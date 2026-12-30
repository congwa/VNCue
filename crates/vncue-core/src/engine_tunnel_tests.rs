//! 隧道和配对的事件回放。

use super::*;
use crate::command::TunnelCommand;
use crate::prefs::{AllowedPort, Tunnel};
use crate::tunnel::{DownReason, TunnelProblem, TunnelState};
use crate::tunnel_wire::{Card, Offer};

const ME: &str = "11111111111111111111111111111111";
const PEER: &str = "22222222222222222222222222222222";
const PAIR: &str = "33333333333333333333333333333333";
const MAC: &str = "192.168.1.20";

fn key() -> String {
    format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}", "a".repeat(43))
}

fn card() -> Card {
    Card {
        protocol: 1,
        pair: PAIR.into(),
        machine: PEER.into(),
        name: "Mac mini".into(),
        host: "mac0.local".into(),
        user: "me".into(),
        port: 22,
        key: key(),
        host_key: Some(key()),
    }
}

fn ssh_record() -> Record {
    Record {
        key: RecordKey { service: Service::Ssh, instance: "Mac mini".into(), domain: "local".into(), ifindex: WIFI },
        host: "mac0.local".into(),
        port: 22,
        addrs: [ip(MAC)].into(),
        generation: 0,
    }
}

/// 执行层：记下隧道动作，由测试决定何时有结果。
struct Rig {
    e: Engine,
    now: Millis,
    ssh_ok: bool,
    pending: Vec<(Millis, Event)>,
    acts: Vec<TunnelEffect>,
    notices: Vec<String>,
    finished: Vec<Result<Link, FailReason>>,
    /// 附近各台 Mac 的核对结果，没写的读不到。
    same: HashMap<String, bool>,
    checks: Vec<String>,
    /// 没有回应的地址。
    silent: Vec<IpAddr>,
}

impl Rig {
    fn new(prefs: Prefs) -> Self {
        let mut e = Engine::new(prefs, "macbook.local", Box::new(|_| true));
        e.start(1_000_000);
        let mut r = Rig {
            e,
            now: 1_000_000,
            ssh_ok: true,
            pending: vec![],
            acts: vec![],
            notices: vec![],
            finished: vec![],
            same: HashMap::new(),
            checks: vec![],
            silent: vec![],
        };
        r.send(Event::Ifaces { ifaces: vec![wifi()] });
        r.send(Event::Found { record: ssh_record() });
        r
    }

    fn unpaired() -> Self {
        let mut prefs = Prefs { machine: ME.into(), ..Default::default() };
        push_device(&mut prefs, Device { name: "Mac mini".into(), hosts: vec!["mac0.local".into()], ..Default::default() });
        Self::new(prefs)
    }

    fn paired() -> Self {
        let mut prefs = Prefs { machine: ME.into(), ..Default::default() };
        let tunnel = Tunnel { pair: PAIR.into(), peer: PEER.into(), user: "me".into(), host_key: Some(key()), ..Default::default() };
        push_device(
            &mut prefs,
            Device { name: "Mac mini".into(), hosts: vec!["mac0.local".into()], tunnel: Some(tunnel), ..Default::default() },
        );
        Self::new(prefs)
    }

    fn send(&mut self, event: Event) {
        self.e.handle(event, self.now);
        self.drain();
    }

    fn tunnel(&mut self, event: TunnelEvent) {
        self.send(Event::Tunnel { event });
    }

    fn run(&mut self, action: TunnelCommand) -> Result<Ack, CommandError> {
        let r = self.e.command(Source::Window, Command::Tunnel { action }, self.now);
        self.drain();
        r
    }

    fn drain(&mut self) {
        for effect in self.e.take_effects() {
            match effect {
                Effect::Probe { path, generation, verify } => {
                    let outcome = match path.service {
                        _ if self.silent.contains(&path.addr) => Outcome::Err(ProbeError::Timeout),
                        Service::Ssh if self.ssh_ok => Outcome::Ok { micros: 900 },
                        Service::Ssh => Outcome::Err(ProbeError::Refused),
                        _ => Outcome::Err(ProbeError::Timeout),
                    };
                    self.pending.push((self.now + 5, Event::Probed { path, generation, verify, outcome }));
                }
                Effect::Tunnel(TunnelEffect::Find { device, host, spot, .. }) => {
                    let same = self.same.get(&host).copied();
                    let fingerprint = (same == Some(true)).then(|| print("a"));
                    self.checks.push(host.clone());
                    let event = TunnelEvent::Checked { device, host, spot, same, fingerprint };
                    self.pending.push((self.now + 50, Event::Tunnel { event }));
                }
                Effect::Tunnel(t) => self.acts.push(t),
                Effect::Notify(n) => self.notices.push(n.id),
                Effect::Finished { result, .. } => self.finished.push(result),
                _ => {}
            }
        }
    }

    fn run_for(&mut self, ms: Millis) {
        let end = self.now + ms;
        loop {
            self.pending.sort_by_key(|(at, _)| *at);
            let event = self.pending.first().map(|(at, _)| *at);
            let next = [event, self.e.next_wake()].into_iter().flatten().min().filter(|at| *at <= end);
            let Some(at) = next else { break };
            self.now = self.now.max(at);
            if event == Some(at) {
                let (_, e) = self.pending.remove(0);
                self.send(e);
            } else {
                self.now += u64::from(at < self.now);
                self.send(Event::Tick);
            }
        }
        self.now = end;
    }

    fn dialed(&mut self) -> Option<u64> {
        let at = self.acts.iter().position(|a| matches!(a, TunnelEffect::Dial { .. }))?;
        match self.acts.remove(at) {
            TunnelEffect::Dial { conn, .. } => Some(conn),
            _ => None,
        }
    }

    fn connect(&mut self) -> u64 {
        self.run_for(1_000);
        let conn = self.dialed().expect("应该发起连接");
        self.tunnel(TunnelEvent::Up { conn, host_key: None });
        conn
    }

