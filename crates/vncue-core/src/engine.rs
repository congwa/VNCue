//! 唯一的状态处理器。菜单、快捷键、窗口、命令行和插线事件都从这里经过。
//!
//! 每次输入先改状态，再由 [`Engine::settle`] 统一算出要执行的动作。
//! 需要等待的事情都换算成下一次唤醒时间，不做轮询。

use crate::actions;
use crate::command::{Command, CommandError, Page, Source, TunnelCommand, Via};
use crate::handoff;
use crate::health::{Health, Status};
use crate::model::*;
use crate::prefs::{ChangedFingerprint, Device, DeviceIcon, Prefs, Settings, Tailnet, Terminal};
use crate::select::{self, Choice, Reason};
use crate::text::T;
use crate::view::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::net::IpAddr;

#[path = "engine_expiry.rs"]
mod expiry;
use crate::tunnel_wire::ScreenFlow;
pub use expiry::Inbound;
#[path = "engine_live.rs"]
mod live;
#[path = "engine_tunnel.rs"]
mod tunnels;
pub use live::{Echo, Viewer};
pub use tunnels::{Proof, Sending, TunnelEffect, TunnelEvent, compatible, entry_address};

/// 接口变化后先等事件合并，再开始探测。
const SETTLE: Millis = 300;
/// 唤醒后这段时间内出现的接口不算插线。
const WAKE_QUIET: Millis = 10_000;
/// 唤醒后线路和对方可能晚一点才就绪，这段时间内有线不通就尽快再测。
const WAKE_RECOVER: Millis = 30_000;
/// 插线后多久内允许自动打开。
const PLUG_VALID: Millis = 30_000;
/// 短时断开先等恢复。
const DROP_GRACE: Millis = 2_000;
/// 有线会话断开后，这么久以内出现替代线路仍会提醒。
const DROP_NOTICE: Millis = 60_000;
/// 普通屏幕请求的总等待上限，插拔和复核不重置。
const RECOVERY_LIMIT: Millis = 30_000;
/// 偏好写入失败后，隔这么久再存一次。
const RESAVE: Millis = 60_000;
/// 交给系统应用后，应用还开着时，这么久以内继续留意连接是否建立。
const LOGIN_WATCH: Millis = 600_000;
/// 交接后一直没看到连接，过了这段时间就当作没有会话。要留够输入密码的时间。
const HANDOFF_LIMIT: Millis = 60_000;
/// 启动失败的提示保留多久。
const FAIL_KEEP: Millis = 60_000;
/// 同时接好的几台合并提醒。
const MERGE: Millis = 1_500;
const LAUNCH_LIMIT: Millis = 15_000;
const CHECK_LIMIT: Millis = 4_000;
/// 从第一次复核算起，一个请求最多用这么久，中途换网络也不重新计时。
const VERIFY_LIMIT: Millis = 12_000;
/// 开始查找或刚连上网络后，这段时间内“没查到”不等于“不存在”。
const DISCOVER: Millis = 3_000;
/// 缺少本地网络权限时重新查找，这么久没有再被拒绝就当作已经允许。
const ACCESS_LIMIT: Millis = 1_500;
/// Tailscale 状态最多等这么久，超过就当作没有回应。
const TAILNET_LIMIT: Millis = 5_000;
/// 连接前，超过这么久的 Tailscale 状态要重新读取。
const TAILNET_FRESH: Millis = 60_000;
const BACKGROUND: Millis = 600_000;
/// 不通的线路从这个间隔开始复测，之后逐次加倍，直到上限。
const RETRY_DOWN: Millis = 30_000;
/// 对方明确拒绝时，很快再测也不会改变结论。
const RETRY_REFUSED: Millis = 120_000;
/// 刚插上线、还没有结论时，对方可能晚一点才回应。
const RETRY_PLUGGED: Millis = 2_000;
/// 屏幕共享没有回应时，最长多久再测一次。
const RETRY_ASLEEP: Millis = 120_000;
/// 插线后在同一个地址上最多读取几次指纹，每次失败后等待更久。
const SCAN_TRIES: u8 = 3;
const SCAN_GAP: Millis = 1_000;
/// 插线的有效期过后，最多再等这么久，让已经开始的读取有个结果。
const SCAN_LIMIT: Millis = 30_000;
const CHART_SPAN: Millis = 60_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Event {
    Ifaces { ifaces: Vec<Iface> },
    Found { record: Record },
    Lost { key: RecordKey },
    HostAddrs { host: String, addrs: BTreeSet<(u32, IpAddr)> },
    Access { access: Access },
    Probed { path: Path, generation: u64, verify: bool, outcome: Outcome },
    Opened { request: u64, ok: bool },
    ObservationFailed,
    Media { device: DeviceId, spot: Spot, activity: Option<MediaActivity> },
    ScreenSample { seen: Vec<Seen>, app_running: bool, owner: Option<i32>, foreground: Option<i32>, flow: Option<ScreenFlow> },
    Inbound { flows: Option<Vec<Inbound>> },
    ExpiryRead { ticket: u64, confirmed: bool },
    Sessions { seen: Vec<Seen>, app_running: bool },
    Live { viewers: Option<Vec<Viewer>>, echoes: Vec<Echo> },
    Woke,
    Locked { locked: bool },
    Facts { facts: Box<Facts> },
    Tailnet { state: TailnetState },
    Fingerprint { device: DeviceId, spot: Spot, fingerprint: Option<String> },
    MenuOpen { open: bool },
    WindowFocused,
    Tunnel { event: TunnelEvent },
    Tick,
}

/// 一个地址在某个接口、某个网络代次上的位置。接口一变代次就变，此前的结论随之作废。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    pub ifindex: u32,
    pub generation: u64,
    pub addr: IpAddr,
}

/// 在系统应用的连接中实际看到的一条。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub service: Service,
    pub remote: IpAddr,
    pub port: u16,
    pub ifindex: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Browse,
    WatchHost(String),
    UnwatchHost(String),
    Probe {
        path: Path,
        generation: u64,
        verify: bool,
    },
    ReadExpiry {
        ticket: u64,
        daemon: u32,
    },
    Open {
        expired: Option<(i32, Millis)>,
        request: u64,
        path: Path,
        url: String,
        terminal: Terminal,
    },
    Copy(String),
    Notify(Notice),
    /// 状态已经解除，撤回这条通知。
    Withdraw(String),
    Finished {
        request: u64,
        result: Result<Link, FailReason>,
    },
    ScanFingerprint {
        device: DeviceId,
        spot: Spot,
        port: u16,
    },
    RefreshTailnet,
    Show {
        page: Page,
        device: Option<DeviceId>,
    },
    /// 第一次有了设备，登录时自动启动。
    LaunchAtLogin,
    /// 把已经打开的系统应用带到前面，不新建会话。
    Activate(Service),
    ActivateIfFrontmost,
    Tunnel(TunnelEffect),
    /// 需要应用层执行的操作，例如检查更新和退出。
    App(Command),
}

/// 一句话加一个按钮。
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// 相同标识的通知会互相替换。
    pub id: String,
    pub title: String,
    pub button: String,
    pub command: Command,
}

/// 已经发出的通知为什么成立。理由不在了就撤回。
#[derive(Clone, Debug, PartialEq)]
enum Cause {
    /// 这些设备刚接好线，还没打开。
    Ready(Vec<(DeviceId, u32)>),
    /// 正在用无线，可以改用这个接口上的有线。
    Upgrade(DeviceId, u32),
    /// 有线会话断开，可以改用这条线路。
    Dropped(Key, Link),
    Failed(Key),
    Identity(DeviceId),
    /// 对方主动配对成功。
    Paired(DeviceId),
    /// 允许过的端口被别的程序占用。
    Port(DeviceId, u16),
    /// 收到对方拖过来的文件。
    Received(DeviceId),
    /// 这个地址正在控制这台 Mac。
    Watched(IpAddr),
}

/// 一次连接请求。每个请求恰好结束一次，见 [`Engine::finish`]。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Request {
    id: u64,
    source: Source,
    via: Via,
    at: Millis,
    /// 已由用户明确确认旧窗口关闭，仅对这一次请求有效。
    confirmed_closed: bool,
    /// 开始复核后的总时限。
    by: Option<Millis>,
}

/// 按设备和服务隔离，各状态互斥。
#[derive(Clone, Debug, Default, PartialEq)]
enum Session {
    #[default]
    Idle,
    /// 等候地址。`until` 为空表示一直等到插线或取消。
    Waiting {
        request: Request,
        until: Option<Millis>,
    },
    /// 点击时复核地址、服务和路由。
    Verifying {
        request: Request,
        path: Path,
        generation: u64,
        ticket: u64,
        tried: Vec<Path>,
    },
    Launching {
        request: Request,
        path: Path,
        since: Millis,
    },
    /// 未看到原连接，但系统应用仍在。超时或取消后保留原端点供复查。
    Recovering {
        path: Path,
        request: Option<Request>,
    },
    Live {
        path: Path,
        observed: bool,
        since: Millis,
        lost_at: Option<Millis>,
        noted: bool,
        /// 想改用别的线路但没成功，原来的会话还在。原因只显示一阵。
        failure: Option<(FailReason, Millis)>,
    },
    Failed {
        reason: FailReason,
        path: Option<Path>,
        at: Millis,
        via: Via,
        /// 失败时看上去正常的线路。只凭它们又测通一次，不能说明问题已经解决。
        known: Vec<Path>,
    },
}

/// 读到的指纹与保存的不同。
#[derive(Clone, Debug, PartialEq)]
struct Mismatch {
    /// 接口编号只在本次运行中有意义，重启后为空。
    ifindex: Option<u32>,
    addr: IpAddr,
    found: String,
}

impl Mismatch {
    fn at(&self, ifindex: u32, addr: IpAddr) -> bool {
        self.addr == addr && self.ifindex.is_none_or(|i| i == ifindex)
    }
}

/// 一台设备在某个位置上读取指纹的进度。换了位置就重新开始。
#[derive(Clone, Debug, PartialEq)]
struct Scan {
    spot: Spot,
    fails: u8,
    /// 最早何时再读。
    next: Millis,
}

