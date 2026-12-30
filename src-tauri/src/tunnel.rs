//! 隧道的数据通道：一条连接上的多路复用、控制消息、入口监听和数据搬运。
//!
//! 连到哪里、何时连、用哪一条，都由 `vncue-core` 决定。这里只执行，并把结果作为事件送回去。

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path as FsPath, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, copy_bidirectional_with_sizes,
};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::compat::{Compat, FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};
use vncue_core::engine::{TunnelEffect, TunnelEvent, compatible};
use vncue_core::model::Path;
use vncue_core::prefs::Tunnel;
use vncue_core::tunnel::{ConnId, DownReason};
use vncue_core::tunnel_wire::{CONTROL, Control, DROP, MAX_LINE, Open, Served, TUNNEL_PROTOCOL, entry_id, forward_port};
use vncue_keys::authorized_keys::AuthorizedKeys;
use vncue_keys::tunnel_keys::TunnelKeys;
use vncue_macos::power::Awake;
use vncue_macos::tunnel_ssh::{self, Target};

use crate::parcel::Inbox;

/// 每个配对同时最多这么多次访问，两个方向合计。
const MAX_STREAMS: usize = 256;
/// 多路复用层自己的上限。要比上面的宽，否则多出的一次访问会断开整条连接。
const MAX_MUXED: usize = 1024;
const HELLO_LIMIT: Duration = Duration::from_secs(8);
const PING: Duration = Duration::from_secs(5);
/// 这么久没有任何消息就当作断了。
const SILENCE: Duration = Duration::from_secs(20);
/// 旧连接收尾时，至少留这么久给还没换过去的对方。
const LINGER: Duration = Duration::from_secs(5);
const COPY: usize = 64 * 1024;
/// 对方发起的连接从这里开始编号，不与自己的重复。
const INCOMING: ConnId = 1 << 40;

pub type Stream = BufReader<Compat<yamux::Stream>>;
type Opener = mpsc::Sender<oneshot::Sender<yamux::Stream>>;

enum Order {
    Expiry(u64, vncue_core::tunnel_wire::Expiry),
    Services(Vec<Served>),
    Drain,
    /// 告诉对方已经解除，然后关闭。
    Unpair,
    Quit,
}

struct Conn {
    pair: String,
    orders: mpsc::UnboundedSender<Order>,
    task: Option<AbortHandle>,
    /// 等状态机决定是否接受。
    accept: Option<oneshot::Sender<String>>,
    opener: Option<Opener>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        // 还没建好的不用道别。建好的由任务自己收尾。
        if self.opener.is_none()
            && let Some(task) = &self.task
        {
            task.abort();
        }
    }
}

struct Entry {
    port: u16,
    task: AbortHandle,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Pair {
    used: Option<ConnId>,
    /// 断开时为空。
    served: watch::Sender<Option<Vec<Served>>>,
    entries: HashMap<String, Entry>,
    slots: Arc<Semaphore>,
}

impl Default for Pair {
    fn default() -> Self {
        Self { used: None, served: watch::Sender::default(), entries: HashMap::new(), slots: Arc::new(Semaphore::new(MAX_STREAMS)) }
    }
}

struct State {
    conns: HashMap<ConnId, Conn>,
    pairs: HashMap<String, Pair>,
    next: ConnId,
}

struct Inner {
    me: Me,
    keys: TunnelKeys,
    grants: AuthorizedKeys,
    inbox: Inbox,
    /// 最近一次收到的文件在哪里。
    received: Mutex<Vec<PathBuf>>,
    send: Box<dyn Fn(TunnelEvent) + Send + Sync>,
    called: watch::Sender<Option<Called>>,
    state: Mutex<State>,
}

/// 告诉对方自己是谁。
#[derive(Clone, Debug)]
pub struct Me {
    pub machine: String,
    pub version: String,
}

/// 这台 Mac 现在的主机名和电脑名称，用户随时可能改。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Called {
    pub host: String,
    pub name: String,
}

#[derive(Clone)]
pub struct Tunnels(Arc<Inner>);

/// 任务结束时一并停止。
struct Owned(JoinHandle<()>);

