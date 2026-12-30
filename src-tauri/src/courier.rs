//! 把拖进来的文件送到另一台：断线后等隧道恢复再接着传，算出进度，直到成功、失败或取消。
//! 一次只传一批，后面的排队。还没有配对时先收着，配对完再传。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use vncue_core::engine::Sending;
use vncue_core::parcel::{Ready, Target, Trouble};
use vncue_core::text::Lang;
use vncue_core::view::SendState;
use vncue_macos::power::Awake;

use crate::parcel::{self, Load, Stop};
use crate::tunnel::Tunnels;

/// 这么久没有进展就停下来，由用户决定要不要再试。
const PATIENCE: Duration = Duration::from_secs(60);
/// 刚连上时，对方开放了什么还没送到。
const OFF_LIMIT: Duration = Duration::from_secs(4);
/// 取消后，给对方留这么久清理。
const FAREWELL: Duration = Duration::from_secs(2);
/// 等配对的文件收这么久，之后用户多半已经不记得了。
const HOLD: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// 正在清点，或正在接上。
    Preparing,
    /// 对方的系统正在询问用户。
    Asking,
    Sending,
    Paused,
    Done,
    Failed(Trouble),
    Canceled,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub pair: String,
    pub to: String,
    pub what: String,
    pub stage: Stage,
    pub sent: u64,
    pub total: u64,
    /// 估计还要多少秒。
    pub left: Option<u64>,
    /// 后面还排着几批。
    pub queued: usize,
}

impl Status {
    /// 没有全部收好之前不到 100。
    pub fn percent(&self) -> u8 {
        match self.stage {
            Stage::Done => 100,
            _ if self.total == 0 => 0,
            _ => u8::try_from(u128::from(self.sent) * 100 / u128::from(self.total)).map_or(99, |p| p.min(99)),
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Preparing | Stage::Asking | Stage::Sending | Stage::Paused)
    }

    pub fn failed(&self) -> bool {
        matches!(self.stage, Stage::Failed(_))
    }
}

struct Job {
    cancel: CancellationToken,
    roots: Vec<PathBuf>,
    /// 清点过的内容，重试时接着用。
    load: Arc<tokio::sync::Mutex<Option<Load>>>,
}

/// 排着队，还没开始传的一批。
struct Batch {
    pair: String,
    to: String,
    roots: Vec<PathBuf>,
    what: String,
}

/// 还没有配对时放下的一批。
struct Held {
    at: Instant,
    roots: Vec<PathBuf>,
    what: String,
}

#[derive(Default)]
struct Work {
    job: Option<Job>,
    queue: VecDeque<Batch>,
    held: Vec<Held>,
}

type Tell = dyn Fn(Option<Sending>) + Send + Sync;

struct Shared {
    tunnels: Tunnels,
    runtime: Handle,
    /// 可以传给谁，以及界面现在用哪种语言。
    targets: watch::Sender<(Lang, Vec<Target>)>,
    status: watch::Sender<Option<Status>>,
    work: Mutex<Work>,
    /// 队伍的长度。改状态时要用，那时不一定能拿到 `work`。
    queued: AtomicUsize,
    tell: Box<Tell>,
}

#[derive(Clone)]
pub struct Courier(Arc<Shared>);

