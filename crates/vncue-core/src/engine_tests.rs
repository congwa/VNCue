//! 事件回放：用虚拟时钟和虚拟网络驱动状态机。

use super::*;
use crate::menu::{self, Entry, Item};
use crate::prefs::SettingChange;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[path = "engine_scenes.rs"]
mod scenes;

const USB: u32 = 4;
const WIFI: u32 = 1;
const TAIL: u32 = 9;

struct Sim {
    e: Engine,
    now: Millis,
    /// 每个地址的回应，缺省为超时。
    net: HashMap<(IpAddr, u16), Outcome>,
    pending: VecDeque<(Millis, Event)>,
    opened: Vec<String>,
    /// 最近一次打开前要关掉连着哪些地址的窗口。
    notices: Vec<Notice>,
    finished: Vec<(u64, Result<Link, FailReason>)>,
    copied: Vec<String>,
    shown: Vec<Page>,
    activated: usize,
    probes: usize,
    scans: usize,
    /// 每次读取指纹用的端口。
    ports: Vec<u16>,
    browses: usize,
    tail_reads: usize,
    withdrawn: Vec<String>,
    /// 读取 Tailscale 状态的结果，为空表示没有回应。
    tailnet: Option<TailnetState>,
    open_ok: bool,
    fingerprint: Option<String>,
    disk_ok: Arc<AtomicBool>,
    saved: Arc<Mutex<Vec<Prefs>>>,
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn iface(index: u32, name: &str, link: Link, addr: &str) -> Iface {
    Iface { index, name: name.into(), link, active: true, addrs: [ip(addr)].into() }
}

fn wifi() -> Iface {
    iface(WIFI, "en0", Link::Wifi, "192.168.1.10")
}

fn usb() -> Iface {
    iface(USB, "en4", Link::Usb, "169.254.1.1")
}

fn fp(c: &str) -> String {
    format!("SHA256:{}", c.repeat(43))
}

impl Sim {
    fn new(prefs: Prefs) -> Self {
        let disk_ok = Arc::new(AtomicBool::new(true));
        let saved = Arc::new(Mutex::new(vec![]));
        let (ok, log) = (disk_ok.clone(), saved.clone());
        let saver = move |p: &Prefs| {
            let good = ok.load(Ordering::Relaxed);
            if good {
                log.lock().unwrap().push(p.clone());
            }
            good
        };
        let e = Engine::new(prefs, "macbook.local", Box::new(saver));
        let mut sim = Sim {
            e,
            now: 1_000_000,
            net: HashMap::new(),
            pending: VecDeque::new(),
            opened: vec![],
            notices: vec![],
            finished: vec![],
            copied: vec![],
            shown: vec![],
            activated: 0,
            probes: 0,
            scans: 0,
            ports: vec![],
            browses: 0,
            tail_reads: 0,
            withdrawn: vec![],
            tailnet: None,
            open_ok: true,
            fingerprint: None,
            disk_ok,
            saved,
        };
        sim.e.start(sim.now);
        sim.drain();
        sim
    }

    /// 已收藏若干台设备，Wi-Fi 已连上。
    fn with_devices(names: &[&str]) -> Self {
        let mut prefs = Prefs::default();
        for (i, name) in names.iter().enumerate() {
            push_device(
                &mut prefs,
                Device { name: (*name).into(), hosts: vec![format!("mac{i}.local")], instance: Some((*name).into()), ..Default::default() },
            );
        }
        let mut sim = Sim::new(prefs);
        sim.ifaces(vec![wifi()]);
        sim
    }

    fn send(&mut self, event: Event) {
        self.e.handle(event, self.now);
        self.drain();
    }

    fn ifaces(&mut self, list: Vec<Iface>) {
        self.send(Event::Ifaces { ifaces: list });
    }

    fn drain(&mut self) {
        for effect in self.e.take_effects() {
            match effect {
                Effect::Probe { path, generation, verify } => {
                    self.probes += 1;
                    let outcome = self.net.get(&(path.addr, path.port)).copied().unwrap_or(Outcome::Err(ProbeError::Timeout));
                    let delay = match outcome {
                        Outcome::Ok { micros } => micros / 1000 + 1,
                        Outcome::Err(ProbeError::Timeout) => 1_500,
                        Outcome::Err(_) => 2,
                    };
                    self.pending.push_back((self.now + delay, Event::Probed { path, generation, verify, outcome }));
                }
                Effect::Open { request, url, .. } => {
                    self.opened.push(url);
                    self.pending.push_back((self.now + 50, Event::Opened { request, ok: self.open_ok }));
                }
                Effect::ScanFingerprint { device, spot, port } => {
                    self.scans += 1;
                    self.ports.push(port);
                    self.pending.push_back((self.now + 80, Event::Fingerprint { device, spot, fingerprint: self.fingerprint.clone() }));
                }
                Effect::Tunnel(TunnelEffect::Find { device, host, spot, proof, .. }) => {
                    let same = self.fingerprint.clone().map(|f| proof == Proof::Fingerprint(f));
                    let fingerprint = self.fingerprint.clone().filter(|_| same == Some(true));
                    let event = TunnelEvent::Checked { device, host, spot, same, fingerprint };
                    self.pending.push_back((self.now + 80, Event::Tunnel { event }));
                }
                Effect::RefreshTailnet => {
                    self.tail_reads += 1;
                    if let Some(state) = self.tailnet.clone() {
                        self.pending.push_back((self.now + 100, Event::Tailnet { state }));
                    }
                }
                Effect::Browse => self.browses += 1,
                Effect::Withdraw(id) => self.withdrawn.push(id),
                Effect::Notify(n) => self.notices.push(n),
                Effect::Finished { request, result } => self.finished.push((request, result)),
                Effect::Copy(text) => self.copied.push(text),
                Effect::Show { page, .. } => self.shown.push(page),
                Effect::Activate(_) | Effect::ActivateIfFrontmost => self.activated += 1,
                _ => {}
            }
        }
    }

    /// 推进虚拟时间，期间按到期顺序送达探测结果和定时器。
    fn run(&mut self, ms: Millis) {
        let end = self.now + ms;
        for _ in 0..100_000 {
            let next = self.pending.iter().enumerate().min_by_key(|(i, (at, _))| (*at, *i)).map(|(i, (at, _))| (i, *at));
            let wake = self.e.next_wake().map(|w| w.max(self.now + 1));
            match (next, wake) {
                (Some((i, at)), w) if at <= end && w.is_none_or(|w| at <= w) => {
                    self.now = self.now.max(at);
                    let (_, event) = self.pending.remove(i).unwrap();
                    self.send(event);
                }
                (_, Some(w)) if w <= end => {
                    self.now = w;
                    self.send(Event::Tick);
                }
                _ => {
                    self.now = end;
                    return;
                }
            }
        }
        panic!("定时器没有收敛");
    }

    fn found(&mut self, host: &str, instance: &str, ifindex: u32, addr: &str) {
        for service in Service::ALL {
            let key = RecordKey { service, instance: instance.into(), domain: "local.".into(), ifindex };
            let record = Record { key, host: format!("{host}."), port: service.default_port(), addrs: [ip(addr)].into(), generation: 0 };
            self.send(Event::Found { record });
        }
    }

    fn lost(&mut self, instance: &str, ifindex: u32) {
        for service in Service::ALL {
            self.send(Event::Lost { key: RecordKey { service, instance: instance.into(), domain: "local.".into(), ifindex } });
        }
    }

    fn reachable(&mut self, addr: &str, ms: u64) {
        for service in Service::ALL {
            self.net.insert((ip(addr), service.default_port()), Outcome::Ok { micros: ms * 1000 });
        }
    }

    fn unreachable(&mut self, addr: &str) {
        self.net.retain(|(a, _), _| *a != ip(addr));
    }

    /// 第 `i` 台设备在 Wi-Fi 上可用。
    fn on_wifi(&mut self, i: usize) {
        let addr = format!("192.168.1.{}", 20 + i);
        self.reachable(&addr, 40);
        let name = self.e.prefs().devices[i].name.clone();
        self.found(&format!("mac{i}.local"), &name, WIFI, &addr);
    }

    fn plug(&mut self) {
        self.ifaces(vec![wifi(), usb()]);
    }

    fn wire(&mut self, i: usize) {
        let addr = format!("169.254.2.{}", 1 + i);
        self.reachable(&addr, 1);
        let name = self.e.prefs().devices[i].name.clone();
        self.found(&format!("mac{i}.local"), &name, USB, &addr);
    }

    fn unplug(&mut self) {
        self.ifaces(vec![wifi()]);
    }

    fn cmd(&mut self, command: Command) -> Result<Ack, CommandError> {
        self.cmd_from(Source::Menu, command)
    }

    fn cmd_from(&mut self, source: Source, command: Command) -> Result<Ack, CommandError> {
        let r = self.e.command(source, command, self.now);
        self.drain();
        r
    }

    fn screen(&mut self, id: &str, via: Via) {
        self.cmd(Command::Connect { device: id.into(), service: Service::Screen, via }).unwrap();
    }

    fn snap(&self) -> Snapshot {
        self.e.snapshot(self.now)
    }

    fn dev(&self, id: &str) -> DeviceView {
        self.snap().devices.into_iter().find(|d| d.config.id == id).unwrap()
    }

    fn menu(&self) -> Vec<Entry> {
        menu::build(&self.snap())
    }

    fn labels(&self) -> Vec<String> {
        labels(&self.menu())
    }

    fn click(&mut self, label: &str) {
        let item = find(&self.menu(), label).unwrap_or_else(|| panic!("菜单里没有 {label}：{:?}", self.labels()));
        self.cmd(item.command.unwrap_or_else(|| panic!("{label} 不可点"))).unwrap();
    }

    fn observe(&mut self, addr: &str, ifindex: u32) {
        self.send(Event::Sessions {
            seen: vec![Seen { service: Service::Screen, remote: ip(addr), port: 5900, ifindex }],
            app_running: true,
        });
    }
}

fn labels(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) => Some(i.label.clone()),
            _ => None,
        })
        .collect()
}

fn find(entries: &[Entry], label: &str) -> Option<Item> {
    entries.iter().find_map(|e| match e {
        Entry::Item(i) if i.label == label => Some(i.clone()),
        Entry::Item(i) => find(&i.children, label),
        _ => None,
    })
}

fn one() -> Sim {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.on_wifi(0);
    s.run(2_000);
    s
}

// ---- 菜单状态表的十种情况 ----

#[test]
fn state_ready_opens_the_verified_address() {
    let mut s = one();
    let labels = s.labels();
    assert_eq!(labels, ["打开屏幕共享", "SSH 终端", "共享文件夹", "线路", "更多"]);
    s.click("打开屏幕共享");
    assert_eq!(s.snap().icon, Glyph::Opening);
    s.run(200);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
    assert_eq!(s.finished.last().unwrap().1, Ok(Link::Wifi));
}