impl Drop for Owned {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Tunnels {
    pub fn new(me: Me, keys: TunnelKeys, grants: AuthorizedKeys, inbox: Inbox, send: impl Fn(TunnelEvent) + Send + Sync + 'static) -> Self {
        let state = Mutex::new(State { conns: HashMap::new(), pairs: HashMap::new(), next: INCOMING });
        Self(Arc::new(Inner {
            me,
            keys,
            grants,
            inbox,
            received: Mutex::default(),
            send: Box::new(send),
            called: watch::Sender::default(),
            state,
        }))
    }

    /// 告诉所有对方自己现在叫什么。
    pub fn rename(&self, called: Called) {
        self.0.called.send_if_modified(|old| old.replace(called.clone()).as_ref() != Some(&called));
    }

    /// 须在 tokio 运行时中调用。与配对和打开应用有关的动作不在这里处理。
    pub fn execute(&self, effect: TunnelEffect) {
        match effect {
            TunnelEffect::Expiry { conn, generation, message } => self.order(conn, Order::Expiry(generation, message)),
            TunnelEffect::Dial { conn, path, tunnel } => self.dial(conn, path, *tunnel),
            TunnelEffect::Accept { conn, peer, .. } => {
                if let Some(accept) = self.lock().conns.get_mut(&conn).and_then(|c| c.accept.take()) {
                    let _ = accept.send(peer);
                }
            }
            TunnelEffect::Close { conn, drain: true } => self.order(conn, Order::Drain),
            TunnelEffect::Close { conn, drain: false } => {
                let gone = self.lock().conns.remove(&conn);
                // 线路已经没了，不等道别。
                if let Some(task) = gone.as_ref().and_then(|c| c.task.as_ref()) {
                    task.abort();
                }
            }
            TunnelEffect::Use { pair, conn } => self.lock().pairs.entry(pair).or_default().used = conn,
            TunnelEffect::Serve { pair, served } => {
                let mut state = self.lock();
                state.pairs.entry(pair.clone()).or_default().served.send_replace(served.clone());
                for conn in state.conns.values().filter(|c| c.pair == pair) {
                    let _ = conn.orders.send(Order::Services(served.clone().unwrap_or_default()));
                }
            }
            TunnelEffect::Listen { pair, ports } => self.listen(pair, ports),
            TunnelEffect::Forget { pair, tell } => self.forget(&pair, tell),
            _ => {}
        }
    }

    /// 告诉所有对方自己要退出，最多等一秒。
    pub async fn stop(&self) {
        {
            let mut state = self.lock();
            state.pairs.clear();
            state.conns.retain(|_, c| c.opener.is_some());
            state.conns.values().for_each(|c| drop(c.orders.send(Order::Quit)));
        }
        self.0.inbox.stop(None).await;
        let end = Instant::now() + Duration::from_secs(1);
        while !self.lock().conns.is_empty() && Instant::now() < end {
            sleep(Duration::from_millis(20)).await;
        }
        self.lock().conns.drain().filter_map(|(_, c)| c.task.clone()).for_each(|t| t.abort());
    }

    /// 对方的 sshd 启动了 `vncue tunnel-agent`，它连到了本机套接字。
    pub async fn incoming(&self, stream: UnixStream) {
        let mut stream = BufReader::new(stream);
        let first = timeout(Duration::from_secs(5), read_line(&mut stream)).await;
        let Some(pair) = first.ok().and_then(Result::ok).and_then(|l| serde_json::from_str::<Agent>(&l).ok()).map(|a| a.pair) else {
            return;
        };
        let (orders, inbox) = mpsc::unbounded_channel();
        let (accept, accepted) = oneshot::channel();
        let conn = {
            let mut state = self.lock();
            state.next += 1;
            let id = state.next;
            state.conns.insert(id, Conn { pair: pair.clone(), orders, task: None, accept: Some(accept), opener: None });
            id
        };
        let this = self.clone();
        let task = tokio::spawn(async move {
            (this.0.send)(TunnelEvent::Incoming { conn, pair: pair.clone() });
            let reason = match timeout(Duration::from_secs(5), accepted).await {
                Ok(Ok(peer)) => this.session(stream, Session { conn, pair, peer, dialed: false }, inbox).await.0,
                _ => DownReason::Lost,
            };
            this.ended(conn, reason);
        });
        self.adopt(conn, task.abort_handle());
    }

