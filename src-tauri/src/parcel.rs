//! 把文件和文件夹经隧道传给另一台，以及收下对方传来的。
//!
//! 接收时先放进“下载”里的隐藏文件夹，全部收完再移到最终位置，不会留下半个文件，也不覆盖已有的文件。

use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io::{self, SeekFrom};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufRead, AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use vncue_core::parcel::{Answer, MAX_BLOCK, MAX_ITEMS, Parcel, Piece, Refusal, Trouble, check_path, numbered};
use vncue_core::tunnel_wire::check_id;

use crate::tunnel::{read_line, write_line};

/// 断线后，收到一半的内容为接着传保留这么久。
const KEEP: Duration = Duration::from_secs(600);
/// 系统询问能不能使用“下载”时，等用户这么久。
const ASK_LIMIT: Duration = Duration::from_secs(120);
/// 超过这么久没有结果，多半是系统正在询问。
const ASK_SIGN: Duration = Duration::from_millis(1_500);
/// 给磁盘留的余地。
const SPARE: u64 = 64 << 20;
const PREFIX: &str = ".VNCue-";

// ---- 发送 ----

#[derive(Debug)]
enum Kind {
    Folder,
    File { size: u64, mode: u32, modified: i64 },
    Link { target: String },
}

#[derive(Debug)]
struct Item {
    path: Vec<String>,
    source: PathBuf,
    kind: Kind,
}

/// 要传的一批内容，顺序固定，断线后据此接着传。
#[derive(Debug)]
pub struct Load {
    id: String,
    items: Vec<Item>,
}

impl Load {
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(Item::size).sum()
    }

    /// 列出全部内容。要读目录，放在后台线程。
    pub fn scan(id: String, roots: &[PathBuf]) -> Result<Self, Trouble> {
        let mut load = Self { id, items: vec![] };
        let mut taken = HashSet::new();
        for root in roots {
            let name = root.file_name().and_then(|n| n.to_str()).ok_or_else(|| unreadable(root))?;
            // 拖进来的替身按它指向的内容传，里面的原样传。
            let meta = fs::metadata(root).map_err(|_| unreadable(root))?;
            // 不同位置的同名文件一起拖进来时，也不能互相覆盖。
            let name = free_name(name, meta.is_dir(), |n| taken.insert(n.to_lowercase()));
            load.add(vec![name], root.clone(), &meta)?;
        }
        Ok(load)
    }

    fn add(&mut self, path: Vec<String>, source: PathBuf, meta: &Metadata) -> Result<(), Trouble> {
        if self.items.len() >= MAX_ITEMS {
            return Err(Trouble::TooMany);
        }
        if !check_path(&path) {
            return Err(unreadable(&source));
        }
        if meta.is_symlink() {
            let target = fs::read_link(&source).ok().and_then(|t| t.into_os_string().into_string().ok());
            let target = target.ok_or_else(|| unreadable(&source))?;
            self.items.push(Item { path, source, kind: Kind::Link { target } });
        } else if meta.is_file() {
            let kind = file_kind(meta);
            self.items.push(Item { path, source, kind });
        } else if meta.is_dir() {
            let list = fs::read_dir(&source).and_then(Iterator::collect::<io::Result<Vec<_>>>).map_err(|_| unreadable(&source))?;
            self.items.push(Item { path: path.clone(), source, kind: Kind::Folder });
            for entry in list {
                let at = entry.path();
                let name = entry.file_name().into_string().map_err(|_| unreadable(&at))?;
                let meta = entry.metadata().map_err(|_| unreadable(&at))?;
                self.add(path.iter().cloned().chain([name]).collect(), at, &meta)?;
            }
        }
        // 套接字、管道和设备没有可以传的内容。
        Ok(())
    }
}

impl Item {
    fn size(&self) -> u64 {
        if let Kind::File { size, .. } = self.kind { size } else { 0 }
    }

    fn name(&self) -> String {
        self.path.last().cloned().unwrap_or_default()
    }
}

fn file_kind(meta: &Metadata) -> Kind {
    Kind::File { size: meta.len(), mode: meta.mode() & 0o777, modified: meta.mtime() }
}

