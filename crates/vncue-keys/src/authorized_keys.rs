//! 在用户的 `authorized_keys` 中增删 VNCue 自己的行。其他内容逐字节保留。

use crate::replace;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use vncue_core::tunnel_wire::{check_id, check_key};

const START: &[u8] = b"restrict,command=\"";
const MARK: &str = "vncue:";

/// 同一进程里的改动逐个进行，避免互相覆盖。
static EDITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug)]
pub struct AuthorizedKeys {
    path: PathBuf,
    /// 包内的 `vncue`，由 sshd 运行。
    program: PathBuf,
}

/// 自己写的一行。
struct Ours {
    pair: String,
    key: String,
}

impl AuthorizedKeys {
    pub fn new(path: PathBuf, program: PathBuf) -> Self {
        Self { path, program }
    }

    pub fn add(&self, pair: &str, key: &str) -> io::Result<()> {
        let line = line(&self.program, pair, key)?;
        self.edit(|old| {
            let mut out: Vec<u8> = lines(old).filter(|l| ours(l).is_none_or(|o| o.pair != pair)).flatten().copied().collect();
            if out.last().is_some_and(|b| *b != b'\n') {
                out.push(b'\n');
            }
            out.extend(line.as_bytes());
            out
        })
    }

    pub fn remove(&self, pair: &str) -> io::Result<()> {
        self.edit(|old| lines(old).filter(|l| ours(l).is_none_or(|o| o.pair != pair)).flatten().copied().collect())
    }

    /// 只留下这些配对的行，并改成应用现在的位置。
    pub fn retain(&self, pairs: &[String]) -> io::Result<()> {
        self.edit(|old| {
            let keep = |l: &[u8]| match ours(l) {
                None => l.to_vec(),
                Some(o) if pairs.contains(&o.pair) => line(&self.program, &o.pair, &o.key).map_or_else(|_| l.to_vec(), String::into_bytes),
                Some(_) => vec![],
            };
            lines(old).flat_map(keep).collect()
        })
    }

    fn edit(&self, change: impl FnOnce(&[u8]) -> Vec<u8>) -> io::Result<()> {
        let _one = EDITING.lock().unwrap_or_else(|e| e.into_inner());
        // 文件是符号链接时，改链接指向的那个，不替换链接本身。
        let path = match fs::canonicalize(&self.path) {
            Ok(path) => path,
            Err(e) if e.kind() == ErrorKind::NotFound => match fs::read_link(&self.path) {
                Ok(target) => self.path.parent().unwrap_or(Path::new("/")).join(target),
                Err(_) => self.path.clone(),
            },
            Err(e) => return Err(e),
        };
        let (old, mode) = match fs::read(&path) {
            Ok(old) => (old, fs::metadata(&path)?.permissions().mode() & 0o777),
            Err(e) if e.kind() == ErrorKind::NotFound => (vec![], 0o600),
            Err(e) => return Err(e),
        };
        let new = change(&old);
        if new == old {
            return Ok(());
        }
        if let Some(dir) = path.parent().filter(|d| !d.exists()) {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        replace(&path, &new, mode)
    }
}

fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split_inclusive(|b| *b == b'\n')
}

fn ours(line: &[u8]) -> Option<Ours> {
    let text = std::str::from_utf8(line.strip_prefix(START)?).ok()?.trim_end();
    let (rest, mark) = text.rsplit_once(' ')?;
    let pair = check_id(mark.strip_prefix(MARK)?)?;
    let (_, key) = rest.rsplit_once("\" ")?;
    Some(Ours { pair, key: check_key(key)? })
}