    /// 给对方开一条传文件的流。没有可用的连接时为空。
    pub async fn parcel(&self, pair: &str) -> Option<(Stream, Lease)> {
        let (opener, slot) = self.lock().ready(pair)?;
        let mut stream = timeout(HELLO_LIMIT, open(&opener)).await.ok()??;
        write_line(&mut stream, &Open { open: DROP.into() }).await.ok()?;
        Some((stream, Lease { _slot: slot, _opener: opener }))
    }

    /// 最近一次收到的文件在哪里，已经移走的不算。都不在时给出收文件的文件夹。
    pub fn received(&self) -> Vec<PathBuf> {
        let mut all = self.0.received.lock().unwrap_or_else(|e| e.into_inner()).clone();
        all.retain(|p| p.symlink_metadata().is_ok());
        if all.is_empty() { vec![self.0.inbox.dir().to_owned()] } else { all }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn order(&self, conn: ConnId, order: Order) {
        if let Some(c) = self.lock().conns.get(&conn) {
            let _ = c.orders.send(order);
        }
    }

    fn adopt(&self, conn: ConnId, task: AbortHandle) {
        match self.lock().conns.get_mut(&conn) {
            Some(c) => c.task = Some(task),
            // 已经结束，或刚刚被要求关闭。
            None => task.abort(),
        }
    }

    fn ended(&self, conn: ConnId, reason: DownReason) {
        self.lock().conns.remove(&conn);
        (self.0.send)(TunnelEvent::Down { conn, reason });
    }

    fn forget(&self, pair: &str, tell: bool) {
        {
            let mut state = self.lock();
            state.pairs.remove(pair);
            let gone: Vec<ConnId> = state.conns.iter().filter(|(_, c)| c.pair == pair).map(|(id, _)| *id).collect();
            for conn in gone.into_iter().filter_map(|id| state.conns.remove(&id)) {
                let _ = conn.orders.send(if tell { Order::Unpair } else { Order::Quit });
            }
        }
        let (keys, grants, pair) = (self.0.keys.clone(), self.0.grants.clone(), pair.to_owned());
        // 与其他改动按顺序进行，不放到后台，避免晚于之后的配对。
        for result in [grants.remove(&pair), keys.remove(&pair)] {
            if let Err(e) = result {
                tracing::warn!(kind = ?e.kind(), "配对的密钥没有清理干净");
            }
        }
    }

    // ---- 连接 ----

    fn dial(&self, conn: ConnId, path: Path, tunnel: Tunnel) {
        let (orders, inbox) = mpsc::unbounded_channel();
        self.lock().conns.insert(conn, Conn { pair: tunnel.pair.clone(), orders, task: None, accept: None, opener: None });
        let this = self.clone();
        let task = tokio::spawn(async move {
            let reason = this.dialed(conn, &path, tunnel, inbox).await;
            this.ended(conn, reason);
        });
        self.adopt(conn, task.abort_handle());
    }

    async fn dialed(&self, conn: ConnId, path: &Path, tunnel: Tunnel, inbox: mpsc::UnboundedReceiver<Order>) -> DownReason {
        let Some(host_key) = &tunnel.host_key else { return DownReason::HostKey };
        let target = Target { addr: path.addr, ifindex: path.ifindex, port: path.port, user: &tunnel.user, pair: &tunnel.pair };
        let started = self.0.keys.trust(&tunnel.pair, host_key).and_then(|()| tunnel_ssh::spawn(&self.0.keys.dir(&tunnel.pair)?, &target));
        let mut child = match started {
            Ok(child) => child,
            // 密钥被删掉了，只能重新配对。
            Err(e) if e.kind() == io::ErrorKind::NotFound => return DownReason::Denied,
            Err(_) => return DownReason::Lost,
        };
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            return DownReason::Lost;
        };
        let errors = tokio::spawn(async move {
            let mut text = vec![];
            let _ = stderr.take(8 * 1024).read_to_end(&mut text).await;
            String::from_utf8_lossy(&text).into_owned()
        });
        let about = Session { conn, pair: tunnel.pair, peer: tunnel.peer, dialed: true };
        let (reason, was_up) = self.session(tokio::io::join(stdout, stdin), about, inbox).await;
        if was_up || reason != DownReason::Lost {
            return reason;
        }
        // 没打上招呼，原因多半在 ssh 的错误里。
        match timeout(Duration::from_secs(1), errors).await {
            Ok(Ok(text)) => tunnel_ssh::reason(&text),
            _ => DownReason::Lost,
        }
    }

