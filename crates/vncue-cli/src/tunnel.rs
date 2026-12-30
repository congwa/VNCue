//! 隧道相关的命令，多数不由用户直接运行。

use crate::client;
use std::io::{BufRead, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use vncue_core::ipc::{Action, ErrorCode, MAX_LINE, Reply};
use vncue_core::tunnel_wire::{Card, check_id};
use vncue_keys::authorized_keys::AuthorizedKeys;
use vncue_keys::tunnel_keys::TunnelKeys;

const FAILED: u8 = 1;
const UNAVAILABLE: u8 = 3;

pub fn internal(args: &[String]) -> Option<u8> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Some(match args.as_slice() {
        ["tunnel-agent", "--pair", pair] => agent(pair),
        ["pair"] => pair(),
        ["tunnel-cleanup"] => match cleanup() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                FAILED
            }
        },
        _ => return None,
    })
}

/// 由 sshd 启动：在标准输入输出和 VNCue 之间搬运数据，不看内容。VNCue 没有运行时直接退出，不去启动它。
fn agent(pair: &str) -> u8 {
    let Some(pair) = check_id(pair) else { return FAILED };
    let stream = client::places().and_then(|(dir, _)| UnixStream::connect(dir.join("vncue-tunnel.sock")).ok());
    let Some(mut up) = stream.filter(client::same_user) else { return UNAVAILABLE };
    let Ok(mut down) = up.try_clone() else { return FAILED };
    if writeln!(up, "{{\"pair\":\"{pair}\"}}").is_err() {
        return FAILED;
    }
    std::thread::spawn(move || {
        // 标准输入带缓冲，直接用描述符。
        let _ = relay(&mut *raw(0), &mut up);
        let _ = up.shutdown(Shutdown::Write);
    });
    // VNCue 关闭连接后退出，sshd 随之结束这次登录。
    let _ = relay(&mut down, &mut *raw(1));
    0
}

fn raw(fd: i32) -> std::mem::ManuallyDrop<std::fs::File> {
    use std::os::fd::FromRawFd;
    std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) })
}

fn relay(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => to.write_all(&buffer[..n])?,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// 由配对流程经 SSH 运行：标准输入收对方的信息，标准输出给出自己的。
fn pair() -> u8 {
    let mut line = String::new();
    let read = std::io::stdin().lock().take(MAX_LINE as u64).read_line(&mut line);
    let Some(card) = read.ok().and_then(|_| serde_json::from_str::<Card>(&line).ok()) else { return FAILED };
    match client::ask(&Action::Pair { card: Box::new(card) }) {
        Ok(Reply::Paired { card }) => match serde_json::to_string(&card) {
            Ok(text) => {
                println!("{text}");
                0
            }
            Err(_) => FAILED,
        },
        // 正在运行的 VNCue 是旧版，不认识这个请求。
        Ok(Reply::Error { code: ErrorCode::Protocol, .. }) => 2,
        Ok(_) => FAILED,
        Err(_) => UNAVAILABLE,
    }
}

pub fn json(action: &Action) -> u8 {
    match client::ask(action) {
        Ok(Reply::Status { devices, .. }) => {
            println!("{}", serde_json::to_string_pretty(&devices).unwrap_or_default());
            0
        }
        Ok(result @ Reply::Diagnosis { .. }) => {
            println!("{}", serde_json::to_string_pretty(&result).unwrap_or_default());
            0
        }
        Ok(Reply::Tunnels { devices, .. }) => {
            println!("{}", serde_json::to_string_pretty(&devices).unwrap_or_default());
            0
        }
        Ok(Reply::Ambiguous { candidates, .. }) => {
            eprintln!("{}", candidates.join("\n"));
            2
        }
        Ok(Reply::Error { message, .. }) => {
            eprintln!("{message}");
            FAILED
        }
        Ok(_) => FAILED,
        Err(problem) => {
            eprintln!("{problem}");
            UNAVAILABLE
        }
    }
}

/// 卸载前调用，这时 VNCue 已经退出：删除全部配对的授权行、密钥和记录，其他设置不动。
fn cleanup() -> std::io::Result<()> {
    let (dir, keys) = client::places().ok_or(std::io::ErrorKind::NotFound)?;
    // 先撤销授权，中途失败时对方也已经进不来。
    AuthorizedKeys::new(keys, "vncue".into()).retain(&[])?;
    TunnelKeys::new(&dir).retain(&[])?;
    let file = dir.join("preferences.json");
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(()) };
    let Some(new) = without_tunnels(&text) else { return Ok(()) };
    vncue_keys::replace(&file, new.as_bytes(), 0o600)
}

/// 没有配对或读不懂时不改。按通用格式处理，更新版本写入的其他内容也能保留。
fn without_tunnels(text: &str) -> Option<String> {
    let mut prefs: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut found = false;
    for device in prefs.get_mut("devices")?.as_array_mut()? {
        found |= device.as_object_mut().and_then(|d| d.remove("tunnel")).is_some_and(|t| !t.is_null());
    }
    found.then(|| serde_json::to_string_pretty(&prefs).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_keeps_everything_else() {
        let text = r#"{"schema":9,"later":{"a":1},"devices":[{"id":"d1","tunnel":{"pair":"x"}},{"id":"d2","tunnel":null}]}"#;
        let new: serde_json::Value = serde_json::from_str(&without_tunnels(text).unwrap()).unwrap();
        assert_eq!(new, serde_json::json!({"schema":9,"later":{"a":1},"devices":[{"id":"d1"},{"id":"d2"}]}));
        assert_eq!(without_tunnels(r#"{"devices":[{"id":"d1","tunnel":null}]}"#), None);
        assert_eq!(without_tunnels("{oops"), None);
    }

    #[test]
    fn only_exact_internal_commands_match() {
        for args in [&["pair", "x"][..], &["tunnel-agent"], &["tunnel-agent", "--pair"], &["tunnel"]] {
            assert_eq!(internal(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>()), None);
        }
        assert_eq!(internal(&["tunnel-agent".into(), "--pair".into(), "../x".into()]), Some(FAILED));
    }
}