fn unreadable(at: &Path) -> Trouble {
    Trouble::Unreadable(at.file_name().map_or_else(|| at.display().to_string(), |n| n.to_string_lossy().into_owned()))
}

/// 从原名开始试，直到 `free` 认可。
fn free_name(name: &str, folder: bool, mut free: impl FnMut(&str) -> bool) -> String {
    let mut candidate = name.to_owned();
    let mut n = 1;
    while !free(&candidate) {
        n += 1;
        candidate = numbered(name, folder, n);
    }
    candidate
}

/// 一次发送为什么停下。
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    /// 流断了。连接可能没了，也可能是对方不接收。
    Lost,
    Canceled,
    Trouble(Trouble),
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self {
        Stop::Lost
    }
}

/// 在一条流上发送，从对方指定的位置接着传。`seen` 在进度变化时调用，参数为已传的字节数；对方在等用户允许时为空。
pub async fn send<S>(stream: S, load: &mut Load, cancel: &CancellationToken, seen: impl Fn(Option<u64>)) -> Result<(), Stop>
where
    S: AsyncBufRead + AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = tokio::io::BufReader::new(reader);
    let parcel = Parcel { id: load.id.clone(), items: load.items.len(), bytes: load.bytes() };
    write_line(&mut writer, &parcel).await?;
    let (first, offset) = loop {
        let answer = tokio::select! {
            a = answer(&mut reader) => a?,
            () = cancel.cancelled() => {
                let _ = timeout(Duration::from_secs(1), write_line(&mut writer, &Piece::Cancel)).await;
                return Err(Stop::Canceled);
            }
        };
        match answer {
            Answer::Asking => seen(None),
            Answer::Go { item, offset } if item <= load.items.len() => break (item, offset),
            // 上次其实已经收完，只是没来得及告诉这边。
            Answer::Done => return Ok(()),
            Answer::Refused { reason } => return Err(Stop::Trouble(Trouble::Refused(reason))),
            Answer::Go { .. } => return Err(Stop::Lost),
        }
    };
    let reply = answer(&mut reader);
    tokio::pin!(reply);
    let answered = {
        let work = pump(&mut writer, load, first, offset, cancel, &seen);
        tokio::pin!(work);
        // 对方中途说不行，例如磁盘满了，就不再发。
        tokio::select! {
            biased;
            a = &mut reply => Some(a),
            done = &mut work => match done {
                Ok(()) => None,
                // 对方说完原因就会关闭，写失败时先看看它说了什么。
                Err(Stop::Lost) => Some(timeout(Duration::from_secs(1), &mut reply).await.unwrap_or(Err(io::ErrorKind::TimedOut.into()))),
                Err(other) => return Err(other),
            },
        }
    };
    let last = match answered {
        Some(a) => a?,
        None => reply.await?,
    };
    match last {
        Answer::Done => Ok(()),
        Answer::Refused { reason } => Err(Stop::Trouble(Trouble::Refused(reason))),
        _ => Err(Stop::Lost),
    }
}

async fn answer<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Answer> {
    Ok(serde_json::from_str(&read_line(reader).await?)?)
}