    fn device(&self) -> DeviceView {
        self.e.snapshot(self.now).devices.remove(0)
    }

    fn state(&self) -> TunnelState {
        self.device().tunnel.unwrap().state
    }

    fn offers(&mut self, conn: u64, ids: &[(&str, Option<Service>, u16)]) {
        let offers = ids.iter().map(|(id, service, _)| Offer { id: (*id).into(), service: *service, name: "x".into() }).collect();
        self.tunnel(TunnelEvent::Offers { conn, offers });
        let ports = ids.iter().map(|(id, _, port)| ((*id).to_string(), *port)).collect();
        self.tunnel(TunnelEvent::Entries { pair: PAIR.into(), ports });
    }

    fn local(&mut self, login: bool, ports: &[(u16, &str)]) {
        let ports = ports.iter().map(|(port, program)| LocalPort { port: *port, program: (*program).into(), web: None }).collect();
        self.tunnel(TunnelEvent::Local { local: LocalServices { login, ports, ..Default::default() } });
    }
}

#[test]
fn a_paired_mac_connects_by_itself_and_comes_back() {
    let mut r = Rig::paired();
    let conn = r.connect();
    assert_eq!(r.state(), TunnelState::Up);
    assert_eq!(r.device().tunnel.unwrap().link, Some(Link::Wifi));
    r.tunnel(TunnelEvent::Down { conn, reason: DownReason::Lost });
    assert_eq!(r.state(), TunnelState::Backoff);
    let conn = r.connect();
    // 唤醒后之前的连接不再可信，立即重建。
    r.acts.clear();
    r.send(Event::Woke);
    assert!(r.acts.contains(&TunnelEffect::Close { conn, drain: false }));
    r.send(Event::Found { record: ssh_record() });
    r.run_for(2_000);
    assert!(r.dialed().is_some());
}

#[test]
fn a_changed_host_key_waits_for_the_user() {
    let mut r = Rig::paired();
    r.run_for(1_000);
    let conn = r.dialed().unwrap();
    r.tunnel(TunnelEvent::Down { conn, reason: DownReason::HostKey });
    r.run_for(3_600_000);
    assert!(r.dialed().is_none());
    assert_eq!(r.device().tunnel.unwrap().problem, Some(TunnelProblem::HostKey));
    r.run(TunnelCommand::Retry { device: "d1".into() }).unwrap();
    assert!(r.dialed().is_some());
}

#[test]
fn remote_login_off_on_both_is_explained() {
    let mut r = Rig::paired();
    r.ssh_ok = false;
    r.run_for(10_000);
    assert!(r.dialed().is_none());
    assert_eq!(r.device().tunnel.unwrap().problem, Some(TunnelProblem::LoginOff));
    r.local(true, &[]);
    assert_eq!(r.state(), TunnelState::Waiting);
    // 对方连过来就能用。
    r.tunnel(TunnelEvent::Incoming { conn: 1 << 40, pair: PAIR.into() });
    assert!(r.acts.contains(&TunnelEffect::Accept { conn: 1 << 40, pair: PAIR.into(), peer: PEER.into() }));
    r.tunnel(TunnelEvent::Up { conn: 1 << 40, host_key: None });
    assert_eq!(r.state(), TunnelState::Up);
}

#[test]
fn strangers_and_switched_off_tunnels_are_refused() {
    let mut r = Rig::paired();
    r.tunnel(TunnelEvent::Incoming { conn: 1 << 40, pair: "4".repeat(32) });
    assert!(r.acts.contains(&TunnelEffect::Close { conn: 1 << 40, drain: false }));
    let conn = r.connect();
    r.run(TunnelCommand::Auto { device: "d1".into(), on: false }).unwrap();
    assert!(r.acts.contains(&TunnelEffect::Close { conn, drain: false }));
    r.tunnel(TunnelEvent::Incoming { conn: 2 << 40, pair: PAIR.into() });
    assert!(r.acts.contains(&TunnelEffect::Close { conn: 2 << 40, drain: false }));
    r.run_for(3_600_000);
    assert!(r.dialed().is_none());
    assert_eq!(r.state(), TunnelState::Off);
}

#[test]
fn entries_keep_their_ports_and_vanish_with_the_tunnel() {
    let mut r = Rig::paired();
    let conn = r.connect();
    r.offers(conn, &[("ssh", Some(Service::Ssh), 52001), ("port-3000", None, 52002)]);
    let rev = r.device().config.rev;
    assert_eq!(r.device().tunnel.unwrap().offers[1].address.as_deref(), Some("127.0.0.1:52002"));
    // 记住端口不算用户编辑。
    assert_eq!(rev, 0);
    r.acts.clear();
    r.tunnel(TunnelEvent::Down { conn, reason: DownReason::Lost });
    assert!(r.acts.contains(&TunnelEffect::Listen { pair: PAIR.into(), ports: vec![] }));
    assert_eq!(r.run(TunnelCommand::Open { device: "d1".into(), offer: "ssh".into() }), Err(CommandError::NoAddress));
    let conn = r.connect();
    r.acts.clear();
    r.tunnel(TunnelEvent::Offers { conn, offers: vec![Offer { id: "port-3000".into(), service: None, name: "node".into() }] });
    assert!(r.acts.contains(&TunnelEffect::Listen { pair: PAIR.into(), ports: vec![("port-3000".into(), Some(52002))] }));
}