    /// 一条连接从打招呼到结束。返回结束原因，以及是否连通过。
    async fn session<T>(&self, io: T, about: Session, mut orders: mpsc::UnboundedReceiver<Order>) -> (DownReason, bool)
    where
        T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let lost = (DownReason::Lost, false);
        let (opener, open_rx) = mpsc::channel(64);
        let (inbound_tx, mut inbound) = mpsc::unbounded_channel();
        let (close, closing) = oneshot::channel();
        let mode = if about.dialed { yamux::Mode::Client } else { yamux::Mode::Server };
        let mux = yamux::Connection::new(io.compat(), config(), mode);
        let mut driver = Owned(tokio::spawn(drive(mux, open_rx, inbound_tx, closing)));

        let greeting = async {
            let mut control = if about.dialed {
                let mut s = open(&opener).await.ok_or(DownReason::Lost)?;
                write_line(&mut s, &Open { open: CONTROL.into() }).await.map_err(|_| DownReason::Lost)?;
                s
            } else {
                let mut s = wrap(inbound.recv().await.ok_or(DownReason::Lost)?);
                let line = read_line(&mut s).await.map_err(|_| DownReason::Lost)?;
                let first = serde_json::from_str::<Open>(&line).map_err(|_| DownReason::Lost)?;
                (first.open == CONTROL).then_some(s).ok_or(DownReason::Lost)?
            };
            let me = &self.0.me;
            let hello = Control::Hello {
                protocol: TUNNEL_PROTOCOL,
                version: me.version.clone(),
                machine: me.machine.clone(),
                host_key: self.0.keys.host_key(),
            };
            write_line(&mut control, &hello).await.map_err(|_| DownReason::Lost)?;
            let line = read_line(&mut control).await.map_err(|_| DownReason::Lost)?;
            match serde_json::from_str(&line) {
                Ok(Control::Hello { protocol, .. }) if !compatible(protocol) => Err(DownReason::Version),
                Ok(Control::Hello { machine, .. }) if machine != about.peer => Err(DownReason::Denied),
                Ok(Control::Hello { host_key, .. }) => Ok((control, host_key.and_then(|k| vncue_core::tunnel_wire::check_key(&k)))),
                _ => Err(DownReason::Lost),
            }
        };
        let (control, host_key) = match timeout(HELLO_LIMIT, greeting).await {
            Ok(Ok(got)) => got,
            Ok(Err(reason)) => {
                // 让对方也读到自己的版本，再断开。
                if reason != DownReason::Lost {
                    sleep(Duration::from_millis(200)).await;
                }
                return (reason, false);
            }
            Err(_) => return lost,
        };
        let served = {
            let mut state = self.lock();
            let Some(c) = state.conns.get_mut(&about.conn) else { return lost };
            c.opener = Some(opener);
            state.pairs.entry(about.pair.clone()).or_default().served.borrow().clone().unwrap_or_default()
        };
        (self.0.send)(TunnelEvent::Up { conn: about.conn, host_key });