impl Courier {
    /// 须在 tokio 运行时中调用。`tell` 在百分比或状态变化时调用，参数与 `TunnelEvent::Sending` 相同。
    pub fn new(tunnels: Tunnels, tell: impl Fn(Option<Sending>) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            tunnels,
            runtime: Handle::current(),
            targets: watch::Sender::default(),
            status: watch::Sender::default(),
            work: Mutex::default(),
            queued: AtomicUsize::new(0),
            tell: Box::new(tell),
        }))
    }

    /// 更新可以传给谁。刚配对好时，接着传之前收下的。
    pub fn aim(&self, lang: Lang, targets: Vec<Target>) {
        let first = targets.iter().find(|t| t.ready == Ready::Yes).cloned();
        let now = (lang, targets);
        self.0.targets.send_if_modified(|old| {
            let changed = *old != now;
            *old = now;
            changed
        });
        let held = {
            let mut work = self.work();
            work.held.retain(|h| h.at.elapsed() < HOLD);
            if first.is_some() { std::mem::take(&mut work.held) } else { vec![] }
        };
        if let Some(to) = first {
            for h in held {
                self.start(&to, h.roots, h.what);
            }
        }
    }

    /// 还没有配对，先收着。
    pub fn hold(&self, roots: Vec<PathBuf>, what: String) {
        self.work().held.push(Held { at: Instant::now(), roots, what });
    }

    pub fn holding(&self) -> bool {
        !self.work().held.is_empty()
    }

    pub fn targets(&self) -> (Lang, Vec<Target>) {
        self.0.targets.borrow().clone()
    }

    pub fn status(&self) -> Option<Status> {
        self.0.status.borrow().clone()
    }

    fn work(&self) -> std::sync::MutexGuard<'_, Work> {
        self.0.work.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn busy(&self) -> bool {
        self.0.status.borrow().as_ref().is_some_and(Status::busy)
    }

    /// 开始传。上一批还没传完时排在后面；上一批没传成的，不再重试。
    pub fn start(&self, to: &Target, roots: Vec<PathBuf>, what: String) {
        let mut work = self.work();
        work.queue.push_back(Batch { pair: to.pair.clone(), to: to.name.clone(), roots, what });
        if self.busy() { self.recount(&work) } else { self.next(&mut work) }
    }

    /// 传排在最前面的一批。
    fn next(&self, work: &mut Work) {
        let Some(Batch { pair, to, roots, what }) = work.queue.pop_front() else { return };
        self.0.queued.store(work.queue.len(), Ordering::Relaxed);
        let new = Job { cancel: CancellationToken::new(), roots, load: Arc::default() };
        self.run(&new, Status { pair, to, what, stage: Stage::Preparing, sent: 0, total: 0, left: None, queued: 0 });
        work.job = Some(new);
    }

    /// 队伍变长了，正在传的那一批不受影响。
    fn recount(&self, work: &Work) {
        let queued = work.queue.len();
        self.0.queued.store(queued, Ordering::Relaxed);
        self.0.status.send_modify(|s| {
            if let Some(s) = s {
                s.queued = queued;
            }
        });
        self.tell();
    }

    pub fn retry(&self) {
        let mut work = self.work();
        let status = self.status().filter(Status::failed);
        if let (Some(job), Some(status)) = (work.job.as_mut(), status) {
            job.cancel = CancellationToken::new();
            self.run(job, Status { stage: Stage::Preparing, left: None, ..status });
        }
    }

    /// 停止这一批，接着传后面的。已经停下来的不再提示。
    pub fn cancel(&self) {
        let mut work = self.work();
        if self.busy() {
            if let Some(job) = &work.job {
                job.cancel.cancel();
            }
        } else {
            work.job = None;
            self.set(None);
            self.next(&mut work);
        }
    }

    /// 应用要退出，告诉对方不用保留了。
    pub async fn stop(&self) {
        let load = {
            let mut work = self.work();
            work.queue.clear();
            work.job.as_ref().map(|j| {
                j.cancel.cancel();
                j.load.clone()
            })
        };
        if let Some(load) = load {
            let _ = timeout(Duration::from_millis(500), load.lock()).await;
        }
    }

    fn set(&self, mut status: Option<Status>) {
        if let Some(s) = &mut status {
            s.queued = self.0.queued.load(Ordering::Relaxed);
        }
        let key = |s: &Option<Status>| s.as_ref().map(|s| (s.stage.clone(), s.percent(), s.queued));
        let old = self.0.status.send_replace(status);
        if key(&old) != key(&self.0.status.borrow()) {
            self.tell();
        }
    }

    fn tell(&self) {
        let shown = |s: &Status| Sending {
            pair: s.pair.clone(),
            percent: s.percent(),
            state: match s.stage {
                Stage::Paused => SendState::Paused,
                Stage::Failed(_) => SendState::Failed,
                _ => SendState::Sending,
            },
            queued: s.queued,
        };
        let now = self.0.status.borrow().as_ref().filter(|s| s.busy() || s.failed()).map(shown);
        (self.0.tell)(now);
    }

    fn run(&self, job: &Job, mut status: Status) {
        self.set(Some(status.clone()));
        let (this, cancel, roots, load) = (self.clone(), job.cancel.clone(), job.roots.clone(), job.load.clone());
        self.0.runtime.spawn(async move {
            let _awake = Awake::new();
            let mut load = load.lock().await;
            let end = tokio::select! {
                end = this.deliver(&mut load, roots, &cancel, &mut status) => end,
                // 正在写的一块可能卡在断掉的连接上，不一直等。
                () = async { cancel.cancelled().await; sleep(FAREWELL).await } => Err(Stop::Canceled),
            };
            status.left = None;
            status.stage = match end {
                Ok(()) => Stage::Done,
                Err(Stop::Trouble(t)) => {
                    // 内容有问题的，重试时重新清点。
                    if matches!(t, Trouble::Unreadable(_) | Trouble::Changed(_) | Trouble::TooMany) {
                        *load = None;
                        (status.sent, status.total) = (0, 0);
                    }
                    Stage::Failed(t)
                }
                Err(Stop::Canceled | Stop::Lost) => Stage::Canceled,
            };
            this.set(Some(status));
            // 没传成时停在这里，等用户决定。期间用户可能已经开始了新的一批。
            let mut work = this.work();
            if !this.busy() && !this.status().is_some_and(|s| s.failed()) {
                this.next(&mut work);
            }
        });
    }

    async fn deliver(
        &self,
        load: &mut Option<Load>,
        roots: Vec<PathBuf>,
        cancel: &CancellationToken,
        status: &mut Status,
    ) -> Result<(), Stop> {
        let load = match load {
            Some(load) => load,
            None => {
                let scan = tokio::task::spawn_blocking(move || Load::scan(crate::pairing::random_id(), &roots));
                load.insert(scan.await.map_err(|_| Stop::Canceled)?.map_err(Stop::Trouble)?)
            }
        };
        status.total = load.bytes();
        let mut targets = self.0.targets.subscribe();
        // 最近一次有进展的时间，以及对方从什么时候起不接收。
        let mut moved = Instant::now();
        let mut off: Option<Instant> = None;
        loop {
            if cancel.is_cancelled() {
                return Err(Stop::Canceled);
            }
            let ready = targets.borrow_and_update().1.iter().find(|t| t.pair == status.pair).map(|t| t.ready);
            match ready {
                // 已经解除配对。
                None => return Err(Stop::Trouble(Trouble::Offline)),
                Some(Ready::Off) => {
                    if off.get_or_insert_with(Instant::now).elapsed() > OFF_LIMIT {
                        return Err(Stop::Trouble(Trouble::Off));
                    }
                }
                Some(Ready::Offline) => off = None,
                Some(Ready::Yes) => {
                    off = None;
                    if let Some((stream, _lease)) = self.0.tunnels.parcel(&status.pair).await {
                        let before = status.sent;
                        let progress = Mutex::new((status.clone(), Rate::default()));
                        let end = parcel::send(stream, load, cancel, |sent| {
                            let mut p = progress.lock().unwrap_or_else(|e| e.into_inner());
                            let (now, rate) = &mut *p;
                            match sent {
                                None => now.stage = Stage::Asking,
                                Some(sent) => {
                                    now.stage = Stage::Sending;
                                    now.sent = sent;
                                    now.left = rate.left(sent, now.total);
                                }
                            }
                            self.set(Some(now.clone()));
                        });
                        let end = end.await;
                        *status = progress.into_inner().unwrap_or_else(|e| e.into_inner()).0;
                        match end {
                            Err(Stop::Lost) => {}
                            other => return other,
                        }
                        // 清点之后改过的文件，大小可能不同了。
                        status.total = load.bytes();
                        if status.sent > before {
                            moved = Instant::now();
                        }
                    }
                }
            }
            if moved.elapsed() > PATIENCE {
                return Err(Stop::Trouble(Trouble::Offline));
            }
            // 刚断开时多半马上就能接上，不闪一下“断开了”。
            if moved.elapsed() > Duration::from_secs(2) && status.stage != Stage::Paused {
                (status.stage, status.left) = (Stage::Paused, None);
                self.set(Some(status.clone()));
            }
            tokio::select! {
                () = cancel.cancelled() => {}
                _ = timeout(Duration::from_millis(500), targets.changed()) => {}
            }
        }
    }
}

/// 从最近的速度估计剩余时间。
#[derive(Default)]
struct Rate {
    mark: Option<(Instant, u64)>,
    /// 每秒多少字节。
    speed: f64,
    left: Option<u64>,
}

impl Rate {
    fn left(&mut self, sent: u64, total: u64) -> Option<u64> {
        let now = Instant::now();
        let (at, from) = *self.mark.get_or_insert((now, sent));
        let took = now.duration_since(at).as_secs_f64();
        // 每秒算一次，数字才不会一直跳。
        if took >= 1.0 {
            let speed = sent.saturating_sub(from) as f64 / took;
            self.speed = if self.speed == 0.0 { speed } else { self.speed * 0.7 + speed * 0.3 };
            self.mark = Some((now, sent));
            self.left = (self.speed > 1.0).then(|| (total.saturating_sub(sent) as f64 / self.speed).ceil() as u64);
        }
        self.left
    }
}