async fn pump<W: AsyncWrite + Unpin>(
    writer: &mut W,
    load: &mut Load,
    first: usize,
    mut offset: u64,
    cancel: &CancellationToken,
    seen: &impl Fn(Option<u64>),
) -> Result<(), Stop> {
    let mut sent = load.items[..first].iter().map(Item::size).sum::<u64>() + offset;
    seen(Some(sent));
    // 前四字节是长度，和内容一起写出去。
    let mut block = vec![0u8; 4 + MAX_BLOCK];
    for item in &mut load.items[first..] {
        if cancel.is_cancelled() {
            write_line(writer, &Piece::Cancel).await?;
            return Err(Stop::Canceled);
        }
        let from = std::mem::take(&mut offset);
        let path = item.path.clone();
        let (size, mode, modified) = match &item.kind {
            Kind::Folder => {
                write_line(writer, &Piece::Folder { path }).await?;
                continue;
            }
            Kind::Link { target } => {
                write_line(writer, &Piece::Link { path, target: target.clone() }).await?;
                continue;
            }
            Kind::File { size, mode, modified } => (*size, *mode, *modified),
        };
        let opened = async {
            let file = tokio::fs::File::open(&item.source).await?;
            let meta = file.metadata().await?;
            io::Result::Ok((file, meta))
        };
        let Ok((mut file, meta)) = opened.await else {
            write_line(writer, &Piece::Cancel).await?;
            return Err(Stop::Trouble(Trouble::Unreadable(item.name())));
        };
        let same = meta.len() == size && meta.mtime() == modified;
        // 清点之后又改过：按现在的内容从头传，对方会丢掉之前那一段。
        let from = if same { from.min(size) } else { 0 };
        let (size, mode, modified) = if same { (size, mode, modified) } else { (meta.len(), meta.mode() & 0o777, meta.mtime()) };
        item.kind = Kind::File { size, mode, modified };
        file.seek(SeekFrom::Start(from)).await?;
        write_line(writer, &Piece::File { path, size, mode, modified, from }).await?;
        let mut left = size - from;
        while left > 0 {
            if cancel.is_cancelled() {
                writer.write_all(&[0; 4]).await?;
                writer.flush().await?;
                return Err(Stop::Canceled);
            }
            let want = usize::try_from(left).unwrap_or(MAX_BLOCK).min(MAX_BLOCK);
            let n = match file.read(&mut block[4..4 + want]).await {
                Ok(n) if n > 0 => n,
                // 读的时候变短了，或磁盘被拔掉。对方已经在等内容，只能整批取消。
                failed => {
                    writer.write_all(&[0; 4]).await?;
                    writer.flush().await?;
                    let name = item.name();
                    return Err(Stop::Trouble(if failed.is_ok() { Trouble::Changed(name) } else { Trouble::Unreadable(name) }));
                }
            };
            block[..4].copy_from_slice(&u32::try_from(n).expect("不超过一块").to_be_bytes());
            writer.write_all(&block[..4 + n]).await?;
            left -= n as u64;
            sent += n as u64;
            seen(Some(sent));
        }
        // 读的过程中被改写过，对方收到的可能新旧混在一起。
        if !file.metadata().await.is_ok_and(|m| m.len() == size && m.mtime() == modified) {
            write_line(writer, &Piece::Cancel).await?;
            return Err(Stop::Trouble(Trouble::Changed(item.name())));
        }
    }
    write_line(writer, &Piece::End).await?;
    Ok(())
}

// ---- 接收 ----

/// 收到的一批文件最后放在哪里。
#[derive(Clone, Debug)]
pub struct Received {
    pub names: Vec<String>,
    pub paths: Vec<PathBuf>,
}

/// 收到一半的一批。
struct Partial {
    dir: PathBuf,
    /// 收完了几项，以及当前这一项收了多少。
    item: usize,
    offset: u64,
    bytes: u64,
    current: Vec<String>,
    folders: HashSet<Vec<String>>,
    links: Vec<(Vec<String>, String)>,
    tops: Vec<(String, bool)>,
}

#[derive(Default)]
struct Slot {
    /// 正在用的那条流。新的流来了就让旧的停下，它多半已经断了。
    active: CancellationToken,
    partial: Arc<tokio::sync::Mutex<Option<Partial>>>,
    finished: bool,
    touched: Option<Instant>,
}

/// 收文件的地方。
#[derive(Clone)]
pub struct Inbox {
    dir: PathBuf,
    slots: Arc<Mutex<HashMap<(String, String), Slot>>>,
    /// 上次运行留下的有没有清理过。
    swept: Arc<Mutex<bool>>,
}

enum Fault {
    Lost,
    Canceled,
    Refused(Refusal),
}

impl From<io::Error> for Fault {
    fn from(_: io::Error) -> Self {
        Fault::Lost
    }
}

/// 写本机磁盘出的错。
fn local(e: &io::Error) -> Fault {
    tracing::warn!(kind = ?e.kind(), "收到的文件没有存下");
    Fault::Refused(match e.kind() {
        io::ErrorKind::PermissionDenied => Refusal::Denied,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Refusal::Space,
        _ => Refusal::Failed,
    })
}

