//! 偏好文件的读写。写入先落到临时文件再替换，中断时保留旧内容。

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use vncue_core::prefs::{LoadError, Prefs};

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    /// 文件由更新版本写入时只读，避免覆盖。
    read_only: bool,
}

impl Store {
    pub fn open(dir: PathBuf) -> std::io::Result<(Self, Prefs)> {
        if !dir.exists() {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        let mut store = Self { dir, read_only: false };
        let prefs = match fs::read_to_string(store.file()) {
            Ok(text) => match Prefs::parse(&text) {
                Ok(prefs) => prefs,
                Err(LoadError::Newer) => {
                    store.read_only = true;
                    Prefs::default()
                }
                Err(LoadError::Corrupt) => {
                    // 留一份损坏的原件，便于用户找回。
                    if let Err(e) = fs::rename(store.file(), store.spare()) {
                        tracing::warn!(kind = ?e.kind(), "损坏的偏好没有留存");
                    }
                    Prefs::default()
                }
            },
            Err(e) if e.kind() == ErrorKind::NotFound => Prefs::default(),
            Err(e) => return Err(e),
        };
        Ok((store, prefs))
    }

    /// 偏好由更新的版本写入，自己读不懂，也不知道里面有哪些配对。
    pub fn unreadable(&self) -> bool {
        self.read_only
    }

    fn file(&self) -> PathBuf {
        self.dir.join("preferences.json")
    }

    /// 损坏的原件放在哪里。之前留下的不覆盖，用户可能还没找回。
    fn spare(&self) -> PathBuf {
        let name = |n: u32| if n == 1 { "preferences.damaged.json".into() } else { format!("preferences.damaged-{n}.json") };
        (1..).map(|n| self.dir.join(name(n))).find(|p| !p.exists()).expect("总有没用过的名称")
    }

    pub fn save(&self, prefs: &Prefs) -> bool {
        !self.read_only
            && replace(&self.file(), prefs.to_text().as_bytes()).inspect_err(|e| tracing::warn!(kind = ?e.kind(), "偏好没有保存")).is_ok()
    }
}

fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension("json.new");
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temp)?;
    file.write_all(content)?;
    file.sync_all()?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vncue_core::prefs::Device;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vncue-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn saves_privately_and_reads_back() {
        let dir = dir("save");
        let (store, mut prefs) = Store::open(dir.clone()).unwrap();
        prefs.devices.push(Device { id: "d1".into(), name: "Mac".into(), hosts: vec!["a.local".into()], ..Default::default() });
        prefs.default_device = Some("d1".into());
        assert!(store.save(&prefs));
        assert_eq!(Store::open(dir.clone()).unwrap().1, prefs);
        assert_eq!(fs::metadata(dir.join("preferences.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn never_overwrites_a_newer_file_and_keeps_a_damaged_one() {
        let dir = dir("newer");
        fs::create_dir_all(&dir).unwrap();
        let newer = r#"{"schema":99,"settings":{"terminal":"someday"}}"#;
        fs::write(dir.join("preferences.json"), newer).unwrap();
        let (store, prefs) = Store::open(dir.clone()).unwrap();
        assert!(!store.save(&prefs));
        assert_eq!(fs::read_to_string(dir.join("preferences.json")).unwrap(), newer);
        assert!(!dir.join("preferences.damaged.json").exists());
        fs::write(dir.join("preferences.json"), "{oops").unwrap();
        Store::open(dir.clone()).unwrap();
        assert_eq!(fs::read_to_string(dir.join("preferences.damaged.json")).unwrap(), "{oops");
        // 再次损坏时，之前留下的还在。
        fs::write(dir.join("preferences.json"), "{again").unwrap();
        Store::open(dir.clone()).unwrap();
        assert_eq!(fs::read_to_string(dir.join("preferences.damaged.json")).unwrap(), "{oops");
        assert_eq!(fs::read_to_string(dir.join("preferences.damaged-2.json")).unwrap(), "{again");
        fs::remove_dir_all(dir).unwrap();
    }
}