#[test]
fn web_servers_are_shared_by_themselves_until_switched_off() {
    let mut r = Rig::paired();
    r.connect();
    let port = |port, program: &str, web: Option<&str>| LocalPort { port, program: program.into(), web: web.map(Into::into) };
    let ports = vec![port(3000, "node", Some("vite")), port(5432, "postgres", None)];
    r.tunnel(TunnelEvent::Local { local: LocalServices { ports, ..Default::default() } });
    let served = |r: &Rig| {
        r.acts.iter().rev().find_map(|a| match a {
            TunnelEffect::Serve { served, .. } => Some(served.iter().flatten().map(|s| s.offer.name.clone()).collect::<Vec<_>>()),
            _ => None,
        })
    };
    assert_eq!(served(&r).unwrap(), ["drop", "vite 3000"]);
    r.run(TunnelCommand::Web { device: "d1".into(), on: false }).unwrap();
    assert_eq!(served(&r).unwrap(), ["drop"]);
    // 总开关关着时，仍可以单独允许一个。
    r.run(TunnelCommand::Allow { device: "d1".into(), port: 3000, program: "node".into(), on: true }).unwrap();
    assert_eq!(served(&r).unwrap(), ["drop", "vite 3000"]);
}

#[test]
fn only_allowed_programs_are_shared() {
    let mut r = Rig::paired();
    r.connect();
    let served = |r: &mut Rig| {
        let last = r.acts.iter().rev().find_map(|a| match a {
            TunnelEffect::Serve { served, .. } => Some(served.iter().flatten().map(|s| s.offer.id.clone()).collect::<Vec<_>>()),
            _ => None,
        });
        r.acts.clear();
        last
    };
    r.local(true, &[(3000, "node"), (5432, "postgres")]);
    assert_eq!(served(&mut r).unwrap(), ["drop", "ssh"]);
    r.run(TunnelCommand::Allow { device: "d1".into(), port: 3000, program: "node".into(), on: true }).unwrap();
    assert_eq!(served(&mut r).unwrap(), ["drop", "ssh", "port-3000"]);
    r.run(TunnelCommand::Share { device: "d1".into(), service: Service::Ssh, on: false }).unwrap();
    assert_eq!(served(&mut r).unwrap(), ["drop", "port-3000"]);
    r.run(TunnelCommand::Receive { device: "d1".into(), on: false }).unwrap();
    assert_eq!(served(&mut r).unwrap(), ["port-3000"]);
    // 停止后消失，换成别的程序时提醒一次，不开放。
    r.local(true, &[]);
    assert!(served(&mut r).unwrap().is_empty() && r.notices.is_empty());
    r.local(true, &[(3000, "nc")]);
    r.local(true, &[(3000, "nc"), (4000, "x")]);
    assert_eq!((served(&mut r), r.notices.as_slice()), (None, &["port-d1-3000".to_string()][..]));
}

#[test]
fn a_service_opens_through_the_tunnel_only_without_a_direct_route() {
    let mut r = Rig::paired();
    let conn = r.connect();
    r.offers(conn, &[("screen", Some(Service::Screen), 52001), ("ssh", Some(Service::Ssh), 52002)]);
    r.run_for(5_000);
    r.acts.clear();
    let open = |r: &mut Rig, service, via| {
        r.e.command(Source::Window, Command::Connect { device: "d1".into(), service, via }, r.now).unwrap();
        r.drain();
        r.run_for(15_000);
        let hit = r.acts.iter().find_map(|a| match a {
            TunnelEffect::Open { url, .. } => Some(url.clone()),
            _ => None,
        });
        r.acts.clear();
        hit
    };
    assert_eq!(open(&mut r, Service::Ssh, Via::Best), None);
    assert_eq!(open(&mut r, Service::Screen, Via::Best), None);
    assert!(r.finished.last().unwrap().is_err());
    assert!(!r.device().tunnel.unwrap().offers.iter().any(|o| o.service == Some(Service::Screen)));
    // 指定了线路就不绕路。
    assert_eq!(open(&mut r, Service::Screen, Via::Wired), None);
}

#[test]
fn pairing_takes_effect_only_after_the_tunnel_works() {
    let mut r = Rig::unpaired();
    r.run_for(1_000);
    r.run(TunnelCommand::Pair { device: "d1".into(), user: None }).unwrap();
    assert!(matches!(r.acts.last(), Some(TunnelEffect::Pair { host, .. }) if host == "mac0.local"));
    r.tunnel(TunnelEvent::PairStep { device: "d1".into(), step: PairStep::Exchanging });
    r.tunnel(TunnelEvent::Trial { device: Some("d1".into()), card: card() });
    assert!(r.e.pairs().len() == 1 && !r.e.is_paired("d1"));
    let conn = r.dialed().expect("发起配对的一方马上连接");
    r.tunnel(TunnelEvent::Up { conn, host_key: None });
    let d = r.device();
    assert_eq!((r.e.prefs().devices[0].tunnel.as_ref().unwrap().peer.as_str(), d.pairing), (PEER, None));
    assert_eq!(r.state(), TunnelState::Up);
}

#[test]
fn pairing_trusts_the_key_and_opens_automatically_on_the_asking_side() {
    for mine in [true, false] {
        let mut r = Rig::unpaired();
        r.run_for(1_000);
        if mine {
            r.run(TunnelCommand::Pair { device: "d1".into(), user: None }).unwrap();
        }
        r.tunnel(TunnelEvent::Trial { device: mine.then(|| "d1".into()), card: card() });
        let conn = if mine { r.dialed().unwrap() } else { 1 << 40 };
        if !mine {
            r.tunnel(TunnelEvent::Incoming { conn, pair: PAIR.into() });
        }
        r.tunnel(TunnelEvent::Up { conn, host_key: None });
        let d = r.device();
        assert_eq!(d.config.auto_open, mine, "被配对的一方不自动打开");
        assert!(d.config.ssh_fingerprint.is_some() && !d.auto_open_needs_trust);
        assert_eq!(d.auto.user.as_deref(), Some("me"));
        // 再次配对不改用户关掉的开关。
        if mine {
            r.e.command(Source::Window, Command::SetAutoOpen { device: "d1".into(), on: false }, r.now).unwrap();
            r.run(TunnelCommand::Pair { device: "d1".into(), user: None }).unwrap();
            r.acts.clear();
            r.tunnel(TunnelEvent::Trial { device: Some("d1".into()), card: Card { pair: "5".repeat(32), ..card() } });
            let conn = r.dialed().unwrap();
            r.tunnel(TunnelEvent::Up { conn, host_key: None });
            assert!(!r.device().config.auto_open);
        }
    }
}