impl Inbox {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, slots: Arc::default(), swept: Arc::default() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Slot>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 收下一条流上的内容。全部收完并放好才返回。
    pub async fn receive<S>(&self, pair: &str, stream: S) -> Option<Received>
    where
        S: AsyncBufRead + AsyncWrite + Unpin,
    {
        let (reader, mut writer) = tokio::io::split(stream);
        let mut reader = tokio::io::BufReader::with_capacity(MAX_BLOCK, reader);
        let line = timeout(Duration::from_secs(8), read_line(&mut reader)).await.ok()?.ok()?;
        let parcel: Parcel = serde_json::from_str(&line).ok()?;
        let key = (pair.to_owned(), check_id(&parcel.id)?);
        if parcel.items > MAX_ITEMS {
            return None;
        }
        let (me, partial) = {
            let mut slots = self.lock();
            let slot = slots.entry(key.clone()).or_default();
            slot.active.cancel();
            slot.active = CancellationToken::new();
            slot.touched = None;
            (slot.active.clone(), slot.partial.clone())
        };
        // 旧的流停下后才拿得到。
        let mut held = partial.lock().await;
        // 旧的流可能刚好收完，只是没来得及告诉对方。
        if self.lock().get(&key).is_some_and(|s| s.finished) {
            let _ = write_line(&mut writer, &Answer::Done).await;
            self.leave(&key, true);
            return None;
        }
        let taken = tokio::select! {
            r = self.take(&mut reader, &mut writer, &parcel, &mut held) => r,
            () = me.cancelled() => Err(Fault::Lost),
        };
        // 收完以后不再受断线影响，要么全部放好，要么告诉对方没有存下。
        let result = match (taken, held.take()) {
            (Ok(()), Some(p)) => {
                let inbox = self.dir.clone();
                let placed = tokio::task::spawn_blocking(move || place(&inbox, p)).await;
                placed.unwrap_or_else(|_| Err(io::ErrorKind::Other.into())).map_err(|e| local(&e))
            }
            (Ok(()), None) => Err(Fault::Lost),
            (Err(fault), partial) => {
                *held = partial;
                Err(fault)
            }
        };
        let done = match result {
            Ok(received) => {
                self.leave(&key, true);
                let _ = write_line(&mut writer, &Answer::Done).await;
                Some(received)
            }
            Err(Fault::Lost) => {
                drop(held);
                // 已经有新的流接手时，不由这边安排清理。
                if !me.is_cancelled() {
                    self.leave(&key, false);
                }
                return None;
            }
            Err(fault) => {
                if let Some(p) = held.take() {
                    discard(p.dir).await;
                }
                self.lock().remove(&key);
                if let Fault::Refused(reason) = fault {
                    let _ = write_line(&mut writer, &Answer::Refused { reason }).await;
                }
                None
            }
        };
        let _ = timeout(Duration::from_secs(2), writer.shutdown()).await;
        done
    }

    /// 过一阵没有接着传，就清理掉。
    fn leave(&self, key: &(String, String), finished: bool) {
        let at = Instant::now();
        if let Some(slot) = self.lock().get_mut(key) {
            slot.finished = finished;
            slot.touched = Some(at);
        }
        let (this, key) = (self.clone(), key.clone());
        tokio::spawn(async move {
            sleep(KEEP).await;
            let slot = {
                let mut slots = this.lock();
                if slots.get(&key).is_none_or(|s| s.touched != Some(at)) {
                    return;
                }
                slots.remove(&key)
            };
            if let Some(slot) = slot
                && let Some(p) = slot.partial.lock().await.take()
            {
                discard(p.dir).await;
            }
        });
    }

    /// 不再接收。收到一半的不再保留。`pair` 为空表示全部，用于退出。
    pub async fn stop(&self, pair: Option<&str>) {
        let slots: Vec<Slot> = self.lock().extract_if(|(p, _), _| pair.is_none_or(|x| x == p)).map(|(_, s)| s).collect();
        for slot in slots {
            slot.active.cancel();
            if let Ok(mut held) = timeout(Duration::from_millis(300), slot.partial.lock()).await
                && let Some(p) = held.take()
            {
                discard(p.dir).await;
            }
        }
    }