#[test]
fn state_identifying_waits_for_the_wire_then_opens_once() {
    let mut s = one();
    s.plug();
    s.run(500);
    assert_eq!(s.labels()[..2], ["接好后自动打开", "现在用 Wi‑Fi"]);
    assert_eq!(s.snap().icon, Glyph::Identifying);
    s.click("接好后自动打开");
    s.run(1_000);
    assert!(s.opened.is_empty(), "不能抢先走 Wi-Fi");
    s.wire(0);
    s.run(1_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
    s.unplug();
    s.send(Event::Sessions { seen: vec![], app_running: false });
    s.run(15_000);
    s.plug();
    s.wire(0);
    s.run(20_000);
    assert_eq!(s.opened.len(), 1, "只等待这一次");
}

#[test]
fn state_identifying_can_choose_wifi_right_away() {
    let mut s = one();
    s.plug();
    s.run(500);
    s.click("现在用 Wi‑Fi");
    s.run(300);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

#[test]
fn state_live_returns_without_a_second_session() {
    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    s.observe("192.168.1.20", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
    s.run(60_000);
    s.click("查看屏幕共享");
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (1, 1));
}

#[test]
fn state_live_on_wifi_offers_the_wire() {
    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    s.plug();
    // 插线后马上会看一次会话。
    s.observe("192.168.1.20", WIFI);
    s.wire(0);
    s.run(3_000);
    assert_eq!(s.labels()[0], "查看屏幕共享");
    assert_eq!(s.notices.iter().map(|n| (n.title.as_str(), n.button.as_str())).collect::<Vec<_>>(), [("有线已接好", "查看屏幕共享")]);
    assert_eq!(s.opened.len(), 1, "由用户决定何时重连");
    s.click("查看屏幕共享");
    s.run(300);
    assert_eq!(s.activated, 1);
    assert_eq!(s.opened.len(), 1);
}

#[test]
fn switching_to_wired_keeps_windows_of_other_macs() {
    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    s.plug();
    s.wire(0);
    let seen = ["192.168.1.20", "192.168.1.99"].map(|a| Seen { service: Service::Screen, remote: ip(a), port: 5900, ifindex: WIFI });
    s.send(Event::Sessions { seen: seen.to_vec(), app_running: true });
    s.run(3_000);
    assert!(matches!(s.dev("d1").primary, Primary::Return));
}

#[test]
fn state_live_wire_pulled_recovers_original_first() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.notices.clear();
    s.click("打开屏幕共享");
    s.run(200);
    s.observe("169.254.2.1", USB);
    s.unplug();
    s.lost("我的 Mac mini", USB);
    s.run(1_000);
    assert!(s.notices.is_empty(), "短时断开先等恢复");
    s.run(2_000);
    assert_eq!(s.labels()[0], "恢复屏幕共享");
    assert_eq!(s.snap().icon, Glyph::Dropped);
    assert_eq!(s.notices.iter().map(|n| (n.title.as_str(), n.button.as_str())).collect::<Vec<_>>(), [("有线断开了", "恢复屏幕共享")]);
    assert_eq!(s.opened.len(), 1);
    s.click("恢复屏幕共享");
    s.run(300);
    assert_eq!(s.opened.len(), 1);
    no_sessions(&mut s, false);
    s.run(500);
    assert_eq!(s.opened.last().unwrap(), "vnc://192.168.1.20");
}

#[test]
fn state_wired_only_without_a_cable() {
    let mut s = one();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    assert_eq!(s.labels()[..2], ["插线后自动打开", "这次用 Wi‑Fi"]);
    s.click("这次用 Wi‑Fi");
    s.run(300);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
    assert_eq!(s.e.prefs().devices[0].route, Some(RoutePolicy::WiredOnly), "例外一次，不改设置");
}

#[test]
fn state_wired_only_can_wait_for_the_cable() {
    let mut s = one();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    s.click("插线后自动打开");
    s.run(120_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.labels()[0], "停止等待");
    s.plug();
    s.wire(0);
    s.run(2_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
}

#[test]
fn state_offline_offers_search_and_reason() {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.run(DISCOVER);
    assert_eq!(s.labels()[..2], ["重新查找", "查看原因…"]);
    assert_eq!(s.snap().icon, Glyph::Offline);
    s.click("查看原因…");
    assert_eq!(s.shown, [Page::Diagnose]);
}

#[test]
fn state_service_off_offers_retry_without_stale_address() {
    let mut s = one();
    s.net.insert((ip("192.168.1.20"), 5900), Outcome::Err(ProbeError::Refused));
    s.click("打开屏幕共享");
    s.run(500);
    assert_eq!(s.labels()[..2], ["再试一次", "查看原因…"]);
    assert_eq!(s.snap().icon, Glyph::Attention);
    assert_eq!(s.dev("d1").failure, Some(FailReason::ServiceOff));
    assert_eq!(s.notices.last().unwrap().title, "对方没有打开屏幕共享");
    assert!(s.cmd(Command::CopyAddress { device: "d1".into(), service: Service::Screen }).is_err());
    s.reachable("192.168.1.20", 40);
    s.click("再试一次");
    s.run(500);
    assert_eq!(s.opened.len(), 1);
}

#[test]
fn state_same_name_on_another_host_pauses_everything() {
    let mut s = Sim::with_devices(&["Mac mini"]);
    s.reachable("192.168.1.66", 5);
    s.found("other.local", "Mac mini (2)", WIFI, "192.168.1.66");
    s.run(1_000);
    assert_eq!(s.snap().icon, Glyph::Identifying, "自己的设备可能只是晚一点出现");
    s.run(DISCOVER);
    assert_eq!(s.labels()[0], "选是哪一台…");
    s.screen("d1", Via::Best);
    s.run(5_000);
    assert!(s.opened.is_empty());
    s.cmd(Command::ConfirmIdentity { device: "d1".into(), host: "other.local".into() }).unwrap();
    s.run(1_000);
    assert_eq!(s.labels()[0], "打开屏幕共享");
}

#[test]
fn state_window_failure_keeps_connecting_available() {
    let mut s = one();
    s.send(Event::Facts { facts: Box::new(Facts { window_failed: true, ..Default::default() }) });
    assert_eq!(s.labels()[..2], ["打开屏幕共享", "重新打开管理窗口"]);
}

// ---- 首次使用与权限 ----

#[test]
fn nothing_is_browsed_until_the_user_asks() {
    let mut e = Engine::new(Prefs::default(), "macbook.local", Box::new(|_| true));
    e.start(0);
    assert!(e.take_effects().is_empty());
    e.command(Source::Window, Command::StartSearch, 1).unwrap();
    assert!(e.take_effects().contains(&Effect::Browse));
}

#[test]
fn denied_access_points_to_system_settings() {
    let mut s = Sim::new(Prefs::default());
    s.cmd(Command::StartSearch).unwrap();
    s.send(Event::Access { access: Access::Denied });
    assert_eq!(s.labels(), ["去系统设置打开…", "设置…", "退出 VNCue"]);
    assert_eq!(s.snap().icon, Glyph::Attention);
}

#[test]
fn one_click_adds_and_opens_the_screen() {
    let mut s = Sim::new(Prefs::default());
    s.ifaces(vec![wifi()]);
    s.cmd(Command::StartSearch).unwrap();
    for (host, name, addr) in [
        ("a.local", "Mac mini", "192.168.1.20"),
        ("b.local", "书房 iMac", "192.168.1.21"),
        ("macbook.local", "我的 MacBook", "192.168.1.10"),
    ] {
        s.found(host, name, WIFI, addr);
        s.reachable(addr, 2);
    }
    let names: Vec<String> = s.snap().nearby.into_iter().map(|n| n.name).collect();
    assert_eq!(names, ["Mac mini", "书房 iMac"]);
    s.cmd(Command::AddDevice { host: "a.local".into() }).unwrap();
    s.run(5_000);
    assert_eq!(s.opened.len(), 1);
    let snap = s.snap();
    assert_eq!((snap.devices.len(), snap.default_device.as_deref(), snap.nearby.len()), (1, Some("d1"), 1));
    assert!(!snap.devices[0].config.auto_open);
    assert_eq!(s.cmd(Command::AddDevice { host: "gone.local".into() }), Err(CommandError::UnknownDevice));
    // 默认设备不因为又添加了一台而改变。
    s.cmd(Command::AddDevice { host: "b.local".into() }).unwrap();
    assert_eq!(s.snap().default_device.as_deref(), Some("d1"));
}

#[test]
fn the_first_mac_turns_on_launch_at_login_unless_the_user_decided() {
    let add = |h: &str| Command::AddManual { host: h.into(), name: String::new() };
    let mut s = Sim::new(Prefs::default());
    s.cmd(add("a.local")).unwrap();
    assert!(s.snap().settings.launch_at_login);
    // 之后关掉，移除后再添加也不会自己打开。
    s.cmd(Command::Change { change: SettingChange::LaunchAtLogin(false) }).unwrap();
    s.cmd(Command::Remove { device: "d1".into() }).unwrap();
    s.cmd(add("b.local")).unwrap();
    assert!(!s.snap().settings.launch_at_login);
}

#[test]
fn manual_hosts_are_checked_and_not_duplicated() {
    let mut s = Sim::new(Prefs::default());
    let add = |h: &str| Command::AddManual { host: h.into(), name: String::new() };
    assert_eq!(s.cmd(add("vnc://x")), Err(CommandError::Invalid { field: handoff::InvalidInput::Host }));
    s.cmd(add("mini.local")).unwrap();
    assert_eq!(s.cmd(add("Mini.local.")), Err(CommandError::AlreadyAdded));
}

const AT: &str = "192.168.1.20";

/// 附近有一台 Mac，广播里的主机名是 `mac0.local`。
fn nearby() -> Sim {
    let mut s = Sim::new(Prefs::default());
    s.ifaces(vec![wifi()]);
    s.reachable(AT, 40);
    s
}

fn by_ip(s: &mut Sim) -> Result<Ack, CommandError> {
    let r = s.cmd(Command::AddManual { host: AT.into(), name: String::new() });
    s.send(Event::HostAddrs { host: AT.into(), addrs: [(WIFI, ip(AT))].into() });
    r
}

fn hosts(s: &Sim) -> Vec<String> {
    s.e.prefs().devices[0].hosts.clone()
}

#[test]
fn a_nearby_mac_added_by_address_keeps_its_name_instead() {
    let mut s = nearby();
    s.found("mac0.local", "Mac mini", WIFI, AT);
    by_ip(&mut s).unwrap();
    let d = s.e.prefs().devices[0].clone();
    assert_eq!((d.name.as_str(), d.hosts, d.instance.as_deref()), ("Mac mini", vec!["mac0.local".into()], Some("Mac mini")));
    assert_eq!(by_ip(&mut s), Err(CommandError::AlreadyAdded));
    // 换了 IP，仍然连得上。
    s.run(5_000);
    s.lost("Mac mini", WIFI);
    s.unreachable(AT);
    s.reachable("192.168.1.99", 40);
    s.found("mac0.local", "Mac mini", WIFI, "192.168.1.99");
    s.run(HANDOFF_LIMIT + 5_000);
    s.screen("d1", Via::Best);
    s.run(3_000);
    assert_eq!(s.opened.last().unwrap(), "vnc://192.168.1.99");
}

#[test]
fn a_mac_added_by_address_learns_its_name_once_connected() {
    // 添加时还没找到，连上以后广播才到。
    let mut s = nearby();
    by_ip(&mut s).unwrap();
    s.run(3_000);
    assert_eq!((s.opened.len(), hosts(&s)), (1, vec![AT.to_string()]));
    s.found("mac0.local", "Mac mini", WIFI, AT);
    assert_eq!(hosts(&s), ["mac0.local"]);
    let d = &s.e.prefs().devices[0];
    assert_eq!((d.name.as_str(), d.rev), (AT, 0), "名称是用户的，也不影响正在编辑的内容");

    // 只是附近出现，没有连上过，不能认定是它。
    let mut s = nearby();
    s.unreachable(AT);
    by_ip(&mut s).unwrap();
    s.run(30_000);
    s.found("mac0.local", "Mac mini", WIFI, AT);
    s.run(5_000);
    assert!(s.opened.is_empty() && hosts(&s) == [AT]);
}

#[test]
fn an_address_that_could_be_two_macs_is_kept() {
    let mut s = nearby();
    s.found("mac0.local", "Mac mini", WIFI, AT);
    s.found("mac1.local", "Studio", WIFI, AT);
    by_ip(&mut s).unwrap();
    s.run(5_000);
    assert_eq!((s.opened.len(), hosts(&s)), (1, vec![AT.to_string()]));
}

#[test]
fn the_first_connection_saves_the_fingerprint() {
    let mut s = one();
    s.fingerprint = Some(fp("a"));
    s.run(5_000);
    assert_eq!(s.scans, 0, "没有连接时不读");
    s.screen("d1", Via::Best);
    s.run(3_000);
    let d = &s.e.prefs().devices[0];
    assert_eq!((d.ssh_fingerprint.clone(), d.rev, s.scans), (Some(fp("a")), 0, 1));
    assert_eq!(s.saved.lock().unwrap().last().unwrap().devices[0].ssh_fingerprint, Some(fp("a")), "重启后仍然有效");

    // 以后读到不同的，也不替换。
    s.fingerprint = Some(fp("b"));
    s.run(HANDOFF_LIMIT + 5_000);
    s.screen("d1", Via::Best);
    s.run(3_000);
    assert_eq!((s.e.prefs().devices[0].ssh_fingerprint.clone(), s.scans), (Some(fp("a")), 1));

    // 断开期间改成完全不同的名称，靠指纹认回。
    s.fingerprint = Some(fp("a"));
    s.run(HANDOFF_LIMIT + 5_000);
    s.lost("我的 Mac mini", WIFI);
    s.unreachable(AT);
    s.reachable("192.168.1.77", 40);
    s.found("studio.local", "Studio", WIFI, "192.168.1.77");
    s.run(30_000);
    assert_eq!(hosts(&s), ["studio.local"]);
    assert_eq!(s.dev("d1").config.name, "我的 Mac mini");
}

#[test]
fn a_fingerprint_that_cannot_be_read_or_saved_is_tried_next_time() {
    let mut s = one();
    let open = |s: &mut Sim| {
        s.run(HANDOFF_LIMIT + 5_000);
        s.screen("d1", Via::Best);
        s.run(3_000);
        s.e.prefs().devices[0].ssh_fingerprint.clone()
    };
    // 对方没打开远程登录，不影响打开屏幕共享。
    assert_eq!(open(&mut s), None);
    assert_eq!(s.opened.len(), 1);
    s.fingerprint = Some(fp("a"));
    s.disk_ok.store(false, Ordering::Relaxed);
    assert_eq!(open(&mut s), None);
    s.disk_ok.store(true, Ordering::Relaxed);
    assert_eq!(open(&mut s), Some(fp("a")));
}

#[test]
fn an_old_address_with_another_mac_behind_it_is_noticed() {
    // 只记了 IP，也保存过指纹。
    let start = |found: &str| {
        let mut prefs = Prefs::default();
        push_device(
            &mut prefs,
            Device { name: "Mac".into(), hosts: vec![AT.into()], ssh_fingerprint: Some(fp("a")), ..Default::default() },
        );
        let mut s = Sim::new(prefs);
        s.ifaces(vec![wifi()]);
        s.reachable(AT, 40);
        s.send(Event::HostAddrs { host: AT.into(), addrs: [(WIFI, ip(AT))].into() });
        s.found("mac0.local", "Mac mini", WIFI, AT);
        s.run(5_000);
        s.fingerprint = Some(fp(found));
        s.screen("d1", Via::Best);
        s.run(3_000);
        s
    };
    assert_eq!(hosts(&start("a")), ["mac0.local"], "核对一致才补主机名");
    let s = start("b");
    assert_eq!(hosts(&s), [AT]);
    assert_eq!(s.dev("d1").changed_fingerprint, Some(fp("b")));
}

#[test]
fn a_fingerprint_the_user_is_checking_is_left_to_the_user() {
    let mut s = one();
    s.fingerprint = Some(fp("a"));
    s.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    s.run(3_000);
    assert_eq!(s.e.prefs().devices[0].ssh_fingerprint, None);
}

#[test]
fn a_tailscale_node_is_matched_only_when_it_is_certain() {
    let node =
        |id: &str, name: &str, mine| TailnetNode { id: id.into(), name: name.into(), address: "100.64.0.9".into(), online: true, mine };
    let guess = |hosts: &[&str], nodes: Vec<TailnetNode>, off: bool| {
        let mut p = Prefs::default();
        for (i, h) in hosts.iter().enumerate() {
            p.devices.push(Device {
                id: format!("d{i}"),
                name: "Mac".into(),
                hosts: vec![(*h).into()],
                tailnet_off: off,
                ..Default::default()
            });
        }
        let mut s = Sim::new(p);
        s.send(Event::Tailnet { state: TailnetState::Running(nodes) });
        s.snap().devices[0].auto.tailnet.clone()
    };
    let one = || vec![node("n1", "mac-mini", true), node("n2", "studio", true)];
    assert_eq!(guess(&["Mac-mini.local"], one(), false).as_deref(), Some("mac-mini"));
    assert_eq!(guess(&["Mac-mini.local"], one(), true), None, "用户选了不用");
    assert_eq!(guess(&["192.168.1.5"], one(), false), None);
    assert_eq!(guess(&["mac-mini.local"], vec![node("n1", "mac-mini", false)], false), None, "别人的节点");
    assert_eq!(guess(&["mac-mini.local"], vec![node("n1", "mac-mini", true), node("n2", "mac-mini-1", true)], false), None, "两台同名");
    assert_eq!(guess(&["mac-mini.local", "mac-mini.lan"], one(), false), None, "两台设备都对得上");
}

// ---- 多台设备 ----

fn many(n: usize) -> Sim {
    let names: Vec<String> = (0..n).map(|i| format!("Mac {i}")).collect();
    let mut s = Sim::with_devices(&names.iter().map(String::as_str).collect::<Vec<_>>());
    for i in 0..n {
        s.on_wifi(i);
    }
    s.run(DISCOVER);
    s
}

#[test]
fn layout_follows_the_number_of_saved_devices() {
    assert!(many(1).labels().contains(&"线路".to_string()));
    for n in [2, 5] {
        let labels = many(n).labels();
        assert!(!labels.contains(&"线路".to_string()));
        assert_eq!(labels.len(), n + 3);
    }
    let six = many(6);
    let labels = six.labels();
    assert_eq!(labels[..5], ["Mac 0", "Mac 1", "Mac 2", "Mac 3", "全部 6 台"]);
    assert_eq!(find(&six.menu(), "全部 6 台").unwrap().children.len(), 6);
}

#[test]
fn nearby_devices_do_not_change_the_layout() {
    let mut s = one();
    s.found("new.local", "会议室 Mac mini", WIFI, "192.168.1.90");
    assert!(s.labels().contains(&"线路".to_string()));
    s.on_wifi(0);
    assert_eq!(s.snap().nearby.len(), 1);
}

#[test]
fn default_first_and_offline_last() {
    let mut s = many(3);
    s.cmd(Command::SetDefault { device: "d3".into() }).unwrap();
    assert_eq!(s.labels()[..3], ["Mac 2", "Mac 0", "Mac 1"]);
    s.lost("Mac 2", WIFI);
    assert_eq!(s.labels()[..3], ["Mac 0", "Mac 1", "Mac 2"]);
    assert!(!find(&s.menu(), "Mac 2").unwrap().enabled());
}

#[test]
fn clicking_a_row_opens_only_that_device() {
    let mut s = many(3);
    s.click("Mac 1");
    s.run(500);
    assert_eq!(s.opened, ["vnc://192.168.1.21"]);
    assert_eq!(s.dev("d1").session, SessionView::None);
}

#[test]
fn removing_down_to_one_restores_the_single_layout() {
    let mut s = many(2);
    s.cmd(Command::SetRoute { device: "d2".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    s.cmd(Command::Remove { device: "d1".into() }).unwrap();
    let snap = s.snap();
    assert_eq!(snap.default_device.as_deref(), Some("d2"));
    assert_eq!(snap.devices[0].policy, RoutePolicy::WiredOnly);
    assert!(s.labels().contains(&"线路".to_string()));
}

#[test]
fn icon_shows_another_device_working_then_returns() {
    let mut s = many(2);
    assert_eq!(s.snap().icon, Glyph::Wireless);
    s.screen("d2", Via::Best);
    assert_eq!(s.snap().icon, Glyph::Opening);
    s.run(500);
    assert_eq!(s.snap().icon, Glyph::Wireless);
}

#[test]
fn several_wires_ready_become_one_notice() {
    let mut s = many(2);
    s.plug();
    s.wire(0);
    s.wire(1);
    s.run(3_000);
    let titles: Vec<&str> = s.notices.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["2 台 Mac 已接好"]);
    assert_eq!(s.notices[0].button, "选一台");
}

// ---- 选路与网络变化 ----

#[test]
fn repeated_clicks_hand_off_once() {
    let mut s = one();
    for source in [Source::Menu, Source::Cli, Source::Window, Source::Shortcut] {
        s.cmd_from(source, Command::Connect { device: "d1".into(), service: Service::Screen, via: Via::Best }).unwrap();
    }
    s.run(1_000);
    assert_eq!(s.opened.len(), 1);
}

#[test]
fn moving_the_cable_never_reuses_the_old_address() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    for turn in 0..10u8 {
        s.unplug();
        s.unreachable("169.254.2.1");
        s.run(1_000);
        assert_eq!(s.dev("d1").link, Some(Link::Wifi));
        let (index, addr) = if turn % 2 == 0 { (5, format!("169.254.7.{turn}")) } else { (USB, format!("169.254.8.{turn}")) };
        s.ifaces(vec![wifi(), iface(index, "enX", Link::Usb, "169.254.1.1")]);
        s.reachable(&addr, 1);
        s.lost("我的 Mac mini", USB);
        s.lost("我的 Mac mini", 5);
        s.found("mac0.local", "我的 Mac mini", index, &addr);
        s.run(3_000);
        s.opened.clear();
        s.send(Event::Sessions { seen: vec![], app_running: false });
        s.run(11_000);
        s.send(Event::Sessions { seen: vec![], app_running: false });
        s.screen("d1", Via::Best);
        s.run(200);
        assert_eq!(s.opened, [format!("vnc://{addr}")]);
        s.unreachable(&addr);
    }
}

#[test]
fn late_probe_results_cannot_revive_an_old_link() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    let path = Path { service: Service::Screen, link: Link::Usb, ifindex: USB, addr: ip("169.254.2.1"), port: 5900 };
    let old = s.e.path_gen(&path);
    s.unplug();
    s.send(Event::Probed { path, generation: old, verify: false, outcome: Outcome::Ok { micros: 100 } });
    assert_eq!(s.dev("d1").link, Some(Link::Wifi));
}

#[test]
fn unplugging_drops_the_wire_immediately() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    assert_eq!(s.snap().icon, Glyph::Wired);
    s.unplug();
    assert_eq!(s.snap().icon, Glyph::Wireless);
}