#[test]
fn pairing_waits_for_remote_login_and_goes_on_by_itself() {
    let asked = |r: &Rig| r.acts.iter().filter(|a| matches!(a, TunnelEffect::Pair { .. })).count();
    let step = |r: &Rig| r.device().pairing.map(|p| (p.step, p.error));
    let waiting = Some((PairStep::WaitingLogin, None));
    let mut r = Rig::unpaired();
    r.ssh_ok = false;
    r.run_for(3_000);
    r.run(TunnelCommand::Pair { device: "d1".into(), user: None }).unwrap();
    assert_eq!((step(&r), asked(&r)), (waiting, 0));
    r.run_for(20_000);
    assert_eq!((step(&r), asked(&r)), (waiting, 0));
    r.ssh_ok = true;
    r.run_for(5_000);
    assert_eq!((step(&r), asked(&r)), (Some((PairStep::SigningIn, None)), 1));
    // 登录时才发现关着，同样等着。
    r.ssh_ok = false;
    r.tunnel(TunnelEvent::PairFailed { device: "d1".into(), error: PairError::LoginOff });
    r.run_for(5_000);
    assert_eq!((step(&r), asked(&r)), (waiting, 1));
    r.run(TunnelCommand::CancelPair { device: "d1".into() }).unwrap();
    r.ssh_ok = true;
    r.run_for(300_000);
    assert_eq!((step(&r), asked(&r)), (None, 1), "取消后不再继续");
}

#[test]
fn a_typed_user_name_is_used_for_the_next_sign_in() {
    let mut r = Rig::unpaired();
    r.run_for(1_000);
    let pair = |user: Option<&str>| TunnelCommand::Pair { device: "d1".into(), user: user.map(Into::into) };
    r.run(pair(None)).unwrap();
    r.tunnel(TunnelEvent::PairFailed { device: "d1".into(), error: PairError::SignIn });
    assert!(r.run(pair(Some("-x"))).is_err());
    r.run(pair(Some("studio"))).unwrap();
    let last = |r: &Rig| match r.acts.last() {
        Some(TunnelEffect::Pair { user, .. }) => user.clone(),
        _ => None,
    };
    assert_eq!(last(&r), Some("studio".to_string()));
    // 别的原因没成功，再试时还用它。
    r.tunnel(TunnelEvent::PairFailed { device: "d1".into(), error: PairError::TimedOut });
    r.run(pair(None)).unwrap();
    assert_eq!(last(&r).as_deref(), Some("studio"));
    assert_eq!(r.device().config.ssh_user, None, "不算用户的设置");
}

#[test]
fn failed_or_cancelled_pairing_leaves_nothing() {
    let forget = |tell| TunnelEffect::Forget { pair: PAIR.into(), tell };
    // 密钥被拒绝、一直连不上、用户取消。
    for (case, error) in [(0, Some(PairError::NotVerified)), (1, Some(PairError::NotVerified)), (2, None)] {
        let mut r = Rig::unpaired();
        r.run_for(1_000);
        r.run(TunnelCommand::Pair { device: "d1".into(), user: None }).unwrap();
        r.tunnel(TunnelEvent::Trial { device: Some("d1".into()), card: card() });
        let conn = r.dialed().unwrap();
        match case {
            0 => r.tunnel(TunnelEvent::Down { conn, reason: DownReason::Denied }),
            1 => r.run_for(130_000),
            _ => drop(r.run(TunnelCommand::CancelPair { device: "d1".into() }).unwrap()),
        }
        assert!(r.acts.contains(&forget(case == 2)), "{case}");
        let d = r.device();
        assert_eq!((d.tunnel, d.pairing.and_then(|p| p.error)), (None, error), "{case}");
        assert!(r.e.pairs().is_empty());
        // 取消之后才到的结果不会让配对复活。
        r.acts.clear();
        r.tunnel(TunnelEvent::Trial { device: Some("d1".into()), card: card() });
        assert!(r.acts.contains(&forget(false)) && r.e.pairs().is_empty(), "{case}");
    }
}

#[test]
fn the_other_side_adds_the_mac_and_tells_the_user() {
    let mut r = Rig::new(Prefs { machine: ME.into(), ..Default::default() });
    r.tunnel(TunnelEvent::Trial { device: None, card: Card { host: "macbook-2.local".into(), ..card() } });
    r.run_for(5_000);
    assert!(r.dialed().is_none() && r.e.prefs().devices.is_empty());
    r.tunnel(TunnelEvent::Incoming { conn: 1 << 40, pair: PAIR.into() });
    r.tunnel(TunnelEvent::Up { conn: 1 << 40, host_key: None });
    assert_eq!(r.e.prefs().devices[0].hosts, ["macbook-2.local"]);
    assert_eq!(r.notices, ["paired-d1"]);
    // 重新配对替换旧的，不会多出一台。
    let again = "5".repeat(32);
    r.tunnel(TunnelEvent::Trial { device: None, card: Card { pair: again.clone(), ..card() } });
    r.tunnel(TunnelEvent::Incoming { conn: 2 << 40, pair: again.clone() });
    r.tunnel(TunnelEvent::Up { conn: 2 << 40, host_key: None });
    assert_eq!(r.e.pairs(), [again]);
    assert_eq!(r.e.prefs().devices.len(), 1);
    assert!(r.acts.contains(&TunnelEffect::Forget { pair: PAIR.into(), tell: false }));
}

