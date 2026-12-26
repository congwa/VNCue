//! 把随应用附带的 `vncue` 链接到用户的命令目录，不需要管理员权限。

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn bundled() -> Option<PathBuf> {
    let path = env::current_exe().ok()?.canonicalize().ok()?.with_file_name("vncue");
    path.is_file().then_some(path)
}

fn places() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
    [Some(PathBuf::from("/usr/local/bin")), home].into_iter().flatten().collect()
}

pub fn installed() -> Option<String> {
    let target = bundled()?;
    places().into_iter().map(|d| d.join("vncue")).find(|l| l.canonicalize().is_ok_and(|t| t == target)).map(|l| l.display().to_string())
}

pub fn install() -> Result<String, String> {
    if let Some(path) = installed() {
        return Ok(path);
    }
    let target = bundled().ok_or("应用中没有命令行程序")?;
    let mut problem = String::new();
    for dir in places() {
        match link(&target, &dir) {
            Ok(path) => return Ok(path.display().to_string()),
            Err(e) => problem = e,
        }
    }
    Err(problem)
}

fn link(target: &Path, dir: &Path) -> Result<PathBuf, String> {
    let link = dir.join("vncue");
    match fs::symlink_metadata(&link) {
        // 只替换指向旧版 VNCue 的链接，不动别的同名文件。
        Ok(meta) if meta.is_symlink() && fs::read_link(&link).is_ok_and(|t| t.ends_with("Contents/MacOS/vncue")) => {
            fs::remove_file(&link).map_err(|e| e.to_string())?;
        }
        Ok(_) => return Err(format!("{} 已存在", link.display())),
        Err(_) => {}
    }
    if dir.ends_with(".local/bin") {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    symlink(target, &link).map_err(|e| e.to_string())?;
    Ok(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_replaces_someone_elses_command() {
        let dir = env::temp_dir().join(format!("vncue-cli-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        fs::write(&target, "").unwrap();
        fs::write(dir.join("vncue"), "别人的程序").unwrap();
        assert!(link(&target, &dir).is_err());
        assert_eq!(fs::read_to_string(dir.join("vncue")).unwrap(), "别人的程序");
        fs::remove_file(dir.join("vncue")).unwrap();
        symlink("/Applications/Old.app/Contents/MacOS/vncue", dir.join("vncue")).unwrap();
        assert!(link(&target, &dir).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