        let (reader, mut writer) = tokio::io::split(control);
        let (lines_tx, mut lines) = mpsc::channel(16);
        let _reader = Owned(tokio::spawn(async move {
            let mut reader = BufReader::new(reader);
            while let Ok(line) = read_line(&mut reader).await {
                if lines_tx.send(line).await.is_err() {
                    break;
                }
            }
        }));
        // 每次访问都拿着一份，用来知道还有几次没结束。
        let busy = Arc::new(());
        let mut ping = tokio::time::interval(PING);
        let mut heard = Instant::now();
        let mut draining: Option<Instant> = None;
        let mut peer_left = false;
        let mut called = self.0.called.subscribe();
        let mut outbox = vec![services(served)];
        outbox.extend(called.borrow_and_update().clone().map(host));
        let reason = 'talk: loop {
            for message in outbox.drain(..) {
                if !matches!(timeout(SILENCE, write_line(&mut writer, &message)).await, Ok(Ok(()))) {
                    break 'talk DownReason::Lost;
                }
            }
            tokio::select! {
                order = orders.recv() => match order {
                    Some(Order::Expiry(generation, message)) => outbox.push(Control::ExpiryV1 { generation, message }),
                    Some(Order::Services(served)) => outbox.push(services(served)),
                    Some(Order::Drain) => {
                        draining = Some(Instant::now());
                        outbox.push(Control::Bye);
                    }
                    last => {
                        let message = if matches!(last, Some(Order::Unpair)) { Control::Unpair } else { Control::Bye };
                        // 对方看到结尾后会关闭。等它关了再断，否则最后这句可能还没送到。
                        let farewell = async {
                            write_line(&mut writer, &message).await?;
                            writer.shutdown().await?;
                            while lines.recv().await.is_some() {}
                            io::Result::Ok(())
                        };
                        let _ = timeout(Duration::from_millis(700), farewell).await;
                        break DownReason::Lost;
                    }
                },
                line = lines.recv() => {
                    let Some(line) = line else { break DownReason::Lost };
                    heard = Instant::now();
                    match serde_json::from_str(&line) {
                        Ok(Control::ExpiryV1 { generation, message }) => (self.0.send)(TunnelEvent::Expiry { conn: about.conn, generation, message }),
                        Ok(Control::Services { offers }) => (self.0.send)(TunnelEvent::Offers { conn: about.conn, offers }),
                        Ok(Control::Host { host, name }) => (self.0.send)(TunnelEvent::Host { conn: about.conn, host, name }),
                        Ok(Control::Unpair) => {
                            (self.0.send)(TunnelEvent::Unpaired { pair: about.pair.clone() });
                            break DownReason::Lost;
                        }
                        Ok(Control::Bye) => peer_left = true,
                        Ok(_) => {}
                        Err(_) => break DownReason::Lost,
                    }
                }
                Ok(()) = called.changed() => outbox.extend(called.borrow_and_update().clone().map(host)),
                stream = inbound.recv() => {
                    let Some(stream) = stream else { break DownReason::Lost };
                    let (this, pair, busy) = (Arc::downgrade(&self.0), about.pair.clone(), busy.clone());
                    tokio::spawn(async move {
                        serve(this, &pair, wrap(stream)).await;
                        drop(busy);
                    });
                }
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE {
                        break DownReason::Lost;
                    }
                    outbox.push(Control::Ping);
                }
                () = sleep(Duration::from_millis(250)), if draining.is_some() => {
                    let idle = Arc::strong_count(&busy) == 1 && self.outgoing(about.conn) == 0;
                    if idle && (peer_left || draining.is_some_and(|at| at.elapsed() > LINGER)) {
                        break DownReason::Lost;
                    }
                }
            }
        };
        // 把已经写下的发完再关。
        let _ = close.send(());
        let _ = timeout(Duration::from_millis(200), &mut driver.0).await;
        (reason, true)
    }

    /// 自己发起的访问还有几次没结束。
    fn outgoing(&self, conn: ConnId) -> usize {
        self.lock().conns.get(&conn).and_then(|c| c.opener.as_ref()).map_or(0, |o| o.strong_count() - 1)
    }

    // ---- 入口 ----

    fn listen(&self, pair: String, mut ports: Vec<(String, Option<u16>)>) {
        ports.retain(|(id, _)| entry_id(id));
        let mut state = self.lock();
        let entries = &mut state.pairs.entry(pair.clone()).or_default().entries;
        entries.retain(|id, _| ports.iter().any(|(p, _)| p == id));
        for (id, last) in ports {
            let last = last.filter(|p| forward_port(*p));
            if entries.contains_key(&id) {
                continue;
            }
            match bind(last) {
                Ok((listener, port)) => {
                    let task = tokio::spawn(accept(Arc::downgrade(&self.0), pair.clone(), id.clone(), listener)).abort_handle();
                    entries.insert(id, Entry { port, task });
                }
                Err(e) => tracing::warn!(kind = ?e.kind(), "入口端口没有打开"),
            }
        }
        let ports = entries.iter().map(|(id, e)| (id.clone(), e.port)).collect();
        drop(state);
        (self.0.send)(TunnelEvent::Entries { pair, ports });
    }
}