#[test]
fn unpairing_or_removing_cleans_up_on_both_sides() {
    let mut r = Rig::paired();
    r.connect();
    r.run(TunnelCommand::Unpair { device: "d1".into() }).unwrap();
    assert!(r.acts.contains(&TunnelEffect::Forget { pair: PAIR.into(), tell: true }));
    assert!(r.device().tunnel.is_none());

    let mut r = Rig::paired();
    r.tunnel(TunnelEvent::Unpaired { pair: PAIR.into() });
    assert!(r.acts.contains(&TunnelEffect::Forget { pair: PAIR.into(), tell: false }));

    let mut r = Rig::paired();
    r.e.command(Source::Window, Command::Remove { device: "d1".into() }, r.now).unwrap();
    r.drain();
    assert!(r.acts.contains(&TunnelEffect::Forget { pair: PAIR.into(), tell: true }));
    assert!(r.e.pairs().is_empty());
}

#[test]
fn hand_edited_pairings_are_dropped() {
    let mut p = Rig::paired().e.prefs().clone();
    assert!(Prefs::parse(&p.to_text()).unwrap().devices[0].tunnel.is_some());
    p.devices[0].tunnel.as_mut().unwrap().allowed.push(AllowedPort { port: 0, program: "x".into() });
    assert!(Prefs::parse(&p.to_text()).unwrap().devices[0].tunnel.as_ref().unwrap().allowed.is_empty());
    p.devices[0].tunnel.as_mut().unwrap().pair = "../../etc".into();
    assert!(Prefs::parse(&p.to_text()).unwrap().devices[0].tunnel.is_none());
}

#[test]
fn private_details_stay_out_of_the_window_and_the_report() {
    let mut r = Rig::paired();
    r.e.edit_tunnel(PAIR, |t| t.user = "secretuser".into());
    r.connect();
    let snapshot = r.e.snapshot(r.now);
    let report = crate::report::build(&snapshot, "macOS", false);
    let text = serde_json::to_string(&snapshot).unwrap() + &report;
    for private in ["ssh-ed25519", PAIR, PEER, ME] {
        assert!(!text.contains(private), "{private}");
    }
    // 用户名只显示在连接信息里，不进诊断报告。
    assert_eq!(snapshot.devices[0].auto.user.as_deref(), Some("secretuser"));
    assert!(!report.contains("secretuser"));
}

fn print(c: &str) -> String {
    format!("SHA256:{}", c.repeat(43))
}

/// 附近一台打开了远程登录的 Mac。
fn nearby(host: &str, name: &str, addr: &str) -> Record {
    let mut r = ssh_record();
    (r.host, r.key.instance, r.addrs) = (host.into(), name.into(), [ip(addr)].into());
    r
}

impl Rig {
    /// 原来的主机名消失，换成 `now` 这些。
    fn renamed(&mut self, now: Vec<Record>) {
        self.send(Event::Lost { key: ssh_record().key });
        now.into_iter().for_each(|record| self.send(Event::Found { record }));
        self.run_for(5_000);
    }

    fn hosts(&self) -> Vec<String> {
        self.e.prefs().devices[0].hosts.clone()
    }

    fn told(&mut self, conn: u64, host: &str) {
        self.tunnel(TunnelEvent::Host { conn, host: host.into(), name: "Studio".into() });
    }
}

#[test]
fn a_connected_mac_reports_its_new_name() {
    let mut r = Rig::paired();
    let mut prefs = r.e.prefs().clone();
    push_device(&mut prefs, Device { name: "Other".into(), hosts: vec!["other.local".into()], ..Default::default() });
    r = Rig::new(prefs);
    let conn = r.connect();
    r.told(conn, "Studio.local.");
    assert_eq!(r.hosts(), ["studio.local"]);
    let d = &r.e.prefs().devices[0];
    // 用户起的名称和正在编辑的内容不受影响。
    assert_eq!((d.name.as_str(), d.instance.as_deref(), d.rev), ("Mac mini", Some("Studio"), 0));
    // 不合法的、自己的、属于另一台的，都不接受。
    for bad in ["-oProxyCommand=x", "", "10.0.0.9", "example.com", "macbook.local", "other.local"] {
        r.told(conn, bad);
        assert_eq!(r.hosts(), ["studio.local"], "{bad}");
    }
    // 不认识的连接报来的不算。
    r.told(99, "evil.local");
    assert_eq!(r.hosts(), ["studio.local"]);
}

#[test]
fn a_mac_added_by_address_learns_its_name() {
    let mut prefs = Rig::paired().e.prefs().clone();
    prefs.devices[0].hosts = vec![MAC.into(), "mini.example.com".into()];
    let mut r = Rig::new(prefs);
    r.send(Event::Lost { key: ssh_record().key });
    r.send(Event::HostAddrs { host: MAC.into(), addrs: [(WIFI, ip(MAC))].into() });
    let conn = r.connect();
    r.told(conn, "mac0.local");
    // 名称能找到同一个地址之前先留着，之后只去掉这个地址，域名还在。
    assert_eq!(r.hosts(), ["mac0.local", MAC, "mini.example.com"]);
    r.send(Event::Found { record: ssh_record() });
    assert_eq!(r.hosts(), ["mac0.local", "mini.example.com"]);
}

#[test]
fn a_renamed_mac_is_found_by_its_key() {
    let mut r = Rig::paired();
    r.connect();
    r.same = [("stranger.local".into(), false), ("studio.local".into(), true)].into();
    // 连着时不核对。
    r.send(Event::Found { record: nearby("stranger.local", "Mac mini (2)", "192.168.1.21") });
    r.run_for(10_000);
    assert!(r.checks.is_empty());
    let conn = r.acts.iter().find_map(|a| if let TunnelEffect::Use { conn, .. } = a { *conn } else { None }).unwrap();
    r.tunnel(TunnelEvent::Down { conn, reason: DownReason::Lost });
    r.acts.clear();
    r.renamed(vec![nearby("studio.local", "Studio", "192.168.1.77")]);
    assert_eq!(r.hosts(), ["studio.local"]);
    let path = r.acts.iter().find_map(|a| if let TunnelEffect::Dial { path, .. } = a { Some(path.addr) } else { None });
    assert_eq!(path, Some(ip("192.168.1.77")), "认回后自动重连");
}