#[test]
fn automatic_policy_can_use_direct_wifi_after_wired_priority() {
    let mut s = one();
    s.plug();
    s.run(500);
    s.click("接好后自动打开");
    s.run(6_000);
    assert!(s.opened.is_empty());
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

#[test]
fn wait_time_is_configurable() {
    let mut s = one();
    s.cmd(Command::Change { change: SettingChange::WiredWaitSecs(20) }).unwrap();
    s.plug();
    s.run(12_000);
    assert_eq!(s.labels()[0], "接好后自动打开");
    s.run(9_000);
    assert_eq!(s.labels()[0], "打开屏幕共享");
}

#[test]
fn a_pinned_link_never_switches_silently() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::Only(Link::Usb)) }).unwrap();
    s.unreachable("169.254.2.1");
    s.screen("d1", Via::Best);
    s.run(5_000);
    assert!(s.opened.is_empty());
    assert!(matches!(s.finished.last().unwrap().1, Err(FailReason::Silent)));
}

#[test]
fn verification_moves_on_to_the_next_link_when_automatic() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(9_000);
    s.unreachable("169.254.2.1");
    s.screen("d1", Via::Best);
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

#[test]
fn services_are_judged_separately() {
    let mut s = one();
    s.net.insert((ip("192.168.1.20"), 22), Outcome::Err(ProbeError::Refused));
    s.cmd(Command::Refresh).unwrap();
    s.run(1_000);
    s.cmd(Command::Watch { viewing: None, device: Some("d1".into()), service: Service::Ssh, nearby: false }).unwrap();
    let checks: Vec<Option<bool>> = s.snap().diagnosis.unwrap().checks.iter().map(|c| c.ok).collect();
    assert_eq!(checks, [Some(true), Some(false), Some(true)]);
    s.screen("d1", Via::Best);
    s.run(300);
    assert_eq!(s.opened.len(), 1);
}

#[test]
fn tailscale_is_only_a_fallback_and_never_with_wired_only() {
    let mut s = one();
    s.cmd(Command::SaveDevice {
        device: "d1".into(),
        base_rev: 0,
        draft: crate::prefs::DeviceDraft {
            name: "我的 Mac mini".into(),
            route: None,
            make_default: false,
            ssh_user: String::new(),
            ssh_port: None,
            share: String::new(),
            tailnet: Some(Tailnet::Node { id: "n1".into(), name: "mini".into() }),
            tailnet_off: false,
        },
    })
    .unwrap();
    s.reachable("100.64.0.9", 60);
    let tail = iface(TAIL, "utun4", Link::Tailscale, "100.64.0.1");
    s.ifaces(vec![wifi(), tail.clone()]);
    let nodes = vec![TailnetNode { id: "n1".into(), name: "mini".into(), address: "100.64.0.9".into(), online: true, mine: true }];
    s.send(Event::Tailnet { state: TailnetState::Running(nodes) });
    s.run(1_000);
    assert_eq!(s.dev("d1").link, Some(Link::Wifi));
    s.lost("我的 Mac mini", WIFI);
    assert_eq!(s.dev("d1").link, None);
    assert!(s.e.address("d1", Service::Screen, false, s.now).is_err());
    assert!(s.e.paths(s.e.device("d1").unwrap(), Service::Ssh).iter().any(|p| p.link == Link::Tailscale));
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    assert_eq!(s.dev("d1").link, None);
}

#[test]
fn scoped_ipv6_is_never_a_screen_address() {
    let mut s = Sim::with_devices(&["Mac mini"]);
    s.reachable("fe80::2", 1);
    s.found("mac0.local", "Mac mini", WIFI, "fe80::2");
    s.run(1_000);
    s.screen("d1", Via::Best);
    s.run(500);
    assert!(s.opened.is_empty());
    assert_ne!(s.dev("d1").failure, Some(FailReason::ManualOnly));
    assert!(s.cmd(Command::CopyAddress { device: "d1".into(), service: Service::Screen }).is_err());
    assert!(s.e.address("d1", Service::Screen, false, s.now).is_err());
    assert!(s.copied.is_empty());
}

// ---- 自动打开 ----

fn auto() -> Sim {
    let mut s = one();
    s.cmd(Command::SetAutoOpen { device: "d1".into(), on: true }).unwrap();
    s.fingerprint = Some(fp("a"));
    s.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    s.run(200);
    s.cmd(Command::TrustFingerprint { device: "d1".into(), fingerprint: fp("a") }).unwrap();
    s
}

#[test]
fn auto_open_runs_once_per_plug_when_trusted() {
    let mut s = auto();
    s.plug();
    s.wire(0);
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
    // 地址续租、用户关闭窗口都不算再次插线。
    s.send(Event::Sessions { seen: vec![], app_running: false });
    let mut renewed = usb();
    renewed.addrs.insert(ip("10.9.0.2"));
    s.ifaces(vec![wifi(), renewed]);
    s.run(40_000);
    assert_eq!(s.opened.len(), 1);
}

#[test]
fn auto_open_is_off_by_default() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.notices.last().unwrap().title, "我的 Mac mini 已接好");
}

#[test]
fn auto_open_without_trust_only_reminds() {
    let mut s = one();
    s.cmd(Command::SetAutoOpen { device: "d1".into(), on: true }).unwrap();
    assert!(s.dev("d1").auto_open_needs_trust);
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.notices.len(), 1);
}

#[test]
fn auto_open_stops_when_the_fingerprint_changed() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.dev("d1").failure, Some(FailReason::IdentityChanged));
    assert_eq!(s.e.prefs().devices[0].ssh_fingerprint, Some(fp("a")), "不自动替换");
}

#[test]
fn auto_open_skips_lock_screen_launch_and_wake() {
    let mut s = auto();
    s.send(Event::Locked { locked: true });
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty());

    let mut s = auto();
    s.send(Event::Woke);
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty(), "唤醒后出现的线不算插线");

    let prefs = auto().e.prefs().clone();
    let mut s = Sim::new(prefs);
    s.fingerprint = Some(fp("a"));
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert!(s.opened.is_empty(), "启动时已经插着的线不算插线");
}

#[test]
fn rapid_replugging_triggers_at_most_once() {
    let mut s = auto();
    for _ in 0..5 {
        s.plug();
        s.run(100);
        s.unplug();
        s.run(50);
    }
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert_eq!(s.opened.len(), 1);
}

// ---- 设置、草稿与资源 ----

#[test]
fn failed_saves_keep_the_confirmed_value() {
    let mut s = one();
    s.disk_ok.store(false, Ordering::Relaxed);
    let r = s.cmd(Command::Change { change: SettingChange::LaunchAtLogin(true) });
    assert_eq!(r, Err(CommandError::SaveFailed));
    assert!(!s.snap().settings.launch_at_login);
}

#[test]
fn stale_edits_report_the_conflict() {
    let mut s = one();
    let draft = crate::prefs::DeviceDraft {
        name: "工作室".into(),
        route: None,
        make_default: false,
        ssh_user: "me".into(),
        ssh_port: Some(2222),
        share: "公共".into(),
        tailnet: None,
        tailnet_off: false,
    };
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    let save = |rev| Command::SaveDevice { device: "d1".into(), base_rev: rev, draft: draft.clone() };
    let Err(CommandError::Conflict { current }) = s.cmd(save(0)) else { panic!("应报告冲突") };
    assert_eq!(current.route, Some(RoutePolicy::WiredOnly));
    s.cmd(save(1)).unwrap();
    assert_eq!(s.e.prefs().devices[0].name, "工作室");
}

#[test]
fn saving_other_fields_keeps_the_default_chosen_meanwhile() {
    let mut s = many(2);
    let draft = |make_default| crate::prefs::DeviceDraft {
        name: "工作室".into(),
        route: None,
        make_default,
        ssh_user: String::new(),
        ssh_port: None,
        share: String::new(),
        tailnet: None,
        tailnet_off: false,
    };
    // 打开默认设备的草稿后，在别处把另一台设为默认。
    s.cmd(Command::SetDefault { device: "d2".into() }).unwrap();
    s.cmd(Command::SaveDevice { device: "d1".into(), base_rev: 0, draft: draft(false) }).unwrap();
    assert_eq!(s.e.prefs().devices[0].name, "工作室");
    assert_eq!(s.e.default_device().as_deref(), Some("d2"));
    // 在草稿里明确打开了“设为默认”才改。
    s.cmd(Command::SaveDevice { device: "d1".into(), base_rev: 1, draft: draft(true) }).unwrap();
    assert_eq!(s.e.default_device().as_deref(), Some("d1"));
}

#[test]
fn reset_keeps_devices() {
    let mut s = one();
    s.cmd(Command::Change { change: SettingChange::IconAnimation(false) }).unwrap();
    s.cmd(Command::ResetSettings).unwrap();
    assert!(s.snap().settings.icon_animation);
    assert_eq!(s.snap().devices.len(), 1);
    assert_eq!(s.saved.lock().unwrap().len(), 2);
}

#[test]
fn removing_a_device_cleans_everything_about_it() {
    let mut s = auto();
    s.cmd(Command::Watch { viewing: None, device: Some("d1".into()), service: Service::Screen, nearby: false }).unwrap();
    s.run(3_000);
    s.cmd(Command::Remove { device: "d1".into() }).unwrap();
    assert!(s.e.sessions.is_empty() && s.e.current.is_empty() && s.e.trusted.is_empty() && s.e.history.is_empty());
    assert!(s.snap().diagnosis.is_none());
    s.run(1_000);
    assert!(s.e.health.is_empty());
}

#[test]
fn idle_makes_almost_no_requests() {
    let mut s = one();
    s.probes = 0;
    s.run(30 * 60_000);
    assert!(s.probes <= 9, "30 分钟内探测了 {} 次", s.probes);
}

#[test]
fn sampling_runs_only_while_someone_watches() {
    let mut s = one();
    s.cmd(Command::Watch { viewing: None, device: Some("d1".into()), service: Service::Screen, nearby: false }).unwrap();
    s.run(10_000);
    let points = s.snap().diagnosis.unwrap().points;
    assert!(points.len() >= 8, "{}", points.len());
    s.cmd(Command::Watch { viewing: None, device: None, service: Service::Screen, nearby: false }).unwrap();
    s.probes = 0;
    s.run(60_000);
    assert_eq!(s.probes, 0);
}

#[test]
fn chart_breaks_when_the_network_changes() {
    let mut s = one();
    s.cmd(Command::Watch { viewing: None, device: Some("d1".into()), service: Service::Screen, nearby: false }).unwrap();
    s.run(4_000);
    s.ifaces(vec![iface(WIFI, "en0", Link::Wifi, "192.168.1.11")]);
    s.run(4_000);
    let segments: BTreeSet<u64> = s.snap().diagnosis.unwrap().points.iter().map(|p| p.segment).collect();
    assert_eq!(segments.len(), 2);
}

#[test]
fn copy_only_terminal_never_opens_an_app() {
    let mut s = one();
    s.cmd(Command::Change { change: SettingChange::Terminal(Terminal::Copy) }).unwrap();
    s.cmd(Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }).unwrap();
    s.run(500);
    assert!(s.opened.is_empty());
    assert_eq!(s.copied, ["ssh 192.168.1.20"]);
}

#[test]
fn failed_launch_can_be_retried() {
    let mut s = one();
    s.open_ok = false;
    s.screen("d1", Via::Best);
    s.run(500);
    let n = s.notices.last().unwrap();
    assert_eq!((n.title.as_str(), n.button.as_str()), ("屏幕共享没有打开", "再试一次"));
    s.open_ok = true;
    s.cmd(n.command.clone()).unwrap();
    s.run(500);
    assert_eq!(s.opened.len(), 2);
}

#[test]
fn exported_report_reveals_nothing_personal() {
    let mut s = auto();
    s.cmd(Command::Watch { viewing: None, device: Some("d1".into()), service: Service::Screen, nearby: false }).unwrap();
    s.run(3_000);
    let text = crate::report::build(&s.snap(), "macOS 27.0 arm64", false);
    for secret in ["我的 Mac mini", "mac0", "192.168.1.20", "SHA256", "macbook"] {
        assert!(!text.contains(secret), "{secret}\n{text}");
    }
    assert!(text.contains("* Wi"));
    let full = crate::report::build(&s.snap(), "macOS 27.0 arm64", true);
    assert!(full.contains("我的 Mac mini") && full.contains("192.168.1.20") && !full.contains("SHA256"));
}

// ---- 请求必须有结果 ----