/// 访问期间一直拿着，旧连接据此知道还有访问没完。
pub struct Lease {
    _slot: OwnedSemaphorePermit,
    _opener: Opener,
}

impl State {
    /// 正在使用的连接，以及一个空位。
    fn ready(&self, pair: &str) -> Option<(Opener, OwnedSemaphorePermit)> {
        let p = self.pairs.get(pair)?;
        let opener = self.conns.get(&p.used?)?.opener.clone()?;
        Some((opener, p.slots.clone().try_acquire_owned().ok()?))
    }
}

struct Session {
    conn: ConnId,
    pair: String,
    peer: String,
    dialed: bool,
}

/// `tunnel-agent` 发来的第一行。
#[derive(serde::Deserialize)]
struct Agent {
    pair: String,
}

fn config() -> yamux::Config {
    let mut c = yamux::Config::default();
    c.set_max_num_streams(MAX_MUXED);
    // 每条流至少要有 256 KiB 的窗口，这是下限。读得慢的一方最多积压这么多。
    c.set_max_connection_receive_window(Some(MAX_MUXED * 256 * 1024));
    c
}

fn services(served: Vec<Served>) -> Control {
    Control::Services { offers: served.into_iter().map(|s| s.offer).collect() }
}

fn host(called: Called) -> Control {
    Control::Host { host: called.host, name: called.name }
}

fn wrap(s: yamux::Stream) -> Stream {
    BufReader::new(s.compat())
}

async fn open(opener: &Opener) -> Option<Stream> {
    let (tx, rx) = oneshot::channel();
    opener.send(tx).await.ok()?;
    rx.await.ok().map(wrap)
}

/// 一直推动多路复用，直到连接断开或要求关闭。
async fn drive<T: futures_util::AsyncRead + futures_util::AsyncWrite + Unpin>(
    mut mux: yamux::Connection<T>,
    mut opens: mpsc::Receiver<oneshot::Sender<yamux::Stream>>,
    inbound: mpsc::UnboundedSender<yamux::Stream>,
    mut closing: oneshot::Receiver<()>,
) {
    let mut waiting: Option<oneshot::Sender<yamux::Stream>> = None;
    let step = |cx: &mut Context<'_>| -> Poll<bool> {
        loop {
            if Pin::new(&mut closing).poll(cx).is_ready() {
                return Poll::Ready(true);
            }
            if waiting.is_none()
                && let Poll::Ready(Some(next)) = opens.poll_recv(cx)
            {
                waiting = Some(next);
            }
            if let Some(reply) = waiting.take() {
                match mux.poll_new_outbound(cx) {
                    Poll::Ready(Ok(stream)) => {
                        let _ = reply.send(stream);
                        continue;
                    }
                    Poll::Ready(Err(_)) => return Poll::Ready(false),
                    Poll::Pending => waiting = Some(reply),
                }
            }
            match mux.poll_next_inbound(cx) {
                Poll::Ready(Some(Ok(stream))) => drop(inbound.send(stream)),
                Poll::Ready(_) => return Poll::Ready(false),
                Poll::Pending => return Poll::Pending,
            }
        }
    };
    if std::future::poll_fn(step).await {
        let _ = std::future::poll_fn(|cx| mux.poll_close(cx)).await;
    }
}

pub async fn read_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<String> {
    let mut line = vec![];
    let n = (&mut *reader).take(MAX_LINE as u64).read_until(b'\n', &mut line).await?;
    if n == 0 || line.pop() != Some(b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    String::from_utf8(line).map_err(|_| io::ErrorKind::InvalidData.into())
}

pub async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, message: &impl serde::Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}

/// 优先用上次的端口，让用户记下的地址继续有效。
fn bind(last: Option<u16>) -> io::Result<(TcpListener, u16)> {
    let open = |port: u16| {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok((TcpListener::from_std(listener)?, port))
    };
    // 别的程序可能在所有地址上监听同一端口，这时仍能绑定成功，却会抢走它的本机访问。
    let free = |port: &u16| {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, *port));
        std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_err()
    };
    last.filter(|p| *p != 0).filter(free).and_then(|p| open(p).ok()).map_or_else(|| open(0), Ok)
}

