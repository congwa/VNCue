//! 读取已安装的 Tailscale CLI 的结构化状态。缺失或未登录都不影响本地连接。

use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use vncue_core::view::{TailnetNode, TailnetState};

/// 只认这些固定位置，不从环境变量里找可执行文件。
const PLACES: [&str; 3] =
    ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale"];

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Status {
    backend_state: String,
    #[serde(default)]
    peer: Option<HashMap<String, Peer>>,
    #[serde(rename = "Self", default)]
    own: Option<Own>,
}

#[derive(Deserialize)]
struct Own {
    #[serde(rename = "UserID", default)]
    user: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Peer {
    #[serde(rename = "UserID", default)]
    user: Option<i64>,
    #[serde(rename = "ID")]
    id: String,
    #[serde(default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "TailscaleIPs", default)]
    ips: Option<Vec<String>>,
    #[serde(default)]
    online: bool,
}

pub async fn state() -> TailnetState {
    let Some(cli) = PLACES.iter().map(PathBuf::from).find(|p| p.exists()) else { return TailnetState::NotInstalled };
    let output = Command::new(cli)
        .args(["status", "--json"])
        .env("TAILSCALE_BE_CLI", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(4), output).await {
        Ok(Ok(out)) => parse(&out.stdout),
        _ => TailnetState::Stopped,
    }
}

fn parse(json: &[u8]) -> TailnetState {
    let Ok(status) = serde_json::from_slice::<Status>(json) else { return TailnetState::Stopped };
    match status.backend_state.as_str() {
        "Running" => {}
        "NeedsLogin" | "NoState" => return TailnetState::SignedOut,
        _ => return TailnetState::Stopped,
    }
    let me = status.own.and_then(|o| o.user);
    let mut nodes: Vec<TailnetNode> = status
        .peer
        .unwrap_or_default()
        .into_values()
        .filter(|p| p.os == "macOS")
        .filter_map(|p| {
            let address = p.ips?.into_iter().find(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok())?;
            let name = p.dns_name.split('.').next().filter(|n| !n.is_empty()).unwrap_or(&p.host_name).to_owned();
            Some(TailnetNode { id: p.id, name, address, online: p.online, mine: me.is_some() && p.user == me })
        })
        .collect();
    nodes.sort_by_key(|n| (!n.online, n.name.clone()));
    TailnetState::Running(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_macs_with_addresses() {
        let json = br#"{"BackendState":"Running","Self":{"UserID":7},"Peer":{
            "a":{"ID":"n1","UserID":7,"HostName":"Mini","DNSName":"mini.example.ts.net.","OS":"macOS","TailscaleIPs":["100.64.0.9","fd7a:115c:a1e0::9"],"Online":true},
            "b":{"ID":"n2","HostName":"phone","DNSName":"","OS":"iOS","TailscaleIPs":["100.64.0.10"],"Online":true},
            "c":{"ID":"n3","HostName":"old","DNSName":"","OS":"macOS","TailscaleIPs":null}}}"#;
        let expected = TailnetNode { id: "n1".into(), name: "mini".into(), address: "100.64.0.9".into(), online: true, mine: true };
        assert_eq!(parse(json), TailnetState::Running(vec![expected]));
    }

    #[test]
    fn explains_why_it_is_unavailable() {
        assert_eq!(parse(br#"{"BackendState":"NeedsLogin"}"#), TailnetState::SignedOut);
        assert_eq!(parse(br#"{"BackendState":"Stopped"}"#), TailnetState::Stopped);
        assert_eq!(parse(b"not json"), TailnetState::Stopped);
    }
}