#[test]
fn another_mac_is_never_taken_for_it() {
    let mut prefs = Rig::paired().e.prefs().clone();
    prefs.devices[0].instance = Some("Mac mini".into());
    let mut r = Rig::new(prefs);
    r.same = [("mini-2.local".into(), false)].into();
    // 同名但公钥不同，例如重装过系统，仍然由用户决定。读不到的只试几次。
    r.renamed(vec![nearby("mini-2.local", "Mac mini", "192.168.1.21"), nearby("mute.local", "Mute", "192.168.1.22")]);
    r.run_for(3_600_000);
    assert_eq!(r.hosts(), ["mac0.local"]);
    assert_eq!(r.device().primary, Primary::PickIdentity);
    let count = |r: &Rig, host: &str| r.checks.iter().filter(|h| *h == host).count();
    assert_eq!((count(&r, "mini-2.local"), count(&r, "mute.local")), (1, 3));
    // 用户要求重新查找时再核对。
    r.e.command(Source::Window, Command::Refresh, r.now).unwrap();
    r.drain();
    r.run_for(5_000);
    assert_eq!(count(&r, "mini-2.local"), 2);
}

#[test]
fn an_address_now_used_by_another_mac_is_left_behind() {
    let start = |silent: bool| {
        let mut prefs = Rig::paired().e.prefs().clone();
        prefs.devices[0].hosts = vec![MAC.into()];
        let mut r = Rig::new(prefs);
        r.same = [("studio.local".into(), true)].into();
        if silent {
            r.silent.push(ip(MAC));
        }
        r.send(Event::HostAddrs { host: MAC.into(), addrs: [(WIFI, ip(MAC))].into() });
        r.renamed(vec![nearby("studio.local", "Studio", "192.168.1.77")]);
        r
    };
    // 旧地址没有回应。
    assert_eq!(start(true).hosts(), ["studio.local"]);
    // 旧地址上是另一台机器，公钥对不上。
    let mut r = start(false);
    assert_eq!(r.hosts(), [MAC]);
    let conn = r.dialed().unwrap();
    r.tunnel(TunnelEvent::Down { conn, reason: DownReason::HostKey });
    r.run_for(5_000);
    assert_eq!(r.hosts(), ["studio.local"]);
    assert_eq!(r.device().tunnel.unwrap().problem, None);
    assert!(r.dialed().is_some());
}

#[test]
fn a_verified_fingerprint_is_enough_without_pairing() {
    let start = |fingerprint| {
        let mut prefs = Rig::unpaired().e.prefs().clone();
        prefs.devices[0].ssh_fingerprint = fingerprint;
        let mut r = Rig::new(prefs);
        r.same = [("studio.local".into(), true)].into();
        r.renamed(vec![nearby("studio.local", "Studio", "192.168.1.77")]);
        r
    };
    assert_eq!(start(Some(print("a"))).hosts(), ["studio.local"]);
    // 没有依据时不碰附近的 Mac。
    let r = start(None);
    assert!(r.checks.is_empty() && r.hosts() == ["mac0.local"]);
}

#[test]
fn dropped_files_are_offered_shown_and_announced() {
    use crate::parcel::Ready;
    let mut r = Rig::paired();
    let ready = |r: &Rig| r.e.targets(&r.e.snapshot(r.now)).remove(0).ready;
    assert_eq!(ready(&r), Ready::Offline);
    let conn = r.connect();
    r.offers(conn, &[("ssh", Some(Service::Ssh), 52001)]);
    assert_eq!(ready(&r), Ready::Off, "对方的版本太旧，或关掉了接收");
    r.acts.clear();
    r.tunnel(TunnelEvent::Offers {
        conn,
        offers: vec![
            Offer { id: "ssh".into(), service: Some(Service::Ssh), name: "x".into() },
            Offer { id: "drop".into(), service: None, name: "x".into() },
        ],
    });
    assert_eq!(ready(&r), Ready::Yes);
    // 不算一项可以访问的服务，也不为它打开入口。
    assert_eq!(r.device().tunnel.unwrap().offers.len(), 1);
    assert!(!r.acts.iter().any(|a| matches!(a, TunnelEffect::Listen { ports, .. } if ports.iter().any(|(id, _)| id == "drop"))));

    let sending = |failed, queued| {
        Some(Sending { pair: PAIR.into(), percent: 46, state: if failed { SendState::Failed } else { SendState::Sending }, queued })
    };
    let menu = |r: &Rig| format!("{:?}", crate::menu::build(&r.e.snapshot(r.now)));
    r.tunnel(TunnelEvent::Sending { now: sending(false, 0) });
    assert!(menu(&r).contains("正在传到 Mac mini") && menu(&r).contains("46%") && !menu(&r).contains("RetrySend"));
    r.tunnel(TunnelEvent::Sending { now: sending(false, 1) });
    assert!(menu(&r).contains("46%，后面还有 1 批"));
    r.tunnel(TunnelEvent::Sending { now: sending(true, 0) });
    assert!(menu(&r).contains("没能传到 Mac mini") && menu(&r).contains("RetrySend"));
    r.tunnel(TunnelEvent::Sending { now: None });
    assert!(!menu(&r).contains("Mac mini\", 46"));

    r.tunnel(TunnelEvent::Received { pair: PAIR.into(), name: "a".into(), count: 1 });
    r.tunnel(TunnelEvent::Received { pair: "f".repeat(32), name: "a".into(), count: 1 });
    assert_eq!(r.notices, ["received-d1"]);
}

