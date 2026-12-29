//! 与主进程通信。没有运行时先启动已安装的应用，等待有上限。

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vncue_core::ipc::{Action, MAX_LINE, PROTOCOL, Reply, Request, Response};

const START_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(75);
const UNAVAILABLE: &str = "VNCue is not responding. / VNCue 没有响应。";

/// 数据目录和授权文件。开发时换了数据目录，就不动用户自己的授权文件。
pub fn places() -> Option<(PathBuf, PathBuf)> {
    const KEYS: &str = ".ssh/authorized_keys";
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("VNCUE_HOME").map(PathBuf::from)
    {
        let keys = dir.join(KEYS);
        return Some((dir, keys));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some((home.join("Library/Application Support/io.github.congwa.vncue"), home.join(KEYS)))
}

fn socket() -> Option<PathBuf> {
    Some(places()?.0.join("vncue.sock"))
}

pub fn ask(action: &Action) -> Result<Reply, &'static str> {
    let path = socket().ok_or(UNAVAILABLE)?;
    let stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) => start(&path).ok_or(UNAVAILABLE)?,
    };
    exchange(stream, action).ok_or(UNAVAILABLE)
}

fn start(path: &Path) -> Option<UnixStream> {
    // 只启动自己所在的那个应用。
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?;
    let status =
        Command::new("/usr/bin/open").args(["-g", "-a"]).arg(app).args(["--args", "--background"]).stdin(Stdio::null()).status().ok()?;
    if !status.success() {
        return None;
    }
    let end = Instant::now() + START_LIMIT;
    while Instant::now() < end {
        if let Ok(s) = UnixStream::connect(path) {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn exchange(mut stream: UnixStream, action: &Action) -> Option<Reply> {
    if !same_user(&stream) {
        return None;
    }
    stream.set_read_timeout(Some(REPLY_LIMIT)).ok()?;
    let id = format!("cli-{}", std::process::id());
    let mut line = serde_json::to_string(&Request { protocol: PROTOCOL, id: id.clone(), action: action.clone() }).ok()?;
    line.push('\n');
    stream.write_all(line.as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(stream.take(16 * MAX_LINE as u64)).read_line(&mut answer).ok()?;
    let response: Response = serde_json::from_str(&answer).ok()?;
    (response.id == id || response.id.is_empty()).then_some(response.reply)
}

pub fn same_user(stream: &UnixStream) -> bool {
    let (mut uid, mut gid) = (0, 0);
    unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == libc::getuid() }
}
