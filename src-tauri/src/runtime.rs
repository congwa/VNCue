//! 后台任务：唯一持有状态机，串行处理全部输入，执行它要求的动作。

use crate::courier::Courier;
use crate::pairing::{self, Mine, Pairing, Pairings};
use crate::parcel::Inbox;
use crate::store::Store;
use crate::tray::{Tray, on_main};
use crate::tunnel::{Called, Me, Tunnels, authorized_keys, downloads};
use crate::window::Windows;
use crate::{app_menu, cli_install, dropzone, shortcut, updater};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::AppHandle;
use tauri::ipc::Channel;
use tokio::sync::{Semaphore, mpsc, oneshot};
use vncue_core::command::{Command, CommandError, Page, Source, TunnelCommand, Via};
use vncue_core::engine::{Ack, Effect, Engine, Event, TunnelEffect, TunnelEvent};
use vncue_core::ipc::{Action, Check, ErrorCode, Reply, StatusLine, TunnelLine, match_name};
use vncue_core::model::{Link, Millis, Service};
use vncue_core::prefs::{Language, SettingChange, Settings};
use vncue_core::text::{Lang, T};
use vncue_core::view::{Access, Facts, FailReason, LocalServices, Push, PushBody, Snapshot};
use vncue_keys::authorized_keys::AuthorizedKeys;
use vncue_keys::tunnel_keys::TunnelKeys;
use vncue_macos::{
    clock, dnssd::Discovery, keyscan, listeners, live, login, net, notify::Notifier, open, pair_ssh, power, probe, sessions, tailscale,
};

const OBSERVE: Duration = Duration::from_secs(3);
/// 正在使用屏幕共享时，隔这么久更新一次延迟。
const LIVE: Duration = Duration::from_secs(2);
/// 刚启动时，命令行最多等这么久让线路测出结论。
const CLI_SETTLE: Millis = 4_000;
const MAX_PROBES: usize = 16;
/// 启动后过一阵再检查更新，之后每天一次。
const UPDATE_FIRST: Duration = Duration::from_secs(30);
const UPDATE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
type CommandResult = Result<(), CommandError>;