    /// 建好这一批的临时文件夹。第一次用到“下载”时，系统可能会询问用户。
    async fn prepare<W: AsyncWrite + Unpin>(&self, writer: &mut W) -> Result<PathBuf, Fault> {
        let (inbox, swept) = (self.dir.clone(), self.swept.clone());
        let (tx, mut rx) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let dir = inbox.join(format!("{PREFIX}{}", crate::pairing::random_id()));
            let made = fs::create_dir_all(&inbox).and_then(|()| {
                let mut swept = swept.lock().unwrap_or_else(|e| e.into_inner());
                if !std::mem::replace(&mut *swept, true) {
                    sweep(&inbox);
                }
                fs::DirBuilder::new().mode(0o700).create(&dir)
            });
            // 用户很久以后才点允许时，已经没有人在等。
            if tx.send(made.map(|()| dir.clone())).is_err() {
                let _ = fs::remove_dir(dir);
            }
        });
        let made = match timeout(ASK_SIGN, &mut rx).await {
            Ok(made) => made,
            Err(_) => {
                write_line(writer, &Answer::Asking).await?;
                timeout(ASK_LIMIT, rx).await.map_err(|_| Fault::Refused(Refusal::Denied))?
            }
        };
        made.map_err(|_| Fault::Refused(Refusal::Failed))?.map_err(|e| local(&e))
    }

    async fn take<R, W>(&self, reader: &mut R, writer: &mut W, parcel: &Parcel, held: &mut Option<Partial>) -> Result<(), Fault>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let p = match held {
            Some(p) => p,
            None => held.insert(Partial {
                dir: self.prepare(writer).await?,
                item: 0,
                offset: 0,
                bytes: 0,
                current: vec![],
                folders: HashSet::new(),
                links: vec![],
                tops: vec![],
            }),
        };
        if vncue_macos::open::free_space(&p.dir).is_some_and(|free| free < parcel.bytes.saturating_sub(p.bytes).saturating_add(SPARE)) {
            return Err(Fault::Refused(Refusal::Space));
        }
        write_line(writer, &Answer::Go { item: p.item, offset: p.offset }).await?;
        loop {
            let line = read_line(reader).await?;
            let bad = Fault::Refused(Refusal::Failed);
            match serde_json::from_str(&line).map_err(|_| Fault::Lost)? {
                Piece::Folder { path } => {
                    p.admit(&path, true).ok_or(bad)?;
                    tokio::fs::DirBuilder::new().mode(0o700).create(p.at(&path)).await.map_err(|e| local(&e))?;
                    p.folders.insert(path);
                    p.next();
                }
                Piece::Link { path, target } => {
                    p.admit(&path, false).ok_or(bad)?;
                    // 最后才建，之后的内容不会顺着它写到别处。
                    p.links.push((path, target));
                    p.next();
                }
                Piece::File { path, size, mode, modified, from } => {
                    p.file(reader, path, size, mode, modified, from).await?;
                    p.next();
                }
                Piece::End if p.item == parcel.items => return Ok(()),
                Piece::End => return Err(bad),
                Piece::Cancel => return Err(Fault::Canceled),
            }
            if p.item > parcel.items {
                return Err(Fault::Refused(Refusal::Failed));
            }
        }
    }
}

impl Partial {
    /// 路径合法，并且上一层就是这批里建过的文件夹。
    fn admit(&mut self, path: &[String], folder: bool) -> Option<()> {
        let (name, parent) = path.split_last()?;
        if !check_path(path) || !(parent.is_empty() || self.folders.contains(parent)) {
            return None;
        }
        if parent.is_empty() && !self.tops.iter().any(|(n, _)| n == name) {
            self.tops.push((name.clone(), folder));
        }
        Some(())
    }

    fn at(&self, path: &[String]) -> PathBuf {
        path.iter().fold(self.dir.clone(), |at, part| at.join(part))
    }

    fn next(&mut self) {
        self.item += 1;
        self.offset = 0;
        self.current.clear();
    }