/// 点击后、复核结果返回前换了地址或刚唤醒，请求继续完成。
#[test]
fn a_network_change_while_verifying_does_not_strand_the_request() {
    for woke in [false, true] {
        let mut s = one();
        s.screen("d1", Via::Best);
        assert_eq!(s.snap().icon, Glyph::Opening);
        if woke {
            s.send(Event::Woke);
        } else {
            let mut w = wifi();
            w.addrs.insert(ip("192.168.1.11"));
            s.ifaces(vec![w]);
        }
        s.run(3_000);
        assert_eq!(s.opened, ["vnc://192.168.1.20"], "唤醒：{woke}");
        assert_eq!(s.finished, [(1, Ok(Link::Wifi))]);
    }
}

#[test]
fn a_network_that_keeps_changing_still_ends_in_time() {
    let mut s = one();
    s.screen("d1", Via::Best);
    for i in 0..200u8 {
        s.ifaces(vec![iface(WIFI, "en0", Link::Wifi, &format!("192.168.1.{}", 100 + i % 2))]);
        s.run(100);
    }
    assert_eq!(s.finished.len(), 1);
    assert!(s.finished[0].1.is_err() && s.opened.is_empty());
    s.run(2_000);
    s.screen("d1", Via::Best);
    s.run(500);
    assert_eq!(s.opened.len(), 1, "失败后可以再试");
}

#[test]
fn a_lost_probe_result_fails_instead_of_hanging() {
    let mut s = one();
    s.e.command(Source::Cli, Command::ConnectDefault, s.now).unwrap();
    s.e.take_effects(); // 丢掉复核请求，结果永远不会回来
    s.run(VERIFY_LIMIT);
    assert_eq!(s.finished, [(1, Err(FailReason::Silent))]);
}

#[test]
fn cancelling_and_removing_finish_the_request() {
    let mut s = one();
    s.screen("d1", Via::Best);
    s.cmd(Command::Cancel { device: "d1".into(), service: Service::Screen }).unwrap();
    s.run(1_000);
    assert_eq!((s.finished.clone(), s.opened.len()), (vec![(1, Err(FailReason::Canceled))], 0));

    for via in [Via::Best, Via::WhenWired] {
        let mut s = one();
        s.screen("d1", via);
        s.cmd(Command::Remove { device: "d1".into() }).unwrap();
        assert_eq!(s.finished, [(1, Err(FailReason::Canceled))], "{via:?}");
    }
}

/// 打乱事件顺序，每个请求都在时限内恰好结束一次。
#[test]
fn every_request_finishes_exactly_once_whatever_happens() {
    // 等有线、复核、启动三段时限之和，再留一点余量。
    const LIMIT: Millis = 8_000 + VERIFY_LIMIT + LAUNCH_LIMIT + 1_000;
    for seed in 0..300u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut roll = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let mut s = Sim::with_devices(&["Mac A", "Mac B"]);
        s.fingerprint = Some(fp("a"));
        // 请求编号 -> 开始时间。等插线的请求没有时限，单独记录。
        let mut open: BTreeMap<u64, (Millis, bool)> = BTreeMap::new();
        for _ in 0..60 {
            let i = roll(2) as usize;
            let device = format!("d{}", i + 1);
            match roll(16) {
                0 => s.plug(),
                1 => s.unplug(),
                2 => s.wire(i),
                3 => s.on_wifi(i),
                4 => s.lost(["Mac A", "Mac B"][i], [WIFI, USB][roll(2) as usize]),
                5 => s.send(Event::Woke),
                6 => {
                    let mut u = usb();
                    u.addrs.insert(ip(&format!("10.9.0.{}", 1 + roll(3))));
                    s.ifaces(vec![wifi(), u]);
                }
                7 => s.unreachable(&format!("{}.{}", ["192.168.1", "169.254.2"][roll(2) as usize], [20 + i, 1 + i][roll(2) as usize])),
                8 => s.cmd(Command::Refresh).map(|_| ()).unwrap(),
                9 => s.cmd(Command::Cancel { device, service: Service::Screen }).map(|_| ()).unwrap(),
                10 => s.send(Event::Sessions { seen: vec![], app_running: roll(2) == 0 }),
                11 => s.open_ok = roll(3) > 0,
                12 => s.ifaces(vec![]),
                _ => {
                    let via = [Via::Best, Via::Wired, Via::Once(Link::Wifi), Via::WhenWired][roll(4) as usize];
                    let service = Service::ALL[roll(3) as usize];
                    let Ok(Ack::Started(id)) = s.cmd(Command::Connect { device, service, via }) else { panic!("应接受请求") };
                    open.entry(id).or_insert((s.now, via == Via::WhenWired));
                }
            }
            s.run(roll(2_500));
            for (id, (at, forever)) in &open {
                let times = s.finished.iter().filter(|(f, _)| f == id).count();
                assert!(times == 1 || times == 0 && (*forever || s.now < at + LIMIT), "种子 {seed}，请求 {id} 结束了 {times} 次");
            }
        }
        s.run(LIMIT);
        for d in ["d1", "d2"] {
            s.cmd(Command::Remove { device: d.into() }).unwrap();
        }
        for id in open.keys() {
            assert_eq!(s.finished.iter().filter(|(f, _)| f == id).count(), 1, "种子 {seed}，请求 {id}");
        }
    }
}

// ---- 首轮发现 ----

#[test]
fn a_cold_start_waits_for_discovery_before_answering() {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    assert!(s.e.settling(s.now), "还没查完，不能报离线");
    assert_eq!(s.snap().icon, Glyph::Identifying);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(DISCOVER - 200);
    assert!(s.finished.is_empty());
    s.on_wifi(0);
    s.run(1_000);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

#[test]
fn a_cold_start_still_reports_a_missing_device_in_time() {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.run(DISCOVER);
    assert!(!s.e.settling(s.now));
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(DISCOVER + 2_000);
    assert_eq!(s.finished, [(1, Err(FailReason::NoRoute))]);
    assert_eq!(s.snap().icon, Glyph::Offline);
}

#[test]
fn without_a_network_the_answer_is_immediate() {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.ifaces(vec![]);
    assert!(!s.e.settling(s.now));
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    assert_eq!(s.finished, [(1, Err(FailReason::NoRoute))]);
}

#[test]
fn search_again_really_searches() {
    let mut s = Sim::with_devices(&["我的 Mac mini"]);
    s.run(10_000);
    assert_eq!((s.browses, s.snap().icon), (1, Glyph::Offline));
    for _ in 0..5 {
        s.cmd(Command::Refresh).unwrap();
        s.run(100);
    }
    assert_eq!(s.browses, 2, "连续点击只重建一次");
    assert_eq!(s.snap().icon, Glyph::Identifying);
    s.on_wifi(0);
    s.run(1_000);
    assert_eq!(s.labels()[0], "打开屏幕共享");
}

// ---- Tailscale 状态 ----

fn nodes(online: bool) -> TailnetState {
    TailnetState::Running(vec![TailnetNode { id: "n1".into(), name: "mini".into(), address: "100.64.0.9".into(), online, mine: true }])
}

/// 在外面，只有 Tailscale 可用。
fn away(state: Option<TailnetState>) -> Sim {
    let mut prefs = Prefs::default();
    push_device(
        &mut prefs,
        Device {
            name: "Mac mini".into(),
            hosts: vec!["mac0.local".into()],
            tailnet: Some(Tailnet::Node { id: "n1".into(), name: "mini".into() }),
            ..Default::default()
        },
    );
    let mut s = Sim::new(prefs);
    s.tailnet = state;
    s.reachable("100.64.0.9", 60);
    s.ifaces(vec![wifi(), iface(TAIL, "utun4", Link::Tailscale, "100.64.0.1")]);
    s
}

#[test]
fn the_tailnet_is_known_without_opening_the_menu() {
    let mut s = away(Some(nodes(true)));
    s.cmd_from(Source::Shortcut, Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }).unwrap();
    s.run(6_000);
    assert!(s.opened.iter().any(|url| url.starts_with("ssh://") && url.contains("100.64.0.9")));
    let reads = s.tail_reads;
    s.run(60 * 60_000);
    assert_eq!(s.tail_reads, reads, "空闲时不反复读取");
    s.send(Event::Woke);
    s.run(1_000);
    assert_eq!(s.tail_reads, reads + 1);
}

#[test]
fn a_stale_tailnet_state_is_read_again_before_connecting() {
    let mut s = away(Some(nodes(false)));
    s.run(6_000);
    assert_eq!(s.dev("d1").link, None);
    s.run(10 * 60_000);
    s.tailnet = Some(nodes(true));
    s.cmd_from(Source::Shortcut, Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }).unwrap();
    s.run(1_000);
    assert!(s.opened.iter().any(|url| url.starts_with("ssh://") && url.contains("100.64.0.9")));
}

#[test]
fn a_silent_tailnet_ends_in_time_and_is_left_alone_when_unused() {
    let mut s = away(None);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(8_000);
    assert_eq!(s.finished, [(1, Err(FailReason::NoRoute))]);
    let mut s = one();
    s.send(Event::MenuOpen { open: true });
    s.send(Event::Woke);
    s.run(5_000);
    assert_eq!(s.tail_reads, 0);
}

// ---- 指纹 ----

#[test]
fn swapping_the_machine_always_means_checking_again() {
    for lost_first in [true, false] {
        let mut s = auto();
        s.plug();
        s.wire(0);
        s.run(3_000);
        assert_eq!(s.opened.len(), 1);
        s.send(Event::Sessions { seen: vec![], app_running: false });
        s.run(HANDOFF_LIMIT);
        if lost_first {
            s.lost("我的 Mac mini", USB);
            s.unplug();
        } else {
            s.unplug();
            s.lost("我的 Mac mini", USB);
        }
        s.run(5_000);
        s.opened.clear();
        s.fingerprint = Some(fp("b"));
        s.plug();
        s.wire(0);
        s.run(5_000);
        assert!(s.opened.is_empty(), "记录先消失：{lost_first}");
        assert_eq!(s.dev("d1").failure, Some(FailReason::IdentityChanged));
    }
}

#[test]
fn auto_open_uses_exactly_the_checked_address() {
    let mut s = auto();
    let bridge = iface(7, "bridge0", Link::Thunderbolt, "169.254.9.1");
    s.reachable("169.254.9.2", 0);
    s.ifaces(vec![wifi(), bridge.clone()]);
    s.found("mac0.local", "我的 Mac mini", 7, "169.254.9.2");
    s.lost("我的 Mac mini", 7);
    s.run(PLUG_VALID);
    s.found("mac0.local", "我的 Mac mini", 7, "169.254.9.2");
    s.run(2_000);
    assert!(s.opened.is_empty());
    s.ifaces(vec![wifi(), bridge, usb()]);
    s.wire(0);
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"], "只核对过 USB，就只能用 USB");
}

#[test]
fn auto_open_never_falls_back_to_another_link() {
    let mut s = auto();
    s.plug();
    s.wire(0);
    // 正在核对指纹时，有线突然不通。
    while s.e.scanning.is_empty() {
        s.run(1);
    }
    s.unreachable("169.254.2.1");
    s.run(VERIFY_LIMIT);
    assert!(s.opened.is_empty());
    assert_eq!(s.finished.last().unwrap().1, Err(FailReason::Silent));
}

#[test]
fn auto_open_survives_an_address_change_while_opening() {
    let mut s = auto();
    s.plug();
    s.wire(0);
    for _ in 0..5_000 {
        if matches!(s.e.sessions.get(&("d1".to_string(), Service::Screen)), Some(Session::Verifying { .. })) {
            break;
        }
        s.run(1);
    }
    assert_eq!(s.snap().icon, Glyph::Opening);
    let scans = s.scans;
    let mut u = usb();
    u.addrs.insert(ip("10.9.0.2"));
    s.ifaces(vec![wifi(), u]);
    s.run(5_000);
    assert_eq!(s.scans, scans + 1, "换了地址要重新核对");
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
}

#[test]
fn a_changed_fingerprint_is_cleared_only_by_verifying_it() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.plug();
    s.wire(0);
    s.run(5_000);
    let d = s.dev("d1");
    assert_eq!((d.primary, d.changed_fingerprint), (Primary::VerifyIdentity, Some(fp("b"))));
    assert!(d.identity.is_empty() && d.services.is_empty());
    assert_eq!(s.labels()[0], "核对指纹…");
    assert_eq!(s.notices.iter().map(|n| (n.title.as_str(), n.button.as_str())).collect::<Vec<_>>(), [("我的 Mac mini 要处理", "查看")]);
    let confirm = Command::ConfirmIdentity { device: "d1".into(), host: "mac0.local".into() };
    assert_eq!(s.cmd(confirm), Err(CommandError::NotAllowed));
    s.screen("d1", Via::Best);
    s.run(1_000);
    assert!(s.opened.is_empty());
    // 核对的是读到新指纹的地址。
    s.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    assert!(s.e.scanning.iter().any(|(_, spot)| spot.addr == ip("169.254.2.1")));
    s.run(200);
    s.cmd(Command::TrustFingerprint { device: "d1".into(), fingerprint: fp("b") }).unwrap();
    assert_eq!(s.labels()[0], "打开屏幕共享");
    s.unplug();
    s.run(1_000);
    s.plug();
    s.run(5_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"], "重新插线不再报错");
}

#[test]
fn unreadable_fingerprints_are_retried_a_few_times_then_reported_once() {
    let mut s = auto();
    s.fingerprint = None;
    s.scans = 0;
    s.plug();
    s.wire(0);
    s.run(60_000);
    assert_eq!(s.scans, usize::from(SCAN_TRIES));
    assert!(s.opened.is_empty());
    assert_eq!(s.notices.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["我的 Mac mini 已接好，但没能核对指纹"]);

    let mut s = auto();
    s.fingerprint = None;
    s.plug();
    s.wire(0);
    s.run(1_500);
    s.fingerprint = Some(fp("a"));
    s.run(10_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"], "中途读到仍然自动打开");
}

// ---- 各服务与会话 ----

#[test]
fn ssh_stays_available_when_only_screen_sharing_is_off() {
    let mut s = one();
    s.net.insert((ip("192.168.1.20"), 5900), Outcome::Err(ProbeError::Refused));
    s.cmd(Command::Refresh).unwrap();
    s.run(1_000);
    let d = s.dev("d1");
    assert_eq!((d.link, d.failure), (None, Some(FailReason::ServiceOff)));
    assert!(d.services.contains(&Service::Ssh) && d.services.contains(&Service::Files));
    assert!(find(&s.menu(), "SSH 终端").unwrap().enabled());
    s.click("SSH 终端");
    s.run(500);
    assert_eq!(s.opened, ["ssh://192.168.1.20"]);
}

#[test]
fn an_expired_record_does_not_end_the_session() {
    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    s.observe("192.168.1.20", WIFI);
    s.lost("我的 Mac mini", WIFI);
    s.observe("192.168.1.20", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
    assert!(s.e.wants_observation(s.now));
    s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap();
    s.on_wifi(0);
    s.run(1_000);
    s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap();
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (1, 2));
    s.send(Event::Sessions { seen: vec![], app_running: true });
    assert_eq!(s.dev("d1").session, SessionView::None);
}

#[test]
fn a_cancelled_login_requires_confirmation_before_reopening() {
    let mut s = auto();
    s.click("打开屏幕共享");
    s.run(200);
    s.send(Event::Sessions { seen: vec![], app_running: true });
    s.run(HANDOFF_LIMIT / 2);
    assert_eq!(s.labels()[0], "查看屏幕共享", "可能还在输入密码");
    s.click("查看屏幕共享");
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (1, 1));
    s.run(HANDOFF_LIMIT);
    assert_eq!(s.dev("d1").failure, Some(FailReason::CheckWindow));
    s.opened.clear();
    s.plug();
    s.wire(0);
    s.run(5_000);
    assert!(s.opened.is_empty());
    s.click("已关闭原窗口，重新连接");
    s.run(500);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
}

