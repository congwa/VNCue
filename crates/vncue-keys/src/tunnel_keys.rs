//! 每个配对一个目录，存放它专用的私钥和对方的主机公钥。

use crate::replace;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vncue_core::tunnel_wire::{check_id, check_key};

pub const KEY: &str = "key";
pub const KNOWN_HOSTS: &str = "known_hosts";

#[derive(Clone, Debug)]
pub struct TunnelKeys {
    root: PathBuf,
    host_key: PathBuf,
}

impl TunnelKeys {
    /// `dir` 是 VNCue 的数据目录。
    pub fn new(dir: &Path) -> Self {
        Self::with_host_key(dir, "/etc/ssh/ssh_host_ed25519_key.pub".into())
    }

    /// 本机的 sshd 用的是别的主机密钥。
    pub fn with_host_key(dir: &Path, host_key: PathBuf) -> Self {
        Self { root: dir.join("tunnels"), host_key }
    }

    /// 本机的主机公钥，对方用它确认连到的是这台。从未打开过远程登录时没有。
    pub fn host_key(&self) -> Option<String> {
        check_key(fs::read_to_string(&self.host_key).ok()?.trim())
    }

    pub fn dir(&self, pair: &str) -> io::Result<PathBuf> {
        Ok(self.root.join(check_id(pair).ok_or(ErrorKind::InvalidInput)?))
    }

    /// 生成新密钥，返回公钥。
    pub fn create(&self, pair: &str) -> io::Result<String> {
        let dir = self.dir(pair)?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let made = Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", KEY])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        let key = fs::read_to_string(dir.join("key.pub"));
        match key.ok().filter(|_| made.success()).and_then(|k| check_key(k.trim())) {
            Some(key) => Ok(key),
            None => {
                self.remove(pair)?;
                Err(io::Error::other("ssh-keygen"))
            }
        }
    }

    /// 隧道只认这把主机公钥。
    pub fn trust(&self, pair: &str, host_key: &str) -> io::Result<()> {
        let key = check_key(host_key).ok_or(ErrorKind::InvalidInput)?;
        replace(&self.dir(pair)?.join(KNOWN_HOSTS), format!("{pair} {key}\n").as_bytes(), 0o600)
    }

    pub fn remove(&self, pair: &str) -> io::Result<()> {
        gone(fs::remove_dir_all(self.dir(pair)?))
    }

    /// 清理不再使用的，例如配对中途退出时留下的。
    pub fn retain(&self, pairs: &[String]) -> io::Result<()> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(e) => return gone(Err(e)),
        };
        for entry in entries.flatten() {
            let pair = entry.file_name().to_str().and_then(check_id);
            if let Some(pair) = pair.filter(|p| !pairs.contains(p)) {
                self.remove(&pair)?;
            }
        }
        Ok(())
    }
}

fn gone(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_dir;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn keys_are_private_and_unused_ones_are_removed() {
        let dir = temp_dir("keys");
        let keys = TunnelKeys::new(&dir);
        let (a, b) = ("a".repeat(32), "b".repeat(32));
        let key = keys.create(&a).unwrap();
        assert_ne!(keys.create(&b).unwrap(), key);
        keys.trust(&a, &key).unwrap();
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let place = keys.dir(&a).unwrap();
        assert_eq!((mode(place.clone()), mode(place.join(KEY)), mode(place.join(KNOWN_HOSTS))), (0o700, 0o600, 0o600));
        assert_eq!(fs::read_to_string(place.join(KNOWN_HOSTS)).unwrap(), format!("{a} {key}\n"));
        keys.retain(std::slice::from_ref(&a)).unwrap();
        assert!(place.exists() && !keys.dir(&b).unwrap().exists());
        keys.remove(&a).unwrap();
        keys.remove(&a).unwrap();
        assert!(keys.dir("../x").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