impl Session {
    /// 还没有给出结果的请求。
    fn pending(&self) -> Option<u64> {
        match self {
            Session::Recovering { request: Some(request), .. }
            | Session::Waiting { request, .. }
            | Session::Verifying { request, .. }
            | Session::Launching { request, .. } => Some(request.id),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Plug {
    ifindex: u32,
    at: Millis,
    /// 启动、唤醒时出现的接口不触发自动打开。
    genuine: bool,
    /// 已经为这些设备打开或提醒过。
    done: HashSet<DeviceId>,
    /// 已经提醒过，但条件具备时仍可自动打开。
    told: HashSet<DeviceId>,
    /// 插线后查看过系统应用的会话。
    looked: bool,
    scans: HashMap<DeviceId, Scan>,
}

impl Plug {
    fn close(&mut self, id: &str) {
        self.done.insert(id.to_owned());
        self.scans.remove(id);
    }

    /// 还有设备的指纹没有读出结果。
    fn reading(&self) -> bool {
        self.scans.values().any(|s| s.fails < SCAN_TRIES)
    }
}

/// 等待合并提醒的设备。
#[derive(Clone, Debug)]
struct Ready {
    device: DeviceId,
    ifindex: u32,
    at: Millis,
    /// 本来要自动打开，但没能核对指纹。
    unverified: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ack {
    Done,
    /// 已接受，结果稍后由 [`Effect::Finished`] 给出。
    Started(u64),
}

type Key = (DeviceId, Service);
type Saver = Box<dyn FnMut(&Prefs) -> bool + Send>;

pub struct Engine {
    prefs: Prefs,
    saver: Saver,
    local_host: String,
    version: u64,
    generation: u64,
    started: bool,
    ifaces: BTreeMap<u32, Iface>,
    iface_gen: HashMap<u32, u64>,
    records: BTreeMap<RecordKey, Record>,
    host_addrs: BTreeMap<String, BTreeSet<(u32, IpAddr)>>,
    health: HashMap<Path, Health>,
    inflight: HashSet<Path>,
    probe_after: Millis,
    sessions: HashMap<Key, Session>,
    current: HashMap<Key, Path>,
    plugs: Vec<Plug>,
    ready: Vec<Ready>,
    /// 通知中心里还有效的通知。
    posted: BTreeMap<String, (Cause, Command)>,
    woke_at: Option<Millis>,
    expiry: expiry::Recovery,
    locked: bool,
    /// 上次看到的屏幕共享应用是否在运行，以及上次交给它的时间。
    app_running: bool,
    /// 上次看到的全部屏幕共享连接，包括别的 Mac 的。
    seen: Vec<Seen>,
    handed_at: Option<Millis>,
    access: Access,
    /// 被拒绝后又试了一次，还不知道结果。
    access_asked: Option<Millis>,
    browsing: bool,
    browsed_at: Millis,
    /// 在此之前，没查到的设备按识别中处理。
    discover_until: Millis,
    watched_hosts: BTreeSet<String>,
    rejected: HashSet<(DeviceId, String)>,
    /// 已用保存的指纹核对过的位置。只对核对时的接口、代次和地址有效。
    trusted: HashSet<(DeviceId, Spot)>,
    /// 指纹与保存的不同的设备，同时存入偏好。
    mismatched: HashMap<DeviceId, Mismatch>,
    /// 指纹变化没能写入偏好时，最早何时再试。
    resave_at: Millis,
    scanning: HashSet<(DeviceId, Spot)>,
    fingerprint: Option<FingerprintView>,
    tailnet: TailnetState,
    /// 上次读到结果的时间。
    tailnet_at: Option<Millis>,
    /// 需要重新读取，以及已经发出、还没回来的读取。
    tailnet_due: Option<Millis>,
    tailnet_asked: Option<Millis>,
    /// 在此之前测得不通的线路要立即复测。
    recheck_since: Millis,
    facts: Facts,
    watch: Option<Key>,
    viewing: Option<DeviceId>,
    media: Option<(DeviceId, Spot, MediaActivity, Millis)>,
    watch_nearby: bool,
    menu_open: bool,
    history: VecDeque<(Key, Point)>,
    next_ticket: u64,
    next_request: u64,
    effects: Vec<Effect>,
    wake: Option<Millis>,
    allow_self: bool,
    tunnels: tunnels::Tunnels,
    live: live::Live,
}

impl Engine {
    pub fn new(prefs: Prefs, local_host: &str, saver: Saver) -> Self {
        let changed = |d: &Device| {
            let c = d.changed_fingerprint.clone()?;
            Some((d.id.clone(), Mismatch { ifindex: None, addr: c.address, found: c.fingerprint }))
        };
        let mismatched = prefs.devices.iter().filter_map(changed).collect();
        Self {
            prefs,
            saver,
            local_host: normalize_host(local_host),
            version: 0,
            generation: 0,
            started: false,
            ifaces: BTreeMap::new(),
            iface_gen: HashMap::new(),
            records: BTreeMap::new(),
            host_addrs: BTreeMap::new(),
            health: HashMap::new(),
            inflight: HashSet::new(),
            probe_after: 0,
            sessions: HashMap::new(),
            current: HashMap::new(),
            plugs: vec![],
            ready: vec![],
            posted: BTreeMap::new(),
            woke_at: None,
            expiry: expiry::Recovery::default(),
            locked: false,
            app_running: false,
            seen: vec![],
            handed_at: None,
            access: Access::Unknown,
            access_asked: None,
            browsing: false,
            browsed_at: 0,
            discover_until: 0,
            watched_hosts: BTreeSet::new(),
            rejected: HashSet::new(),
            trusted: HashSet::new(),
            mismatched,
            resave_at: 0,
            scanning: HashSet::new(),
            fingerprint: None,
            tailnet: TailnetState::NotInstalled,
            tailnet_at: None,
            tailnet_due: None,
            tailnet_asked: None,
            recheck_since: 0,
            facts: Facts::default(),
            watch: None,
            viewing: None,
            media: None,
            watch_nearby: false,
            menu_open: false,
            history: VecDeque::new(),
            next_ticket: 0,
            next_request: 1,
            effects: vec![],
            wake: None,
            allow_self: false,
            tunnels: tunnels::Tunnels::default(),
            live: live::Live::default(),
        }
    }

    /// 仅供开发时在单台 Mac 上联调，发布构建不会调用。
    pub fn allow_self(&mut self) {
        self.allow_self = true;
    }

    /// 有收藏设备时启动即发现；没有时等查找页打开，避免登录启动时无故弹出授权。
    pub fn start(&mut self, now: Millis) {
        if !self.prefs.devices.is_empty() {
            self.browse(now);
        }
        self.want_tailnet(now);
        self.settle(now);
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// 下一次需要 [`Event::Tick`] 的时间。
    pub fn next_wake(&self) -> Option<Millis> {
        self.wake
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn default_device(&self) -> Option<DeviceId> {
        self.prefs.default_device.clone()
    }

    /// 这台 Mac 改了主机名。
    pub fn set_local_host(&mut self, host: &str) {
        self.local_host = normalize_host(host);
    }

    // ---- 输入 ----

    pub fn handle(&mut self, event: Event, now: Millis) {
        match event {
            Event::Ifaces { ifaces } => self.on_ifaces(ifaces, now),
            Event::Found { mut record } => {
                record.host = normalize_host(&record.host);
                self.access = Access::Granted;
                if self.records.get(&record.key) != Some(&record) {
                    // 对方可能刚打开这项服务，之前测得不通的结论不再可信。
                    self.health
                        .retain(|p, h| p.service != record.key.service || h.status() != Status::Down || !record.addrs.contains(&p.addr));
                }
                if !self.records.contains_key(&record.key) {
                    self.tunnels.kick(now);
                }
                if record.key.service == Service::Ssh && self.records.get(&record.key) != Some(&record) {
                    self.tunnels.recheck(&record.host);
                }
                self.records.insert(record.key.clone(), record);
            }
            Event::Lost { key } => {
                self.records.remove(&key);
            }
            Event::HostAddrs { host, addrs } => {
                let host = normalize_host(&host);
                if self.watched_hosts.contains(&host) {
                    self.host_addrs.insert(host, addrs);
                }
            }
            Event::Access { access } => {
                self.access = access;
                self.access_asked = None;
            }
            Event::Probed { path, generation, verify, outcome } => self.on_probed(path, generation, verify, outcome, now),
            Event::Opened { request, ok } => self.on_opened(request, ok, now),
            Event::Media { device, spot, activity } => {
                if self.media_target() == Some((device.clone(), spot.clone())) {
                    self.check_media(&device, activity.as_ref(), now);
                    self.media = activity.map(|a| (device, spot, a, now));
                }
            }
            Event::ObservationFailed => {
                self.stop_expiry();
                self.media = None;
                let failed: Vec<_> = self
                    .sessions
                    .iter()
                    .filter_map(|(k, s)| match s {
                        Session::Verifying { request, path, .. } if k.1 == Service::Screen => Some((k.clone(), *request, path.clone())),
                        _ => None,
                    })
                    .collect();
                for (key, request, path) in failed {
                    self.sessions.insert(key, Session::Recovering { path, request: None });
                    self.finish(request.id, Err(FailReason::CheckWindow));
                }
            }
            Event::ScreenSample { seen, app_running, owner, foreground, flow } => {
                self.on_sessions(&seen, app_running, now);
                self.screen_sample(flow, owner, foreground, now);
            }
            Event::Inbound { flows } => self.inbound_sample(flows, now),
            Event::ExpiryRead { ticket, confirmed } => self.expiry_read(ticket, confirmed, now),
            Event::Sessions { seen, app_running } => self.on_sessions(&seen, app_running, now),
            Event::Live { viewers, echoes } => self.on_live(viewers, echoes, now),
            Event::Woke => {
                self.reset_expiry();
                self.woke_at = Some(now);
                self.plugs.clear();
                self.health.clear();
                self.inflight.clear();
                self.generation += 1;
                let generation = self.generation;
                self.iface_gen.values_mut().for_each(|g| *g = generation);
                self.probe_after = now + SETTLE;
                self.want_tailnet(now + SETTLE);
                self.tunnels.woke(now);
                // 睡眠期间的变化收不到通知，之前的记录和监听都不再可信。
                if self.browsing {
                    self.start_browse(now);
                }
            }
            Event::Locked { locked } => self.locked = locked,
            Event::Facts { facts } => self.facts = *facts,
            Event::Tailnet { state } => {
                self.tailnet = state;
                self.tailnet_at = Some(now);
                self.tailnet_asked = None;
            }
            Event::Fingerprint { device, spot, fingerprint } => self.on_fingerprint(device, spot, fingerprint, now),
            Event::MenuOpen { open } => {
                self.menu_open = open;
                if open {
                    self.retry_access(now);
                    self.recheck_since = now;
                    self.want_tailnet(now);
                }
            }
            Event::WindowFocused => self.retry_access(now),
            Event::Tunnel { event } => self.on_tunnel(event, now),
            Event::Tick => {}
        }
        self.settle(now);
    }

    pub fn command(&mut self, source: Source, command: Command, now: Millis) -> Result<Ack, CommandError> {
        let result = self.run(source, command, now);
        self.settle(now);
        result
    }

    fn run(&mut self, source: Source, command: Command, now: Millis) -> Result<Ack, CommandError> {
        // 通知可能是很久以前发的。理由已经不成立时不连接，只带用户去看现状。
        if source == Source::Notification
            && let Command::Connect { device, .. } = &command
            && !self.posted.values().any(|(_, c)| *c == command)
        {
            self.device(device)?;
            self.effects.push(Effect::Show { page: Page::Device, device: Some(device.clone()) });
            return Ok(Ack::Done);
        }
        match command {
            Command::Connect { device, service, via } => return self.connect(source, &device, service, via, now),
            Command::ConnectDefault => {
                let device = self.default_device().ok_or(CommandError::UnknownDevice)?;
                return self.connect(source, &device, Service::Screen, Via::Best, now);
            }
            Command::ConfirmClosed { device } => {
                let key = (device.clone(), Service::Screen);
                // 只接受仍对应提示的明确操作。观察器刚看到原连接时只激活它。
                if matches!(self.sessions.get(&key), Some(Session::Recovering { request: None, .. })) {
                    let target = self.device(&device)?.clone();
                    let mut request = self.new_request(source, Via::Best, now);
                    request.confirmed_closed = true;
                    self.sessions.remove(&key);
                    self.start_connection(target, key, request, now);
                    return Ok(Ack::Started(request.id));
                }
                if matches!(self.sessions.get(&key), Some(Session::Live { lost_at: None, .. })) {
                    self.effects.push(Effect::Activate(Service::Screen));
                }
            }
            Command::Cancel { device, service } => {
                if service == Service::Screen && self.is_reconnecting(&device) {
                    self.stop_expiry();
                }
                let key = (device, service);
                if let Some(Session::Recovering { request, .. }) = self.sessions.get_mut(&key) {
                    if let Some(r) = request.take() {
                        self.finish(r.id, Err(FailReason::Canceled));
                    }
                    self.suppress_plugs(&key);
                }
                // 已经交给系统应用的无法收回。
                if matches!(self.sessions.get(&key), Some(Session::Waiting { .. } | Session::Verifying { .. })) {
                    self.suppress_plugs(&key);
                    self.end(&key);
                }
            }
            Command::StartSearch => self.browse(now),
            Command::Refresh => {
                self.rebrowse(now);
                self.health.clear();
                self.inflight.clear();
                self.sessions.retain(|_, s| !matches!(s, Session::Failed { .. }));
                self.tunnels.recheck_all();
                self.want_tailnet(now);
            }
            Command::CopyKeyCommand => self.effects.push(Effect::Copy(handoff::KEY_COMMAND.into())),
            // 设备页要列出可以关联的节点，没有关联时也读取。
            Command::RefreshTailnet => self.tailnet_due = Some(now),
            Command::CopyAddress { device, service } => {
                let path = if service == Service::Screen {
                    self.screen_address(self.device(&device)?, false, now).map_err(|_| CommandError::NoAddress)?
                } else {
                    self.best_known_path(&device, service)?
                };
                let name = self.ifaces.get(&path.ifindex).map(|i| i.name.as_str());
                let mut text = handoff::display_address(&path, name);
                if path.port != service.default_port() {
                    text = if path.addr.is_ipv6() { format!("[{text}]:{}", path.port) } else { format!("{text}:{}", path.port) };
                }
                self.effects.push(Effect::Copy(text));
            }
            Command::CopySshCommand { device } => {
                let text = self.ssh_command(&device)?;
                self.effects.push(Effect::Copy(text));
            }
            Command::AddDevice { host } => {
                let id = self.add_nearby(&host)?;
                return self.connect(source, &id, Service::Screen, Via::Best, now);
            }
            Command::AddManual { host, name } => {
                let host = handoff::check_host(&host)?;
                // 附近找到的正是这台时，记下主机名，不记以后会变的 IP。
                let nearby = self.listed(&host);
                let known = |h: &str| self.prefs.devices.iter().any(|d| d.knows_host(h));
                if known(&host) || nearby.as_ref().is_some_and(|(h, _)| known(h)) {
                    return Err(CommandError::AlreadyAdded);
                }
                let (host, instance) = nearby.map_or((host, None), |(h, i)| (h, Some(i)));
                let name = match name.trim() {
                    "" => instance.as_deref().and_then(|i| handoff::check_name(i).ok()).unwrap_or_else(|| host.clone()),
                    _ => handoff::check_name(&name)?,
                };
                let mut prefs = self.prefs.clone();
                let device = Device { icon: DeviceIcon::guess(&name), name, hosts: vec![host], instance, ..Default::default() };
                let id = push_device(&mut prefs, device);
                self.commit_new(prefs)?;
                self.browse(now);
                return self.connect(source, &id, Service::Screen, Via::Best, now);
            }
            Command::SaveDevice { device, base_rev, draft } => {
                let current = self.device(&device)?.clone();
                if current.rev != base_rev {
                    return Err(CommandError::Conflict { current: Box::new(current) });
                }
                self.edit(&device, |d| draft.apply(d))?;
                if draft.make_default {
                    self.set_default(&device)?;
                }
            }
            Command::SetDefault { device } => self.set_default(&device)?,
            Command::SetAutoOpen { device, on } => self.edit(&device, |d| {
                d.auto_open = on;
                Ok(())
            })?,
            Command::SetRoute { device, route } => self.edit(&device, |d| {
                d.route = route;
                Ok(())
            })?,
            Command::Rename { device, name } => self.edit(&device, |d| {
                d.name = handoff::check_name(&name)?;
                Ok(())
            })?,
            Command::Remove { device } => {
                let pair = self.device(&device)?.tunnel.as_ref().map(|t| t.pair.clone());
                let mut prefs = self.prefs.clone();
                prefs.devices.retain(|d| d.id != device);
                if prefs.default_device.as_deref() == Some(&device) {
                    prefs.default_device = prefs.devices.first().map(|d| d.id.clone());
                }
                self.commit(prefs)?;
                self.forget_pairing(&device);
                if let Some(pair) = pair {
                    self.forget_pair(&pair, true);
                }
                self.forget(&device);
            }
            Command::ConfirmIdentity { device, host } => {
                // 指纹变化只能靠核对新指纹解除，见 TrustFingerprint。对方改了名时先选好是哪一台，才有地址可以核对。
                if self.mismatched.contains_key(&device) && self.identity(self.device(&device)?, now).is_empty() {
                    return Err(CommandError::NotAllowed);
                }
                let host = handoff::check_host(&host)?;
                // 选的就是原来那台：现有的主机名不用改，其他同名的不再问。
                if self.device(&device)?.knows_host(&host) {
                    self.reject_others(&device, now)?;
                    return Ok(Ack::Done);
                }
                let instance = self.records.values().find(|r| r.host == host).map(|r| r.key.instance.clone());
                self.sessions.retain(|(d, _), s| *d != device || !matches!(s, Session::Failed { .. }));
                self.edit(&device, |d| {
                    d.hosts = vec![host.clone()];
                    d.instance = instance.or(d.instance.take());
                    Ok(())
                })?;
            }
            Command::RejectIdentity { device } => self.reject_others(&device, now)?,
            Command::ScanFingerprint { device } => {
                // 指纹变了时，要核对的是读到新指纹的那个地址，不是另一条还正常的线路。
                let changed = self.mismatched.get(&device).and_then(|m| {
                    let paths = self.paths(self.prefs.device(&device)?, Service::Ssh);
                    paths.into_iter().find(|p| m.at(p.ifindex, p.addr))
                });
                let path = match changed {
                    Some(path) => path,
                    None => self.best_known_path(&device, Service::Ssh)?,
                };
                let spot = self.spot(&path);
                self.fingerprint = Some(FingerprintView::Scanning { device: device.clone() });
                self.scanning.insert((device.clone(), spot.clone()));
                self.effects.push(Effect::ScanFingerprint { device, spot, port: path.port });
            }
            Command::TrustFingerprint { device, fingerprint } => {
                let fingerprint = handoff::check_fingerprint(&fingerprint)?;
                // 只接受刚扫描到、并由用户核对过的指纹。
                let shown = matches!(&self.fingerprint, Some(FingerprintView::Found { device: d, fingerprint: f, .. }) if *d == device && *f == fingerprint);
                if !shown {
                    return Err(CommandError::NotAllowed);
                }
                self.edit(&device, |d| {
                    d.ssh_fingerprint = Some(fingerprint);
                    d.changed_fingerprint = None;
                    Ok(())
                })?;
                self.mismatched.remove(&device);
                self.trusted.retain(|(d, _)| *d != device);
                self.fingerprint = None;
            }
            Command::Change { change } => {
                let mut prefs = self.prefs.clone();
                prefs.settings.apply(change);
                self.commit(prefs)?;
            }
            Command::ResetSettings => {
                let mut prefs = self.prefs.clone();
                prefs.settings = Settings::default();
                self.commit(prefs)?;
            }
            Command::Watch { viewing, device, service, nearby } => {
                self.viewing = viewing;
                let next = device.map(|d| (d, service));
                if next != self.watch {
                    self.watch = next;
                    self.media = None;
                    self.recheck_since = now;
                }
                self.watch_nearby = nearby;
                if nearby {
                    self.browse(now);
                }
            }
            Command::OpenWindow { page, device } => {
                let page = match page {
                    Page::Home if self.prefs.devices.is_empty() => Page::Find,
                    Page::Home if self.prefs.devices.len() > 1 => Page::All,
                    Page::Home => Page::Device,
                    other => other,
                };
                self.effects.push(Effect::Show { page, device: device.or_else(|| self.default_device()) });
            }
            Command::Tunnel { action } => self.run_tunnel(action, now)?,
            other => self.effects.push(Effect::App(other)),
        }
        Ok(Ack::Done)
    }

    // ---- 偏好 ----

    /// 先写入磁盘再生效。写入失败时保留已确认的值。
    fn commit(&mut self, prefs: Prefs) -> Result<(), CommandError> {
        if prefs == self.prefs {
            return Ok(());
        }
        if !(self.saver)(&prefs) {
            return Err(CommandError::SaveFailed);
        }
        self.prefs = prefs;
        Ok(())
    }

    fn device(&self, id: &str) -> Result<&Device, CommandError> {
        self.prefs.device(id).ok_or(CommandError::UnknownDevice)
    }

    fn edit(&mut self, id: &str, change: impl FnOnce(&mut Device) -> Result<(), handoff::InvalidInput>) -> Result<(), CommandError> {
        let mut prefs = self.prefs.clone();
        let device = prefs.device_mut(id).ok_or(CommandError::UnknownDevice)?;
        let before = device.clone();
        change(device)?;
        if *device != before {
            device.rev += 1;
        }
        self.commit(prefs)
    }

    fn set_default(&mut self, id: &str) -> Result<(), CommandError> {
        self.device(id)?;
        let mut prefs = self.prefs.clone();
        prefs.default_device = Some(id.to_owned());
        self.commit(prefs)
    }

    fn add_nearby(&mut self, host: &str) -> Result<DeviceId, CommandError> {
        let host = normalize_host(host);
        let found = self.nearby().into_iter().find(|n| n.host == host).ok_or(CommandError::UnknownDevice)?;
        let mut prefs = self.prefs.clone();
        let device = Device {
            name: handoff::check_name(&found.name).unwrap_or_else(|_| "Mac".into()),
            icon: found.icon,
            hosts: vec![handoff::check_host(&found.host)?],
            instance: Some(found.name),
            ..Default::default()
        };
        let id = push_device(&mut prefs, device);
        self.commit_new(prefs)?;
        Ok(id)
    }

    /// 保存可能多出来的设备。第一次有设备时，登录时启动也会一起打开。
    fn commit_new(&mut self, mut prefs: Prefs) -> Result<(), CommandError> {
        let settings = &mut prefs.settings;
        let login = self.prefs.devices.is_empty() && !settings.login_decided && !settings.launch_at_login;
        if login {
            (settings.launch_at_login, settings.login_decided) = (true, true);
        }
        self.commit(prefs)?;
        if login {
            self.effects.push(Effect::LaunchAtLogin);
        }
        Ok(())
    }

    /// 移除设备时一并清理与它有关的记录。
    fn forget(&mut self, id: &str) {
        for service in Service::ALL {
            self.end(&(id.to_owned(), service));
        }
        self.current.retain(|(d, _), _| d != id);
        self.trusted.retain(|(d, _)| d != id);
        self.rejected.retain(|(d, _)| d != id);
        self.mismatched.remove(id);
        self.history.retain(|((d, _), _)| d != id);
        if self.watch.as_ref().is_some_and(|(d, _)| d == id) {
            self.watch = None;
        }
    }

    /// 确保正在查找。
    fn browse(&mut self, now: Millis) {
        if !self.browsing || self.access == Access::Denied {
            self.start_browse(now);
        }
    }

    /// 用户要求重新查找。连续点击时，上一轮还没结束就不重来。
    fn rebrowse(&mut self, now: Millis) {
        if !self.browsing || self.access == Access::Denied || now >= self.browsed_at + DISCOVER {
            self.start_browse(now);
        }
    }

    fn start_browse(&mut self, now: Millis) {
        self.browsing = true;
        self.browsed_at = now;
        self.discover_until = now + DISCOVER;
        if self.access == Access::Denied {
            self.access_asked.get_or_insert(now);
        }
        self.effects.push(Effect::Browse);
    }

    /// 用户可能刚在系统设置里重新允许，回到菜单或窗口时再试一次。
    fn retry_access(&mut self, now: Millis) {
        if self.browsing && self.access == Access::Denied {
            self.start_browse(now);
        }
    }

    /// 仍然不允许时很快会再收到拒绝。没有收到就是已经允许，只是附近还没找到 Mac。
    fn settle_access(&mut self, now: Millis) {
        let Some(at) = self.access_asked else { return };
        if self.access != Access::Denied {
            self.access_asked = None;
        } else if now < at + ACCESS_LIMIT {
            self.arm(at + ACCESS_LIMIT);
        } else {
            self.access_asked = None;
            self.access = Access::Unknown;
            self.discover_until = now + DISCOVER;
        }
    }

    /// 局域网里是否还可能马上出现新的设备。
    fn searching(&self, now: Millis) -> Option<Millis> {
        (self.browsing && self.access != Access::Denied && now < self.discover_until).then_some(self.discover_until)
    }

    fn uses_tailnet(device: &Device) -> bool {
        !device.tailnet_off && !matches!(device.tailnet, Some(Tailnet::Address { .. }))
    }

    /// 有设备可能用到节点时，安排重新读取 Tailscale 状态。
    fn want_tailnet(&mut self, at: Millis) {
        // 只为按名称对应而读时，没连着 Tailscale 就不用读。
        let on = self.ifaces.values().any(|i| i.link == Link::Tailscale);
        if self.prefs.devices.iter().any(|d| Self::uses_tailnet(d) && (on || d.tailnet.is_some())) {
            self.tailnet_due = Some(at);
        }
    }

    /// 还没拿到这台设备的 Tailscale 地址，但结果快回来了。
    fn tailnet_pending(&self, device: &Device, now: Millis) -> Option<Millis> {
        let on = self.ifaces.values().any(|i| i.link == Link::Tailscale && i.usable());
        // 按名称对应的，读到过一次就知道有没有。
        let guessed = device.tailnet.is_none() && self.tailnet_at.is_some();
        if !on || guessed || !Self::uses_tailnet(device) || self.tailnet_addr(device).is_some() {
            return None;
        }
        self.tailnet_due.or(self.tailnet_asked).map(|at| at + TAILNET_LIMIT).filter(|until| now < *until)
    }

    /// 现在没有可用线路，但查找还没结束，不能下结论。
    fn discovering(&self, device: &Device, service: Service, policy: RoutePolicy, now: Millis) -> Option<Millis> {
        let lan = self.searching(now).filter(|_| {
            self.ifaces.values().any(|i| i.usable() && i.link != Link::Tailscale && policy.allows(i.link))
                && !self.paths(device, service).iter().any(|p| policy.allows(p.link))
        });
        let tail = self.tailnet_pending(device, now).filter(|_| service != Service::Screen && policy.allows(Link::Tailscale));
        lan.max(tail)
    }

    // ---- 网络 ----

    fn on_ifaces(&mut self, ifaces: Vec<Iface>, now: Millis) {
        // 路由变化也会走到这里，即使接口本身没变，之前“路由不符”的结论也要重新核对。
        let known = self.health.len();
        self.health.retain(|_, h| h.last_error != Some(ProbeError::RouteMismatch));
        if self.health.len() != known {
            self.probe_after = now + SETTLE;
        }
        let next: BTreeMap<u32, Iface> = ifaces.into_iter().map(|i| (i.index, i)).collect();
        if self.started && next == self.ifaces {
            return;
        }
        self.generation += 1;
        let indexes: BTreeSet<u32> = self.ifaces.keys().chain(next.keys()).copied().collect();
        for index in indexes {
            let (old, new) = (self.ifaces.get(&index), next.get(&index));
            if old == new {
                continue;
            }
            // 接口变了，此前在它上面测得的结果全部作废。
            self.iface_gen.insert(index, self.generation);
            self.health.retain(|p, _| p.ifindex != index);
            self.inflight.retain(|p| p.ifindex != index);
            let kept = |i: &Iface| new.is_some_and(|n| n.usable() && n.link == i.link && i.addrs.is_subset(&n.addrs));
            if old.is_some_and(|i| !kept(i)) {
                self.tunnels.iface_lost(index);
            }
            let was_active = old.is_some_and(|i| i.active);
            if new.is_some_and(Iface::usable) && !old.is_some_and(Iface::usable) {
                self.discover_until = self.discover_until.max(now + DISCOVER);
            }
            match new {
                Some(new) if new.active && !was_active && new.link.is_wired() => {
                    let woke = self.woke_at.is_some_and(|w| now < w + WAKE_QUIET);
                    self.plugs.retain(|p| p.ifindex != index);
                    self.plugs.push(Plug {
                        ifindex: index,
                        at: now,
                        genuine: self.started && !woke,
                        done: HashSet::new(),
                        told: HashSet::new(),
                        looked: false,
                        scans: HashMap::new(),
                    });
                }
                Some(new) if new.active => {}
                _ => self.plugs.retain(|p| p.ifindex != index),
            }
        }
        self.ifaces = next;
        self.probe_after = now + SETTLE;
        self.started = true;
        self.want_tailnet(now + SETTLE);
    }

    fn own_addrs(&self) -> impl Iterator<Item = &IpAddr> {
        self.ifaces.values().flat_map(|i| i.addrs.iter())
    }

    fn is_self(&self, host: &str, addrs: &BTreeSet<IpAddr>) -> bool {
        !self.allow_self && (host == self.local_host || self.own_addrs().any(|a| addrs.contains(a)))
    }

    fn usable_iface(&self, index: u32) -> Option<&Iface> {
        self.ifaces.get(&index).filter(|i| i.usable())
    }

    /// 一台设备某项服务当前所有可以尝试的路径。
    fn paths(&self, device: &Device, service: Service) -> Vec<Path> {
        let out = self.all_paths(device, service);
        if service == Service::Screen {
            return out
                .into_iter()
                .filter(|p| {
                    handoff::ScreenTarget::new(p).is_some() && (self.allow_self || !self.own_addrs().any(|a| a.to_canonical() == p.addr))
                })
                .collect();
        }
        // 同一接口有其他地址时，不用带作用域的 IPv6。
        let plain: HashSet<u32> = out.iter().filter(|p| !is_link_local_v6(&p.addr)).map(|p| p.ifindex).collect();
        out.into_iter().filter(|p| !is_link_local_v6(&p.addr) || !plain.contains(&p.ifindex)).collect()
    }

    /// 对方的全部地址，包括 VNCue 自己不会选用的。用户从系统应用打开的会话可能用到它们。
    fn all_paths(&self, device: &Device, service: Service) -> BTreeSet<Path> {
        let mut out: BTreeSet<Path> = BTreeSet::new();
        let port = |advertised: u16| match (service, device.ssh_port) {
            (Service::Ssh, Some(p)) => p,
            _ => advertised,
        };
        // 没有广播时用的端口。
        let unlisted = if service == Service::Ssh { device.login_port() } else { service.default_port() };
        let mut covered: HashSet<(u32, IpAddr)> = HashSet::new();
        for r in self.records.values() {
            if r.key.service != service || !device.knows_host(&r.host) || self.is_self(&r.host, &r.addrs) {
                continue;
            }
            let Some(iface) = self.usable_iface(r.key.ifindex) else { continue };
            for addr in &r.addrs {
                covered.insert((iface.index, *addr));
                out.insert(Path { service, link: iface.link, ifindex: iface.index, addr: *addr, port: port(r.port) });
            }
        }
        for host in &device.hosts {
            for (index, addr) in self.host_addrs.get(host).into_iter().flatten() {
                let Some(iface) = self.usable_iface(*index) else { continue };
                if covered.contains(&(*index, *addr)) || (!self.allow_self && self.own_addrs().any(|a| a == addr)) {
                    continue;
                }
                out.insert(Path { service, link: iface.link, ifindex: iface.index, addr: *addr, port: port(unlisted) });
            }
        }
        if let (Some(addr), Some(iface)) =
            (self.tailnet_addr(device), self.ifaces.values().find(|i| i.link == Link::Tailscale && i.usable()))
        {
            out.insert(Path { service, link: Link::Tailscale, ifindex: iface.index, addr, port: port(unlisted) });
        }
        out
    }

    /// 在这个位置上读取指纹用的端口。用户填的优先，其次是对方公布的。
    fn ssh_port(&self, device: &Device, spot: &Spot) -> u16 {
        let paths: Vec<Path> = self.all_paths(device, Service::Ssh).into_iter().filter(|p| p.ifindex == spot.ifindex).collect();
        let path = paths.iter().find(|p| p.addr == spot.addr).or(paths.first());
        path.map_or_else(|| device.login_port(), |p| p.port)
    }

    fn tailnet_addr(&self, device: &Device) -> Option<IpAddr> {
        match (&device.tailnet, &self.tailnet) {
            (Some(Tailnet::Address { address }), _) => {
                address.parse().ok().or_else(|| self.host_addrs.get(address).and_then(|a| a.first()).map(|(_, a)| *a))
            }
            (Some(Tailnet::Node { id, .. }), TailnetState::Running(nodes)) => {
                nodes.iter().find(|n| n.id == *id && n.online).and_then(|n| n.address.parse().ok())
            }
            (None, _) => self.guess_node(device).filter(|n| n.online).and_then(|n| n.address.parse().ok()),
            _ => None,
        }
    }

    /// 没有手动关联时，按名称找对应的节点。只认同一个用户的，而且必须唯一；拿不准就不用。
    fn guess_node(&self, device: &Device) -> Option<&TailnetNode> {
        let TailnetState::Running(nodes) = &self.tailnet else { return None };
        let fits = |d: &Device, n: &TailnetNode| {
            let node = n.name.to_lowercase();
            // 重名的节点会加上数字后缀，也算候选，这样有两台同名时不会猜错。
            let base = node.rsplit_once('-').filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map(|(b, _)| b);
            let hosts = d.hosts.iter().filter(|h| h.parse::<IpAddr>().is_err()).map(|h| normalize_host(h));
            hosts.filter_map(|h| h.split('.').next().map(str::to_owned)).any(|h| h == node || Some(h.as_str()) == base)
        };
        if device.tailnet_off || device.tailnet.is_some() {
            return None;
        }
        let mut found = nodes.iter().filter(|n| fits(device, n));
        let node = found.next().filter(|n| n.mine && found.next().is_none())?;
        let linked =
            |d: &Device| matches!(&d.tailnet, Some(Tailnet::Node { id, .. }) if *id == node.id) || d.tailnet.is_none() && fits(d, node);
        (!self.prefs.devices.iter().any(|d| d.id != device.id && linked(d))).then_some(node)
    }

    fn policy(&self, device: &Device) -> RoutePolicy {
        device.route.unwrap_or(self.prefs.settings.default_route)
    }

    /// 有线刚插上、还没有结论，且这台设备暂时没有可用的有线线路。
    fn identifying(&self, device: &Device, now: Millis) -> Option<Millis> {
        let wait = u64::from(self.prefs.settings.wired_wait_secs) * 1000;
        let deadline = self.plugs.iter().filter(|p| p.genuine).map(|p| p.at + wait).filter(|d| now < *d).max()?;
        let settled = self.paths(device, Service::Screen).iter().any(|p| p.link.is_wired() && self.status(p) == Status::Up);
        (!settled).then_some(deadline)
    }

    fn status(&self, path: &Path) -> Status {
        self.health.get(path).map_or(Status::Checking, Health::status)
    }

    fn choice(&self, device: &Device, service: Service, policy: RoutePolicy, except: &[Path], now: Millis) -> Choice {
        let paths: Vec<Path> = self.paths(device, service).into_iter().filter(|p| !except.contains(p)).collect();
        let current = self.current.get(&(device.id.clone(), service));
        let pending = self.wired_priority(device, policy, now).is_some() || self.discovering(device, service, policy, now).is_some();
        select::choose(&paths, &self.health, policy, current, pending)
    }

    fn on_probed(&mut self, path: Path, generation: u64, verify: bool, outcome: Outcome, now: Millis) {
        // 主动复核回传的是本次复核编号，周期探测回传的是接口代次。
        let (generation, owner_key) = if verify {
            let Some((key, current)) = self.sessions.iter().find_map(|(key, s)| match s {
                Session::Verifying { path: p, generation: current, ticket, .. } if p == &path && *ticket == generation => {
                    Some((key.clone(), *current))
                }
                _ => None,
            }) else {
                return;
            };
            (current, Some(key))
        } else {
            (generation, None)
        };
        if !verify {
            self.inflight.remove(&path);
        }
        // 接口已经变过，迟到的结果不能恢复旧线路。
        if self.iface_gen.get(&path.ifindex).copied().unwrap_or(0) != generation {
            return;
        }
        self.health.entry(path.clone()).or_default().record(now, outcome);
        if outcome == Outcome::Err(ProbeError::Denied) {
            self.access = Access::Denied;
        }
        let owner = self
            .watch
            .clone()
            .filter(|(d, s)| *s == path.service && self.prefs.device(d).is_some_and(|d| self.paths(d, *s).contains(&path)));
        if let Some(key) = owner {
            let ms = match outcome {
                Outcome::Ok { micros } => Some(to_ms(micros)),
                Outcome::Err(_) => None,
            };
            self.history.push_back((key, Point { at: now, link: path.link, segment: generation, ms }));
        }
        if let Some(key) = owner_key {
            self.on_verified(key, &path, outcome, now);
        }
    }

    // ---- 连接 ----

    /// 请求唯一的结束出口。
    fn finish(&mut self, request: u64, result: Result<Link, FailReason>) {
        self.effects.push(Effect::Finished { request, result });
    }

    /// 放弃会话。还没有结果的请求按取消结束。
    fn end(&mut self, key: &Key) {
        if let Some(request) = self.sessions.remove(key).and_then(|s| s.pending()) {
            self.finish(request, Err(FailReason::Canceled));
        }
    }

    fn new_request(&mut self, source: Source, via: Via, now: Millis) -> Request {
        let id = self.next_request;
        self.next_request += 1;
        Request { id, source, via, at: now, by: None, confirmed_closed: false }
    }

    fn suppress_plugs(&mut self, key: &Key) {
        if key.1 == Service::Screen {
            for plug in &mut self.plugs {
                plug.close(&key.0);
            }
            self.ready.retain(|r| r.device != key.0);
        }
    }

    fn connect(&mut self, source: Source, id: &str, service: Service, via: Via, now: Millis) -> Result<Ack, CommandError> {
        let device = self.device(id)?.clone();
        let key = (device.id.clone(), service);
        if service == Service::Screen {
            self.screen_intent(id, now);
        }
        let policy = self.via_policy(&device, via);
        if service == Service::Screen
            && matches!(via, Via::Wired | Via::WhenWired)
            && let RoutePolicy::Only(link) = self.policy(&device)
            && !link.is_wired()
        {
            let request = self.new_request(source, via, now);
            self.finish(request.id, Err(FailReason::ChosenDown));
            return Ok(Ack::Started(request.id));
        }
        // 同一设备、同一服务进行中的请求合并，快速连点只交接一次。正在用的线路不合要求时另起一个。
        match self.sessions.get_mut(&key) {
            Some(Session::Recovering { request: Some(request), .. }) => return Ok(Ack::Started(request.id)),
            Some(Session::Verifying { request, path, .. }) if policy.allows(path.link) => {
                // 自动打开还没交接时用户自己点了，之后按用户的请求处理：可以换线路，也不再要求核对指纹。
                if request.source == Source::Plug {
                    (request.source, request.via) = (source, via);
                } else if via != Via::Best {
                    // 指定了线路，失败后也不能改走别的。
                    request.via = via;
                }
                return Ok(Ack::Started(request.id));
            }
            Some(Session::Launching { request, path, .. }) if policy.allows(path.link) => {
                return Ok(Ack::Started(request.id));
            }
            Some(Session::Launching { .. }) if service == Service::Screen => {
                let request = self.new_request(source, via, now);
                self.finish(request.id, Err(FailReason::CheckWindow));
                return Ok(Ack::Started(request.id));
            }
            Some(Session::Launching { request, path, .. }) => {
                // 已经交给系统应用，收不回来。
                let (id, link) = (request.id, path.link);
                self.sessions.remove(&key);
                self.finish(id, Ok(link));
            }
            Some(Session::Waiting { request, .. }) if request.via == via => return Ok(Ack::Started(request.id)),
            Some(Session::Verifying { .. } | Session::Waiting { .. }) => self.end(&key),
            _ => {}
        }
        let request = self.new_request(source, via, now);
        match self.sessions.get(&key) {
            Some(Session::Live { path, lost_at: None, .. }) => {
                let link = path.link;
                if via != Via::Best
                    && !policy.allows(link)
                    && let Some(Session::Live { failure, .. }) = self.sessions.get_mut(&key)
                {
                    *failure = Some((FailReason::CheckWindow, now));
                }
                self.effects.push(Effect::Activate(service));
                self.finish(request.id, if via == Via::Best || policy.allows(link) { Ok(link) } else { Err(FailReason::CheckWindow) });
            }
            Some(Session::Live { path, lost_at: Some(_), .. }) => {
                self.sessions.insert(key, Session::Recovering { path: path.clone(), request: Some(request) });
            }
            Some(Session::Recovering { request: None, .. }) => {
                self.effects.push(Effect::Activate(service));
                self.finish(request.id, Err(FailReason::CheckWindow));
            }
            _ => self.start_connection(device, key, request, now),
        }
        Ok(Ack::Started(request.id))
    }

    fn start_connection(&mut self, device: Device, key: Key, request: Request, now: Millis) {
        let service = key.1;
        let policy = self.via_policy(&device, request.via);
        if let Some(reason) = self.identity_problem(&device, now) {
            self.fail(&key, request, reason, None, now);
            return;
        }
        // 用户再次点击时重新检测之前不通的线路，不沿用旧结论。
        for path in self.paths(&device, service) {
            if self.status(&path) == Status::Down {
                self.health.remove(&path);
            }
        }
        // 只剩 Tailscale 可用时，先确认节点状态不是很久以前的。
        let local = self.paths(&device, service).iter().any(|p| policy.allows(p.link) && self.status(p) == Status::Up);
        if service != Service::Screen
            && !local
            && policy.allows(Link::Tailscale)
            && self.tailnet_asked.is_none()
            && self.tailnet_at.is_none_or(|at| now >= at + TAILNET_FRESH)
        {
            self.want_tailnet(now);
        }
        self.advance(&device, service, request, vec![], now);
    }

    fn wired_priority(&self, device: &Device, policy: RoutePolicy, now: Millis) -> Option<Millis> {
        self.identifying(device, now).filter(|_| [Link::Usb, Link::Thunderbolt, Link::Ethernet].into_iter().any(|l| policy.allows(l)))
    }

    fn preparing_screen(&self, device: &Device, policy: RoutePolicy) -> bool {
        self.plugs.iter().any(|p| p.genuine && self.ifaces.get(&p.ifindex).is_some_and(|i| i.active && policy.allows(i.link)))
            || self
                .all_paths(device, Service::Screen)
                .iter()
                .any(|p| policy.allows(p.link) && p.link.is_wired() && is_link_local_v6(&p.addr))
    }

    fn via_policy(&self, device: &Device, via: Via) -> RoutePolicy {
        match via {
            Via::Best => self.policy(device),
            Via::Wired | Via::WhenWired => match self.policy(device) {
                RoutePolicy::Only(link) if link.is_wired() => RoutePolicy::Only(link),
                _ => RoutePolicy::WiredOnly,
            },
            Via::Once(link) => RoutePolicy::Only(link),
        }
    }

    /// 选出线路并开始复核；还不能确定时进入等待。
    fn advance(&mut self, device: &Device, service: Service, mut request: Request, tried: Vec<Path>, now: Millis) {
        let key = (device.id.clone(), service);
        let policy = self.via_policy(device, request.via);
        let choice = self.choice(device, service, policy, &tried, now);
        let wire = self.wired_priority(device, policy, now);
        let on_wire = choice.path.as_ref().is_some_and(|p| p.link.is_wired());
        if service == Service::Screen && request.via != Via::WhenWired {
            let deadline = request.at + RECOVERY_LIMIT;
            if now >= deadline {
                self.fail(&key, request, FailReason::WireTimeout, None, now);
                return;
            }
            if tried.is_empty() && !on_wire && (wire.is_some() || choice.path.is_none() && self.preparing_screen(device, policy)) {
                self.sessions.insert(key, Session::Waiting { request, until: Some(deadline) });
                self.arm(wire.unwrap_or(deadline).min(deadline));
                return;
            }
        }
        if tried.is_empty() && !on_wire {
            let until = match (request.via, wire, choice.reason) {
                (Via::WhenWired, ..) => Some(None),
                (_, Some(deadline), _) => Some(Some(deadline)),
                (_, None, Reason::Identifying) => {
                    // 查找结束前才出现的设备，还要留出检测的时间。
                    let found = self.discovering(device, service, policy, now).map_or(0, |at| at + 1_000);
                    Some(Some(found.max(now + CHECK_LIMIT)))
                }
                _ => None,
            };
            if let Some(until) = until {
                if until.is_none() {
                    request.by = None;
                }
                let until = until.map(|u| request.by.map_or(u, |by| u.min(by)));
                self.sessions.insert(key, Session::Waiting { request, until });
                if let Some(until) = until {
                    self.arm(until);
                }
                return;
            }
        }
        match choice.path {
            Some(path) => self.verify(key, request, path, tried, now),
            // 直连不通而隧道通着，就经隧道打开。指定了线路时照用户说的，不绕路。
            None if service != Service::Screen
                && request.via == Via::Best
                && (service != Service::Ssh || self.prefs.settings.terminal != Terminal::Copy)
                && let Some((port, link)) = self.through_tunnel(device, service) =>
            {
                self.open_entry(&key.0, Some(service), port);
                self.sessions.remove(&key);
                self.finish(request.id, Ok(link));
            }
            None => {
                let reason = self.explain(device, service, choice.reason, &tried);
                self.fail(&key, request, reason, tried.last().cloned(), now);
            }
        }
    }

    /// 只复核这一条线路，通过后就用它打开。
    fn verify(&mut self, key: Key, mut request: Request, path: Path, tried: Vec<Path>, now: Millis) {
        let copy_only = key.1 == Service::Ssh && self.prefs.settings.terminal == Terminal::Copy;
        if handoff::url(&path, None, None).is_none() && !copy_only {
            self.fail(&key, request, FailReason::ManualOnly, Some(path), now);
            return;
        }
        let mut limit = now + VERIFY_LIMIT;
        if key.1 == Service::Screen && request.via != Via::WhenWired {
            limit = limit.min(request.at + RECOVERY_LIMIT);
        }
        let by = *request.by.get_or_insert(limit);
        self.arm(by);
        let generation = self.path_gen(&path);
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.effects.push(Effect::Probe { path: path.clone(), generation: ticket, verify: true });
        self.sessions.insert(key, Session::Verifying { request, path, generation, ticket, tried });
    }

    fn explain(&self, device: &Device, service: Service, reason: Reason, tried: &[Path]) -> FailReason {
        let refused = |p: &Path| self.health.get(p).and_then(|h| h.last_error) == Some(ProbeError::Refused);
        let paths = self.paths(device, service);
        if tried.iter().chain(&paths).any(refused) {
            return FailReason::ServiceOff;
        }
        match reason {
            // 已经试过线路，问题在对方，不是没插线。
            _ if !tried.is_empty() => FailReason::Silent,
            Reason::NeedsWire => FailReason::NeedsWire,
            Reason::ChosenDown => FailReason::ChosenDown,
            // 等到最后也没有出现任何地址。
            Reason::Identifying if paths.is_empty() => FailReason::NoRoute,
            Reason::ServiceSilent | Reason::Identifying => FailReason::Silent,
            _ => FailReason::NoRoute,
        }
    }

    fn on_verified(&mut self, key: Key, path: &Path, outcome: Outcome, now: Millis) {
        let Some(Session::Verifying { request, mut tried, .. }) = self.sessions.get(&key).cloned() else {
            return;
        };
        let Some(device) = self.prefs.device(&key.0).cloned() else { return };
        if request.source == Source::Expiry && !self.can_reopen(&device, request.id, path, now) {
            self.stop_expiry();
            return;
        }
        if request.by.is_some_and(|by| now >= by) {
            self.fail(&key, request, FailReason::Silent, Some(path.clone()), now);
            return;
        }
        if key.1 == Service::Screen && !self.paths(&device, key.1).contains(path) {
            self.fail(&key, request, FailReason::NoRoute, None, now);
            return;
        }
        // 复核期间锁了屏、关了自动打开或改了线路，都以现在的为准。
        if request.source == Source::Plug {
            let mark = (key.0.clone(), self.spot(path));
            if self.identity_problem(&device, now).is_some() {
                // 由 settle_plugs 提醒用户核对。
                self.end(&key);
                for plug in self.plugs.iter_mut().filter(|p| p.ifindex == path.ifindex) {
                    plug.done.remove(&key.0);
                }
                return;
            }
            if self.locked || !device.auto_open || !self.policy(&device).allows(path.link) || !self.trusted.contains(&mark) {
                self.end(&key);
                let told = self.plugs.iter_mut().find(|p| p.ifindex == path.ifindex).is_none_or(|p| !p.told.insert(key.0.clone()));
                if !told {
                    self.ready.push(Ready { device: key.0, ifindex: path.ifindex, at: now, unverified: false });
                }
                return;
            }
        } else if let Some(reason) = self.identity_problem(&device, now) {
            self.fail(&key, request, reason, None, now);
            return;
        } else if !self.via_policy(&device, request.via).allows(path.link) {
            self.advance(&device, key.1, request, vec![], now);
            return;
        }
        if matches!(outcome, Outcome::Err(_)) {
            tried.push(path.clone());
            // 指定线路失败时说明原因，不暗中换线；自动打开只认核对过指纹的那一条。
            // 其余情况改用下一条，最多三次。
            let fixed = matches!(request.source, Source::Plug | Source::Expiry)
                || matches!(self.via_policy(&device, request.via), RoutePolicy::Only(_));
            if fixed || tried.len() >= 3 {
                let reason = self.explain(&device, key.1, Reason::ServiceSilent, &tried);
                self.fail(&key, request, reason, Some(path.clone()), now);
            } else {
                self.advance(&device, key.1, request, tried, now);
            }
            return;
        }
        if key.1 == Service::Ssh && self.prefs.settings.terminal == Terminal::Copy {
            let name = self.ifaces.get(&path.ifindex).map(|i| i.name.as_str());
            self.effects.push(Effect::Copy(handoff::ssh_command(path, device.login_user(), name)));
            self.finish(request.id, Ok(path.link));
            self.sessions.remove(&key);
            self.remember(&key.0, path, now);
            return;
        }
        let Some(url) = handoff::url(path, device.login_user(), device.share.as_deref()) else {
            self.fail(&key, request, FailReason::ManualOnly, Some(path.clone()), now);
            return;
        };
        if key.1 == Service::Screen
            && request.source != Source::Expiry
            && !request.confirmed_closed
            && self.app_running
            && self.seen.is_empty()
        {
            self.suppress_plugs(&key);
            self.sessions.insert(key, Session::Recovering { path: path.clone(), request: None });
            self.finish(request.id, Err(FailReason::CheckWindow));
            return;
        }
        let expired = if request.source == Source::Expiry {
            let Some(pid) = self.consume_expiry() else {
                self.end(&key);
                return;
            };
            Some((pid, request.by.unwrap_or(now)))
        } else {
            None
        };
        self.effects.push(Effect::Open { expired, request: request.id, path: path.clone(), url, terminal: self.prefs.settings.terminal });
        self.sessions.insert(key, Session::Launching { request, path: path.clone(), since: now });
    }

    fn on_opened(&mut self, request: u64, ok: bool, now: Millis) {
        let found = self.sessions.iter().find_map(|(k, s)| match s {
            Session::Launching { request: r, path, .. } if r.id == request => Some((k.clone(), *r, path.clone())),
            _ => None,
        });
        let Some((key, request, path)) = found else { return };
        if ok {
            self.finish(request.id, Ok(path.link));
            self.remember(&key.0, &path, now);
            if key.1 == Service::Screen {
                if request.source != Source::Plug {
                    self.adopt_screen(&key.0, true, now);
                }
                self.handed_at = Some(now);
                self.sessions.insert(key, Session::Live { path, observed: false, since: now, lost_at: None, noted: false, failure: None });
            } else {
                self.sessions.remove(&key);
            }
        } else {
            self.fail(&key, request, FailReason::AppFailed, Some(path), now);
        }
    }

    fn fail(&mut self, key: &Key, request: Request, reason: FailReason, path: Option<Path>, now: Millis) {
        self.suppress_plugs(key);
        self.finish(request.id, Err(reason));
        let checked = path.is_some() && matches!(reason, FailReason::Silent | FailReason::ServiceOff | FailReason::ManualOnly);
        let known = match self.prefs.device(&key.0).filter(|_| checked) {
            Some(device) => self.paths(device, key.1).into_iter().filter(|p| self.health.contains_key(p)).collect(),
            None => vec![],
        };
        self.sessions.insert(key.clone(), Session::Failed { reason, path, at: now, via: request.via, known });
        // 窗口和命令行自己会显示结果，只有没有界面的入口才发通知。
        if matches!(request.source, Source::Window | Source::Cli) {
            return;
        }
        let (id, service) = key.clone();
        let name = self.name_if_many(&id);
        let lang = self.facts.lang;
        let retry = Command::Connect { device: id.clone(), service, via: Via::Best };
        let device = self.prefs.device(&id);
        let other = device.and_then(|d| self.unwired_link(d, service));
        let (title, button, command) = match reason {
            FailReason::WireTimeout if service != Service::Screen && other.is_some() => {
                let link = other.expect("刚检查过");
                (
                    lang.not_ready(name.as_deref()),
                    lang.use_link(link),
                    Command::Connect { device: id.clone(), service, via: Via::Once(link) },
                )
            }
            FailReason::IdentityUnknown | FailReason::IdentityChanged => (
                lang.needs_attention(&self.name(&id)),
                lang.t(T::View).into(),
                Command::OpenWindow { page: Page::Device, device: Some(id.clone()) },
            ),
            FailReason::ManualOnly => {
                (lang.failure(service, reason), lang.t(T::CopyAddress).into(), Command::CopyAddress { device: id.clone(), service })
            }
            _ => {
                let text = lang.failure(service, reason);
                (name.map(|n| format!("{n}：{text}")).unwrap_or(text), lang.t(T::TryAgain).into(), retry)
            }
        };
        self.notify(Cause::Failed(key.clone()), Notice { id: format!("fail-{id}"), title, button, command });
    }

    /// 发出通知，并记住它为什么成立。
    fn notify(&mut self, cause: Cause, notice: Notice) {
        self.posted.insert(notice.id.clone(), (cause, notice.command.clone()));
        self.effects.push(Effect::Notify(notice));
    }

    fn name(&self, id: &str) -> String {
        self.prefs.device(id).map(|d| self.prefs.label(d)).unwrap_or_default()
    }

    /// 收藏多台时才在通知里写明是哪一台。
    fn name_if_many(&self, id: &str) -> Option<String> {
        (self.prefs.devices.len() > 1).then(|| self.name(id))
    }

    /// 除有线外当前可用的最佳线路。
    fn unwired_link(&self, device: &Device, service: Service) -> Option<Link> {
        self.paths(device, service)
            .iter()
            .filter(|p| !p.link.is_wired() && self.status(p) == Status::Up)
            .map(|p| p.link)
            .min_by_key(|l| l.tier())
    }

    fn wired_up(&self, device: &Device, service: Service) -> Option<Path> {
        let up: Vec<Path> = self.paths(device, service).into_iter().filter(|p| p.link.is_wired() && self.status(p) == Status::Up).collect();
        up.into_iter().min_by_key(|p| p.link.tier())
    }

    fn on_sessions(&mut self, seen: &[Seen], app_running: bool, now: Millis) {
        self.app_running = app_running;
        self.seen = seen.to_vec();
        for plug in &mut self.plugs {
            plug.looked = true;
        }
        let devices = self.prefs.devices.clone();
        for device in &devices {
            let key = (device.id.clone(), Service::Screen);
            let mut paths = self.all_paths(device, Service::Screen);
            // 发现记录会过期，连接不会因此断开，所以会话自己的地址也参与比对。
            // 接口已经断开时除外：系统里残留的旧连接不算还在使用。
            let previous = self.sessions.get(&key).cloned();
            if let Some(
                Session::Live { path, .. }
                | Session::Recovering { path, .. }
                | Session::Verifying { path, .. }
                | Session::Launching { path, .. },
            ) = &previous
                && self.usable_iface(path.ifindex).is_some()
            {
                paths.insert(path.clone());
            }
            let hit = paths
                .into_iter()
                .filter(|p| {
                    // 用户在系统中已打开的带作用域端点也要识别，避免再开一个。
                    (handoff::ScreenTarget::new(p).is_some() || is_link_local_v6(&p.addr) && (p.link.is_wired() || p.link == Link::Wifi))
                        && seen.iter().any(|s| {
                            s.service == p.service && p.addr == s.remote && p.port == s.port && (s.ifindex == 0 || p.ifindex == s.ifindex)
                        })
                })
                .min_by_key(|p| p.link.tier());
            if let Some(path) = hit {
                if let Some(
                    Session::Waiting { request, .. }
                    | Session::Verifying { request, .. }
                    | Session::Launching { request, .. }
                    | Session::Recovering { request: Some(request), .. },
                ) = previous
                {
                    if request.source != Source::Plug
                        && (request.source != Source::Expiry || matches!(self.sessions.get(&key), Some(Session::Launching { .. })))
                    {
                        self.adopt_screen(&key.0, true, now);
                    }
                    if request.source == Source::Window && self.viewing.as_ref() == Some(&key.0) {
                        self.effects.push(Effect::ActivateIfFrontmost);
                    }
                    let ok = self.via_policy(device, request.via).allows(path.link);
                    self.finish(request.id, if ok { Ok(path.link) } else { Err(FailReason::RouteMismatch) });
                }
                let failure = (!self.policy(device).allows(path.link)).then_some((FailReason::RouteMismatch, now));
                self.sessions.insert(key, Session::Live { path, observed: true, since: now, lost_at: None, noted: false, failure });
                continue;
            }
            if self.media.as_ref().is_some_and(|(id, ..)| id == &device.id) {
                self.media = None;
            }
            match self.sessions.get_mut(&key) {
                Some(Session::Live { observed, since, .. }) if !app_running && (*observed || now >= *since + 10_000) => {
                    self.sessions.remove(&key);
                }
                Some(Session::Live { observed: true, lost_at, .. }) => {
                    lost_at.get_or_insert(now);
                }
                Some(Session::Recovering { request, .. }) if !app_running => {
                    let request = *request;
                    self.sessions.remove(&key);
                    if let Some(request) = request {
                        self.start_connection(device.clone(), key, request, now);
                    }
                }
                _ => {}
            }
        }
    }

    // ---- 身份 ----

    /// 有同名设备时的候选。指纹变化不在这里处理。
    fn identity(&self, device: &Device, now: Millis) -> Vec<IdentityCandidate> {
        let link_of = |r: &Record| self.usable_iface(r.key.ifindex).map(|i| i.link);
        let known_present = self.records.values().any(|r| device.knows_host(&r.host) && link_of(r).is_some())
            || device.hosts.iter().any(|h| self.host_addrs.get(h).is_some_and(|a| !a.is_empty()));
        // 查找还没结束时，自己的设备可能只是晚一点出现。
        let settled = !known_present && self.searching(now).is_none();
        let Some(instance) = device.instance.as_deref().filter(|_| settled) else { return vec![] };
        let base = base_name(instance);
        let mut out: BTreeMap<String, IdentityCandidate> = BTreeMap::new();
        for r in self.records.values() {
            let taken = self.prefs.devices.iter().any(|d| d.knows_host(&r.host));
            let rejected = self.rejected.contains(&(device.id.clone(), r.host.clone()));
            // 有主机公钥或指纹的先自动核对，核对不出来才问用户。
            let checking = self.unchecked(device, &r.host);
            if base_name(&r.key.instance) != base || taken || rejected || checking || self.is_self(&r.host, &r.addrs) {
                continue;
            }
            let Some(link) = link_of(r) else { continue };
            let entry = out.entry(r.host.clone()).or_insert_with(|| IdentityCandidate {
                host: r.host.clone(),
                name: r.key.instance.clone(),
                link: Some(link),
                known: false,
            });
            entry.link = entry.link.into_iter().chain([link]).min_by_key(|l| l.tier());
        }
        if out.is_empty() {
            return vec![];
        }
        let known = device.hosts.iter().map(|h| IdentityCandidate { host: h.clone(), name: instance.to_owned(), link: None, known: true });
        known.chain(out.into_values()).collect()
    }

    /// 其他同名设备都不是这一台，不再询问。
    fn reject_others(&mut self, id: &str, now: Millis) -> Result<(), CommandError> {
        let device = self.device(id)?;
        let others: Vec<String> = self.identity(device, now).into_iter().filter(|c| !c.known).map(|c| c.host).collect();
        self.rejected.extend(others.into_iter().map(|host| (id.to_owned(), host)));
        Ok(())
    }

    fn identity_problem(&self, device: &Device, now: Millis) -> Option<FailReason> {
        // 对方改了名就先选是哪一台，才有地址可以核对指纹。
        if !self.identity(device, now).is_empty() {
            return Some(FailReason::IdentityUnknown);
        }
        self.mismatched.contains_key(&device.id).then_some(FailReason::IdentityChanged)
    }

    fn spot(&self, path: &Path) -> Spot {
        Spot { ifindex: path.ifindex, generation: self.path_gen(path), addr: path.addr }
    }

    /// 把指纹变化存入偏好。写入失败时，本次运行仍然按内存里的结论处理，过一会儿再存。
    fn save_mismatched(&mut self, now: Millis) {
        let mut prefs = self.prefs.clone();
        for device in &mut prefs.devices {
            // 不是用户的修改，不影响正在编辑的草稿，因此不改 rev。
            device.changed_fingerprint =
                self.mismatched.get(&device.id).map(|m| ChangedFingerprint { fingerprint: m.found.clone(), address: m.addr });
        }
        if prefs == self.prefs {
            return;
        }
        if now >= self.resave_at && self.commit(prefs).is_err() {
            self.resave_at = now + RESAVE;
        }
        if self.resave_at > now {
            self.arm(self.resave_at);
        }
    }

    fn on_fingerprint(&mut self, id: DeviceId, spot: Spot, fingerprint: Option<String>, now: Millis) {
        if !self.scanning.remove(&(id.clone(), spot.clone())) {
            return;
        }
        let Some(device) = self.prefs.device(&id) else { return };
        let asked = matches!(&self.fingerprint, Some(FingerprintView::Scanning { device }) if *device == id);
        let saved = device.known_fingerprint();
        let found = fingerprint.and_then(|f| handoff::check_fingerprint(&f).ok());
        let matches = saved.as_ref().zip(found.as_ref()).map(|(a, b)| a == b);
        // 读取期间接口变过时，这个地址后面可能已经是另一台机器，结果只用于显示。
        if self.iface_gen.get(&spot.ifindex).copied().unwrap_or(0) == spot.generation {
            match (matches, &found) {
                (Some(true), _) => {
                    // 只有同一个地址重新核对一致才解除。别的线路正常不能说明这条没问题。
                    if self.mismatched.get(&id).is_some_and(|m| m.at(spot.ifindex, spot.addr)) {
                        self.mismatched.remove(&id);
                    }
                    self.trusted.insert((id.clone(), spot.clone()));
                    self.learn_host(&id, &spot, now);
                }
                // 用户正在核对的，由用户决定。
                (None, Some(found)) if !asked => self.learn_fingerprint(&id, &spot, found, now),
                // 绝不用新指纹自动替换已保存的。
                (Some(false), Some(found)) => {
                    self.mismatched.insert(id.clone(), Mismatch { ifindex: Some(spot.ifindex), addr: spot.addr, found: found.clone() });
                }
                (_, None) => {
                    for scan in self.plugs.iter_mut().filter_map(|p| p.scans.get_mut(&id)).filter(|s| s.spot == spot) {
                        scan.fails += 1;
                        scan.next = now + SCAN_GAP * Millis::from(scan.fails).pow(2);
                    }
                }
                _ => {}
            }
        }
        let elsewhere = self.mismatched.get(&id).is_some_and(|m| !m.at(spot.ifindex, spot.addr));
        if asked {
            self.fingerprint = Some(match found {
                Some(fingerprint) => FingerprintView::Found { device: id, fingerprint, matches_saved: matches, elsewhere },
                None => FingerprintView::Failed { device: id },
            });
        }
    }

    // ---- 统一结算 ----

    fn arm(&mut self, at: Millis) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    fn settle(&mut self, now: Millis) {
        self.wake = None;
        self.settle_access(now);
        if let Some(until) = self.searching(now) {
            self.arm(until);
        }
        self.save_mismatched(now);
        self.settle_tailnet(now);
        self.settle_hosts(now);
        self.sync_hosts();
        self.settle_expiry(now);
        self.settle_verifying(now);
        self.settle_waiting(now);
        self.settle_launching(now);
        self.settle_failed(now);
        self.settle_live(now);
        self.settle_plugs(now);
        self.remember_choices(now);
        self.settle_tunnels(now);
        self.schedule_probes(now);
        self.settle_notices(now);
        while self.history.front().is_some_and(|(_, p)| p.at + CHART_SPAN + 5_000 < now) {
            self.history.pop_front();
        }
        self.version += 1;
    }

    fn sync_hosts(&mut self) {
        if !self.browsing {
            return;
        }
        let wanted: BTreeSet<String> = self
            .prefs
            .devices
            .iter()
            .flat_map(|d| {
                let tail = match &d.tailnet {
                    Some(Tailnet::Address { address }) if address.parse::<IpAddr>().is_err() => Some(address.clone()),
                    _ => None,
                };
                d.hosts.iter().cloned().chain(tail)
            })
            .collect();
        for host in wanted.difference(&self.watched_hosts) {
            self.effects.push(Effect::WatchHost(host.clone()));
        }
        for host in self.watched_hosts.difference(&wanted) {
            self.effects.push(Effect::UnwatchHost(host.clone()));
            self.host_addrs.remove(host);
        }
        self.watched_hosts = wanted;
    }

    /// 合并短时间内的多次请求，同一时间只读取一次。
    fn settle_tailnet(&mut self, now: Millis) {
        if let Some(asked) = self.tailnet_asked {
            if now < asked + TAILNET_LIMIT {
                self.arm(asked + TAILNET_LIMIT);
                return;
            }
            self.tailnet_asked = None;
        }
        match self.tailnet_due {
            Some(due) if due <= now => {
                self.tailnet_due = None;
                self.tailnet_asked = Some(now);
                self.arm(now + TAILNET_LIMIT);
                self.effects.push(Effect::RefreshTailnet);
            }
            Some(due) => self.arm(due),
            None => {}
        }
    }

    /// 复核必须有结果：接口变过就用同一个请求重新选路，超过总时限按失败处理。
    fn settle_verifying(&mut self, now: Millis) {
        let verifying: Vec<(Key, Request, Path, u64)> = self
            .sessions
            .iter()
            .filter_map(|(k, s)| match s {
                Session::Verifying { request, path, generation, .. } => Some((k.clone(), *request, path.clone(), *generation)),
                _ => None,
            })
            .collect();
        for (key, request, path, generation) in verifying {
            let by = request.by.unwrap_or(now);
            if now >= by {
                self.fail(&key, request, FailReason::Silent, Some(path), now);
                continue;
            }
            self.arm(by);
            if generation == self.path_gen(&path) {
                continue;
            }
            if request.source == Source::Plug {
                // 接口变过，核对过的指纹也作废。线还插着就从头核对一遍。
                self.end(&key);
                for plug in self.plugs.iter_mut().filter(|p| p.ifindex == path.ifindex) {
                    plug.done.remove(&key.0);
                }
                continue;
            }
            let Some(device) = self.prefs.device(&key.0).cloned() else { continue };
            self.advance(&device, key.1, request, vec![], now);
        }
    }

    fn settle_waiting(&mut self, now: Millis) {
        let waiting: Vec<(Key, Request, Option<Millis>)> = self
            .sessions
            .iter()
            .filter_map(|(k, s)| match s {
                Session::Waiting { request, until } => Some((k.clone(), *request, *until)),
                _ => None,
            })
            .collect();
        for (key, request, until) in waiting {
            let Some(device) = self.prefs.device(&key.0).cloned() else { continue };
            if let Some(reason) = self.identity_problem(&device, now) {
                self.fail(&key, request, reason, None, now);
                continue;
            }
            let policy = self.via_policy(&device, request.via);
            let choice = self.choice(&device, key.1, policy, &[], now);
            let wire = self.wired_priority(&device, policy, now);
            if key.1 == Service::Screen && request.via != Via::WhenWired {
                let deadline = request.at + RECOVERY_LIMIT;
                let preparing = self.preparing_screen(&device, policy);
                let until = if preparing { deadline } else { until.unwrap_or(deadline).min(deadline) };
                if now >= deadline {
                    self.fail(&key, request, FailReason::WireTimeout, None, now);
                } else if choice.path.as_ref().is_some_and(|p| p.link.is_wired() || wire.is_none()) {
                    self.advance(&device, key.1, request, vec![], now);
                } else if now >= until {
                    let reason = self.explain(&device, key.1, choice.reason, &[]);
                    self.fail(&key, request, reason, None, now);
                } else {
                    self.arm(wire.unwrap_or(until).min(until));
                }
                continue;
            }
            // 等待途中插了线，就按设置的时长等有线。
            let until = until.map(|until| {
                let wait = u64::from(self.prefs.settings.wired_wait_secs) * 1000;
                let longer = wire.map_or(until, |d| until.max(d.min(request.at + wait + CHECK_LIMIT)));
                request.by.map_or(longer, |by| longer.min(by))
            });
            let wire = wire.is_some();
            // 线还插着，但一直没有接好。拔掉或已经接好的，不影响改走其他线路。
            let stuck = self.plugs.iter().any(|p| p.genuine && self.usable_iface(p.ifindex).is_some())
                && self.wired_up(&device, Service::Screen).is_none();
            match (&choice.path, until) {
                (Some(p), _)
                    if p.link.is_wired() || !wire && request.via != Via::WhenWired && (!stuck || until.is_none_or(|u| now < u)) =>
                {
                    self.advance(&device, key.1, request, vec![], now);
                }
                (_, Some(until)) if now >= until => {
                    // 等的是有线就如实说有线没好，不擅自改走别的线路。
                    let reason = if stuck && !matches!(policy, RoutePolicy::Only(Link::Wifi | Link::Tailscale)) {
                        FailReason::WireTimeout
                    } else {
                        self.explain(&device, key.1, choice.reason, &[])
                    };
                    self.fail(&key, request, reason, None, now);
                }
                (_, Some(until)) => self.arm(until),
                _ => {}
            }
        }
    }

    fn settle_launching(&mut self, now: Millis) {
        let launching: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|(k, s)| match s {
                Session::Launching { request, path, since } => Some((k.clone(), *request, path.clone(), *since)),
                _ => None,
            })
            .collect();
        for (key, request, path, since) in launching {
            if now >= since + LAUNCH_LIMIT {
                self.fail(&key, request, FailReason::AppFailed, Some(path), now);
            } else {
                self.arm(since + LAUNCH_LIMIT);
            }
        }
    }

    /// 失败原因已经消失时，回到正常状态。
    fn settle_failed(&mut self, now: Millis) {
        // 失败后测得不通、或已经换了网络的线路，再测通就是真的恢复了。
        let health = &self.health;
        let failed: Vec<(Key, FailReason, Millis, Via, Vec<Path>)> = self
            .sessions
            .iter_mut()
            .filter_map(|(k, s)| match s {
                Session::Failed { reason, at, via, known, .. } => {
                    known.retain(|p| health.get(p).is_some_and(|h| h.status() != Status::Down));
                    Some((k.clone(), *reason, *at, *via, known.clone()))
                }
                _ => None,
            })
            .collect();
        for (key, reason, at, via, known) in failed {
            let Some(device) = self.prefs.device(&key.0) else { continue };
            let gone = match reason {
                FailReason::AppFailed => {
                    let until = at + FAIL_KEEP;
                    if now < until {
                        self.arm(until);
                    }
                    now >= until
                }
                FailReason::IdentityUnknown | FailReason::IdentityChanged => self.identity_problem(device, now).is_none(),
                _ => {
                    let until = at + FAIL_KEEP;
                    let retested = |p: Path| self.health.get(&p).and_then(Health::last_at).is_some_and(|t| t > at);
                    let better = match reason {
                        FailReason::WireTimeout => {
                            self.wired_up(device, key.1).is_some() || !self.ifaces.values().any(|i| i.link.is_wired() && i.active)
                        }
                        _ => self.choice(device, key.1, self.via_policy(device, via), &known, now).path.is_some_and(retested),
                    };
                    // 已经离开那个网络，再试也没有用，如实显示离线。
                    let away = !self.paths(device, key.1).iter().any(|p| self.via_policy(device, via).allows(p.link));
                    // 终端和文件夹，还有只用一次的线路，失败只作一时的提示。
                    let old = now >= until
                        && (key.1 != Service::Screen
                            || matches!(via, Via::Once(_))
                            || away && reason != FailReason::WireTimeout
                            || self.choice(device, key.1, self.policy(device), &[], now).path.is_some());
                    if now < until {
                        self.arm(until);
                    }
                    better || old
                }
            };
            if gone {
                self.sessions.remove(&key);
            }
        }
    }

    /// 有线会话断开：先等恢复，再提醒一次。
    fn settle_live(&mut self, now: Millis) {
        let mut wake = None;
        let mut expired = vec![];
        for (key, session) in &mut self.sessions {
            let deadline = match session {
                Session::Recovering { request: Some(r), .. } => r.at + RECOVERY_LIMIT,
                Session::Live { observed: false, since, .. } => *since + HANDOFF_LIMIT,
                _ => continue,
            };
            if now < deadline {
                wake = Some(wake.map_or(deadline, |t: Millis| t.min(deadline)));
                continue;
            }
            match session {
                Session::Recovering { request, .. } => {
                    if let Some(r) = request.take() {
                        expired.push((key.clone(), r.id));
                    }
                }
                Session::Live { path, .. } if self.app_running => *session = Session::Recovering { path: path.clone(), request: None },
                _ => *session = Session::Idle,
            }
        }
        if let Some(wake) = wake {
            self.arm(wake);
        }
        for (key, id) in expired {
            self.suppress_plugs(&key);
            self.finish(id, Err(FailReason::CheckWindow));
        }
        let live: Vec<(Key, Path)> = self
            .sessions
            .iter()
            .filter_map(|(k, s)| match s {
                Session::Live { path, .. } => Some((k.clone(), path.clone())),
                _ => None,
            })
            .collect();
        for (key, path) in live {
            let up = self.usable_iface(path.ifindex).is_some();
            let Some(Session::Live { lost_at, noted, .. }) = self.sessions.get_mut(&key) else { continue };
            // 只有重新看到目标 TCP 才能解除断线状态。
            if up {
                continue;
            }
            let lost = *lost_at.get_or_insert(now);
            if now < lost + DROP_GRACE {
                self.arm(lost + DROP_GRACE);
                continue;
            }
            // 替代线路可能晚一点才恢复，过一会儿出现也要提醒。
            if *noted || now >= lost + DROP_NOTICE || !path.link.is_wired() || !self.prefs.settings.notify_changes {
                continue;
            }
            let Some(device) = self.prefs.device(&key.0) else { continue };
            let allowed = self.policy(device);
            let Some(link) = self.unwired_link(device, key.1).filter(|l| allowed.allows(*l)) else { continue };
            let (lang, name) = (self.facts.lang, self.name_if_many(&key.0));
            if let Some(Session::Live { noted, .. }) = self.sessions.get_mut(&key) {
                *noted = true;
            }
            let notice = Notice {
                id: format!("drop-{}", key.0),
                title: lang.dropped(name.as_deref()),
                button: lang.t(T::Recover).into(),
                command: Command::Connect { device: key.0.clone(), service: key.1, via: Via::Best },
            };
            self.notify(Cause::Dropped(key, link), notice);
        }
    }

    /// 插线后：满足全部条件才自动打开，否则最多提醒一次。
    fn settle_plugs(&mut self, now: Millis) {
        // 正在读指纹的，多留一会儿等结果。到最后也没读到就如实提醒。
        let (keep, over): (Vec<Plug>, Vec<Plug>) = std::mem::take(&mut self.plugs)
            .into_iter()
            .partition(|p| now < p.at + PLUG_VALID || (p.reading() && now < p.at + PLUG_VALID + SCAN_LIMIT));
        self.plugs = keep;
        for plug in over {
            for id in plug.scans.keys().filter(|id| !plug.told.contains(*id)) {
                self.ready.push(Ready { device: id.clone(), ifindex: plug.ifindex, at: now, unverified: true });
            }
        }
        let mut upgrades: Vec<(DeviceId, u32)> = vec![];
        let devices = self.prefs.devices.clone();
        for index in 0..self.plugs.len() {
            let plug = self.plugs[index].clone();
            let late = now >= plug.at + PLUG_VALID;
            self.arm(plug.at + PLUG_VALID + if late { SCAN_LIMIT } else { 0 });
            if !plug.genuine {
                continue;
            }
            for device in devices.iter().filter(|d| !plug.done.contains(&d.id) && (!late || plug.scans.contains_key(&d.id))) {
                let path =
                    self.paths(device, Service::Screen).into_iter().find(|p| p.ifindex == plug.ifindex && self.status(p) == Status::Up);
                let Some(path) = path else { continue };
                // 连续两次成功才算稳定。
                if self.health.get(&path).is_none_or(|h| h.consecutive_oks() < 2) {
                    continue;
                }
                let key = (device.id.clone(), Service::Screen);
                let busy = self.sessions.get(&key).is_some_and(|s| {
                    s.pending().is_some() || matches!(s, Session::Recovering { .. } | Session::Live { lost_at: Some(_), .. })
                });
                if busy {
                    self.plugs[index].close(&device.id);
                    continue;
                }
                let allowed = self.policy(device).allows(path.link);
                if let Some(Session::Live { path: live, observed, since, lost_at, .. }) = self.sessions.get(&key) {
                    if lost_at.is_none() {
                        // 会话可能刚结束，或用户取消了登录。插线后确实看到连接，或插线后才打开的，才算在用。
                        let in_use = *since >= plug.at || *observed && plug.looked;
                        let upgrade = !live.link.is_wired() && allowed;
                        if (in_use || plug.looked) && upgrade && self.plugs[index].told.insert(device.id.clone()) {
                            upgrades.push((device.id.clone(), path.ifindex));
                        }
                        if in_use {
                            self.plugs[index].close(&device.id);
                        }
                        continue;
                    }
                    continue;
                }
                if !path.link.is_direct() && !device.auto_open {
                    continue;
                }
                // 用户指定了别的线路，有线接好与否都不用提醒。
                if !allowed {
                    self.plugs[index].close(&device.id);
                    continue;
                }
                if self.identity_problem(device, now).is_some() {
                    self.plugs[index].close(&device.id);
                    let lang = self.facts.lang;
                    let notice = Notice {
                        id: format!("fail-{}", device.id),
                        title: lang.needs_attention(&self.name(&device.id)),
                        button: lang.t(T::View).into(),
                        command: Command::OpenWindow { page: Page::Device, device: Some(device.id.clone()) },
                    };
                    self.notify(Cause::Identity(device.id.clone()), notice);
                    continue;
                }
                let eligible = device.auto_open && path.link.is_direct() && !self.locked && device.known_fingerprint().is_some();
                if !eligible {
                    self.plugs[index].close(&device.id);
                    self.tell(index, device, &path, false, now);
                    continue;
                }
                let spot = self.spot(&path);
                let mark = (device.id.clone(), spot.clone());
                if self.trusted.contains(&mark) {
                    // 只用刚核对过的这一条，不重新选路。
                    self.plugs[index].close(&device.id);
                    let request = self.new_request(Source::Plug, Via::Wired, now);
                    self.verify(key, request, path, vec![], now);
                    continue;
                }
                let scan = plug.scans.get(&device.id).filter(|s| s.spot == spot).cloned();
                let scan = scan.unwrap_or(Scan { spot: spot.clone(), fails: 0, next: now });
                if scan.fails >= SCAN_TRIES {
                    // 换了地址还会再试，所以只提醒，不算处理完。
                    self.tell(index, device, &path, true, now);
                } else if now < scan.next {
                    self.arm(scan.next);
                } else if self.scanning.insert(mark) {
                    let port = self.ssh_port(device, &spot);
                    self.effects.push(Effect::ScanFingerprint { device: device.id.clone(), spot, port });
                }
                self.plugs[index].scans.insert(device.id.clone(), scan);
            }
        }
        // 几台同时接好时稍等一下，合并成一条。等待期间可能已经打开、移除或又拔掉了。
        let ready: Vec<Ready> = match self.ready.first() {
            Some(r) if now < r.at + MERGE => {
                let until = r.at + MERGE;
                self.arm(until);
                vec![]
            }
            _ => std::mem::take(&mut self.ready).into_iter().filter(|r| self.wire_waits(&r.device, r.ifindex)).collect(),
        };
        let ready = self.merge_ready(ready);
        if !self.prefs.settings.notify_changes {
            return;
        }
        let lang = self.facts.lang;
        for (id, ifindex) in upgrades {
            let title = self.name_if_many(&id).map(|n| lang.ready(&n)).unwrap_or_else(|| lang.t(T::WiredReady).into());
            let notice = Notice {
                id: format!("ready-{id}"),
                title,
                button: lang.t(T::ReturnToScreen).into(),
                command: Command::Connect { device: id.clone(), service: Service::Screen, via: Via::Best },
            };
            self.notify(Cause::Upgrade(id, ifindex), notice);
        }
        let cause = Cause::Ready(ready.iter().map(|r| (r.device.clone(), r.ifindex)).collect());
        // 同一台接了两条线，只算一台。
        let mut ready = ready;
        let mut seen = HashSet::new();
        ready.retain(|r| seen.insert(r.device.clone()));
        let notice = match ready.as_slice() {
            [] => return,
            [r] => Notice {
                id: format!("ready-{}", r.device),
                title: if r.unverified { lang.ready_unverified(&self.name(&r.device)) } else { lang.ready(&self.name(&r.device)) },
                button: lang.t(T::Open).into(),
                command: Command::Connect { device: r.device.clone(), service: Service::Screen, via: Via::Wired },
            },
            many => Notice {
                id: "ready-many".into(),
                title: lang.many_ready(many.len()),
                button: lang.t(T::PickOne).into(),
                command: Command::OpenWindow { page: Page::All, device: None },
            },
        };
        self.notify(cause, notice);
    }

    /// 已经提醒过、通知还有效的设备又接好了另一条线，只记下来，不再提醒。
    fn merge_ready(&mut self, mut ready: Vec<Ready>) -> Vec<Ready> {
        ready.retain(|r| {
            let shown = self.posted.values_mut().find_map(|(cause, _)| match cause {
                Cause::Ready(list) if list.iter().any(|(id, _)| *id == r.device) => Some(list),
                _ => None,
            });
            match shown {
                Some(list) => {
                    list.push((r.device.clone(), r.ifindex));
                    false
                }
                None => true,
            }
        });
        ready
    }

    /// 一次插线对每台设备最多提醒一次。
    fn tell(&mut self, plug: usize, device: &Device, path: &Path, unverified: bool, now: Millis) {
        if self.plugs[plug].told.insert(device.id.clone()) {
            self.ready.push(Ready { device: device.id.clone(), ifindex: path.ifindex, at: now, unverified });
        }
    }

    /// 这个接口上的有线还接着，而且这台设备允许使用。刚换地址、还没测完时不算断开。
    fn wire_open(&self, id: &str, ifindex: u32) -> bool {
        // 换地址时会有一小会儿没有地址，线还插着就不算断开。
        let iface = self.ifaces.get(&ifindex).filter(|i| i.active);
        let (Some(device), Some(iface)) = (self.prefs.device(id), iface) else { return false };
        let mut on: Vec<Path> = self.paths(device, Service::Screen);
        on.retain(|p| p.ifindex == ifindex);
        self.policy(device).allows(iface.link) && (on.is_empty() || on.iter().any(|p| self.status(p) != Status::Down))
    }

    /// 有线接好了，用户还没打开。
    fn wire_waits(&self, id: &str, ifindex: u32) -> bool {
        let session = self.sessions.get(&(id.to_owned(), Service::Screen));
        matches!(session, None | Some(Session::Idle | Session::Failed { .. })) && self.wire_open(id, ifindex)
    }

    fn holds(&self, cause: &Cause, now: Millis) -> bool {
        match cause {
            Cause::Ready(list) => list.iter().any(|(id, ifindex)| self.wire_waits(id, *ifindex)),
            Cause::Upgrade(id, ifindex) => {
                let session = self.sessions.get(&(id.clone(), Service::Screen));
                let wireless = matches!(session, Some(Session::Live { path, lost_at:None,.. }) if !path.link.is_wired());
                wireless && self.wire_open(id, *ifindex)
            }
            Cause::Dropped(key, link) => {
                matches!(self.sessions.get(key), Some(Session::Live { lost_at: Some(_), path, .. }) if self.usable_iface(path.ifindex).is_none())
                    && self.prefs.device(&key.0).is_some_and(|d| self.policy(d).allows(*link))
            }
            Cause::Failed(key) => {
                matches!(self.sessions.get(key), Some(Session::Failed { .. } | Session::Live { failure: Some(_), .. }))
            }
            Cause::Paired(id) | Cause::Received(id) => self.is_paired(id),
            Cause::Port(id, port) => self.port_taken(id, *port),
            Cause::Watched(remote) => self.watched_by(*remote),
            Cause::Identity(id) => self.prefs.device(id).is_some_and(|d| self.identity_problem(d, now).is_some()),
        }
    }

    /// 理由已经不成立的通知从通知中心撤回，免得按钮做出过时的动作。
    fn settle_notices(&mut self, now: Millis) {
        let gone: Vec<String> = self.posted.iter().filter(|(_, (cause, _))| !self.holds(cause, now)).map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.posted.remove(&id);
            self.effects.push(Effect::Withdraw(id));
        }
    }

    fn remember_choices(&mut self, now: Millis) {
        for device in self.prefs.devices.clone() {
            for service in Service::ALL {
                let key = (device.id.clone(), service);
                match self.choice(&device, service, self.policy(&device), &[], now).path {
                    Some(path) => self.current.insert(key, path),
                    None => self.current.remove(&key),
                };
            }
        }
    }

    fn path_gen(&self, path: &Path) -> u64 {
        self.iface_gen.get(&path.ifindex).copied().unwrap_or(0)
    }

    fn schedule_probes(&mut self, now: Millis) {
        if now < self.probe_after {
            self.arm(self.probe_after);
            return;
        }
        let mut due: BTreeMap<Path, Millis> = BTreeMap::new();
        let fresh: HashSet<u32> = self.plugs.iter().filter(|p| p.genuine).map(|p| p.ifindex).collect();
        let recovering = self.woke_at.is_some_and(|w| now < w + WAKE_RECOVER);
        // 插线后还没给这台设备下结论。
        let open = |id: &DeviceId, ifindex: u32| self.plugs.iter().any(|p| p.genuine && p.ifindex == ifindex && !p.done.contains(id));
        for device in &self.prefs.devices {
            let urgent = self.identifying(device, now).is_some();
            let polled = self.login_poll(&device.id, now);
            for service in Service::ALL {
                let key = (device.id.clone(), service);
                let watched = self.watch.as_ref() == Some(&key);
                let (waiting, armed) = match self.sessions.get(&key) {
                    Some(Session::Waiting { until, .. }) => (until.is_some(), until.is_none()),
                    _ => (false, false),
                };
                for path in self.paths(device, service) {
                    let health = self.health.get(&path);
                    let at = match health.and_then(|h| h.last_at().map(|at| (h, at))) {
                        None => now,
                        Some((h, at)) if h.needs_confirmation() => at + 700,
                        // 刚插上的线再测一次，确认稳定后才提醒或自动打开。
                        Some((h, at)) if h.consecutive_oks() == 1 && fresh.contains(&path.ifindex) => at + 700,
                        Some((_, at)) if watched => at + 1_000,
                        Some((h, at)) if service == Service::Ssh && h.status() != Status::Up && polled.is_some() => {
                            at + polled.unwrap_or_default()
                        }
                        Some((_, at)) if (waiting || urgent) && path.link.is_wired() && service == Service::Screen => at + 700,
                        Some((h, at))
                            if service == Service::Screen
                                && h.status() != Status::Up
                                && (open(&device.id, path.ifindex) || recovering && path.link.is_wired()) =>
                        {
                            at + RETRY_PLUGGED
                        }
                        Some((_, at)) if self.menu_open && service == Service::Screen => at + 3_000,
                        Some((h, at)) if h.status() == Status::Down => {
                            if at < self.recheck_since {
                                now
                            } else {
                                let gap = retry_after(h, service);
                                // 用户在等这条线，但可能等很久，不必一直高频检测。
                                at + if armed && path.link.is_wired() { gap.min(RETRY_DOWN) } else { gap }
                            }
                        }
                        Some((_, at)) => at + BACKGROUND,
                    };
                    let slot = due.entry(path).or_insert(at);
                    *slot = (*slot).min(at);
                }
            }
        }
        if self.watch_nearby {
            for path in self.nearby_paths() {
                let at = self.health.get(&path).and_then(Health::last_at).map_or(now, |at| at + 5_000);
                due.entry(path).or_insert(at);
            }
        }
        self.health.retain(|p, _| due.contains_key(p));
        for (path, at) in due {
            if at > now {
                self.arm(at);
            } else if self.inflight.insert(path.clone()) {
                let generation = self.path_gen(&path);
                self.effects.push(Effect::Probe { path, generation, verify: false });
            }
        }
    }

    // ---- 快照 ----

    fn nearby_paths(&self) -> Vec<Path> {
        let mut out: BTreeMap<(String, Service), Path> = BTreeMap::new();
        for r in self.records.values() {
            let Some(iface) = self.usable_iface(r.key.ifindex) else { continue };
            if self.is_self(&r.host, &r.addrs) || self.prefs.devices.iter().any(|d| d.knows_host(&r.host)) {
                continue;
            }
            let Some(addr) = r.addrs.iter().find(|a| a.is_ipv4()).or_else(|| r.addrs.first()) else { continue };
            let path = Path { service: r.key.service, link: iface.link, ifindex: iface.index, addr: *addr, port: r.port };
            let slot = out.entry((r.host.clone(), r.key.service)).or_insert_with(|| path.clone());
            if path.link.tier() < slot.link.tier() {
                *slot = path;
            }
        }
        out.into_values().collect()
    }

    fn nearby(&self) -> Vec<NearbyView> {
        let mut out: BTreeMap<String, NearbyView> = BTreeMap::new();
        let paths = self.nearby_paths();
        for r in self.records.values() {
            if self.is_self(&r.host, &r.addrs) || self.prefs.devices.iter().any(|d| d.knows_host(&r.host)) {
                continue;
            }
            let Some(iface) = self.usable_iface(r.key.ifindex) else { continue };
            let entry = out.entry(r.host.clone()).or_insert_with(|| NearbyView {
                host: r.host.clone(),
                name: r.key.instance.clone(),
                icon: DeviceIcon::guess(&format!("{} {}", r.key.instance, r.host)),
                link: None,
                latency_ms: None,
                services: vec![],
            });
            if entry.link.is_none_or(|l| iface.link.tier() < l.tier()) {
                entry.link = Some(iface.link);
            }
            if !entry.services.contains(&r.key.service) {
                entry.services.push(r.key.service);
            }
            for p in paths.iter().filter(|p| r.addrs.contains(&p.addr) && Some(p.link) == entry.link) {
                entry.latency_ms = entry.latency_ms.or(self.latency(p));
            }
        }
        let mut list: Vec<NearbyView> = out.into_values().collect();
        list.sort_by_key(|n| (n.link.map_or(9, Link::tier), n.name.clone()));
        list
    }

    fn latency(&self, path: &Path) -> Option<f64> {
        self.health.get(path).and_then(Health::latest_micros).map(to_ms)
    }

    fn best_known_path(&self, id: &str, service: Service) -> Result<Path, CommandError> {
        let device = self.device(id)?;
        let key = (device.id.clone(), service);
        if let Some(Session::Failed { path: Some(path), .. }) = self.sessions.get(&key) {
            return Ok(path.clone());
        }
        if let Some(path) = self.current.get(&key) {
            return Ok(path.clone());
        }
        self.paths(device, service).into_iter().min_by_key(|p| (p.link.tier(), is_link_local_v6(&p.addr))).ok_or(CommandError::NoAddress)
    }

    pub fn ssh_command(&self, id: &str) -> Result<String, CommandError> {
        let path = self.best_known_path(id, Service::Ssh)?;
        let name = self.ifaces.get(&path.ifindex).map(|i| i.name.as_str());
        Ok(handoff::ssh_command(&path, self.device(id)?.login_user(), name))
    }

    fn screen_address(&self, device: &Device, wired: bool, now: Millis) -> Result<Path, FailReason> {
        if let Some(reason) = self.identity_problem(device, now) {
            return Err(reason);
        }
        let policy = self.policy(device);
        let blocked: Vec<_> = self.paths(device, Service::Screen).into_iter().filter(|p| wired && !p.link.is_wired()).collect();
        let choice = self.choice(device, Service::Screen, policy, &blocked, now);
        choice.path.ok_or_else(|| self.explain(device, Service::Screen, choice.reason, &[]))
    }

    /// 只给出地址，不发起连接。
    pub fn address(&self, id: &str, service: Service, wired: bool, now: Millis) -> Result<String, FailReason> {
        let device = self.prefs.device(id).ok_or(FailReason::NoRoute)?;
        if service == Service::Screen {
            let path = self.screen_address(device, wired, now)?;
            return Ok(handoff::display_address(&path, None));
        }
        let policy = if wired { RoutePolicy::WiredOnly } else { self.policy(device) };
        let choice = self.choice(device, service, policy, &[], now);
        let path = choice.path.ok_or_else(|| self.explain(device, service, choice.reason, &[]))?;
        let name = self.ifaces.get(&path.ifindex).map(|i| i.name.as_str());
        Ok(handoff::display_address(&path, name))
    }

    fn routes(&self, device: &Device, service: Service, now: Millis) -> (Vec<RouteView>, Reason) {
        let paths = self.paths(device, service);
        let choice = self.choice(device, service, self.policy(device), &[], now);
        let live = match self.sessions.get(&(device.id.clone(), service)) {
            Some(Session::Live { path, observed: true, lost_at: None, .. }) => Some(path.clone()),
            _ => None,
        };
        let view = |link: Link| {
            let of_link: Vec<&Path> = paths.iter().filter(|p| p.link == link).collect();
            let chosen = choice.path.as_ref().filter(|p| p.link == link);
            let path = live
                .as_ref()
                .filter(|p| p.link == link)
                .or(chosen)
                .or_else(|| of_link.iter().copied().min_by_key(|p| (self.status(p) != Status::Up, is_link_local_v6(&p.addr))));
            let health = path.and_then(|p| self.health.get(p));
            RouteView {
                link,
                state: match path.map(|p| self.status(p)) {
                    None => RouteState::Absent,
                    Some(Status::Up) => RouteState::Up,
                    Some(Status::Checking) => RouteState::Checking,
                    Some(Status::Down) => RouteState::Down,
                },
                latency_ms: path.and_then(|p| self.latency(p)),
                iface: path.and_then(|p| self.ifaces.get(&p.ifindex)).map(|i| i.name.clone()),
                address: path.map(|p| handoff::display_address(p, self.ifaces.get(&p.ifindex).map(|i| i.name.as_str()))),
                port: path.map(|p| p.port),
                error: health.and_then(|h| h.last_error),
                measured_at: health.and_then(Health::last_at),
                chosen: chosen.is_some(),
                in_use: live.as_ref().is_some_and(|l| l.link == link),
            }
        };
        let wired: BTreeSet<Link> = paths.iter().map(|p| p.link).filter(|l| l.is_wired()).collect();
        let mut out: Vec<RouteView> = if wired.is_empty() { vec![view(Link::Usb)] } else { wired.into_iter().map(view).collect() };
        out.push(view(Link::Wifi));
        if paths.iter().any(|p| p.link == Link::Other) {
            out.push(view(Link::Other));
        }
        if service != Service::Screen {
            out.push(view(Link::Tailscale));
        }
        (out, choice.reason)
    }

    fn device_view(&self, device: &Device, now: Millis) -> DeviceView {
        let key = (device.id.clone(), Service::Screen);
        let policy = self.policy(device);
        let (mut routes, reason) = self.routes(device, Service::Screen, now);
        let choice = self.choice(device, Service::Screen, policy, &[], now);
        let session = self.sessions.get(&key).cloned().unwrap_or_default();
        let identity = self.identity(device, now);
        let changed = self.mismatched.get(&device.id).map(|m| m.found.clone());
        let identifying = self.wired_priority(device, policy, now).is_some();
        let unwired = self.unwired_link(device, Service::Screen);
        let on_wire = choice.path.as_ref().is_some_and(|p| p.link.is_wired());
        let mut link = choice.path.as_ref().map(|p| p.link);
        let mut latency = choice.path.as_ref().and_then(|p| self.latency(p));
        let by_link = |l: Link| if l.is_wired() { Glyph::Wired } else { Glyph::Wireless };
        let (primary, secondary, glyph) = match &session {
            _ if !identity.is_empty() => (Primary::PickIdentity, None, Glyph::Attention),
            _ if changed.is_some() => (Primary::VerifyIdentity, None, Glyph::Attention),
            _ if self.is_reconnecting(&device.id) => (Primary::OpenWhenReady { armed: true }, None, Glyph::Identifying),
            Session::Verifying { path, .. } | Session::Launching { path, .. } => {
                link = Some(path.link);
                latency = self.latency(path);
                (Primary::Opening, None, Glyph::Opening)
            }
            Session::Recovering { request: Some(_), .. } => (Primary::OpenWhenReady { armed: true }, None, Glyph::Identifying),
            Session::Recovering { request: None, .. } => (Primary::Return, Some(Secondary::ConfirmClosed), Glyph::Dropped),
            Session::Waiting { request: Request { via: Via::WhenWired, .. }, .. } if !identifying => {
                (Primary::OpenWhenWired { armed: true }, unwired.map(|link| Secondary::UseOnce { link }), Glyph::Offline)
            }
            Session::Waiting { .. } => {
                (Primary::OpenWhenReady { armed: true }, unwired.map(|link| Secondary::UseNow { link }), Glyph::Identifying)
            }
            Session::Failed {
                reason:
                    FailReason::WireTimeout | FailReason::AppFailed | FailReason::ServiceOff | FailReason::Silent | FailReason::ManualOnly,
                ..
            } => (Primary::Retry, Some(Secondary::ShowReason), Glyph::Attention),
            Session::Live { lost_at: Some(_), .. } => (Primary::Recover, Some(Secondary::ShowReason), Glyph::Dropped),
            Session::Live { path, .. } => {
                link = Some(path.link);
                latency = self.live_latency(path.addr, path.ifindex).or(self.latency(path));
                routes.iter_mut().filter(|r| r.in_use).for_each(|r| r.latency_ms = latency);
                (Primary::Return, None, by_link(path.link))
            }
            _ if (identifying
                || self.preparing_screen(device, policy) && choice.path.is_none() && self.paths(device, Service::Screen).is_empty())
                && !on_wire =>
            {
                (Primary::OpenWhenReady { armed: false }, unwired.map(|link| Secondary::UseNow { link }), Glyph::Identifying)
            }
            // 其余失败原因（没插线、没有线路等）由当前网络状态如实反映。
            _ => match (&choice.path, choice.reason) {
                (Some(p), _) => (Primary::Open, None, by_link(p.link)),
                (None, Reason::Identifying) => (Primary::OpenWhenReady { armed: false }, None, Glyph::Identifying),
                (None, Reason::NeedsWire) => {
                    (Primary::OpenWhenWired { armed: false }, unwired.map(|link| Secondary::UseOnce { link }), Glyph::Offline)
                }
                (None, Reason::ServiceSilent) => (Primary::Retry, Some(Secondary::ShowReason), Glyph::Attention),
                _ => (Primary::Search, Some(Secondary::ShowReason), Glyph::Offline),
            },
        };
        DeviceView {
            is_default: self.prefs.default_device.as_deref() == Some(&device.id),
            policy,
            glyph,
            link,
            latency_ms: latency,
            action: actions::primary(&device.id, primary),
            primary,
            alternative: secondary.map(|s| actions::secondary(&device.id, s)),
            secondary,
            session: match &session {
                Session::Live { path, observed: true, lost_at: None, .. } => SessionView::Observed { link: path.link },
                Session::Live { path, observed: false, lost_at: None, .. } => SessionView::HandedOff { link: path.link },
                _ => SessionView::None,
            },
            failure: match &session {
                _ if changed.is_some() => Some(FailReason::IdentityChanged),
                Session::Recovering { request: None, .. } => Some(FailReason::CheckWindow),
                Session::Failed { reason, .. } | Session::Live { failure: Some((reason, _)), .. } => Some(*reason),
                _ if matches!(primary, Primary::Retry | Primary::Search) => Some(self.explain(device, Service::Screen, reason, &[])),
                _ => None,
            },
            service_failure: [Service::Ssh, Service::Files]
                .into_iter()
                .filter_map(|service| match self.sessions.get(&(device.id.clone(), service)) {
                    Some(Session::Failed { reason, at, .. }) => Some((*at, ServiceFailure { service, reason: *reason })),
                    _ => None,
                })
                // 之后屏幕共享也失败了，就以屏幕共享的为准。
                .filter(|(at, _)| !matches!(&session, Session::Failed { at: later, .. } if later > at))
                .max_by_key(|(at, _)| *at)
                .map(|(_, f)| f),
            opening: [Service::Ssh, Service::Files]
                .into_iter()
                .filter(|s| self.sessions.get(&(device.id.clone(), *s)).is_some_and(|s| s.pending().is_some()))
                .collect(),
            services: Service::ALL.into_iter().filter(|s| self.can_open(device, *s, now)).collect(),
            changed_fingerprint: changed,
            identity,
            auto_open_needs_trust: device.auto_open && device.known_fingerprint().is_none(),
            auto: AutoConnection {
                user: device.tunnel.as_ref().map(|t| t.user.clone()),
                port: device.tunnel.as_ref().map_or(Service::Ssh.default_port(), |t| t.port),
                tailnet: self.guess_node(device).map(|n| n.name.clone()),
            },
            routes,
            reason,
            tunnel: self.tunnel_view(device, now),
            pairing: self.pairing_view(&device.id),
            alias: self.prefs.alias(device),
            // 配对的细节界面用不到，不发过去。
            config: Device { tunnel: None, ssh_fingerprint: device.known_fingerprint(), ..device.clone() },
        }
    }

    /// 这项服务现在点了有没有意义：有允许使用的线路，或者还在识别、点了会等。
    /// 之前测得不通的也可以点，点击时会重新检测。
    fn can_open(&self, device: &Device, service: Service, now: Millis) -> bool {
        let policy = self.policy(device);
        self.identity_problem(device, now).is_none()
            && (self.paths(device, service).iter().any(|p| policy.allows(p.link))
                || self.choice(device, service, policy, &[], now).reason == Reason::Identifying
                || self.through_tunnel(device, service).is_some())
    }

    /// 是否需要观察系统应用的会话。刚插线时也要看，用户可能已经自己打开了。
    /// 登录可能要很久，交接后应用还开着时继续留意一阵。
    pub fn wants_observation(&self, now: Millis) -> bool {
        let login = self.app_running && self.handed_at.is_some_and(|at| now < at + LOGIN_WATCH);
        login
            || !self.plugs.is_empty()
            || self.sessions.values().any(|s| {
                matches!(s, Session::Live { .. } | Session::Recovering { .. } | Session::Verifying { .. } | Session::Waiting { .. })
            })
    }

    /// 还有设备没测出结论，稍等即可得到答案。
    pub fn settling(&self, now: Millis) -> bool {
        self.browsing && self.prefs.devices.iter().any(|d| self.device_view(d, now).glyph == Glyph::Identifying)
    }

    pub fn observed_screen(&self, id: &str) -> Option<Spot> {
        match self.sessions.get(&(id.to_owned(), Service::Screen))? {
            Session::Live { path, observed: true, lost_at: None, .. } => Some(self.spot(path)),
            _ => None,
        }
    }

    pub fn media_target(&self) -> Option<(DeviceId, Spot)> {
        if let Some(target) = self.expiry_media_target() {
            return Some(target);
        }
        let (id, service) = self.watch.as_ref()?;
        if *service != Service::Screen {
            return None;
        }
        Some((id.clone(), self.observed_screen(id)?))
    }

    pub fn diagnose(&self, id: &str, service: Service, now: Millis) -> Option<Diagnosis> {
        let id = id.to_owned();
        let device = self.prefs.device(&id)?;
        let (routes, reason) = self.routes(device, service, now);
        let checks = Service::ALL
            .into_iter()
            .map(|s| {
                let paths = self.paths(device, s);
                let any = |status: Status| paths.iter().any(|p| self.status(p) == status);
                let ok = if any(Status::Up) {
                    Some(true)
                } else if any(Status::Checking) {
                    None
                } else {
                    Some(false)
                };
                let error = if ok == Some(false) { paths.iter().find_map(|p| self.health.get(p).and_then(|h| h.last_error)) } else { None };
                ServiceCheck { service: s, ok, error }
            })
            .collect();
        let none_up = !routes.iter().any(|r| r.state == RouteState::Up || r.state == RouteState::Checking);
        let problem = self.identity_problem(device, now).or_else(|| match self.sessions.get(&(id.clone(), service)) {
            Some(Session::Recovering { request: None, .. }) => Some(FailReason::CheckWindow),
            Some(Session::Live { failure: Some((reason, _)), .. } | Session::Failed { reason, .. }) => Some(*reason),
            _ if reason == Reason::Identifying => None,
            _ if none_up || reason == Reason::NeedsWire => Some(self.explain(device, service, reason, &[])),
            _ => None,
        });
        let media = self
            .media
            .as_ref()
            .filter(|(target, spot, _, at)| {
                service == Service::Screen && target == &id && now < at + 6_000 && self.observed_screen(target).as_ref() == Some(spot)
            })
            .map(|(_, _, a, _)| a.clone());
        Some(Diagnosis {
            media,
            measured_at: routes.iter().filter_map(|r| r.measured_at).max(),
            points: self
                .history
                .iter()
                .filter(|(k, p)| *k == (id.clone(), service) && p.at + CHART_SPAN >= now)
                .map(|(_, p)| p.clone())
                .collect(),
            device: id,
            service,
            routes,
            reason,
            checks,
            problem,
        })
    }

    /// 菜单栏图标和它旁边的延迟。正在被控制最要紧，其次是正在做的事，没有时才看默认设备。
    fn icon(&self, devices: &[DeviceView], viewers: &[ViewerView]) -> (Glyph, Option<f64>) {
        let wired = |link: Option<Link>| link.is_some_and(Link::is_wired);
        if let Some(v) = viewers.first() {
            return (if wired(v.link) { Glyph::WatchedWired } else { Glyph::WatchedWireless }, v.latency_ms);
        }
        let main = devices.iter().find(|d| d.is_default);
        let latency = main.and_then(|d| d.latency_ms);
        if self.access == Access::Denied {
            return (Glyph::Attention, latency);
        }
        let any = |glyph: Glyph| devices.iter().any(|d| d.glyph == glyph);
        if any(Glyph::Opening) {
            return (Glyph::Opening, latency);
        }
        if let Some(d) = devices.iter().find(|d| d.in_use()) {
            return (if wired(d.link) { Glyph::UsingWired } else { Glyph::UsingWireless }, d.latency_ms);
        }
        let glyph = if any(Glyph::Identifying) { Glyph::Identifying } else { main.map(|d| d.glyph).unwrap_or_default() };
        (glyph, latency)
    }

    pub fn snapshot(&self, now: Millis) -> Snapshot {
        let mut devices: Vec<DeviceView> = self.prefs.devices.iter().map(|d| self.device_view(d, now)).collect();
        // 默认设备在前，离线的（包括离线的默认设备）在后，其余保持收藏顺序。
        devices.sort_by_key(|d| (d.glyph == Glyph::Offline && !matches!(d.primary, Primary::OpenWhenWired { .. }), !d.is_default));
        let viewers = self.viewers();
        let (icon, icon_latency_ms) = self.icon(&devices, &viewers);
        Snapshot {
            version: self.version,
            now,
            access: self.access,
            searching: self.browsing && self.access != Access::Denied,
            icon,
            icon_latency_ms,
            viewers,
            default_device: self.prefs.default_device.clone(),
            nearby: self.nearby(),
            settings: self.prefs.settings.clone(),
            facts: self.facts.clone(),
            tailnet: self.tailnet.clone(),
            fingerprint: self.fingerprint.clone(),
            diagnosis: self.watch.as_ref().and_then(|(id, service)| self.diagnose(id, *service, now)),
            sending: self.sending_view(),
            devices,
        }
    }
}

/// 不通的线路多久后再测。连续失败越多等得越久。
fn retry_after(h: &Health, service: Service) -> Millis {
    let refused = h.last_error == Some(ProbeError::Refused);
    let first = if refused { RETRY_REFUSED } else { RETRY_DOWN };
    // 没有回应多半是对方睡着了，醒来后图标要及时更新。
    let limit = if refused || service != Service::Screen { BACKGROUND } else { RETRY_ASLEEP };
    (first << h.consecutive_fails().saturating_sub(1).min(8)).min(limit)
}

fn push_device(prefs: &mut Prefs, mut device: Device) -> DeviceId {
    device.id = format!("d{}", prefs.next_id);
    prefs.next_id += 1;
    let id = device.id.clone();
    prefs.devices.push(device);
    prefs.default_device.get_or_insert_with(|| id.clone());
    id
}

/// 去掉系统为重名自动添加的 “ (2)” 后缀。
fn base_name(instance: &str) -> String {
    let name = instance.trim();
    let base = name
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .map_or(name, |(b, _)| b);
    base.to_lowercase()
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
