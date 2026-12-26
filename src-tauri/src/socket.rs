//! 命令行入口：当前用户专用的 Unix 域套接字，每个连接一问一答。

use crate::runtime::Handle;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use vncue_core::ipc::{ErrorCode, MAX_LINE, PROTOCOL, Reply, Request, Response};

pub fn path(dir: &Path) -> PathBuf {
    dir.join("vncue.sock")
}

pub async fn serve(path: PathBuf, handle: Handle) -> std::io::Result<()> {
    if UnixStream::connect(&path).await.is_ok() {
        // 已有实例在用，不抢占。
        return Err(std::io::ErrorKind::AddrInUse.into());
    }
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    loop {
        let (stream, _) = listener.accept().await?;
        if !same_user(&stream) {
            continue;
        }
        let handle = handle.clone();
        tokio::spawn(async move {
            let _ = answer(stream, handle).await;
        });
    }
}

fn same_user(stream: &UnixStream) -> bool {
    let (mut uid, mut gid) = (0, 0);
    unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == libc::getuid() }
}

async fn answer(mut stream: UnixStream, handle: Handle) -> std::io::Result<()> {
    let (reader, mut writer) = stream.split();
    let mut line = String::new();
    let mut reader = BufReader::new(reader.take(MAX_LINE as u64));
    match tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await {
        Ok(Ok(n)) if n > 0 => {}
        _ => return Ok(()),
    }
    let (id, reply) = match serde_json::from_str::<Request>(&line) {
        Ok(r) if r.protocol == PROTOCOL => (r.id, handle.cli(r.action).await),
        Ok(r) => (r.id, protocol_error()),
        Err(_) => (String::new(), protocol_error()),
    };
    let mut text = serde_json::to_string(&Response { protocol: PROTOCOL, id, reply })?;
    text.push('\n');
    writer.write_all(text.as_bytes()).await
}

fn protocol_error() -> Reply {
    Reply::Error { code: ErrorCode::Protocol, message: "VNCue 与命令行的版本不一致，请重新安装命令行。".into() }
}
