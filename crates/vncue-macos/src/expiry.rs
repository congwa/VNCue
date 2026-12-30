//! 仅在已绑定、唯一的观看者消失时查询最近几秒。日志和活动标识不出本机。
use serde_json::Value;
use std::time::Duration;
use tokio::{process::Command, time::timeout};

const PREDICATE: &str = r#"(process == "liveactivitiesd" AND eventMessage CONTAINS "Ending overdue activity") OR (process == "ScreenSharingLiveActivityAgent" AND (eventMessage CONTAINS "ActivityState.ended" OR eventMessage CONTAINS "terminate all viewers")) OR (process == "screensharingd" AND (eventMessage CONTAINS "release UDP screen sending" OR eventMessage CONTAINS "DisconnectViewerCallback - marking"))"#;
const ENFORCER: &str = "/System/Library/PrivateFrameworks/SessionCore.framework/Support/liveactivitiesd";
const AGENT: &str =
    "/System/Library/CoreServices/RemoteManagement/ScreenSharingLiveActivityAgent.app/Contents/MacOS/ScreenSharingLiveActivityAgent";
const SERVER: &str = "/System/Library/CoreServices/RemoteManagement/screensharingd.bundle/Contents/MacOS/screensharingd";

pub async fn confirmed(daemon: u32) -> bool {
    let Ok(Ok(out)) = timeout(
        Duration::from_secs(4),
        Command::new("/usr/bin/log")
            .args(["show", "--style", "ndjson", "--info", "--last", "12s", "--predicate", PREDICATE])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    else {
        return false;
    };
    out.status.success()
        && out.stdout.len() < 256 * 1024
        && std::str::from_utf8(&out.stdout).ok().is_some_and(|s| matches_chain(s, daemon) == Some(true))
}

// 先按系统可执行文件筛选，再核对活动、代理和原 TCP 服务进程。其他停止顺序或格式一律不接受。
fn matches_chain(text: &str, daemon: u32) -> Option<bool> {
    let mut id = None;
    let mut ended = false;
    let mut disconnect = false;
    let mut marking = false;
    let mut released = false;
    let mut last = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).ok()?;
        if row["finished"] == 1 {
            continue;
        }
        let ts = row["machTimestamp"].as_u64()?;
        if ts < last {
            return None;
        }
        last = ts;
        let pid = row["processID"].as_u64()?;
        let msg = row["eventMessage"].as_str()?;
        match row["processImagePath"].as_str()? {
            ENFORCER if row["category"] == "durationEnforcerParticipant" && id.is_none() => {
                let value = msg.strip_prefix("Ending overdue activity: ")?;
                let (uuid, agent) = value.split_once('.')?;
                if uuid.len() != 36 || !uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                    return None;
                }
                id = Some((value.to_owned(), agent.parse::<u64>().ok()?));
            }
            AGENT => {
                let (activity, agent) = id.as_ref()?;
                if *agent != pid {
                    return None;
                }
                if msg == "Calling disconnect on com.apple.screensharing.agent to terminate all viewers" && ended {
                    disconnect = true; // 系统会重复通知
                } else if !ended
                    && msg.contains(&format!("SubscribedActivity(identifier: \"{activity}\", state: ActivityKit.ActivityState.ended,"))
                    && msg.contains("attributesType: Attributes type: IPActivityAttributes")
                    && msg.matches("ActivityState.ended").count() == 1
                {
                    ended = true;
                } else {
                    return None;
                }
            }
            SERVER if pid == u64::from(daemon) && disconnect => {
                if msg.starts_with("DisconnectViewerCallback - marking connection ") && !marking {
                    marking = true;
                } else if msg == "release UDP screen sending" && marking && !released {
                    released = true
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(released)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requires_one_complete_ordered_chain() {
        let id = "00000000-0000-0000-0000-000000000001.42";
        let log = |image: &str, msg: &str| {
            json!({"processImagePath":image,"machTimestamp":123,"processID":42,"eventMessage":msg,"category":"durationEnforcerParticipant"})
                .to_string()
        };
        let stop = log(AGENT, "Calling disconnect on com.apple.screensharing.agent to terminate all viewers");
        let lines = [
            log(ENFORCER, &format!("Ending overdue activity: {id}")),
            log(
                AGENT,
                &format!(
                    "SubscribedActivity(identifier: \"{id}\", state: ActivityKit.ActivityState.ended, attributesType: Attributes type: IPActivityAttributes"
                ),
            ),
            stop.clone(),
            log(SERVER, "DisconnectViewerCallback - marking connection 0 for removal"),
            log(SERVER, "release UDP screen sending"),
            stop.clone(),
            stop,
        ];
        let data = lines.join("\n");
        assert_eq!(matches_chain(&data, 42), Some(true));
        for n in 0..5 {
            let mut missing = lines.to_vec();
            missing.remove(n);
            assert_ne!(matches_chain(&missing.join("\n"), 42), Some(true));
        }
        assert_ne!(matches_chain(&data, 1), Some(true));
        assert_ne!(matches_chain(&data.replacen(id, "00000000-0000-0000-0000-000000000002.42", 1), 42), Some(true));
        assert_ne!(matches_chain(&data.replace(AGENT, "/tmp/ScreenSharingLiveActivityAgent"), 42), Some(true));
        assert_ne!(matches_chain(&format!("{data}\n{data}"), 42), Some(true));
    }
}