fn line(program: &Path, pair: &str, key: &str) -> io::Result<String> {
    let invalid = || io::Error::from(ErrorKind::InvalidInput);
    let program = program.to_str().filter(|p| !p.chars().any(char::is_control)).ok_or_else(invalid)?;
    let (pair, key) = (check_id(pair).ok_or_else(invalid)?, check_key(key).ok_or_else(invalid)?);
    // 先按 shell 的规则加引号，再按 authorized_keys 的规则转义。
    let command = format!("'{}' tunnel-agent --pair {pair}", program.replace('\'', r"'\''")).replace('"', "\\\"");
    Ok(format!("restrict,command=\"{command}\" {key} {MARK}{pair}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_dir;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn key(c: &str) -> String {
        format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}", c.repeat(43))
    }

    fn file(dir: &Path) -> AuthorizedKeys {
        AuthorizedKeys::new(dir.join("ssh/authorized_keys"), "/Applications/VNCue.app/Contents/MacOS/vncue".into())
    }

    #[test]
    fn everything_else_stays_byte_for_byte() {
        // 空文件、末尾没有换行、非 UTF-8、CRLF，以及长得像但不是自己写的行。
        let lookalike = format!("restrict,command=\"x\" {} vncue:nope\n", key("z"));
        for before in [&b""[..], b"ssh-rsa AAAA me", b"# \xff\xfe\r\n\n  ssh-rsa AAAA x\r\n", lookalike.as_bytes()] {
            let dir = temp_dir("bytes");
            let f = file(&dir);
            fs::create_dir_all(dir.join("ssh")).unwrap();
            fs::write(&f.path, before).unwrap();
            f.add(A, &key("a")).unwrap();
            f.add(B, &key("b")).unwrap();
            f.add(A, &key("c")).unwrap();
            let text = fs::read(&f.path).unwrap();
            assert!(text.starts_with(before));
            assert_eq!(lines(&text).filter(|l| ours(l).is_some()).count(), 2);
            f.remove(A).unwrap();
            f.retain(&[]).unwrap();
            let mut expected = before.to_vec();
            if before.last().is_some_and(|b| *b != b'\n') {
                expected.push(b'\n');
            }
            assert_eq!(fs::read(&f.path).unwrap(), expected);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn links_and_permissions_survive() {
        let dir = temp_dir("link");
        let f = file(&dir);
        fs::create_dir_all(dir.join("ssh")).unwrap();
        fs::write(dir.join("real"), "ssh-rsa AAAA me\n").unwrap();
        fs::set_permissions(dir.join("real"), fs::Permissions::from_mode(0o400)).unwrap();
        std::os::unix::fs::symlink("../real", &f.path).unwrap();
        f.add(A, &key("a")).unwrap();
        assert!(fs::symlink_metadata(&f.path).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(dir.join("real")).unwrap().lines().count(), 2);
        assert_eq!(fs::metadata(dir.join("real")).unwrap().permissions().mode() & 0o777, 0o400);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = temp_dir("fail");
        let f = file(&dir);
        fs::create_dir_all(dir.join("ssh")).unwrap();
        fs::write(&f.path, "keep\n").unwrap();
        fs::set_permissions(dir.join("ssh"), fs::Permissions::from_mode(0o500)).unwrap();
        assert!(f.add(A, &key("a")).is_err());
        fs::set_permissions(dir.join("ssh"), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(fs::read_to_string(&f.path).unwrap(), "keep\n");
        assert_eq!(fs::read_dir(dir.join("ssh")).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_to_do_creates_nothing_and_new_files_are_private() {
        let dir = temp_dir("new");
        let f = file(&dir);
        f.retain(&[]).unwrap();
        f.remove(A).unwrap();
        assert!(!dir.join("ssh").exists());
        f.add(A, &key("a")).unwrap();
        assert_eq!(fs::metadata(dir.join("ssh")).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&f.path).unwrap().permissions().mode() & 0o777, 0o600);
        // 应用换了位置，路径里还有引号和空格。
        let moved = AuthorizedKeys::new(f.path.clone(), "/Users/me/It's \"new\"/vncue".into());
        moved.retain(&[A.into()]).unwrap();
        let text = fs::read_to_string(&f.path).unwrap();
        assert!(text.starts_with(r#"restrict,command="'/Users/me/It'\''s \"new\"/vncue' tunnel-agent --pair aaaa"#), "{text}");
        moved.retain(&[A.into()]).unwrap();
        assert_eq!(fs::read_to_string(&f.path).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hostile_values_never_reach_the_file() {
        let dir = temp_dir("bad");
        let f = file(&dir);
        assert!(f.add("x\nssh-rsa", &key("a")).is_err());
        assert!(f.add(A, "ssh-ed25519 AAAA\nssh-rsa AAAA").is_err());
        let odd = AuthorizedKeys::new(f.path.clone(), "/tmp/a\nssh-rsa AAAA".into());
        assert!(odd.add(A, &key("a")).is_err());
        assert!(!f.path.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