#[test]
fn a_slow_login_is_recognised_again() {
    let mut s = auto();
    s.click("打开屏幕共享");
    s.run(HANDOFF_LIMIT + 1_000);
    s.plug();
    assert!(s.e.wants_observation(s.now), "插线时先看有没有正在用的会话");
    s.observe("192.168.1.20", WIFI);
    s.wire(0);
    s.run(5_000);
    assert_eq!(s.opened.len(), 1);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
}

// ---- 空闲与通知 ----

#[test]
fn services_that_are_off_are_not_polled_forever() {
    let mut s = one();
    for port in [22, 445] {
        s.net.insert((ip("192.168.1.20"), port), Outcome::Err(ProbeError::Refused));
    }
    s.cmd(Command::Refresh).unwrap();
    s.run(5_000);
    s.probes = 0;
    s.run(30 * 60_000);
    assert!(s.probes <= 12, "30 分钟内探测了 {} 次", s.probes);
    let ok = |s: &Sim| s.e.diagnose("d1", Service::Ssh, s.now).unwrap().checks[1].ok;
    assert_eq!(ok(&s), Some(false));
    // 打开菜单、对方重新登记服务时立即复测。
    s.probes = 0;
    s.send(Event::MenuOpen { open: true });
    assert!(s.probes >= 2);
    s.send(Event::MenuOpen { open: false });
    s.run(3_000);
    s.lost("我的 Mac mini", WIFI);
    s.on_wifi(0);
    s.run(500);
    assert_eq!(ok(&s), Some(true));
}

#[test]
fn notices_respect_the_chosen_route() {
    let mut s = one();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::Only(Link::Wifi)) }).unwrap();
    s.plug();
    s.wire(0);
    s.run(5_000);
    assert!(s.notices.is_empty());
    s.click("打开屏幕共享");
    s.run(200);
    s.observe("192.168.1.20", WIFI);
    s.unplug();
    s.plug();
    s.run(5_000);
    assert!(s.notices.is_empty(), "会话中也不建议改用有线");
}

#[test]
fn notices_are_withdrawn_when_they_no_longer_apply() {
    let ready = || {
        let mut s = one();
        s.plug();
        s.wire(0);
        s.run(5_000);
        assert_eq!(s.notices.len(), 1);
        assert!(s.withdrawn.is_empty());
        s
    };
    let mut s = ready();
    let mut u = usb();
    u.addrs.insert(ip("10.9.0.2"));
    s.ifaces(vec![wifi(), u]);
    s.run(3_000);
    assert!(s.withdrawn.is_empty(), "只是换了地址，提醒仍然有效");
    let open = s.notices[0].command.clone();
    s.unplug();
    assert_eq!(s.withdrawn, ["ready-d1"]);
    s.cmd_from(Source::Notification, open.clone()).unwrap();
    s.run(500);
    assert_eq!((s.opened.len(), s.shown.as_slice()), (0, &[Page::Device][..]), "过期的按钮只带用户去看现状");

    let mut s = ready();
    s.cmd_from(Source::Notification, open).unwrap();
    s.run(500);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
    assert_eq!(s.withdrawn, ["ready-d1"]);

    let mut s = ready();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::Only(Link::Wifi)) }).unwrap();
    assert_eq!(s.withdrawn, ["ready-d1"]);

    let mut s = one();
    s.open_ok = false;
    s.screen("d1", Via::Best);
    s.run(500);
    s.open_ok = true;
    s.screen("d1", Via::Best);
    assert_eq!(s.withdrawn, ["fail-d1"]);
}

// ---- 插线自动打开的边界 ----

fn key(id: &str) -> Key {
    (id.into(), Service::Screen)
}

/// 推进到自动打开正在复核的那一刻。
fn verifying() -> Sim {
    let mut s = auto();
    s.plug();
    s.wire(0);
    for _ in 0..5_000 {
        if matches!(s.e.sessions.get(&key("d1")), Some(Session::Verifying { .. })) {
            return s;
        }
        s.run(1);
    }
    panic!("没有开始自动打开");
}

/// 让正在进行的复核得到指定结果。
fn verified(s: &mut Sim, outcome: Outcome) {
    let Some(Session::Verifying { path, ticket: generation, .. }) = s.e.sessions.get(&key("d1")).cloned() else {
        panic!("没有在复核")
    };
    s.pending.clear();
    s.send(Event::Probed { path, generation, verify: true, outcome });
}

fn titles(s: &Sim) -> Vec<&str> {
    s.notices.iter().map(|n| n.title.as_str()).collect()
}

#[test]
fn a_slow_link_still_opens_by_itself() {
    for delay in [10_000, 16_000, 25_000, 28_500] {
        let mut s = auto();
        s.plug();
        s.run(delay);
        s.wire(0);
        s.run(10_000);
        assert_eq!(s.opened, ["vnc://169.254.2.1"], "{delay} 毫秒后才就绪");
        assert!(s.notices.is_empty());
    }
}

#[test]
fn an_unreadable_fingerprint_at_the_last_moment_is_still_reported() {
    let mut s = auto();
    s.fingerprint = None;
    s.plug();
    s.run(28_500);
    s.wire(0);
    s.run(60_000);
    assert!(s.opened.is_empty() && s.e.plugs.is_empty());
    assert_eq!(titles(&s), ["我的 Mac mini 已接好，但没能核对指纹"]);
}

#[test]
fn ipv4_arriving_late_still_opens_by_itself() {
    for late in [3_000, 9_000, 15_000] {
        let mut s = auto();
        let scans = s.scans;
        let mut u = usb();
        u.addrs = [ip("fe80::1")].into();
        s.reachable("fe80::2", 0);
        s.ifaces(vec![wifi(), u.clone()]);
        s.found("mac0.local", "我的 Mac mini", USB, "fe80::2");
        s.run(late);
        assert_eq!(s.scans, scans, "系统应用打不开的地址不用核对");
        // 不把无法交接的地址当作就绪。
        assert!(s.notices.is_empty());
        u.addrs.insert(ip("169.254.2.9"));
        s.ifaces(vec![wifi(), u]);
        s.wire(0);
        s.run(5_000);
        assert_eq!(s.opened, ["vnc://169.254.2.1"], "晚 {late} 毫秒");
        assert!(s.e.posted.is_empty() && s.notices.len() <= 1);
    }
}

#[test]
fn a_new_address_gets_its_own_attempts() {
    let mut s = auto();
    s.fingerprint = None;
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert_eq!(titles(&s), ["我的 Mac mini 已接好，但没能核对指纹"]);
    s.fingerprint = Some(fp("a"));
    let mut u = usb();
    u.addrs.insert(ip("10.9.0.2"));
    s.ifaces(vec![wifi(), u]);
    s.run(5_000);
    assert_eq!((s.opened.len(), s.notices.len()), (1, 1));
}

#[test]
fn a_click_takes_over_an_automatic_open() {
    // 有线突然不通：按用户的请求改走 Wi-Fi。
    let mut s = verifying();
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.unreachable("169.254.2.1");
    verified(&mut s, Outcome::Err(ProbeError::Timeout));
    s.run(3_000);
    assert_eq!((s.opened.clone(), s.finished.last().unwrap().1), (vec!["vnc://192.168.1.20".to_string()], Ok(Link::Wifi)));

    // 拔了线。
    let mut s = verifying();
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.unplug();
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);

    // 指定了别的线路，不再等有线。
    let mut s = verifying();
    s.screen("d1", Via::Once(Link::Wifi));
    s.run(3_000);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);

    // 没人点时仍然只用核对过的线路。
    let mut s = verifying();
    verified(&mut s, Outcome::Err(ProbeError::Timeout));
    s.run(3_000);
    assert!(s.opened.is_empty());
}

#[test]
fn an_automatic_open_rechecks_its_conditions() {
    let ok = Outcome::Ok { micros: 500 };
    let only = Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::Only(Link::Wifi)) };
    let off = Command::SetAutoOpen { device: "d1".into(), on: false };
    for (name, notices, change) in [("锁屏", 1, None), ("关闭", 1, Some(off)), ("改线路", 0, Some(only))] {
        let mut s = verifying();
        match change {
            Some(command) => _ = s.cmd(command).unwrap(),
            None => s.send(Event::Locked { locked: true }),
        }
        verified(&mut s, ok);
        s.run(5_000);
        assert!(s.opened.is_empty(), "{name}");
        assert_eq!(s.notices.len(), notices, "{name}：改为提醒");
    }
}

#[test]
fn replugging_waits_for_the_original_session() {
    let quit = |s: &mut Sim| s.send(Event::Sessions { seen: vec![], app_running: true });
    for (gap, index) in [(500, USB), (1_500, USB), (2_900, USB), (1_500, 8)] {
        let mut s = auto();
        s.plug();
        s.wire(0);
        s.run(3_000);
        s.observe("169.254.2.1", USB);
        s.unplug();
        for _ in 0..20 {
            s.run(3_000);
            quit(&mut s);
        }
        s.lost("我的 Mac mini", USB);
        s.opened.clear();
        // 换一个插口时接口编号会变。
        s.ifaces(vec![wifi(), iface(index, "en7", Link::Usb, "169.254.2.9")]);
        s.found("mac0.local", "我的 Mac mini", index, "169.254.2.1");
        s.run(gap);
        quit(&mut s);
        s.run(5_000);
        assert!(s.opened.is_empty(), "观察晚 {gap} 毫秒，接口 {index}");
        s.observe("169.254.2.1", index);
        assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Usb });
    }
}

#[test]
fn a_session_that_survives_a_short_unplug_is_left_alone() {
    let mut s = auto();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.observe("169.254.2.1", USB);
    s.unplug();
    s.run(5_000);
    s.plug();
    s.observe("169.254.2.1", USB);
    s.run(5_000);
    assert_eq!(s.opened.len(), 1);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Usb });
    assert!(s.withdrawn.contains(&"drop-d1".to_string()));
}

// ---- 断线提醒 ----

/// 正在用有线会话。
fn wired_session() -> Sim {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.screen("d1", Via::Best);
    s.run(500);
    s.observe("169.254.2.1", USB);
    s.notices.clear();
    s
}

#[test]
fn a_dead_connection_that_lingers_is_reported_once() {
    let mut s = wired_session();
    s.unplug();
    for _ in 0..10 {
        s.run(3_000);
        // 本机地址已经不在任何接口上，接口编号读作 0。
        let seen = vec![Seen { service: Service::Screen, remote: ip("169.254.2.1"), port: 5900, ifindex: 0 }];
        s.send(Event::Sessions { seen, app_running: true });
    }
    assert_eq!(titles(&s), ["有线断开了"]);
    assert_eq!(s.snap().icon, Glyph::Dropped);
}

#[test]
fn a_late_alternative_is_still_offered() {
    let mut s = wired_session();
    s.ifaces(vec![]);
    s.run(5_000);
    assert!(s.notices.is_empty());
    s.ifaces(vec![wifi()]);
    s.run(5_000);
    assert_eq!((s.notices.len(), s.notices[0].button.as_str()), (1, "恢复屏幕共享"));
}

#[test]
fn a_brief_address_gap_keeps_the_notice() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(5_000);
    assert_eq!(s.notices.len(), 1);
    let mut u = usb();
    u.addrs.clear();
    s.ifaces(vec![wifi(), u]);
    s.run(500);
    assert!(s.withdrawn.is_empty());
    s.unplug();
    assert_eq!(s.withdrawn, ["ready-d1"]);
}

// ---- 失败的说明 ----

#[test]
fn a_failure_stays_until_something_really_changes() {
    let failed = |via: Via| {
        let mut s = one();
        s.cmd_from(Source::Shortcut, Command::Connect { device: "d1".into(), service: Service::Screen, via }).unwrap();
        // 端口能连上，但对方不是屏幕共享。
        verified(&mut s, Outcome::Err(ProbeError::WrongService));
        assert_eq!(s.notices.len(), 1);
        s
    };
    let mut s = failed(Via::Best);
    s.send(Event::MenuOpen { open: true });
    s.run(FAIL_KEEP / 2);
    assert_eq!((s.dev("d1").failure, s.withdrawn.len()), (Some(FailReason::Silent), 0));
    s.run(FAIL_KEEP);
    assert_eq!((s.labels()[0].as_str(), s.withdrawn.as_slice()), ("打开屏幕共享", &["fail-d1".to_string()][..]));

    // 指定的线路失败，不因为别的线路正常就消失。
    let mut s = failed(Via::Once(Link::Wifi));
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert_eq!(s.dev("d1").failure, Some(FailReason::Silent));

    // 出现了新的线路。
    let mut s = failed(Via::Best);
    s.plug();
    s.wire(0);
    s.run(10_000);
    assert_eq!((s.dev("d1").failure, s.dev("d1").link), (None, Some(Link::Usb)));

    // 对方刚打开屏幕共享。
    let mut s = one();
    s.net.insert((ip("192.168.1.20"), 5900), Outcome::Err(ProbeError::Refused));
    s.screen("d1", Via::Best);
    s.run(5_000);
    assert_eq!(s.dev("d1").failure, Some(FailReason::ServiceOff));
    s.reachable("192.168.1.20", 40);
    s.send(Event::MenuOpen { open: true });
    s.run(5_000);
    assert_eq!(s.dev("d1").failure, None);
}

#[test]
fn the_window_can_tell_why_ssh_failed() {
    let mut s = one();
    s.net.insert((ip("192.168.1.20"), 22), Outcome::Err(ProbeError::Refused));
    s.cmd_from(Source::Window, Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }).unwrap();
    assert_eq!(s.dev("d1").opening, [Service::Ssh]);
    s.run(6_000);
    let d = s.dev("d1");
    assert_eq!(d.service_failure, Some(ServiceFailure { service: Service::Ssh, reason: FailReason::ServiceOff }));
    assert!(d.opening.is_empty() && s.notices.is_empty() && d.failure.is_none());
    s.run(FAIL_KEEP);
    assert_eq!(s.dev("d1").service_failure, None);
}

// ---- 指纹变化 ----

#[test]
fn a_changed_fingerprint_survives_a_restart() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.plug();
    s.wire(0);
    s.run(5_000);
    let rev = s.dev("d1").config.rev;
    let json = serde_json::to_string(s.e.prefs()).unwrap();
    let mut t = Sim::new(serde_json::from_str(&json).unwrap());
    t.reachable("192.168.1.20", 40);
    t.ifaces(vec![wifi()]);
    t.on_wifi(0);
    t.run(5_000);
    let d = t.dev("d1");
    assert_eq!((d.primary, d.changed_fingerprint, d.config.rev), (Primary::VerifyIdentity, Some(fp("b")), rev));
    t.screen("d1", Via::Best);
    t.run(1_000);
    assert!(t.opened.is_empty());
    // 核对后的结论也要保存。
    t.fingerprint = Some(fp("b"));
    t.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    t.run(200);
    t.cmd(Command::TrustFingerprint { device: "d1".into(), fingerprint: fp("b") }).unwrap();
    assert_eq!(t.e.prefs().devices[0].changed_fingerprint, None);
    assert_eq!(t.labels()[0], "打开屏幕共享");
}

#[test]
fn an_unsaved_change_still_blocks() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.disk_ok.store(false, Ordering::Relaxed);
    s.plug();
    s.wire(0);
    s.run(5_000);
    assert_eq!(s.dev("d1").primary, Primary::VerifyIdentity);
}