enum Msg {
    Event(Event),
    Command(Source, Command, Option<oneshot::Sender<CommandResult>>),
    Cli(Action, oneshot::Sender<Reply>),
    Attach(u64, Channel<Push>),
    Detach(u64),
    Focused,
    Resync,
    Push(PushBody),
    Report(bool, oneshot::Sender<String>),
    Agent(tokio::net::UnixStream),
    /// 用户在拖文件的卡片上点了“配对”。
    Pair,
    Facts(Box<dyn FnOnce(&mut Facts) + Send>),
    Stop(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct Handle(mpsc::UnboundedSender<Msg>);

impl Handle {
    fn send(&self, msg: Msg) {
        // 退出过程中接收端已关闭，丢弃即可。
        let _ = self.0.send(msg);
    }

    pub fn event(&self, event: Event) {
        self.send(Msg::Event(event));
    }

    pub fn pair(&self) {
        self.send(Msg::Pair);
    }

    pub fn agent(&self, stream: tokio::net::UnixStream) {
        self.send(Msg::Agent(stream));
    }

    pub fn command(&self, source: Source, command: Command) {
        self.send(Msg::Command(source, command, None));
    }

    pub async fn run(&self, source: Source, command: Command) -> CommandResult {
        let (tx, rx) = oneshot::channel();
        self.send(Msg::Command(source, command, Some(tx)));
        rx.await.unwrap_or(Err(CommandError::NotAllowed))
    }

    pub async fn cli(&self, action: Action) -> Reply {
        let (tx, rx) = oneshot::channel();
        self.send(Msg::Cli(action, tx));
        rx.await.unwrap_or(Reply::Error { code: ErrorCode::Failed, message: "VNCue is quitting. / VNCue 正在退出。".into() })
    }

    pub async fn report(&self, full: bool) -> String {
        let (tx, rx) = oneshot::channel();
        self.send(Msg::Report(full, tx));
        rx.await.unwrap_or_default()
    }

    pub fn attach(&self, window: u64, channel: Channel<Push>) {
        self.send(Msg::Attach(window, channel));
    }

    pub fn detach(&self, window: u64) {
        self.send(Msg::Detach(window));
    }

    /// 管理窗口回到最前面。用户可能刚从系统设置回来。
    pub fn focused(&self) {
        self.send(Msg::Focused);
    }

    pub fn resync(&self) {
        self.send(Msg::Resync);
    }

    pub fn push(&self, body: PushBody) {
        self.send(Msg::Push(body));
    }

    pub fn facts(&self, change: impl FnOnce(&mut Facts) + Send + 'static) {
        self.send(Msg::Facts(Box::new(change)));
    }

    pub async fn stop(&self) {
        let (tx, rx) = oneshot::channel();
        self.send(Msg::Stop(tx));
        let _ = tokio::time::timeout(Duration::from_secs(2), rx).await;
    }
}

struct Attached {
    window: u64,
    seq: u64,
    channel: Channel<Push>,
    last: Option<Snapshot>,
}

/// 等线路测出结论后再回答的命令行请求。
struct Waiting {
    action: Action,
    until: Millis,
    reply: oneshot::Sender<Reply>,
}

struct PendingCli {
    id: String,
    name: String,
    service: Service,
    reply: oneshot::Sender<Reply>,
}

struct Runtime {
    app: AppHandle,
    handle: Handle,
    engine: Engine,
    discovery: Discovery,
    tray: Arc<Tray>,
    windows: Windows,
    notifier: Option<Notifier>,
    attached: Option<Attached>,
    waiting: Vec<Waiting>,
    /// 同一个请求可能有几个终端在等。
    requests: HashMap<u64, Vec<PendingCli>>,
    probes: Arc<Semaphore>,
    tunnels: Tunnels,
    courier: Courier,
    pairing: Pairing,
    pairings: Pairings,
    /// 正在读取连接和延迟，读完才开始下一次。
    reading: Arc<AtomicBool>,
    /// 上次看到的本机服务。
    local: Arc<std::sync::Mutex<Option<LocalServices>>>,
}

/// 状态机的时间。用单调时钟，改系统时间不影响等待和检测。
pub fn now() -> Millis {
    clock::millis()
}

pub fn language(settings: &Settings) -> Lang {
    match settings.language {
        Language::Zh => Lang::Zh,
        Language::En => Lang::En,
        Language::Auto if open::prefers_chinese() => Lang::Zh,
        Language::Auto => Lang::En,
    }
}

/// 建立通道。先有句柄，菜单、窗口和系统订阅才能引用它。
pub fn channel() -> (Handle, Receiver) {
    let (tx, rx) = mpsc::unbounded_channel();
    (Handle(tx), Receiver(rx))
}

pub struct Receiver(mpsc::UnboundedReceiver<Msg>);

pub struct Parts {
    pub app: AppHandle,
    pub handle: Handle,
    pub dir: std::path::PathBuf,
    pub store: Store,
    pub prefs: vncue_core::prefs::Prefs,
    pub tray: Arc<Tray>,
    pub windows: Windows,
}

/// `quiet` 表示由命令行在后台唤起，不打开窗口。
pub async fn run(parts: Parts, quiet: bool, Receiver(mut rx): Receiver) {
    let Parts { app, handle, dir, store, prefs, tray, windows } = parts;
    let settings = prefs.settings.clone();
    let unreadable = store.unreadable();
    let mut engine = Engine::new(prefs, &net::local_host(), Box::new(move |p| store.save(p)));
    if cfg!(debug_assertions) && std::env::var_os("VNCUE_ALLOW_SELF").is_some() {
        engine.allow_self();
    }
    let discovery = {
        let handle = handle.clone();
        Discovery::new(move |event| handle.event(event))
    };
    let notifier = {
        let handle = handle.clone();
        Notifier::new(move |payload| {
            if let Ok(command) = serde_json::from_str(&payload) {
                handle.command(Source::Notification, command);
            }
        })
    };
    let facts = Facts {
        version: app.package_info().version.to_string(),
        lang: language(&settings),
        update: updater::initial(),
        login: login::state(),
        shortcut_taken: !shortcut::replace(&app, None, settings.shortcut.as_deref()),
        cli_path: cli_install::installed(),
        window_failed: false,
    };
    let keys = TunnelKeys::new(&dir);
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_default().with_file_name("vncue");
    let grants = AuthorizedKeys::new(authorized_keys(&dir), program.clone());
    if !unreadable {
        // 应用可能换了位置，或上次在配对中途退出。
        let pairs = engine.pairs();
        for result in [keys.retain(&pairs), grants.retain(&pairs)] {
            if let Err(e) = result {
                tracing::warn!(kind = ?e.kind(), "没有整理隧道的密钥");
            }
        }
    }
    let send: Arc<dyn Fn(TunnelEvent) + Send + Sync> = {
        let handle = handle.clone();
        Arc::new(move |event| handle.event(Event::Tunnel { event }))
    };
    let me = Me { machine: engine.machine().to_owned(), version: facts.version.clone() };
    let tunnels = {
        let send = send.clone();
        Tunnels::new(me, keys.clone(), grants.clone(), Inbox::new(downloads(&dir)), move |event| send(event))
    };
    let courier = {
        let handle = handle.clone();
        Courier::new(tunnels.clone(), move |now| {
            handle.event(Event::Tunnel { event: TunnelEvent::Sending { now } });
            on_main(dropzone::changed);
        })
    };
    on_main({
        let (courier, handle) = (courier.clone(), handle.clone());
        move || dropzone::connect(courier, move || handle.pair())
    });
    let host = net::local_host();
    let name = net::computer_name().unwrap_or_else(|| host.trim_end_matches(".local").to_owned());
    if !host.is_empty() {
        tunnels.rename(Called { host: host.clone(), name: name.clone() });
    }
    let pairing = Pairing {
        mine: Mine { machine: engine.machine().to_owned(), name, host, user: pairing::user() },
        keys,
        grants,
        send,
        app: program.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Into::into),
        places: pair_ssh::Places::default(),
        options: vec![],
    };
    let mut rt = Runtime {
        app,
        handle: handle.clone(),
        engine,
        discovery,
        tray,
        windows,
        notifier,
        attached: None,
        waiting: vec![],
        requests: HashMap::new(),
        probes: Arc::new(Semaphore::new(MAX_PROBES)),
        tunnels,
        courier,
        pairing,
        pairings: Pairings::default(),
        reading: Arc::default(),
        local: Arc::default(),
    };
    rt.windows.set_theme(settings.appearance);
    // 首次读取的接口和锁屏状态是起点，不算插线。
    rt.engine.handle(Event::Facts { facts: Box::new(facts) }, now());
    rt.engine.handle(Event::Locked { locked: power::locked() }, now());
    rt.engine.handle(Event::Ifaces { ifaces: net::snapshot() }, now());
    let watcher = {
        let handle = handle.clone();
        net::Watcher::new(move || handle.event(Event::Ifaces { ifaces: net::snapshot() }))
    };
    if rt.engine.wants_local() {
        rt.look_around();
    }
    rt.engine.start(now());
    rt.settle();
    // 第一次打开时带用户去添加。登录时自动启动的不打扰。
    if rt.engine.prefs().devices.is_empty() && !unreadable && !quiet && !settings.launch_at_login {
        rt.windows.show(Page::Find, None);
    }

    let mut updates = tokio::time::interval_at(tokio::time::Instant::now() + UPDATE_FIRST, UPDATE_EVERY);
    updates.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut observe = tokio::time::interval(OBSERVE);
    observe.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut looked = tokio::time::Instant::now();
    loop {
        let wake = rt.engine.next_wake().map(|at| Duration::from_millis(at.saturating_sub(now()).max(1)));
        let sharing = rt.engine.wants_local();
        let watching = rt.engine.wants_observation(now()) || rt.attached.is_some();
        tokio::select! {
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                if let Msg::Stop(done) = msg {
                    drop(watcher);
                    rt.discovery.stop();
                    rt.leave().await;
                    let _ = done.send(());
                    break;
                }
                rt.receive(msg);
                // 已经排队的消息一并处理，只发布一次结果。
                for _ in 0..64 {
                    match rx.try_recv() {
                        Ok(Msg::Stop(done)) => {
                            drop(watcher);
                            rt.discovery.stop();
                            rt.leave().await;
                            let _ = done.send(());
                            return;
                        }
                        Ok(msg) => rt.receive(msg),
                        Err(_) => break,
                    }
                }
            }
            _ = updates.tick() => {
                if rt.engine.prefs().settings.auto_update {
                    updater::refresh(&rt.app, &rt.handle, &rt.engine.facts().update);
                }
            }
            () = sleep(wake) => rt.engine.handle(Event::Tick, now()),
            () = tokio::time::sleep_until(looked + if rt.engine.is_live() { LIVE } else { OBSERVE }) => {
                looked = tokio::time::Instant::now();
                rt.look_live();
                // 状态没有变，读到的结果会作为事件回来。
                continue;
            }
            _ = observe.tick(), if watching || sharing => {
                if watching {
                    rt.observe();
                    if let Some((device,spot))=rt.engine.media_target() {
                        let handle=rt.handle.clone();
                        tokio::spawn(async move {
                            let activity=vncue_macos::media::sample(&spot).await;
                            handle.event(Event::Media{device,spot,activity});
                        });
                    }
                }
                if sharing {
                    rt.check_name();
                    rt.look_around();
                }
            }
        }
        rt.settle();
    }
}