#[test]
fn old_screen_offers_and_alternate_forwarding_commands_are_ignored() {
    let mut r = Rig::paired();
    let conn = r.connect();
    r.offers(
        conn,
        &[
            ("screen", Some(Service::Screen), 50010),
            ("port-5900", None, 50011),
            ("port-5902", None, 50012),
            ("files", Some(Service::Files), 50013),
        ],
    );
    assert!(r.run(TunnelCommand::Share { device: "d1".into(), service: Service::Screen, on: true }).is_err());
    for id in ["screen", "port-5900", "port-5902"] {
        assert!(r.run(TunnelCommand::Copy { device: "d1".into(), offer: id.into() }).is_err());
        assert!(r.run(TunnelCommand::Open { device: "d1".into(), offer: id.into() }).is_err());
    }
    for port in 5900..=5902 {
        assert!(r.run(TunnelCommand::Allow { device: "d1".into(), port, program: "web".into(), on: true }).is_err());
    }
    let t = r.device().tunnel.unwrap();
    assert_eq!(t.offers.len(), 1);
    assert_eq!(t.offers[0].service, Some(Service::Files));
    assert!(t.shared.iter().all(|s| s.service != Service::Screen));
}

#[test]
fn legacy_preferences_keep_pair_and_unrelated_entries() {
    let mut prefs = Rig::paired().e.prefs().clone();
    let t = prefs.devices[0].tunnel.as_mut().unwrap();
    t.hidden = vec![Service::Screen, Service::Ssh];
    t.entries = [("screen".into(), 51000), ("port-5902".into(), 51001), ("files".into(), 51002)].into();
    for port in [5900, 5901, 5902, 3000] {
        t.allowed.push(AllowedPort { port, program: "node".into() });
    }
    let loaded = Prefs::parse(&prefs.to_text()).unwrap();
    let tunnel = loaded.devices[0].tunnel.as_ref().unwrap();
    assert_eq!(tunnel.pair, PAIR);
    assert_eq!(tunnel.hidden, [Service::Ssh]);
    assert_eq!(tunnel.entries, [("files".into(), 51002)].into());
    assert_eq!(tunnel.allowed, [AllowedPort { port: 3000, program: "node".into() }]);
}
#[test]
fn rfb_discovery_withdraws_only_the_matching_custom_port() {
    let mut r = Rig::paired();
    let conn = r.connect();
    r.offers(conn, &[("port-6012", None, 53000), ("ssh", Some(Service::Ssh), 53001), ("drop", None, 0)]);
    r.acts.clear();
    let mut record = ssh_record();
    record.key.service = Service::Screen;
    record.port = 6012;
    r.send(Event::Found { record });
    let t = r.device().tunnel.unwrap();
    assert!(t.accepts);
    assert_eq!(t.offers.len(), 1);
    assert_eq!(t.offers[0].service, Some(Service::Ssh));
    assert!(r.acts.iter().any(|e| matches!(e,TunnelEffect::Listen{ports,..} if ports.len()==1 && ports[0].0=="ssh")));
    assert!(r.run(TunnelCommand::Open { device: "d1".into(), offer: "port-6012".into() }).is_err());
    r.local(true, &[(6012, "screensharingd"), (5900, "node"), (5173, "node")]);
    assert!(r.device().tunnel.unwrap().ports.iter().all(|p| p.port == 5173));
}

mod expiry {
    use super::*;
    use crate::tunnel_wire::Expiry;

    fn flow() -> ScreenFlow {
        ScreenFlow { viewer: (ip("192.168.1.10"), 51234).into(), host: (ip(MAC), 5900).into() }
    }

    fn sample(connected: bool, active: bool) -> Event {
        let seen = if connected { vec![Seen { remote: ip(MAC), port: 5900, service: Service::Screen, ifindex: WIFI }] } else { vec![] };
        Event::ScreenSample {
            seen,
            owner: connected.then_some(11),
            foreground: active.then_some(11),
            app_running: true,
            flow: connected.then(flow),
        }
    }

    fn message(conn: u64, generation: u64, message: Expiry) -> Event {
        Event::Tunnel { event: TunnelEvent::Expiry { conn, generation, message } }
    }

    fn state(r: &Rig) -> ReconnectState {
        r.device().tunnel.unwrap().reconnect
    }

    fn ready() -> (Rig, u64, u64) {
        let mut r = Rig::paired();
        let conn = r.connect();
        let mut record = ssh_record();
        record.key.service = Service::Screen;
        record.port = 5900;
        r.send(Event::Found { record });
        let device = r.device().config.id;
        r.send(sample(true, true));
        assert_eq!(state(&r), ReconnectState::Off);
        r.run(TunnelCommand::AutoReconnect { device: device.clone(), on: true }).unwrap();
        r.send(sample(true, true));
        let generation = r
            .acts
            .iter()
            .find_map(|e| match e {
                TunnelEffect::Expiry { conn: c, generation, message: Expiry::Query } if *c == conn => Some(*generation),
                _ => None,
            })
            .expect("应绑定用户已接管的会话");
        assert!(!r.acts.iter().any(|e| matches!(e, TunnelEffect::Expiry { message: Expiry::Bind { .. }, .. })));
        r.send(message(conn, generation, Expiry::Available));
        assert!(r.acts.iter().any(|e| matches!(e,TunnelEffect::Expiry{message:Expiry::Bind{flow:f},..} if *f==flow())));
        r.send(message(conn, generation, Expiry::Bound));
        assert_eq!(state(&r), ReconnectState::Waiting);
        let spot = r.e.observed_screen(&device).unwrap();
        r.send(Event::Media {
            device,
            spot,
            activity: Some(MediaActivity {
                local: "192.168.1.10".into(),
                remote: MAC.into(),
                iface: "en0".into(),
                ports: vec![5900],
                received: 1,
                sent: 1,
            }),
        });
        assert_eq!(state(&r), ReconnectState::Armed);
        r.acts.clear();
        (r, conn, generation)
    }