#[test]
fn the_old_fingerprint_on_another_route_is_pointed_out() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.plug();
    s.wire(0);
    s.run(5_000);
    let shown = |s: &Sim| match s.snap().fingerprint {
        Some(FingerprintView::Found { matches_saved, elsewhere, .. }) => (matches_saved, elsewhere),
        other => panic!("{other:?}"),
    };
    let scan = Command::ScanFingerprint { device: "d1".into() };
    s.cmd(scan.clone()).unwrap();
    s.run(200);
    assert_eq!(shown(&s), (Some(false), false));
    s.unplug();
    s.fingerprint = Some(fp("a"));
    s.cmd(scan).unwrap();
    s.run(200);
    assert_eq!(shown(&s), (Some(true), true), "窗口据此说明这不是原来那条线路");
    assert_eq!(s.dev("d1").primary, Primary::VerifyIdentity, "用户确认前仍然拦截");
}

// ---- 等待与检测频率 ----

#[test]
fn waiting_for_a_cable_does_not_poll_a_closed_service() {
    let mut s = one();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    s.screen("d1", Via::WhenWired);
    s.plug();
    s.wire(0);
    s.net.insert((ip("169.254.2.1"), 5900), Outcome::Err(ProbeError::Refused));
    s.run(60_000);
    s.probes = 0;
    s.run(30 * 60_000);
    assert!(s.probes <= 90, "30 分钟内探测了 {} 次", s.probes);
    s.reachable("169.254.2.1", 0);
    s.run(RETRY_DOWN + 2_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"], "对方打开服务后继续完成");
}

#[test]
fn a_mac_that_wakes_up_is_noticed_in_time() {
    for asleep in [2u64, 10, 60] {
        let mut s = one();
        s.unreachable("192.168.1.20");
        s.run((asleep + 12) * 60_000);
        assert_ne!(s.snap().icon, Glyph::Wireless);
        s.reachable("192.168.1.20", 40);
        s.run(RETRY_ASLEEP + 2_000);
        assert_eq!(s.snap().icon, Glyph::Wireless, "睡了 {asleep} 分钟");
    }
}

/// 正在用有线，合盖睡眠后线一直插着。
fn wired() -> Sim {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(60_000);
    assert_eq!(s.dev("d1").link, Some(Link::Usb));
    s
}

#[test]
fn waking_up_searches_again() {
    let mut s = wired();
    let browses = s.browses;
    s.send(Event::Woke);
    assert_eq!(s.browses, browses + 1);
    // 睡眠期间对方换了地址，旧记录随新一轮查找清掉。
    s.unreachable("169.254.2.1");
    s.reachable("169.254.2.7", 1);
    s.lost("我的 Mac mini", USB);
    s.found("mac0.local", "我的 Mac mini", USB, "169.254.2.7");
    s.run(2_000);
    assert_eq!(s.dev("d1").link, Some(Link::Usb));

    // 还没开始查找时，唤醒不会引出授权提示。
    let mut s = Sim::new(Prefs::default());
    s.send(Event::Woke);
    assert_eq!(s.browses, 0);
}

#[test]
fn a_wire_left_in_during_sleep_comes_back_quickly() {
    for down in [3_000, 8_000, 20_000] {
        let mut s = wired();
        let (opened, notices) = (s.opened.len(), s.notices.len());
        s.unreachable("169.254.2.1");
        s.send(Event::Woke);
        s.run(down);
        assert_ne!(s.dev("d1").link, Some(Link::Usb));
        s.reachable("169.254.2.1", 1);
        s.run(5_000);
        assert_eq!(s.dev("d1").link, Some(Link::Usb), "{down} 毫秒后线才恢复");
        assert_eq!((s.opened.len(), s.notices.len()), (opened, notices), "唤醒不算插线");
    }
    // 一直不通时，过了这段时间就恢复平时的间隔。
    let mut s = wired();
    s.unreachable("169.254.2.1");
    s.send(Event::Woke);
    s.run(WAKE_RECOVER + 5_000);
    let probes = s.probes;
    s.run(60_000);
    assert!(s.probes - probes <= 6, "{}", s.probes - probes);
}

#[test]
fn a_route_that_moves_back_to_the_wire_is_noticed() {
    let mut s = wired();
    s.send(Event::Woke);
    for service in Service::ALL {
        s.net.insert((ip("169.254.2.1"), service.default_port()), Outcome::Err(ProbeError::RouteMismatch));
    }
    s.run(WAKE_RECOVER + 60_000);
    assert_eq!(s.dev("d1").link, Some(Link::Wifi));
    // 接口和地址都没变，只有系统路由变了。
    s.reachable("169.254.2.1", 1);
    s.plug();
    s.run(1_000);
    assert_eq!(s.dev("d1").link, Some(Link::Usb));
}

#[test]
fn plugging_in_while_waiting_waits_the_full_time() {
    let mut s = Sim::with_devices(&["Mac mini"]);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(1_000);
    s.plug();
    s.on_wifi(0);
    s.run(6_000);
    assert!(s.finished.is_empty(), "还没等满 8 秒");
    s.wire(0);
    s.run(2_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);

    let mut s = Sim::with_devices(&["Mac mini"]);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(1_000);
    s.plug();
    s.run(9_000);
    assert!(s.finished.is_empty());
    s.run(20_100);
    assert_eq!(s.finished, [(1, Err(FailReason::WireTimeout))]);
}

#[test]
fn a_login_that_takes_minutes_is_recognised() {
    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    let running = |s: &mut Sim, app_running| s.send(Event::Sessions { seen: vec![], app_running });
    running(&mut s, true);
    s.run(3 * 60_000);
    assert!(s.e.wants_observation(s.now), "应用还开着，可能还在输入密码");
    s.observe("192.168.1.20", WIFI);
    s.screen("d1", Via::Best);
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (1, 1), "不重复打开");

    let mut s = one();
    s.click("打开屏幕共享");
    s.run(200);
    running(&mut s, true);
    s.run(3 * 60_000);
    running(&mut s, false);
    assert!(!s.e.wants_observation(s.now), "应用退出后不再观察");
}

#[test]
fn simultaneous_requests_share_one_result() {
    let mut s = one();
    let a = s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    let b = s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    assert_eq!(a, b, "运行时据此把结果发给每一个终端");
    s.run(500);
    assert_eq!((s.finished.len(), s.opened.len()), (1, 1));
}

// ---- 插线后晚一点才有结论 ----

/// 应用开着，看不到连接。
fn no_session(s: &mut Sim) {
    s.send(Event::Sessions { seen: vec![], app_running: true });
}

/// 每 3 秒看一次会话，与实际运行时相同。
fn watch(s: &mut Sim, ms: Millis) {
    for _ in 0..ms / 3_000 {
        no_session(s);
        s.run(3_000);
    }
}

#[test]
fn a_port_that_answers_late_still_opens_by_itself() {
    for late in [2_000, 7_000, 9_000, 12_000, 20_000, 25_000] {
        for error in [ProbeError::Timeout, ProbeError::Refused] {
            let mut s = auto();
            s.net.insert((ip("169.254.2.1"), 5900), Outcome::Err(error));
            s.plug();
            s.found("mac0.local", "我的 Mac mini", USB, "169.254.2.1");
            s.run(late);
            s.reachable("169.254.2.1", 0);
            s.run(6_000);
            assert_eq!(s.opened, ["vnc://169.254.2.1"], "{late} 毫秒后才回应，之前是 {error:?}");
        }
    }
}

#[test]
fn a_plug_without_an_answer_stops_being_tested_often() {
    let mut s = auto();
    s.unreachable("169.254.2.1");
    s.plug();
    s.found("mac0.local", "我的 Mac mini", USB, "169.254.2.1");
    s.run(PLUG_VALID + 5_000);
    s.probes = 0;
    s.run(10 * 60_000);
    assert!(s.probes <= 30, "10 分钟内探测了 {} 次", s.probes);
}

#[test]
fn plugging_in_after_tcp_loss_does_not_duplicate_windows() {
    let wireless = || {
        let mut s = auto();
        s.screen("d1", Via::Best);
        s.run(500);
        s
    };
    // 刚结束无线会话，还没来得及看到。
    for gap in [0, 500, 1_500, 2_900] {
        let mut s = wireless();
        s.observe("192.168.1.20", WIFI);
        s.opened.clear();
        s.plug();
        s.wire(0);
        s.run(gap);
        watch(&mut s, 30_000);
        assert!(s.opened.is_empty(), "{gap} 毫秒后才看到连接消失");
        assert!(s.e.posted.is_empty());
    }

    // 有线会话已经结束，拔下不到 2 秒又插回。
    let mut s = auto();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.observe("169.254.2.1", USB);
    s.opened.clear();
    s.unplug();
    s.run(1_000);
    s.plug();
    watch(&mut s, 15_000);
    assert!(s.opened.is_empty());

    // 插线后才自己打开又取消的，不再替用户打开。
    let mut s = one();
    s.cmd(Command::SetAutoOpen { device: "d1".into(), on: true }).unwrap();
    s.plug();
    s.wire(0);
    s.run(300);
    s.screen("d1", Via::Wired);
    s.run(1_500);
    let opened = s.opened.len();
    s.run(9_000);
    s.send(Event::Sessions { seen: vec![], app_running: false });
    s.run(15_000);
    assert_eq!((opened, s.opened.len()), (1, 1));
}

#[test]
fn plugging_in_after_a_cancelled_login_retracts_the_notice() {
    let start = || {
        let mut s = auto();
        s.screen("d1", Via::Best);
        s.run(500);
        no_session(&mut s);
        s
    };
    // 应用还开着，分不清是在登录还是已经取消，先提醒。
    let mut s = start();
    s.run(10_000);
    s.opened.clear();
    s.plug();
    s.wire(0);
    watch(&mut s, 120_000);
    assert_eq!((titles(&s), s.withdrawn.len(), s.opened.len()), (vec!["有线已接好"], 1, 0));
    s.cmd_from(Source::Notification, s.notices[0].command.clone()).unwrap();
    s.run(500);
    assert!(s.opened.is_empty(), "旧通知不能触发新交接");

    // 登录超时不代表窗口已关。
    let mut s = start();
    s.run(45_000);
    s.opened.clear();
    s.plug();
    s.wire(0);
    watch(&mut s, 30_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.withdrawn, ["ready-d1"]);

    // 登录成功后只提醒，不另开一个。
    let mut s = start();
    s.opened.clear();
    s.plug();
    s.wire(0);
    s.run(2_000);
    for _ in 0..30 {
        s.observe("192.168.1.20", WIFI);
        s.run(3_000);
    }
    assert_eq!((titles(&s), s.opened.len()), (vec!["有线已接好"], 0));
}

#[test]
fn unplugging_while_waiting_falls_back() {
    for out in [500, 2_000, 4_000, 6_000, 7_000] {
        let mut s = Sim::with_devices(&["Mac mini"]);
        s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
        s.run(1_000);
        s.plug();
        s.on_wifi(0);
        s.run(out);
        s.unplug();
        s.run(4_000);
        assert_eq!(
            (s.opened.as_slice(), s.finished.as_slice()),
            (&["vnc://192.168.1.20".to_string()][..], &[(1, Ok(Link::Wifi))][..]),
            "{out}"
        );
    }
    // 没插线的时候也一样：到点才测通的 Wi‑Fi 可以用。线还插着、没有接好时如实说明。
    let mut s = Sim::with_devices(&["Mac mini"]);
    s.cmd_from(Source::Cli, Command::ConnectDefault).unwrap();
    s.run(1_000);
    s.plug();
    s.on_wifi(0);
    s.run(12_000);
    assert_eq!(s.finished, [(1, Ok(Link::Wifi))]);
}

#[test]
fn ssh_uses_wifi_when_the_wire_is_ready_but_refuses_it() {
    for ready in [1_000, 5_500, 7_000] {
        let mut s = Sim::with_devices(&["Mac mini"]);
        s.cmd_from(Source::Cli, Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }).unwrap();
        s.run(1_000);
        s.plug();
        s.on_wifi(0);
        s.run(ready);
        s.wire(0);
        s.net.insert((ip("169.254.2.1"), 22), Outcome::Err(ProbeError::Refused));
        s.run(6_000);
        assert_eq!(s.finished, [(1, Ok(Link::Wifi))], "{ready}");
    }
}

// ---- 失败提示的内容和时长 ----

#[test]
fn a_wired_failure_is_not_blamed_on_the_cable() {
    for error in [ProbeError::Timeout, ProbeError::WrongService, ProbeError::RouteMismatch] {
        for limited in [false, true] {
            let mut s = one();
            if limited {
                s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
            }
            s.plug();
            s.wire(0);
            s.run(3_000);
            s.notices.clear();
            s.withdrawn.clear();
            s.screen("d1", Via::Wired);
            verified(&mut s, Outcome::Err(error));
            assert_eq!((s.finished.last().unwrap().1, titles(&s)), (Err(FailReason::Silent), vec!["对方没有回应"]));
            // 路由不符会立即判为不通，之后测通就是真的恢复了，不必留着。
            if error == ProbeError::RouteMismatch {
                continue;
            }
            s.run(FAIL_KEEP / 2);
            assert_eq!((s.dev("d1").failure, s.withdrawn.contains(&"fail-d1".to_string())), (Some(FailReason::Silent), false), "{error:?}");
            s.run(FAIL_KEEP);
            assert_eq!(s.dev("d1").failure, None);
        }
    }
    // 真的没插线时照旧。
    let mut s = one();
    s.screen("d1", Via::Wired);
    s.run(500);
    assert_eq!(s.finished, [(1, Err(FailReason::NeedsWire))]);
}

#[test]
fn a_wire_timeout_does_not_linger() {
    for service in Service::ALL {
        let mut s = one();
        // 接到扩展坞的网线，到不了对方。
        s.ifaces(vec![wifi(), iface(9, "en9", Link::Ethernet, "10.0.0.5")]);
        s.run(300);
        s.cmd_from(Source::Window, Command::Connect { device: "d1".into(), service, via: Via::Best }).unwrap();
        s.run(10_000);
        if service == Service::Screen {
            assert_eq!(s.finished, [(1, Ok(Link::Wifi))]);
            continue;
        }
        assert_eq!(s.finished, [(1, Err(FailReason::WireTimeout))]);
        let shown = |s: &Sim| s.dev("d1").failure.is_some() || s.dev("d1").service_failure.is_some();
        assert!(shown(&s));
        s.run(FAIL_KEEP);
        assert!(!shown(&s), "{service:?}");
        assert_eq!(s.dev("d1").primary, Primary::Open);
    }
}

#[test]
fn a_failed_one_time_route_returns_to_the_normal_menu() {
    let mut s = one();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    let before = s.labels();
    s.screen("d1", Via::Once(Link::Wifi));
    verified(&mut s, Outcome::Err(ProbeError::Timeout));
    s.run(FAIL_KEEP / 2);
    assert_eq!(s.labels()[0], "再试一次");
    s.run(FAIL_KEEP);
    assert_eq!(s.labels(), before);
}