    async fn file<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        path: Vec<String>,
        size: u64,
        mode: u32,
        modified: i64,
        from: u64,
    ) -> Result<(), Fault> {
        self.admit(&path, false).ok_or(Fault::Refused(Refusal::Failed))?;
        let resumed = self.current == path;
        if from > size || (from > 0 && !(resumed && from == self.offset)) {
            return Err(Fault::Refused(Refusal::Failed));
        }
        let at = self.at(&path);
        if resumed {
            // 上次可能停在收完、但还没算数的时候，那时权限已经改过。
            let _ = tokio::fs::set_permissions(&at, fs::Permissions::from_mode(0o600)).await;
        }
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW);
        // 只会重写自己收到一半的那个，不碰这批里的其他文件。
        if resumed {
            options.truncate(from == 0)
        } else {
            options.create_new(true)
        };
        let mut file = options.open(&at).await.map_err(|e| local(&e))?;
        file.seek(SeekFrom::Start(from)).await.map_err(|e| local(&e))?;
        self.bytes -= self.offset - from;
        self.offset = from;
        self.current = path;
        let mut block = vec![0u8; MAX_BLOCK];
        while self.offset < size {
            let n = reader.read_u32().await? as usize;
            if n == 0 {
                return Err(Fault::Canceled);
            }
            if n > MAX_BLOCK || n as u64 > size - self.offset {
                return Err(Fault::Refused(Refusal::Failed));
            }
            // 断在一块中间时，这一块不算收到。
            reader.read_exact(&mut block[..n]).await?;
            file.write_all(&block[..n]).await.map_err(|e| local(&e))?;
            // 写入在后台进行，等它有了结果才算数。
            file.flush().await.map_err(|e| local(&e))?;
            self.offset += n as u64;
            self.bytes += n as u64;
        }
        let file = file.into_std().await;
        let finish = move || {
            quarantine(file.as_raw_fd());
            file.set_modified(UNIX_EPOCH + Duration::from_secs(modified.max(0).unsigned_abs()))?;
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777))
        };
        tokio::task::spawn_blocking(finish).await.map_err(|_| Fault::Lost)?.map_err(|e| local(&e))
    }
}

/// 全部收完：建好替身，再把最外层的每一项移到最终位置。临时文件夹不留下。
fn place(inbox: &Path, p: Partial) -> io::Result<Received> {
    let placed = arrange(inbox, &p);
    let _ = fs::remove_dir_all(&p.dir);
    placed
}

fn arrange(inbox: &Path, p: &Partial) -> io::Result<Received> {
    for (path, target) in &p.links {
        std::os::unix::fs::symlink(target, p.at(path))?;
    }
    for path in &p.folders {
        let at = p.at(path);
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
        // 应用是文件夹，外层也要标上，系统才会检查。
        if let Ok(dir) = fs::File::open(&at) {
            quarantine(dir.as_raw_fd());
        }
    }
    let mut out = Received { names: vec![], paths: vec![] };
    for (name, folder) in &p.tops {
        let from = p.dir.join(name);
        let mut n = 1;
        let mut to = name.clone();
        // 目标已存在时由系统拒绝，不会先看后写。
        while let Err(e) = rename_new(&from, &inbox.join(&to)) {
            if e.kind() != io::ErrorKind::AlreadyExists || n > 10_000 {
                // 已经放好的留着，告诉对方没有全部成功。
                return Err(e);
            }
            n += 1;
            to = numbered(name, *folder, n);
        }
        out.paths.push(inbox.join(&to));
        out.names.push(to);
    }
    Ok(out)
}

async fn discard(dir: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(dir)).await;
}

/// 上次没来得及清理的临时文件夹，例如应用意外退出。只动名称完全符合的。
fn sweep(inbox: &Path) {
    for entry in fs::read_dir(inbox).into_iter().flatten().flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        let ours = name.strip_prefix(PREFIX).and_then(check_id).is_some();
        if ours && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    Ok(std::ffi::CString::new(path.as_os_str().as_bytes())?)
}

fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// 标明来自别处。与隔空投送一样，第一次打开应用时由系统检查。
fn quarantine(fd: i32) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let value = format!("0081;{now:08x};VNCue;");
    unsafe { libc::fsetxattr(fd, c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
}

#[cfg(test)]
#[path = "parcel_tests.rs"]
mod tests;
