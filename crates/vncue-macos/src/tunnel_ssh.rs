//! 用隧道专用密钥连接对方。对方只会运行固定的 `vncue tunnel-agent`，这里不请求任何命令。

use crate::keyscan::scoped;
use std::net::IpAddr;
use std::path::Path;
use std::process::Stdio;
use tokio::process::{Child, Command};
use vncue_core::tunnel::DownReason;
use vncue_keys::tunnel_keys::{KEY, KNOWN_HOSTS};

pub struct Target<'a> {
    pub addr: IpAddr,
    pub ifindex: u32,
    pub port: u16,
    pub user: &'a str,
    pub pair: &'a str,
}

/// `dir` 是这个配对的密钥目录。在里面运行，参数里就不会出现带空格的路径。
pub fn command(dir: &Path, target: &Target) -> Command {
    let mut c = Command::new("/usr/bin/ssh");
    c.current_dir(dir)
        .args(["-F", "/dev/null", "-T"])
        // 对方断开时写的理由也会进入普通日志，只留 ssh 自己的致命错误。
        .args(["-o", "LogLevel=FATAL"])
        .args(["-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none"])
        .args(["-o", &format!("IdentityFile=./{KEY}"), "-o", "PreferredAuthentications=publickey"])
        .args(["-o", "StrictHostKeyChecking=yes", "-o", &format!("UserKnownHostsFile=./{KNOWN_HOSTS}")])
        .args(["-o", "GlobalKnownHostsFile=/dev/null", "-o", "HostKeyAlgorithms=ssh-ed25519", "-o", "UpdateHostKeys=no"])
        .args(["-o", &format!("HostKeyAlias={}", target.pair)])
        .args(["-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3"])
        .args(["-o", "ClearAllForwardings=yes", "-o", "ForwardAgent=no", "-o", "ControlPath=none"])
        .args(["-p", &target.port.to_string(), "-l", target.user, "--", &scoped(target.addr, target.ifindex)])
        .env("LC_ALL", "C")
        .kill_on_drop(true);
    c
}

pub fn spawn(dir: &Path, target: &Target) -> std::io::Result<Child> {
    command(dir, target).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
}

/// 按 ssh 自己的错误判断为什么没连上。
pub fn reason(stderr: &str) -> DownReason {
    let mut lines = stderr.lines().map(str::trim);
    if lines.clone().any(|l| l == "Host key verification failed.") {
        DownReason::HostKey
    } else if lines.any(|l| l.split_once(": ").is_some_and(|(who, why)| who.contains('@') && why.starts_with("Permission denied ("))) {
        DownReason::Denied
    } else {
        DownReason::Lost
    }
}