async fn sleep(d: Option<Duration>) {
    match d {
        Some(d) => tokio::time::sleep(d).await,
        None => std::future::pending().await,
    }
}

impl Runtime {
    fn receive(&mut self, msg: Msg) {
        match msg {
            Msg::Event(event) => {
                match &event {
                    Event::Ifaces { .. } | Event::Woke => self.discovery.refresh_hosts(),
                    Event::MenuOpen { open: true }
                    | Event::Probed { path: vncue_core::model::Path { service: Service::Screen, .. }, verify: true, .. } => self.observe(),
                    _ => {}
                }
                let changed = matches!(event, Event::Ifaces { .. } | Event::Woke);
                self.engine.handle(event, now());
                // 插拔后马上看一眼会话还在不在，不等下一次定时查看。
                if changed && self.engine.wants_observation(now()) {
                    self.observe();
                }
            }
            Msg::Command(source, command, reply) => {
                let result = self.command(source, command);
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            Msg::Cli(action, reply) => self.waiting.push(Waiting { action, until: now() + CLI_SETTLE, reply }),
            Msg::Attach(window, channel) => {
                self.attached = Some(Attached { window, seq: 0, channel, last: None });
                self.change_facts(|f| f.window_failed = false);
            }
            Msg::Detach(window) => {
                // 迟到的旧窗口消息不影响新窗口。
                if self.attached.as_ref().is_some_and(|a| a.window == window) {
                    self.attached = None;
                    let _ = self.engine.command(
                        Source::Window,
                        Command::Watch { viewing: None, device: None, service: Service::Screen, nearby: false },
                        now(),
                    );
                }
            }
            Msg::Focused => {
                self.engine.handle(Event::WindowFocused, now());
                self.change_facts(|f| f.login = login::state());
            }
            Msg::Resync => {
                if let Some(a) = &mut self.attached {
                    a.last = None;
                }
            }
            Msg::Push(body) => self.push(body),
            Msg::Report(full, reply) => {
                let _ = reply.send(vncue_core::report::build(&self.engine.snapshot(now()), &open::system(), full));
            }
            Msg::Agent(stream) => {
                let tunnels = self.tunnels.clone();
                tokio::spawn(async move { tunnels.incoming(stream).await });
            }
            Msg::Pair => self.pair(),
            Msg::Facts(change) => self.change_facts(change),
            Msg::Stop(_) => unreachable!("在主循环处理"),
        }
    }

    /// 只有一台时直接配对，几台时由用户选，没有时去找。
    fn pair(&mut self) {
        let devices = &self.engine.prefs().devices;
        let (page, device) = match devices.as_slice() {
            [] => (Page::Find, None),
            [one] => (Page::Device, Some(one.id.clone())),
            _ => (Page::All, None),
        };
        if let Some(device) = device.clone() {
            let action = TunnelCommand::Pair { device, user: None };
            let _ = self.command(Source::Window, Command::Tunnel { action });
        }
        self.windows.show(page, device);
    }

    fn change_facts(&mut self, change: impl FnOnce(&mut Facts)) {
        let mut facts = self.engine.facts().clone();
        change(&mut facts);
        self.engine.handle(Event::Facts { facts: Box::new(facts) }, now());
    }

    /// 断开隧道，取消还在进行的配对。
    async fn leave(&mut self) {
        self.pairings.stop();
        self.courier.stop().await;
        self.tunnels.stop().await;
    }

    /// 用户可能改了电脑名称。
    fn check_name(&mut self) {
        let host = net::local_host();
        let name = net::computer_name().unwrap_or_else(|| host.trim_end_matches(".local").to_owned());
        let mine = &mut self.pairing.mine;
        if host.is_empty() || (mine.host == host && mine.name == name) {
            return;
        }
        (mine.host, mine.name) = (host.clone(), name.clone());
        self.engine.set_local_host(&host);
        self.tunnels.rename(Called { host, name });
    }

    /// 看看本机打开了哪些服务。要读很多进程，放到后台，有变化才通知。
    fn look_around(&self) {
        let (handle, last) = (self.handle.clone(), self.local.clone());
        tokio::task::spawn_blocking(move || {
            let local = listeners::local();
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if last.as_ref() != Some(&local) {
                *last = Some(local.clone());
                handle.event(Event::Tunnel { event: TunnelEvent::Local { local } });
            }
        });
    }

    fn tunnel(&mut self, effect: TunnelEffect) {
        match effect {
            TunnelEffect::Pair { device, path, host, user, fingerprint } => {
                self.check_name();
                let login = pair_ssh::Login { host, addr: path.addr, ifindex: path.ifindex, port: path.port, user, fingerprint };
                let note = self.engine.facts().lang.t(T::PairTerminal).to_owned();
                self.look_around();
                let terminal = Arc::new(|script: std::path::PathBuf| {
                    on_main(move || {
                        open::open_script(&script);
                    });
                });
                self.pairings.start(self.pairing.clone(), device, login, note, terminal);
            }
            TunnelEffect::Find { device, host, spot, port, proof } => {
                let handle = self.handle.clone();
                tokio::spawn(async move {
                    let (same, fingerprint) = keyscan::holds(spot.addr, spot.ifindex, port, &proof).await;
                    handle.event(Event::Tunnel { event: TunnelEvent::Checked { device, host, spot, same, fingerprint } });
                });
            }
            TunnelEffect::PairInstall { device } => self.pairings.install(&device),
            TunnelEffect::PairCancel { device } => self.pairings.cancel(&device),
            TunnelEffect::Open { service: Some(Service::Screen), .. } => {}
            TunnelEffect::Open { service: Some(service), url } => on_main(move || open::open(service, &url, |_| ())),
            TunnelEffect::Open { service: None, url } => on_main(move || {
                open::open_entry(&url);
            }),
            TunnelEffect::ShowSend => on_main(dropzone::reopen),
            TunnelEffect::RetrySend => self.courier.retry(),
            TunnelEffect::CancelSend => self.courier.cancel(),
            TunnelEffect::ShowReceived => {
                let paths = self.tunnels.received();
                on_main(move || open::reveal(&paths));
            }
            other => self.tunnels.execute(other),
        }
    }

    /// 看看有没有人在控制这台 Mac，并更新正在用的连接的延迟。都没有时只查一下进程，不做别的。
    fn look_live(&self) {
        let (targets, serving) = (self.engine.live_targets(), live::serving());
        if targets.is_empty() && !serving && !self.engine.is_live() || self.reading.swap(true, Ordering::AcqRel) {
            return;
        }
        let (handle, reading, may_ping) = (self.handle.clone(), self.reading.clone(), self.engine.may_ping());
        tokio::spawn(async move {
            let live::Reading { inbound, viewers, echoes } = live::read(targets, serving, may_ping).await;
            reading.store(false, Ordering::Release);
            handle.event(Event::Inbound { flows: inbound });
            handle.event(Event::Live { viewers, echoes });
        });
    }

    fn observe(&mut self) {
        let event = match sessions::sample() {
            Some(sessions::Sample { seen, app_running, flow, owner, foreground }) => {
                Event::ScreenSample { seen, app_running, flow, owner, foreground }
            }
            None => Event::ObservationFailed,
        };
        self.engine.handle(event, now());
    }

    /// 涉及系统登记的设置先向系统登记，成功后再保存，保存失败则撤回。
    fn command(&mut self, source: Source, command: Command) -> CommandResult {
        // 通知的按钮照所写的做。先查看会让通知失效，点了反而不连接。
        if source != Source::Notification && command.opens_screen() {
            self.observe();
        }
        let before = self.engine.prefs().settings.clone();
        match &command {
            Command::Change { change: SettingChange::LaunchAtLogin(on) } => {
                if !login::set(*on) {
                    return Err(CommandError::SaveFailed);
                }
                let result = self.engine.command(source, command.clone(), now()).map(|_| ());
                if result.is_err() {
                    login::set(before.launch_at_login);
                }
                self.change_facts(|f| f.login = login::state());
                return result;
            }
            Command::Change { change: SettingChange::Shortcut(new) } => {
                if !shortcut::replace(&self.app, before.shortcut.as_deref(), new.as_deref()) {
                    return Err(CommandError::ShortcutTaken);
                }
                let result = self.engine.command(source, command.clone(), now()).map(|_| ());
                if result.is_err() {
                    shortcut::replace(&self.app, new.as_deref(), before.shortcut.as_deref());
                }
                self.change_facts(|f| f.shortcut_taken = false);
                return result;
            }
            Command::InstallCli => {
                let lang = self.engine.facts().lang;
                let path = cli_install::install().map_err(|p| CommandError::Failed { message: p.text(lang) })?;
                self.change_facts(|f| f.cli_path = Some(path));
                return Ok(());
            }
            _ => {}
        }
        let reset = command == Command::ResetSettings;
        let empty = self.engine.prefs().devices.is_empty();
        if command == Command::ConnectDefault && empty {
            // 还没有设备时，快捷键带用户去添加。
            self.windows.show(Page::Find, None);
            return Ok(());
        }
        self.engine.command(source, command, now())?;
        let after = self.engine.prefs().settings.clone();
        if reset {
            if before.launch_at_login {
                login::set(false);
            }
            let ok = shortcut::replace(&self.app, before.shortcut.as_deref(), after.shortcut.as_deref());
            self.change_facts(|f| {
                f.login = login::state();
                f.shortcut_taken = !ok;
            });
        }
        if before.appearance != after.appearance {
            self.windows.set_theme(after.appearance);
        }
        if before.language != after.language {
            let (app, lang) = (self.app.clone(), language(&after));
            self.change_facts(|f| f.lang = lang);
            on_main(move || {
                let _ = app_menu::install(&app, lang).inspect_err(|error| tracing::warn!(%error, "应用菜单没有更新"));
            });
        }
        Ok(())
    }

    /// 执行动作、回答命令行，再把同一份快照发给菜单和窗口。
    fn settle(&mut self) {
        for effect in self.engine.take_effects() {
            self.execute(effect);
        }
        self.answer_cli();
        for effect in self.engine.take_effects() {
            self.execute(effect);
        }
        let snapshot = self.engine.snapshot(now());
        self.tray.apply(&snapshot);
        self.courier.aim(snapshot.facts.lang, self.engine.targets(&snapshot));
        self.publish(snapshot);
    }

    fn execute(&mut self, effect: Effect) {
        let handle = self.handle.clone();
        match effect {
            Effect::Browse => self.discovery.browse(),
            Effect::WatchHost(host) => self.discovery.watch_host(host),
            Effect::UnwatchHost(host) => self.discovery.unwatch_host(host),
            Effect::Probe { path, generation, verify } => {
                let slots = self.probes.clone();
                tokio::spawn(async move {
                    let _slot = slots.acquire_owned().await;
                    let outcome = probe::probe(&path, verify).await;
                    handle.event(Event::Probed { path, generation, verify, outcome });
                });
            }
            Effect::ReadExpiry { ticket, daemon } => {
                tokio::spawn(async move {
                    let confirmed = vncue_macos::expiry::confirmed(daemon).await;
                    handle.event(Event::ExpiryRead { ticket, confirmed });
                });
            }
            Effect::Open { request, path, url, expired, .. } => {
                on_main(move || {
                    let done = move |ok| handle.event(Event::Opened { request, ok });
                    if let Some((owner, until)) = expired {
                        if power::locked()
                            || !matches!(sessions::sample(), Some(s) if s.foreground==Some(owner) && s.seen.is_empty())
                            || now() >= until
                        {
                            return done(false);
                        }
                        open::reopen_screen(&url, done);
                    } else {
                        open::open(path.service, &url, done);
                    }
                });
            }
            Effect::ActivateIfFrontmost => on_main(|| {
                if objc2_app_kit::NSRunningApplication::currentApplication().isActive() {
                    open::activate(Service::Screen);
                }
            }),
            Effect::LaunchAtLogin => {
                if !login::set(true) {
                    // 没有登记成功，设置里如实显示为关。
                    let change = SettingChange::LaunchAtLogin(false);
                    let _ = self.engine.command(Source::Window, Command::Change { change }, now());
                }
                self.change_facts(|f| f.login = login::state());
            }
            Effect::Activate(service) => on_main(move || {
                open::activate(service);
            }),
            Effect::Copy(text) => on_main(move || {
                open::copy(&text);
            }),
            Effect::Notify(n) => {
                if let Some(notifier) = &self.notifier {
                    let payload = serde_json::to_string(&n.command).expect("操作总能序列化");
                    notifier.send(&n.id, &n.title, &n.button, &payload);
                }
            }
            Effect::Withdraw(id) => {
                if let Some(notifier) = &self.notifier {
                    notifier.clear(&id);
                }
            }
            Effect::Finished { request, result } => self.finished(request, result),
            Effect::ScanFingerprint { device, spot, port } => {
                tokio::spawn(async move {
                    let fingerprint = keyscan::fingerprint(spot.addr, spot.ifindex, port).await;
                    handle.event(Event::Fingerprint { device, spot, fingerprint });
                });
            }
            Effect::RefreshTailnet => {
                tokio::spawn(async move { handle.event(Event::Tailnet { state: tailscale::state().await }) });
            }
            Effect::Show { page, device } => self.windows.show(page, device),
            Effect::Tunnel(effect) => self.tunnel(effect),
            Effect::App(command) => self.app_command(command),
        }
    }

    fn app_command(&mut self, command: Command) {
        match command {
            Command::OpenPrivacySettings => on_main(|| {
                open::open_settings(open::Pane::LocalNetwork);
            }),
            Command::OpenSharingSettings => on_main(|| {
                open::open_settings(open::Pane::Sharing);
            }),
            Command::OpenLoginSettings => on_main(login::open_settings),
            Command::CheckUpdate => updater::check(&self.app, &self.handle),
            Command::DownloadUpdate => updater::download(&self.app, &self.handle),
            Command::InstallUpdate { now } => {
                if !now {
                    updater::install_on_quit(&self.app);
                } else if updater::ready(&self.app) {
                    self.windows.relaunch();
                }
            }
            Command::CancelUpdate => updater::cancel(&self.app, &self.handle),
            Command::ManualDownload => on_main(|| {
                open::open_https(updater::DOWNLOAD);
            }),
            Command::Quit => self.windows.quit(),
            other => tracing::warn!(?other, "没有处理的操作"),
        }
    }

    // ---- 窗口 ----

    fn push(&mut self, body: PushBody) {
        if let Some(a) = &mut self.attached {
            a.seq += 1;
            let _ = a.channel.send(Push { window: a.window, seq: a.seq, body });
        }
    }

    fn publish(&mut self, mut snapshot: Snapshot) {
        let Some(a) = &mut self.attached else { return };
        // 时间和版本每次都变，只比较真正的内容。
        let (version, time) = (std::mem::take(&mut snapshot.version), std::mem::take(&mut snapshot.now));
        if a.last.as_ref() == Some(&snapshot) {
            return;
        }
        a.last = Some(snapshot.clone());
        snapshot.version = version;
        snapshot.now = time;
        self.push(PushBody::Snapshot { snapshot: Box::new(snapshot) });
    }

    // ---- 命令行 ----

    fn answer_cli(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let time = now();
        let settling = self.engine.settling(time);
        for w in std::mem::take(&mut self.waiting) {
            let plain_connect = matches!(w.action, Action::Connect { print_only: false, .. } | Action::Pair { .. });
            // 连接请求由状态机自己等待，配对与线路无关，其余等线路测出结论。
            if settling && time < w.until && !plain_connect {
                self.waiting.push(w);
            } else {
                self.answer(w.action, w.reply);
            }
        }
    }

    fn answer(&mut self, action: Action, reply: oneshot::Sender<Reply>) {
        if matches!(action, Action::Status | Action::Diagnose { .. }) {
            self.observe();
        }
        let snapshot = self.engine.snapshot(now());
        let lang = snapshot.facts.lang;
        let mut target = None;
        let result = match action {
            Action::Status => Ok(Reply::Status {
                lang,
                devices: snapshot
                    .devices
                    .iter()
                    .map(|d| StatusLine {
                        reconnect: d.tunnel.as_ref().map(|t| t.reconnect).unwrap_or_default(),
                        session: d.session,
                        name: d.label(),
                        is_default: d.is_default,
                        link: d.link,
                        latency_ms: d.latency_ms,
                        state: d.glyph,
                    })
                    .collect(),
            }),
            Action::Connect { service, device, wired, print_only } => match pick(&snapshot, device.as_deref()) {
                Err(e) => Err(e),
                Ok((id, _)) if print_only => self
                    .engine
                    .address(&id, service, wired, now())
                    .map(|address| Reply::Address { address })
                    .map_err(|r| Reply::Error { code: ErrorCode::Unavailable, message: lang.failure(service, r) }),
                Ok((id, name)) => {
                    let via = if wired { Via::Wired } else { Via::Best };
                    let command = Command::Connect { device: id.clone(), service, via };
                    if command.opens_screen() {
                        self.observe();
                    }
                    match self.engine.command(Source::Cli, command, now()) {
                        Ok(Ack::Started(request)) => {
                            self.requests.entry(request).or_default().push(PendingCli { id, name, service, reply });
                            return;
                        }
                        _ => Err(Reply::Error { code: ErrorCode::Failed, message: lang.failure(service, FailReason::NoRoute) }),
                    }
                }
            },
            Action::Tunnel { device } => match device.as_deref().map(|q| pick(&snapshot, Some(q))).transpose() {
                Err(e) => Err(e),
                Ok(only) => Ok(Reply::Tunnels {
                    lang,
                    devices: snapshot
                        .devices
                        .iter()
                        .filter(|d| only.as_ref().is_none_or(|(id, _)| *id == d.config.id))
                        .filter_map(|d| {
                            let t = d.tunnel.clone()?;
                            Some(TunnelLine {
                                accepts: t.accepts,
                                name: d.label(),
                                state: t.state,
                                problem: t.problem,
                                link: t.link,
                                offers: t.offers,
                            })
                        })
                        .collect(),
                }),
            },
            Action::Pair { card } => {
                self.check_name();
                let work = self.pairing.clone();
                // 要生成密钥，不占用主循环。
                tokio::task::spawn_blocking(move || {
                    let _ = reply.send(match work.answer(*card) {
                        Some(card) => Reply::Paired { card: Box::new(card) },
                        None => Reply::Error { code: ErrorCode::Failed, message: "Pairing failed. / 配对没有成功。".into() },
                    });
                });
                return;
            }
            Action::Diagnose { device } => pick(&snapshot, device.as_deref()).and_then(|(id, name)| {
                let d = self
                    .engine
                    .diagnose(&id, Service::Screen, now())
                    .ok_or(Reply::Error { code: ErrorCode::NotFound, message: String::new() })?;
                let mut checks = vec![Check { label: lang.t(T::LocalNetwork).into(), ok: snapshot.access != Access::Denied, detail: None }];
                checks.extend(d.checks.iter().map(|c| Check {
                    label: lang.service(c.service).into(),
                    ok: c.ok == Some(true),
                    detail: (c.ok == Some(false)).then(|| {
                        let off = c.error == Some(vncue_core::model::ProbeError::Refused);
                        lang.failure(c.service, if off { FailReason::ServiceOff } else { FailReason::Silent })
                    }),
                }));
                target = self.engine.observed_screen(&id);
                let session = snapshot.devices.iter().find(|d| d.config.id == id).map(|d| d.session).unwrap_or_default();
                let reason = d.problem.map_or_else(|| lang.reason(d.reason).into(), |r| lang.failure(Service::Screen, r));
                Ok(Reply::Diagnosis { device: name, checks, reason, lang, session, media: None })
            }),
        };
        let mut result = result.unwrap_or_else(|e| e);
        if let Some(spot) = target {
            tokio::spawn(async move {
                if let Reply::Diagnosis { media, .. } = &mut result {
                    *media = vncue_macos::media::sample(&spot).await.map(Box::new);
                }
                let _ = reply.send(result);
            });
        } else {
            let _ = reply.send(result);
        }
    }

    fn finished(&mut self, request: u64, result: Result<Link, FailReason>) {
        let lang = self.engine.facts().lang;
        for PendingCli { id, name: device, service, reply } in self.requests.remove(&request).unwrap_or_default() {
            let _ = reply.send(match result {
                Ok(link) => Reply::HandedOff {
                    device,
                    link,
                    lang,
                    observed: service == Service::Screen && self.engine.observed_screen(&id).is_some(),
                },
                Err(reason) => {
                    let code = match reason {
                        FailReason::IdentityUnknown | FailReason::IdentityChanged => ErrorCode::NeedsIdentity,
                        FailReason::AppFailed => ErrorCode::Failed,
                        _ => ErrorCode::Unavailable,
                    };
                    Reply::Error { code, message: lang.failure(service, reason) }
                }
            });
        }
    }
}

/// 按名称找设备，不写名称时用默认设备。
fn pick(s: &Snapshot, query: Option<&str>) -> Result<(String, String), Reply> {
    let lang = s.facts.lang;
    if s.devices.is_empty() {
        return Err(Reply::Error { code: ErrorCode::NoDevice, message: lang.t(T::CliNoDevice).into() });
    }
    let saved: Vec<_> = s.devices.iter().map(|d| (d.label(), &d.config)).collect();
    let found = match query {
        None => saved.iter().filter(|(_, d)| Some(&d.id) == s.default_device.as_ref()).collect(),
        Some(q) => match_name(&saved, q),
    };
    match found.as_slice() {
        [(label, d)] => Ok((d.id.clone(), label.clone())),
        [] => Err(Reply::Error { code: ErrorCode::NotFound, message: lang.not_found(query.unwrap_or_default()) }),
        many => Err(Reply::Ambiguous { candidates: many.iter().map(|(label, _)| label.clone()).collect(), lang }),
    }
}