async fn accept(inner: Weak<Inner>, pair: String, id: String, listener: TcpListener) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            // 多半是描述符用完，稍后再接着等。
            sleep(Duration::from_millis(200)).await;
            continue;
        };
        let Some(inner) = inner.upgrade() else { return };
        let ready = inner.state.lock().unwrap_or_else(|e| e.into_inner()).ready(&pair);
        // 没有可用的连接或已经满了，直接断开，不让对方一直等。
        let Some((opener, slot)) = ready else { continue };
        let id = id.clone();
        tokio::spawn(async move {
            // `opener` 留到结束，旧连接据此知道还有访问没完。
            if let Some(mut stream) = open(&opener).await
                && write_line(&mut stream, &Open { open: id }).await.is_ok()
            {
                carry(tcp, stream).await;
            }
            drop((slot, opener));
        });
    }
}

/// 对方要访问本机的一项服务。只认自己开放的标识。
async fn serve(inner: Weak<Inner>, pair: &str, mut stream: Stream) {
    let Ok(Ok(line)) = timeout(HELLO_LIMIT, read_line(&mut stream)).await else { return };
    let Ok(Open { open: id }) = serde_json::from_str(&line) else { return };
    let Some((mut served, _slot)) = inner.upgrade().and_then(|inner| {
        let state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let p = state.pairs.get(pair)?;
        Some((p.served.subscribe(), p.slots.clone().try_acquire_owned().ok()?))
    }) else {
        return;
    };
    let find = |all: &Option<Vec<Served>>| all.iter().flatten().find(|s| s.offer.id == id).map(|s| s.port);
    let Some(port) = find(&served.borrow_and_update()) else { return };
    if id != DROP && (!entry_id(&id) || !forward_port(port)) {
        return;
    }
    // 断线时，文件由那条流自己结束，收到一半的留着接着传。
    let stays = |all: &Option<Vec<Served>>| find(all) == Some(port) || id == DROP && all.is_none();
    let withdrawn = async { while served.changed().await.is_ok() && stays(&served.borrow_and_update()) {} };
    if id == DROP {
        let Some(inbox) = inner.upgrade().map(|i| i.inbox.clone()) else { return };
        let _awake = Awake::new();
        let got = tokio::select! {
            got = inbox.receive(pair, stream) => got,
            () = withdrawn => return inbox.stop(Some(pair)).await,
        };
        if let (Some(got), Some(inner)) = (got, inner.upgrade()) {
            let (name, count) = (got.names.first().cloned().unwrap_or_default(), got.names.len());
            *inner.received.lock().unwrap_or_else(|e| e.into_inner()) = got.paths;
            (inner.send)(TunnelEvent::Received { pair: pair.to_owned(), name, count });
        }
        return;
    }
    let Some(tcp) = connect(port).await else { return };
    tokio::select! {
        () = carry(tcp, stream) => {}
        // 不再开放，已经连上的也断开。
        () = withdrawn => {}
    }
}

async fn connect(port: u16) -> Option<TcpStream> {
    let limit = Duration::from_secs(5);
    for addr in [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))] {
        if let Ok(Ok(tcp)) = timeout(limit, TcpStream::connect(addr)).await {
            return Some(tcp);
        }
    }
    None
}

async fn carry(mut tcp: TcpStream, mut stream: Stream) {
    let _ = tcp.set_nodelay(true);
    let _ = copy_bidirectional_with_sizes(&mut tcp, &mut stream, COPY, COPY).await;
}

/// 用户的个人文件夹。开发时换了数据目录，就不动用户自己的。
fn home(data: &FsPath) -> PathBuf {
    let home = if cfg!(debug_assertions) && std::env::var_os("VNCUE_HOME").is_some() { None } else { std::env::var_os("HOME") };
    home.map_or_else(|| data.to_owned(), Into::into)
}

pub fn authorized_keys(data: &FsPath) -> PathBuf {
    home(data).join(".ssh/authorized_keys")
}

pub fn downloads(data: &FsPath) -> PathBuf {
    home(data).join("Downloads")
}

#[cfg(test)]
#[path = "tunnel_tests.rs"]
mod tests;