    fn expired(early: bool) -> (Rig, u64, u64, Event) {
        let (mut r, conn, generation) = ready();
        let overdue = message(conn, generation, Expiry::Overdue);
        if early {
            r.send(overdue.clone())
        }
        r.send(sample(false, true));
        for _ in 0..3 {
            r.send(overdue.clone())
        }
        assert!(r.acts.is_empty());
        r.now += 3000;
        r.send(sample(false, true));
        assert!(matches!(r.acts.as_slice(), [TunnelEffect::Expiry { message: Expiry::Check, .. }]));
        r.e.handle(message(conn, generation, Expiry::Confirmed), r.now);
        let probe =
            r.e.take_effects()
                .into_iter()
                .find_map(|e| match e {
                    Effect::Probe { verify: true, path, generation } => {
                        Some(Event::Probed { path, verify: true, generation, outcome: Outcome::Ok { micros: 222 } })
                    }
                    _ => None,
                })
                .expect("先复核 RFB");
        (r, conn, generation, probe)
    }

    #[test]
    fn expiry_opens_once_in_either_order() {
        for early in [true, false] {
            let (mut r, conn, generation, probe) = expired(early);
            r.e.handle(sample(false, true), r.now);
            for _ in 0..3 {
                r.e.handle(message(conn, generation, Expiry::Confirmed), r.now);
                r.e.handle(probe.clone(), r.now);
            }
            let opens: Vec<_> =
                r.e.take_effects()
                    .into_iter()
                    .filter_map(|e| match e {
                        Effect::Open { url, request, expired: Some((11, _)), .. } => Some((request, url)),
                        _ => None,
                    })
                    .collect();
            assert_eq!(opens.len(), 1);
            assert!(opens[0].1.starts_with("vnc://192.168.1.20"));
            r.send(Event::Opened { request: opens[0].0, ok: true });
            assert_eq!(state(&r), ReconnectState::HandedOff);
            r.send(sample(true, true));
            assert_eq!(state(&r), ReconnectState::Waiting);
            r.send(message(conn, generation, Expiry::Overdue));
            assert_eq!(state(&r), ReconnectState::Waiting);
        }
    }

    #[test]
    fn expiry_late_probe_cannot_override_stop_or_another_session() {
        for mode in 0..11 {
            let (mut r, conn, generation, probe) = expired(false);
            let device = r.device().config.id;
            match mode {
                0 => {
                    r.e.command(Source::Menu, Command::Cancel { device, service: Service::Screen }, r.now).unwrap();
                }
                1 => r.send(Event::Woke),
                2 => r.send(Event::Locked { locked: true }),
                3 => r.send(Event::ObservationFailed),
                4 => r.send(sample(true, true)),
                5 => r.send(sample(false, false)),
                6 => r.send(message(conn, generation, Expiry::Revoked)),
                7 => r.tunnel(TunnelEvent::Down { conn, reason: DownReason::Lost }),
                8 => {
                    r.run(TunnelCommand::AutoReconnect { device, on: false }).unwrap();
                }
                9 => r.send(Event::ScreenSample { seen: vec![], app_running: true, owner: None, foreground: Some(22), flow: None }),
                _ => r.now += 12000,
            }
            r.e.handle(probe, r.now);
            assert!(!r.e.take_effects().iter().any(|e| matches!(e, Effect::Open { .. })), "mode {mode}");
        }
    }

    #[test]
    fn expiry_never_opens_on_time_or_unrelated_reports() {
        let (mut r, conn, generation) = ready();
        for _ in 0..9601 {
            r.now += 3000;
            r.send(sample(true, true));
        }
        assert_eq!(state(&r), ReconnectState::Armed);
        r.send(sample(false, true));
        r.send(message(conn + 1, generation, Expiry::Overdue));
        r.send(message(conn, generation + 1, Expiry::Overdue));
        r.send(message(conn, generation, Expiry::Confirmed));
        for _ in 0..5 {
            r.now += 3000;
            r.send(sample(false, true));
        }
        assert!(!r.acts.iter().any(|a| matches!(a, TunnelEffect::Expiry { message: Expiry::Check, .. })));
        assert_eq!(state(&r), ReconnectState::Manual);
    }

    #[test]
    fn expiry_host_requires_continuity_consent_and_current_evidence() {
        for mode in 0..6 {
            let mut r = Rig::paired();
            let conn = r.connect();
            let device = r.device().config.id;
            let flow = ScreenFlow { viewer: (ip(MAC), 51234).into(), host: (ip("192.168.1.10"), 5900).into() };
            let screen = Inbound { flow, daemon: 42, ifindex: WIFI, watching: true };
            let inbound = |n| Event::Inbound { flows: Some(vec![screen; n]) };
            r.send(inbound(1));
            let bind = message(conn, 123, Expiry::Bind { flow });
            r.send(bind.clone());
            assert!(!r.acts.iter().any(|a| matches!(a, TunnelEffect::Expiry { .. })));
            r.run(TunnelCommand::AllowReconnect { device: device.clone(), on: true }).unwrap();
            r.send(bind);
            assert!(r.acts.iter().any(|a| matches!(a, TunnelEffect::Expiry { message: Expiry::Bound, .. })));
            for _ in 0..6 {
                r.now += 3000;
                r.send(inbound(1))
            }
            match mode {
                1 => r.send(inbound(2)),
                2 => r.send(Event::Inbound { flows: None }),
                3 => r.now += 12000,
                _ => {}
            }
            r.e.handle(inbound(0), r.now);
            let ticket = r.e.take_effects().into_iter().find_map(|e| match e {
                Effect::ReadExpiry { ticket, daemon: 42 } => Some(ticket),
                _ => None,
            });
            if matches!(mode, 1..=3) {
                assert!(ticket.is_none());
                continue;
            }
            let ticket = ticket.unwrap();
            if mode == 4 {
                r.run(TunnelCommand::AllowReconnect { device, on: false }).unwrap();
            }
            for _ in 0..3 {
                r.send(Event::ExpiryRead { ticket, confirmed: mode != 5 });
                r.send(message(conn, 123, Expiry::Check))
            }
            for msg in [Expiry::Overdue, Expiry::Confirmed] {
                let count = r.acts.iter().filter(|a| matches!(a,TunnelEffect::Expiry{message,..} if *message==msg)).count();
                assert_eq!(count, usize::from(mode == 0));
            }
        }
    }
}
