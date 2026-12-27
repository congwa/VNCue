//! 把随应用附带的 `vncue` 链接到用户的命令目录，不需要管理员权限。

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{env, fs};
use vncue_core::text::{Lang, T};

/// 没有装上的原因。
#[derive(Debug, PartialEq)]
pub enum Problem {
    Missing,
    /// 那个位置上已有别的程序。
    Taken(PathBuf),
    NotWritten(PathBuf),
}

impl Problem {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Problem::Missing => lang.t(T::CliMissing).into(),
            Problem::Taken(path) => lang.cli_taken(&path.display().to_string()),
            Problem::NotWritten(path) => lang.cli_not_written(&path.display().to_string()),
        }
    }
}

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

pub fn install() -> Result<String, Problem> {
    if let Some(path) = installed() {
        return Ok(path);
    }
    let target = bundled().ok_or(Problem::Missing)?;
    let mut problem = Problem::Missing;
    for dir in places() {
        match link(&target, &dir) {
            Ok(path) => return Ok(path.display().to_string()),
            Err(e) => problem = e,
        }
    }
    Err(problem)
}

fn link(target: &Path, dir: &Path) -> Result<PathBuf, Problem> {
    let link = dir.join("vncue");
    let failed = |e: std::io::Error| {
        tracing::warn!(kind = ?e.kind(), "命令行没有装上");
        Problem::NotWritten(link.clone())
    };
    match fs::symlink_metadata(&link) {
        // 只替换指向旧版 VNCue 的链接，不动别的同名文件。
        Ok(meta) if meta.is_symlink() && fs::read_link(&link).is_ok_and(|t| t.ends_with("Contents/MacOS/vncue")) => {
            fs::remove_file(&link).map_err(failed)?;
        }
        Ok(_) => return Err(Problem::Taken(link)),
        Err(_) => {}
    }
    if dir.ends_with(".local/bin") {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    symlink(target, &link).map_err(failed)?;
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
        assert_eq!(link(&target, &dir), Err(Problem::Taken(dir.join("vncue"))));
        assert_eq!(link(&target, &dir.join("gone")), Err(Problem::NotWritten(dir.join("gone/vncue"))));
        for problem in [Problem::Missing, Problem::Taken(dir.join("x")), Problem::NotWritten(dir.join("x"))] {
            assert!(problem.text(Lang::En).is_ascii() || problem.text(Lang::En).contains('’'));
        }
        assert_eq!(fs::read_to_string(dir.join("vncue")).unwrap(), "别人的程序");
        fs::remove_file(dir.join("vncue")).unwrap();
        symlink("/Applications/Old.app/Contents/MacOS/vncue", dir.join("vncue")).unwrap();
        assert!(link(&target, &dir).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
