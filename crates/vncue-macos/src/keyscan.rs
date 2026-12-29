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
use vncue_core::engine::Proof;

const LIMIT: Duration = Duration::from_secs(6);
const ALIAS: &str = "vncue-check";

/// 返回核实过的 `SHA256:` 指纹。`ifindex` 用于只在某个接口上有效的地址。
pub async fn fingerprint(addr: IpAddr, ifindex: u32, port: u16) -> Option<String> {
    let host = scoped(addr, ifindex);
    let port = port.to_string();
    let key = offered(&host, &port, "ed25519,ecdsa,rsa").await?;
    if !holds_key(&host, &port, &key).await {
        return None;
    }
    hash(&key).await
}

/// 这个地址的 sshd 是不是 `proof` 所指的那台，以及核实过的指纹。没读到时为空。
pub async fn holds(addr: IpAddr, ifindex: u32, port: u16, proof: &Proof) -> (Option<bool>, Option<String>) {
    let key = match proof {
        Proof::Key(key) => key.as_str(),
        Proof::Fingerprint(saved) => {
            let found = fingerprint(addr, ifindex, port).await;
            return (found.as_ref().map(|f| f == saved), found.filter(|f| f == saved));
        }
    };
    let host = scoped(addr, ifindex);
    let port = port.to_string();
    match offered(&host, &port, "ed25519").await {
        Some(found) if found != key => (Some(false), None),
        // 公钥相同却没有通过，可能是中途断开，也可能是照抄的，都不算数。
        Some(_) if holds_key(&host, &port, key).await => (Some(true), hash(key).await),
        _ => (None, None),
    }
}

/// 对方出示的公钥。
async fn offered(host: &str, port: &str, kinds: &str) -> Option<String> {
    let scan = Command::new("/usr/bin/ssh-keyscan")
        .args(["-T", "3", "-t", kinds, "-p", port, host])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let scan = timeout(LIMIT, scan).await.ok()?.ok()?;
    preferred_key(&String::from_utf8_lossy(&scan.stdout))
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
pub(crate) fn scoped(addr: IpAddr, ifindex: u32) -> String {
    if vncue_core::model::is_link_local_v6(&addr) && ifindex != 0 { format!("{addr}%{ifindex}") } else { addr.to_string() }
}

async fn holds_key(host: &str, port: &str, key: &str) -> bool {
    let kind = key.split(' ').next().unwrap_or_default();
    let algorithms = if kind == "ssh-rsa" { "rsa-sha2-512,rsa-sha2-256" } else { kind };
    let Some(file) = KnownHosts::write(key) else { return false };
    let output = Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-p", port])
        // 对方断开时写的理由、协商失败时报的算法名都会进入普通日志，内容由对方决定。只留 ssh 自己的致命错误。
        .args(["-o", "LogLevel=FATAL"])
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
    matches!(timeout(LIMIT, output).await, Ok(Ok(out)) if reached_login(&String::from_utf8_lossy(&out.stderr)))
}

/// 走到登录被拒绝这一步，说明密钥交换的签名已经通过。整行都要是 ssh 自己的格式。
fn reached_login(stderr: &str) -> bool {
    let mut lines = stderr.lines().filter(|l| !l.trim().is_empty());
    let refused = |l: &str| l.strip_prefix(ALIAS).is_some_and(|l| l.starts_with('@') && l.contains(": Permission denied ("));
    lines.next().is_some_and(refused) && lines.next().is_none()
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

    #[test]
    fn only_the_whole_refusal_from_ssh_counts() {
        assert!(reached_login("vncue-check@10.0.0.2: Permission denied (publickey,password).\r\n"));
        for forged in [
            "",
            "Permission denied",
            "Received disconnect from 10.0.0.2 port 22:2: vncue-check@10.0.0.2: Permission denied (publickey).",
            "Received disconnect from 10.0.0.2 port 22:2: x\nvncue-check@10.0.0.2: Permission denied (publickey).",
        ] {
            assert!(!reached_login(forged), "{forged}");
        }
    }

    /// 临时密钥，返回目录和公钥。
    fn new_key(name: &str) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("vncue-key-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let made = std::process::Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "test", "-f"])
            .arg(dir.join("key"))
            .status();
        assert!(made.unwrap().success());
        let text = std::fs::read_to_string(dir.join("key.pub")).unwrap();
        let key = text.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        (dir, key)
    }

    #[tokio::test]
    async fn accepts_a_server_that_holds_the_key() {
        let (dir, key) = new_key("real");
        // 先占一个空闲端口再让给 sshd。
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut server = std::process::Command::new("/usr/sbin/sshd")
            .args(["-D", "-f", "/dev/null", "-o", "ListenAddress=127.0.0.1", "-o", "PidFile=none", "-o", "PerSourcePenalties=no"])
            .args(["-p", &port.to_string(), "-h"])
            .arg(dir.join("key"))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..100 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        let right = holds_key("127.0.0.1", &port.to_string(), &key).await;
        let (other, wrong_key) = new_key("other");
        let wrong = holds_key("127.0.0.1", &port.to_string(), &wrong_key).await;
        let local = "127.0.0.1".parse().unwrap();
        let same = holds(local, 0, port, &Proof::Key(key)).await;
        let by_print = holds(local, 0, port, &Proof::Fingerprint(same.1.clone().unwrap_or_default())).await;
        let other_mac = holds(local, 0, port, &Proof::Key(wrong_key)).await;
        server.kill().unwrap();
        server.wait().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
        assert!(right, "真正持有私钥的服务要能通过");
        assert!(!wrong, "出示别的公钥不能通过");
        assert!(same.0 == Some(true) && same.1.is_some());
        assert_eq!(by_print, same);
        assert_eq!(other_mac, (Some(false), None));
    }

    /// 没有私钥的服务：密钥交换之前就断开，把 ssh 的话写进断开理由或算法名里。
    #[tokio::test]
    async fn rejects_a_server_that_only_imitates_the_refusal() {
        use std::io::{BufRead, BufReader, Write};
        let line = "vncue-check@127.0.0.1: Permission denied (publickey,password).";
        let text = |s: &str| [&(s.len() as u32).to_be_bytes()[..], s.as_bytes()].concat();
        let packet = |body: Vec<u8>| {
            let pad = 16 - (body.len() + 5) % 8;
            [&((body.len() + pad + 1) as u32).to_be_bytes()[..], &[pad as u8], &body, &vec![0; pad]].concat()
        };
        let disconnect = |reason: &str| packet([vec![1, 0, 0, 0, 2], text(reason), text("")].concat());
        let offer = |kex: &str| {
            let lists = [kex, line, "aes128-ctr", "aes128-ctr", "hmac-sha2-256", "hmac-sha2-256", "none", "none", "", ""];
            packet([vec![20], vec![7; 16], lists.iter().flat_map(|l| text(l)).collect(), vec![0; 5]].concat())
        };
        let (dir, key) = new_key("fake");
        for answer in [
            disconnect("Permission denied"),
            disconnect(line),
            disconnect(&format!("x\r\n{line}")),
            offer("curve25519-sha256"),
            offer(line),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port().to_string();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.write_all(b"SSH-2.0-OpenSSH_9.9\r\n").unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut String::new()).unwrap();
                stream.write_all(&answer).unwrap();
                // 等对方先断开。
                let _ = std::io::copy(&mut reader, &mut std::io::sink());
            });
            assert!(!holds_key("127.0.0.1", &port, &key).await);
            server.join().unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
