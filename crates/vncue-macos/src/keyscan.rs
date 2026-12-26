//! 用系统 OpenSSH 读取并核实对方的主机公钥。
//!
//! 单靠 `ssh-keyscan` 只能看到对方出示的公钥，公钥可以被别人照抄。
//! 因此再用只认这把公钥的 `ssh` 完成一次密钥交换，确认对方持有私钥。
//! 不登录、不执行命令、不读写用户的 `known_hosts`。

use std::net::IpAddr;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(6);
const ALIAS: &str = "vncue-check";

/// 返回核实过的 `SHA256:` 指纹。`ifindex` 用于只在某个接口上有效的地址。
pub async fn fingerprint(addr: IpAddr, ifindex: u32, port: u16) -> Option<String> {
    let host = scoped(addr, ifindex);
    let port = port.to_string();
    let scan = Command::new("/usr/bin/ssh-keyscan")
        .args(["-T", "3", "-t", "ed25519,ecdsa,rsa", "-p", &port, &host])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let scan = timeout(LIMIT, scan).await.ok()?.ok()?;
    let key = preferred_key(&String::from_utf8_lossy(&scan.stdout))?;
    if !holds_key(&host, &port, &key).await {
        return None;
    }
    hash(&key).await
}

/// 从扫描结果里取一把公钥，返回“类型 内容”两段。
fn preferred_key(text: &str) -> Option<String> {
    let keys: Vec<(&str, &str)> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut parts = l.split_whitespace().skip(1);
            Some((parts.next()?, parts.next()?))
        })
        .collect();
    ["ssh-ed25519", "ecdsa-sha2-nistp256", "ssh-rsa"]
        .iter()
        .find_map(|kind| keys.iter().find(|(k, _)| k == kind))
        .map(|(k, body)| format!("{k} {body}"))
}

/// IPv6 链路本地地址要写明接口，否则系统会走默认接口。
fn scoped(addr: IpAddr, ifindex: u32) -> String {
    if vncue_core::model::is_link_local_v6(&addr) && ifindex != 0 { format!("{addr}%{ifindex}") } else { addr.to_string() }
}

async fn holds_key(host: &str, port: &str, key: &str) -> bool {
    let kind = key.split(' ').next().unwrap_or_default();
    let algorithms = if kind == "ssh-rsa" { "rsa-sha2-512,rsa-sha2-256" } else { kind };
    let Some(file) = KnownHosts::write(key) else { return false };
    let output = Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-p", port])
        .args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "GlobalKnownHostsFile=/dev/null"])
        .args(["-o", "PreferredAuthentications=none", "-o", "PubkeyAuthentication=no", "-o", "ConnectTimeout=3"])
        .args(["-o", &format!("HostKeyAlias={ALIAS}"), "-o", &format!("HostKeyAlgorithms={algorithms}")])
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", file.0.display()))
        .args(["-l", ALIAS, "--", host])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .output();
    // 走到认证这一步说明密钥交换的签名已经通过。
    matches!(timeout(LIMIT, output).await, Ok(Ok(out)) if String::from_utf8_lossy(&out.stderr).contains("Permission denied"))
}

/// 只供这一次核实使用的临时文件，用完即删。
struct KnownHosts(std::path::PathBuf);

impl KnownHosts {
    fn write(key: &str) -> Option<Self> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vncue-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).ok()?;
        let this = Self(path);
        writeln!(file, "{ALIAS} {key}").ok()?;
        Some(this)
    }
}

impl Drop for KnownHosts {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn hash(key: &str) -> Option<String> {
    let mut child = Command::new("/usr/bin/ssh-keygen")
        .args(["-l", "-E", "sha256", "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(format!("{key}\n").as_bytes()).await.ok()?;
    let out = timeout(LIMIT, child.wait_with_output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    vncue_core::handoff::check_fingerprint(text.split_whitespace().nth(1)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_local_addresses_name_their_interface() {
        assert_eq!(scoped("fe80::1".parse().unwrap(), 4), "fe80::1%4");
        assert_eq!(scoped("169.254.2.1".parse().unwrap(), 4), "169.254.2.1");
    }

    #[test]
    fn picks_the_strongest_known_key() {
        let text = "# host:22 SSH-2.0\n10.0.0.2 ssh-rsa AAAAB3\n10.0.0.2 ssh-ed25519 AAAAC3\n";
        assert_eq!(preferred_key(text).as_deref(), Some("ssh-ed25519 AAAAC3"));
        assert_eq!(preferred_key("# nothing\n"), None);
    }
}