#[test]
fn a_failed_switch_is_explained_while_the_old_session_goes_on() {
    let mut s = one();
    s.screen("d1", Via::Best);
    s.run(500);
    s.observe("192.168.1.20", WIFI);
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.screen("d1", Via::Wired);
    assert_eq!(s.dev("d1").failure, Some(FailReason::CheckWindow));
    assert_eq!(s.opened.len(), 1);
    s.observe("192.168.1.20", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
    // 换成了有线就不再提示。
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.screen("d1", Via::Wired);
    verified(&mut s, Outcome::Err(ProbeError::Timeout));
    s.observe("169.254.2.1", USB);
    assert_eq!(s.dev("d1").failure, None);
}

#[test]
fn the_latest_failure_is_the_one_shown() {
    let mut s = one();
    for port in [5900, 22] {
        s.net.insert((ip("192.168.1.20"), port), Outcome::Err(ProbeError::Refused));
    }
    let open = |s: &mut Sim, service| {
        s.cmd_from(Source::Window, Command::Connect { device: "d1".into(), service, via: Via::Best }).unwrap();
        s.run(6_000);
        s.dev("d1").service_failure.map(|f| f.service)
    };
    assert_eq!(open(&mut s, Service::Screen), None);
    assert_eq!(open(&mut s, Service::Ssh), Some(Service::Ssh), "窗口先显示刚失败的这项");
    assert_eq!(open(&mut s, Service::Screen), None);
    assert_eq!(s.dev("d1").failure, Some(FailReason::ServiceOff));
}

// ---- 请求合并、去重与指纹 ----

#[test]
fn a_wired_only_request_never_joins_a_wireless_one() {
    let wired = Command::Connect { device: "d1".into(), service: Service::Screen, via: Via::Wired };
    // 正在复核 Wi‑Fi。
    let mut s = one();
    s.cmd_from(Source::Window, Command::ConnectDefault).unwrap();
    s.cmd_from(Source::Cli, wired.clone()).unwrap();
    s.run(3_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.finished, [(1, Err(FailReason::Canceled)), (2, Err(FailReason::NeedsWire))]);

    // 已经交给系统应用。
    let mut s = one();
    s.cmd_from(Source::Window, Command::ConnectDefault).unwrap();
    verified(&mut s, Outcome::Ok { micros: 500 });
    s.finished.clear();
    s.cmd_from(Source::Cli, wired.clone()).unwrap();
    s.run(3_000);
    assert!(s.finished.contains(&(2, Err(FailReason::CheckWindow))));
    assert_eq!(s.opened.len(), 1);

    // 并入正在复核有线的请求后，失败也不改走 Wi‑Fi。
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    let a = s.cmd_from(Source::Window, Command::ConnectDefault).unwrap();
    let b = s.cmd_from(Source::Cli, wired).unwrap();
    assert_eq!(a, b);
    s.unreachable("169.254.2.1");
    verified(&mut s, Outcome::Err(ProbeError::Timeout));
    s.run(5_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.finished, [(1, Err(FailReason::Silent))]);
}

#[test]
fn two_cables_to_one_mac_count_once() {
    let bridge = || iface(8, "bridge0", Link::Usb, "169.254.8.1");
    for gap in [0, 5_000] {
        let mut s = one();
        for addr in ["169.254.2.1", "169.254.2.2"] {
            s.reachable(addr, 0);
        }
        s.plug();
        s.found("mac0.local", "我的 Mac mini", USB, "169.254.2.1");
        s.run(gap);
        s.ifaces(vec![wifi(), usb(), bridge()]);
        s.found("mac0.local", "我的 Mac mini", 8, "169.254.2.2");
        s.run(6_000);
        assert_eq!(titles(&s), ["我的 Mac mini 已接好"], "{gap}");
        // 拔掉一条，另一条还在。
        s.ifaces(vec![wifi(), bridge()]);
        s.run(1_000);
        assert!(s.withdrawn.is_empty());
        s.ifaces(vec![wifi()]);
        assert_eq!(s.withdrawn, ["ready-d1"]);
    }
}

#[test]
fn a_change_seen_elsewhere_stops_an_automatic_open() {
    let mut s = verifying();
    s.fingerprint = Some(fp("b"));
    let spot = Spot { ifindex: WIFI, generation: s.e.iface_gen.get(&WIFI).copied().unwrap_or(0), addr: ip("192.168.1.20") };
    s.e.scanning.insert(("d1".into(), spot.clone()));
    s.send(Event::Fingerprint { device: "d1".into(), spot, fingerprint: Some(fp("b")) });
    verified(&mut s, Outcome::Ok { micros: 500 });
    s.run(5_000);
    assert!(s.opened.is_empty());
    assert_eq!(titles(&s), ["我的 Mac mini 要处理"]);
}

#[test]
fn a_renamed_mac_with_a_changed_fingerprint_can_be_recovered() {
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.plug();
    s.wire(0);
    s.run(5_000);
    let json = serde_json::to_string(s.e.prefs()).unwrap();
    let mut t = Sim::new(serde_json::from_str(&json).unwrap());
    t.reachable("192.168.1.20", 40);
    t.ifaces(vec![wifi()]);
    t.found("renamed.local", "我的 Mac mini", WIFI, "192.168.1.20");
    t.run(10_000);
    assert_eq!(t.dev("d1").primary, Primary::PickIdentity);
    t.cmd(Command::ConfirmIdentity { device: "d1".into(), host: "renamed.local".into() }).unwrap();
    t.run(1_000);
    // 选好以后仍然拦截，核对指纹才恢复。
    assert_eq!(t.dev("d1").primary, Primary::VerifyIdentity);
    t.screen("d1", Via::Best);
    t.run(1_000);
    assert!(t.opened.is_empty());
    t.fingerprint = Some(fp("b"));
    t.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    t.run(200);
    t.cmd(Command::TrustFingerprint { device: "d1".into(), fingerprint: fp("b") }).unwrap();
    t.screen("d1", Via::Best);
    t.run(1_000);
    assert_eq!(t.opened, ["vnc://192.168.1.20"]);
}

#[test]
fn a_change_that_could_not_be_saved_is_saved_later() {
    let saved = |s: &Sim| s.e.prefs().devices[0].changed_fingerprint.as_ref().map(|c| c.fingerprint.clone());
    let mut s = auto();
    s.fingerprint = Some(fp("b"));
    s.disk_ok.store(false, Ordering::Relaxed);
    s.plug();
    s.wire(0);
    s.run(5_000);
    assert_eq!((s.dev("d1").primary, saved(&s)), (Primary::VerifyIdentity, None));
    s.disk_ok.store(true, Ordering::Relaxed);
    s.run(RESAVE);
    assert_eq!(saved(&s), Some(fp("b")));

    // 解除拦截时写入失败，也要补存，否则重启后又被拦下。
    s.disk_ok.store(false, Ordering::Relaxed);
    s.fingerprint = Some(fp("a"));
    s.cmd(Command::ScanFingerprint { device: "d1".into() }).unwrap();
    s.run(200);
    assert_eq!((s.dev("d1").changed_fingerprint, saved(&s)), (None, Some(fp("b"))));
    s.disk_ok.store(true, Ordering::Relaxed);
    s.run(RESAVE);
    assert_eq!(saved(&s), None);
}

// ---- 第四轮审查 ----

/// 正在用的会话，`addr` 是系统应用连接的地址。
fn look(s: &mut Sim, addr: &str, ifindex: u32, times: usize) {
    for _ in 0..times {
        s.observe(addr, ifindex);
        s.run(3_000);
    }
}

fn no_sessions(s: &mut Sim, app_running: bool) {
    s.send(Event::Sessions { seen: vec![], app_running });
}

#[test]
fn choosing_the_known_mac_stops_asking() {
    let mut s = Sim::with_devices(&["Mac mini"]);
    s.reachable("192.168.1.99", 10);
    s.found("other.local", "Mac mini", WIFI, "192.168.1.99");
    s.run(10_000);
    s.screen("d1", Via::Best);
    assert_eq!(s.dev("d1").identity.len(), 2);
    let before = s.e.prefs().devices[0].hosts.clone();
    s.cmd(Command::ConfirmIdentity { device: "d1".into(), host: "mac0.local".into() }).unwrap();
    s.run(2_000);
    let d = s.dev("d1");
    assert_eq!((d.identity.len(), d.failure), (0, Some(FailReason::NoRoute)), "不再询问，只是还没找到它");
    assert_eq!(s.snap().icon, Glyph::Offline);
    assert_eq!(s.e.prefs().devices[0].hosts, before);
    // 原来那台出现后照常使用，不会连到另一台。
    s.on_wifi(0);
    s.run(2_000);
    s.screen("d1", Via::Best);
    s.run(500);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

/// Wi-Fi 上同时公布 IPv4 和链路本地地址。
fn with_scoped_address() -> Sim {
    let mut s = auto();
    for service in Service::ALL {
        let key = RecordKey { service, instance: "我的 Mac mini".into(), domain: "local.".into(), ifindex: WIFI };
        let addrs = [ip("192.168.1.20"), ip("fe80::2")].into();
        s.send(Event::Found { record: Record { key, host: "mac0.local".into(), port: service.default_port(), addrs, generation: 0 } });
    }
    s.run(2_000);
    s
}

#[test]
fn a_session_on_a_scoped_address_counts_as_in_use() {
    let mut s = with_scoped_address();
    s.observe("fe80::2", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
    s.plug();
    s.observe("fe80::2", WIFI);
    s.wire(0);
    look(&mut s, "fe80::2", WIFI, 4);
    assert!(s.opened.is_empty(), "正在使用，不再自动打开一个");
    assert_eq!(s.labels()[0], "查看屏幕共享");
    // 自己选路时仍然不用这个地址。
    no_sessions(&mut s, false);
    s.unplug();
    s.run(2_000);
    s.screen("d1", Via::Best);
    s.run(500);
    assert_eq!(s.opened, ["vnc://192.168.1.20"]);
}

/// Wi-Fi 会话打开已久，插线后点“改用有线”。插线和交接都过去很久，不会因此继续查看。
fn switching_an_old_session() -> Sim {
    let mut s = one();
    s.screen("d1", Via::Best);
    s.run(500);
    look(&mut s, "192.168.1.20", WIFI, 220);
    s.plug();
    s.observe("192.168.1.20", WIFI);
    s.wire(0);
    look(&mut s, "192.168.1.20", WIFI, 15);
    s.opened.clear();
    s.screen("d1", Via::Wired);
    s
}

#[test]
fn a_failed_switch_does_not_forget_the_old_session() {
    let mut s = switching_an_old_session();
    assert!(s.e.wants_observation(s.now));
    assert_eq!(s.finished.last().unwrap().1, Err(FailReason::CheckWindow));
    s.observe("192.168.1.20", WIFI);
    s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap();
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (0, 2));
    no_sessions(&mut s, true);
    assert!(s.e.wants_observation(s.now));
    no_sessions(&mut s, false);
    assert!(!s.e.wants_observation(s.now));
}

#[test]
fn canceling_a_switch_does_not_forget_the_old_session() {
    let mut s = switching_an_old_session();
    // 请求还没有结果时看到的不算数。
    s.observe("192.168.1.20", WIFI);
    s.cmd(Command::Cancel { device: "d1".into(), service: Service::Screen }).unwrap();
    assert!(s.e.wants_observation(s.now));
    s.observe("192.168.1.20", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
}

#[test]
fn a_matching_session_is_brought_forward_instead_of_opened_twice() {
    for via in [Via::Best, Via::Wired, Via::WhenWired, Via::Once(Link::Usb)] {
        let mut s = one();
        s.plug();
        s.wire(0);
        s.run(3_000);
        s.screen("d1", via);
        s.run(500);
        s.observe("169.254.2.1", USB);
        s.screen("d1", via);
        s.run(1_000);
        assert_eq!((s.opened.len(), s.activated), (1, 1), "{via:?}");
        assert_eq!(s.finished.last().unwrap().1, Ok(Link::Usb));
        // 指定不同线路也不能自动退出或另开窗口。
        s.screen("d1", Via::Once(Link::Wifi));
        s.run(1_000);
        assert_eq!(s.opened.len(), 1);
        assert_eq!(s.finished.last().unwrap().1, Err(FailReason::CheckWindow));
    }
}

#[test]
fn a_session_missing_once_is_not_opened_again() {
    let mut s = one();
    s.screen("d1", Via::Best);
    s.run(500);
    look(&mut s, "192.168.1.20", WIFI, 3);
    // 用户关掉窗口后马上按快捷键。执行前先看一眼，见 `Command::opens_screen`。
    assert!(Command::ConnectDefault.opens_screen());
    assert!(Command::Connect { device: "d1".into(), service: Service::Screen, via: Via::Wired }.opens_screen());
    assert!(!Command::Connect { device: "d1".into(), service: Service::Ssh, via: Via::Best }.opens_screen());
    no_sessions(&mut s, true);
    s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap();
    s.run(500);
    assert_eq!((s.opened.len(), s.activated), (1, 0));
}

fn denied() -> Sim {
    let mut s = one();
    s.send(Event::Access { access: Access::Denied });
    s.run(60_000);
    s
}

#[test]
fn coming_back_to_the_window_retries_local_network_access() {
    // 仍然不允许：很快再次被拒绝，提示一直都在。
    let mut s = denied();
    let before = s.browses;
    s.run(60_000);
    assert_eq!(s.browses, before, "没有人看时不反复重试");
    s.send(Event::WindowFocused);
    assert_eq!((s.browses, s.snap().access), (before + 1, Access::Denied));
    s.run(100);
    s.send(Event::Access { access: Access::Denied });
    s.run(60_000);
    assert_eq!((s.browses, s.snap().access), (before + 1, Access::Denied));

    // 已经允许，也找到了设备。
    s.send(Event::WindowFocused);
    s.on_wifi(0);
    s.run(1_000);
    assert_eq!((s.snap().access, s.labels()[0].as_str()), (Access::Granted, "打开屏幕共享"));
    let settled = s.browses;
    s.send(Event::WindowFocused);
    assert_eq!(s.browses, settled, "正常时切换窗口不重新查找");
}

#[test]
fn allowed_access_is_noticed_even_when_no_mac_is_nearby() {
    for event in [Event::WindowFocused, Event::MenuOpen { open: true }] {
        let mut s = Sim::new(Prefs::default());
        s.ifaces(vec![wifi()]);
        s.cmd(Command::StartSearch).unwrap();
        s.send(Event::Access { access: Access::Denied });
        s.run(60_000);
        s.send(event);
        s.run(ACCESS_LIMIT - 1);
        assert_eq!(s.snap().access, Access::Denied, "还不确定时不闪动");
        s.run(1);
        assert_eq!((s.snap().access, s.snap().searching), (Access::Unknown, true));
        // 迟到的拒绝仍然算数。
        s.send(Event::Access { access: Access::Denied });
        assert_eq!(s.snap().icon, Glyph::Attention);
    }
}

#[test]
fn auto_open_reads_the_fingerprint_on_the_advertised_port() {
    let ssh = |s: &mut Sim, port| {
        let key = RecordKey { service: Service::Ssh, instance: "我的 Mac mini".into(), domain: "local.".into(), ifindex: USB };
        let record = Record { key, host: "mac0.local".into(), port, addrs: [ip("169.254.2.1")].into(), generation: 0 };
        s.send(Event::Found { record });
    };
    let mut s = auto();
    s.ports.clear();
    s.plug();
    s.wire(0);
    ssh(&mut s, 2222);
    s.run(3_000);
    assert_eq!((s.ports.as_slice(), s.opened.len()), (&[2222][..], 1));

    // 用户填的端口优先。
    let mut s = auto();
    s.e.prefs.devices[0].ssh_port = Some(2200);
    s.ports.clear();
    s.plug();
    s.wire(0);
    ssh(&mut s, 2222);
    s.run(3_000);
    assert_eq!(s.ports, [2200]);

    // 没有公布远程登录时用默认端口。
    let mut s = auto();
    s.ports.clear();
    s.plug();
    s.wire(0);
    s.send(Event::Lost {
        key: RecordKey { service: Service::Ssh, instance: "我的 Mac mini".into(), domain: "local.".into(), ifindex: USB },
    });
    s.run(3_000);
    assert_eq!(s.ports, [22]);
}

// ---- 第五轮审查 ----

#[test]
fn repeated_recovery_waits_for_original_connection_and_does_not_steal_focus() {
    let mut s = switching_an_old_session();
    no_sessions(&mut s, true);
    let a = s.cmd(Command::ConnectDefault).unwrap();
    s.run(19_000);
    let b = s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap();
    assert_eq!(a, b);
    let before = s.activated;
    s.observe("169.254.2.1", USB);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Usb });
    assert_eq!(s.activated, before);
    assert!(s.opened.is_empty());
}
#[test]
fn confirmation_is_ignored_if_the_original_window_has_recovered() {
    let mut s = switching_an_old_session();
    no_sessions(&mut s, true);
    s.screen("d1", Via::Best);
    s.run(RECOVERY_LIMIT + 1);
    let confirm = s.dev("d1").alternative.unwrap();
    s.observe("192.168.1.20", WIFI);
    s.cmd(confirm).unwrap();
    s.run(500);
    assert!(s.opened.is_empty());
    s.lost("我的 Mac mini", WIFI);
    s.observe("192.168.1.20", WIFI);
    assert_eq!(s.dev("d1").session, SessionView::Observed { link: Link::Wifi });
}
#[test]
fn canceling_recovery_does_not_grant_permission_to_reopen() {
    let mut s = switching_an_old_session();
    no_sessions(&mut s, true);
    s.screen("d1", Via::Best);
    s.cmd(Command::Cancel { device: "d1".into(), service: Service::Screen }).unwrap();
    s.unplug();
    s.run(10_000);
    s.plug();
    s.wire(0);
    watch(&mut s, 60_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.dev("d1").failure, Some(FailReason::CheckWindow));
    no_sessions(&mut s, false);
    assert_eq!(s.dev("d1").session, SessionView::None);
}

#[test]
fn a_failure_does_not_follow_the_user_to_another_network() {
    let failed = || {
        let mut s = one();
        s.unreachable("192.168.1.20");
        s.screen("d1", Via::Best);
        s.run(20_000);
        assert_eq!((s.snap().icon, s.dev("d1").primary), (Glyph::Attention, Primary::Retry));
        s
    };
    let mut s = failed();
    s.lost("我的 Mac mini", WIFI);
    s.ifaces(vec![]);
    s.run(FAIL_KEEP);
    assert_eq!((s.snap().icon, s.dev("d1").failure), (Glyph::Offline, Some(FailReason::NoRoute)));
    s.ifaces(vec![iface(WIFI, "en0", Link::Wifi, "10.0.0.5")]);
    s.run(10_000);
    assert_eq!((s.snap().icon, s.dev("d1").primary), (Glyph::Offline, Primary::Search));
    // 还在原来的网络，对方一直没有回应时照旧提示。
    let mut s = failed();
    s.run(30 * 60_000);
    assert_eq!((s.snap().icon, s.dev("d1").primary), (Glyph::Attention, Primary::Retry));
}

#[test]
fn a_dropped_session_lasts_until_the_app_quits() {
    let mut s = one();
    s.plug();
    s.wire(0);
    s.run(3_000);
    s.screen("d1", Via::Best);
    s.run(500);
    s.observe("169.254.2.1", USB);
    s.unplug();
    let still_open = |s: &mut Sim, ms: Millis| {
        for _ in 0..ms / 3_000 {
            no_sessions(s, true);
            s.run(3_000);
        }
    };
    still_open(&mut s, 900_000);
    assert_eq!((s.snap().icon, s.labels()[0].as_str()), (Glyph::Dropped, "恢复屏幕共享"));
    no_sessions(&mut s, false);
    assert_eq!((s.snap().icon, s.labels()[0].as_str()), (Glyph::Wireless, "打开屏幕共享"));
    assert!(!s.e.wants_observation(s.now), "不再持续查看");
}

#[test]
fn macs_with_the_same_name_can_be_told_apart() {
    let mut s = Sim::with_devices(&["Mac mini", "mac mini", "书房 iMac"]);
    for i in 0..3 {
        s.on_wifi(i);
    }
    s.run(3_000);
    assert_eq!(s.labels()[..3], ["Mac mini (mac0.local)", "mac mini (mac1.local)", "书房 iMac"]);
    let Some(ssh) = find(&s.menu(), "SSH 终端") else { panic!("没有 SSH 终端") };
    assert_eq!(labels(&ssh.children)[..2], ["Mac mini (mac0.local)", "mac mini (mac1.local)"]);
    assert!(menu::tooltip(&s.snap()).contains("mac0.local"));
    s.plug();
    s.wire(1);
    s.run(10_000);
    assert_eq!(titles(&s), ["mac mini (mac1.local) 已接好"]);
    // 改名后恢复原样，保存的名称从未改变。
    s.cmd(Command::Rename { device: "d2".into(), name: "工作室".into() }).unwrap();
    assert_eq!(s.labels()[..2], ["Mac mini", "工作室"]);
}

#[path = "engine_tunnel_tests.rs"]
mod tunnel;

#[test]
fn wired_recovery_ignores_scoped_address_and_hands_off_once_after_nineteen_seconds() {
    let mut s = auto();
    s.cmd(Command::SetRoute { device: "d1".into(), route: Some(RoutePolicy::WiredOnly) }).unwrap();
    s.plug();
    s.found("mac0.local", "我的 Mac mini", USB, "fe80::2");
    s.reachable("fe80::2", 4);
    s.run(3_000);
    let first = s.cmd(Command::ConnectDefault).unwrap();
    s.run(12_000);
    assert_eq!(s.cmd_from(Source::Shortcut, Command::ConnectDefault).unwrap(), first);
    assert!(s.finished.is_empty() && s.opened.is_empty() && s.notices.is_empty());
    s.run(4_000);
    s.wire(0);
    s.run(15_000);
    assert_eq!(s.opened, ["vnc://169.254.2.1"]);
    assert_eq!(s.finished, [(1, Ok(Link::Usb))]);
}

#[test]
fn stopped_or_expired_request_is_not_revived_by_same_plug() {
    for cancel in [true, false] {
        let mut s = auto();
        s.plug();
        s.screen("d1", Via::Wired);
        s.run(4_000);
        if cancel {
            s.cmd(Command::Cancel { device: "d1".into(), service: Service::Screen }).unwrap();
        } else {
            s.unplug();
            s.plug();
            s.run(26_100);
        }
        s.wire(0);
        s.run(8_000);
        assert_eq!(s.finished, [(1, Err(if cancel { FailReason::Canceled } else { FailReason::WireTimeout }))]);
        assert!(s.opened.is_empty());
    }
}

#[test]
fn canceled_verification_cannot_satisfy_another_request_on_the_same_interface() {
    let mut s = one();
    s.screen("d1", Via::Best);
    let Some(Session::Verifying { path, ticket, .. }) = s.e.sessions.get(&key("d1")).cloned() else { panic!() };
    s.cmd(Command::Cancel { device: "d1".into(), service: Service::Screen }).unwrap();
    s.screen("d1", Via::Best);
    s.send(Event::Probed { path, generation: ticket, verify: true, outcome: Outcome::Ok { micros: 1 } });
    assert!(s.opened.is_empty());
    s.send(Event::ObservationFailed);
    s.run(5_000);
    assert!(s.opened.is_empty());
    assert_eq!(s.dev("d1").failure, Some(FailReason::CheckWindow));
}

#[test]
fn local_and_indirect_targets_are_never_screen_handoffs() {
    let mut path = Path { link: Link::Usb, service: Service::Screen, addr: ip("169.254.1.2"), port: 5900, ifindex: USB };
    for addr in ["::", "0.0.0.0", "127.0.0.1", "::ffff:127.0.0.1", "::1", "fe80::2", "224.0.0.1", "ff02::1"] {
        path.addr = ip(addr);
        assert_eq!(handoff::url(&path, None, None), None);
    }
    path.addr = ip("2001:db8::2");
    assert_eq!(handoff::url(&path, None, None).as_deref(), Some("vnc://[2001:db8::2]"));
    for link in [Link::Tailscale, Link::Other] {
        path.link = link;
        assert_eq!(handoff::url(&path, None, None), None);
    }
}

// ---- 正在使用时的延迟，以及被控制 ----

/// 一次读数：谁在看这台 Mac，以及各处的耗时（微秒）。
fn live(s: &mut Sim, viewers: &[(&str, u32)], echoes: &[(&str, u32, u64)]) {
    let viewers = Some(viewers.iter().map(|(a, i)| Viewer { remote: ip(a), ifindex: *i }).collect());
    let echoes = echoes.iter().map(|(a, i, micros)| Echo { addr: ip(a), ifindex: *i, micros: *micros }).collect();
    s.send(Event::Live { viewers, echoes });
}

/// 连着 Wi-Fi 上的那台。
fn in_use() -> Sim {
    let mut s = one();
    s.observe("192.168.1.20", WIFI);
    s
}

fn row(s: &Sim, label: &str) -> (Option<String>, Option<String>) {
    let item = find(&s.menu(), label).unwrap_or_else(|| panic!("菜单里没有 {label}"));
    (item.badge, item.detail)
}

fn text(s: &str) -> Option<String> {
    Some(s.into())
}

#[test]
fn a_session_in_use_shows_its_link_and_live_latency() {
    let mut s = one();
    s.wire(0);
    s.plug();
    s.wire(0);
    s.run(3_000);
    assert_eq!((s.snap().icon, s.e.live_targets()), (Glyph::Wired, vec![]), "只是就绪，没有在用");
    s.observe("169.254.2.1", USB);
    assert_eq!((s.snap().icon, s.e.live_targets()), (Glyph::UsingWired, vec![(ip("169.254.2.1"), USB)]));
    live(&mut s, &[], &[("169.254.2.1", USB, 500)]);
    assert_eq!(s.snap().icon_latency_ms, Some(0.5));
    assert_eq!(row(&s, "查看屏幕共享").1, text("USB 直连 · 0.5 ms"));
    // 新的读数会反映出来，但不会一下跳过去。
    live(&mut s, &[], &[("169.254.2.1", USB, 900)]);
    assert_eq!(row(&s, "查看屏幕共享").1, text("USB 直连 · 0.7 ms"));
    let used = s.dev("d1").routes.into_iter().find(|r| r.in_use).unwrap();
    assert_eq!(used.latency_ms, Some(0.7), "线路菜单里是同一个数");
}

#[test]
fn several_devices_show_the_link_under_the_one_in_use() {
    let mut s = Sim::with_devices(&["客厅的 Mac mini", "书房的 MacBook Pro"]);
    s.on_wifi(0);
    s.on_wifi(1);
    s.run(2_000);
    s.observe("192.168.1.21", WIFI);
    live(&mut s, &[], &[("192.168.1.21", WIFI, 46_000)]);
    assert_eq!(row(&s, "书房的 MacBook Pro"), (text("使用中"), text("Wi‑Fi · 46 ms")));
    assert_eq!(row(&s, "客厅的 Mac mini").1, None);
    // 图标跟着正在用的那台，不是默认设备。
    let snap = s.snap();
    assert_eq!((snap.icon, snap.icon_latency_ms), (Glyph::UsingWireless, Some(46.0)));
    assert_eq!(menu::tooltip(&snap), "VNCue，书房的 MacBook Pro，使用中，Wi‑Fi");
}

#[test]
fn latency_that_stops_arriving_goes_back_to_the_last_test() {
    let mut s = in_use();
    let tested = s.dev("d1").latency_ms;
    live(&mut s, &[], &[("192.168.1.20", WIFI, 9_000)]);
    assert_eq!(s.dev("d1").latency_ms, Some(9.0));
    s.run(FRESH_ENOUGH);
    live(&mut s, &[], &[]);
    assert_eq!(s.dev("d1").latency_ms, tested);
}
const FRESH_ENOUGH: Millis = 11_000;

#[test]
fn being_controlled_is_shown_without_any_saved_mac() {
    let mut s = Sim::new(Prefs::default());
    s.ifaces(vec![wifi(), usb()]);
    live(&mut s, &[("192.168.1.24", WIFI)], &[]);
    let snap = s.snap();
    assert_eq!((snap.icon, snap.icon_latency_ms), (Glyph::WatchedWireless, None));
    assert_eq!(s.notices.last().unwrap().title, "192.168.1.24 正在通过 Wi‑Fi 控制这台 Mac");
    assert_eq!(row(&s, "192.168.1.24"), (text("控制中"), text("Wi‑Fi")));
    assert!(!s.e.may_ping(), "没有本地网络权限时不主动发包");
    live(&mut s, &[("192.168.1.24", WIFI)], &[("192.168.1.24", WIFI, 48_000)]);
    assert_eq!(row(&s, "192.168.1.24").1, text("Wi‑Fi · 48 ms"));
    assert_eq!(s.notices.len(), 1, "只在开始时通知一次");
    live(&mut s, &[], &[]);
    assert_eq!((s.snap().viewers, s.snap().icon), (vec![], Glyph::Offline));
    assert_eq!(s.withdrawn, ["watched-192.168.1.24"]);
}

#[test]
fn a_saved_mac_is_named_and_shown_first() {
    let mut s = in_use();
    live(&mut s, &[("192.168.1.20", WIFI)], &[("192.168.1.20", WIFI, 40_000)]);
    let entries = s.menu();
    assert!(matches!(&entries[0], Entry::Title(t) if t.label == "正在控制这台 Mac"));
    assert!(
        matches!(&entries[1], Entry::Item(i) if i.label == "我的 Mac mini" && i.command == s.notices.last().map(|n| n.command.clone()))
    );
    // 互相控制时，先告诉用户自己正在被控制。
    assert_eq!(s.snap().icon, Glyph::WatchedWireless);
    // 同一台从两条线路连着，只列一行，写更好的那条。
    s.plug();
    s.wire(0);
    live(&mut s, &[("192.168.1.20", WIFI), ("169.254.2.1", USB)], &[]);
    let viewers = s.snap().viewers;
    assert_eq!((viewers.len(), viewers[0].link), (1, Some(Link::Usb)));
}

#[test]
fn a_brief_interruption_does_not_notify_again() {
    let mut s = in_use();
    let watched = |s: &Sim| s.notices.iter().filter(|n| n.id.starts_with("watched")).count();
    let there = [("192.168.1.24", WIFI)];
    live(&mut s, &there, &[]);
    live(&mut s, &[], &[]);
    s.run(20_000);
    live(&mut s, &there, &[]);
    assert_eq!(watched(&s), 1);
    live(&mut s, &[], &[]);
    s.run(61_000);
    live(&mut s, &there, &[]);
    assert_eq!(watched(&s), 2, "隔了很久再连上是新的一次");
}

#[test]
fn a_viewer_through_a_tunnel_has_no_address_or_latency() {
    let mut s = in_use();
    live(&mut s, &[("127.0.0.1", 1)], &[("127.0.0.1", 1, 100)]);
    assert_eq!(row(&s, "经隧道连接的 Mac"), (text("控制中"), None));
    assert_eq!(s.snap().icon_latency_ms, None);
}

#[test]
fn a_failed_reading_is_not_taken_as_nobody() {
    let mut s = in_use();
    live(&mut s, &[("192.168.1.24", WIFI)], &[]);
    let miss = |s: &mut Sim| s.send(Event::Live { viewers: None, echoes: vec![] });
    miss(&mut s);
    miss(&mut s);
    assert_eq!(s.snap().viewers.len(), 1);
    miss(&mut s);
    assert!(s.snap().viewers.is_empty(), "一直读不到就不再声称有人在控制");
}
