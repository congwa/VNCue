//! 前端开发和测试用的示例场景，由状态机按虚拟网络算出，写入 `src/dev/scenes.json`。
//!
//! 示例因此不会出现状态机给不出的状态。全部为虚构的名称和文档专用地址。

use super::*;
use crate::contract::up_to_date;
use crate::tunnel_wire::{Card, Offer};
use serde_json::{Map, Value, json};

const TB: u32 = 7;

fn wifi_iface() -> Iface {
    iface(WIFI, "en0", Link::Wifi, "192.0.2.10")
}

fn usb_iface() -> Iface {
    iface(USB, "en6", Link::Usb, "169.254.10.1")
}

/// 按编号、名称、图标收藏的设备，主机名为“编号.local”。
fn home(devices: &[(&str, &str, DeviceIcon)]) -> Sim {
    let mut prefs = Prefs::default();
    for (id, name, icon) in devices {
        prefs.devices.push(Device {
            id: (*id).into(),
            rev: 1,
            name: (*name).into(),
            icon: *icon,
            hosts: vec![format!("{id}.local")],
            instance: Some((*name).into()),
            ..Default::default()
        });
    }
    prefs.default_device = devices.first().map(|d| d.0.into());
    let mut s = Sim::new(prefs);
    s.send(Event::Tailnet { state: TailnetState::Stopped });
    facts(&mut s, UpdateState::Idle);
    s.ifaces(vec![wifi_iface()]);
    s
}

fn facts(s: &mut Sim, update: UpdateState) {
    s.send(Event::Facts { facts: Box::new(Facts { version: "1.0.0".into(), update, ..Default::default() }) });
}

fn up(s: &mut Sim, id: &str, name: &str, ifindex: u32, addr: &str, ms: u64) {
    s.reachable(addr, ms);
    s.found(&format!("{id}.local"), name, ifindex, addr);
}

const MINI: (&str, &str, DeviceIcon) = ("mac-mini", "我的 Mac mini", DeviceIcon::Mini);

/// 一台设备在 Wi-Fi 上，附近还有一台没收藏的。
fn mini() -> Sim {
    let mut s = home(&[MINI]);
    up(&mut s, MINI.0, MINI.1, WIFI, "192.0.2.24", 46);
    up(&mut s, "study-imac", "书房 iMac", WIFI, "192.0.2.31", 38);
    settle(&mut s);
    s
}

fn plugged() -> Sim {
    let mut s = mini();
    s.ifaces(vec![wifi_iface(), usb_iface()]);
    up(&mut s, MINI.0, MINI.1, USB, "169.254.10.2", 1);
    settle(&mut s);
    s
}

/// 已经配对并连通，双方都开放了一些服务。
fn tunneled() -> Sim {
    let mut s = plugged();
    let (pair, key) = ("0".repeat(32), format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}", "a".repeat(43)));
    let id = || MINI.0.to_string();
    s.cmd(Command::Tunnel { action: TunnelCommand::Pair { device: id(), user: None } }).unwrap();
    let send = |s: &mut Sim, event| s.send(Event::Tunnel { event });
    let card = Card {
        protocol: 1,
        pair: pair.clone(),
        machine: "f".repeat(32),
        name: MINI.1.into(),
        host: "mac-mini.local".into(),
        user: "me".into(),
        port: 22,
        key: key.clone(),
        host_key: Some(key),
    };
    send(&mut s, TunnelEvent::Trial { device: Some(id()), card });
    let conn = 1;
    send(&mut s, TunnelEvent::Up { conn, host_key: None });
    let port = |port, program: &str, web: Option<&str>| LocalPort { port, program: program.into(), web: web.map(Into::into) };
    let ports = vec![port(3000, "node", Some("next")), port(5432, "postgres", None)];
    let local = LocalServices { login: true, screen: true, files: true, ports };
    send(&mut s, TunnelEvent::Local { local });
    let offer = |id: &str, service, name: &str| Offer { id: id.into(), service, name: name.into() };
    let offers = vec![
        offer("ssh", Some(Service::Ssh), "SSH"),
        offer("port-5173", None, "vite 5173"),
        offer("port-3000", None, "node 3000"),
        offer("drop", None, "drop"),
    ];
    send(&mut s, TunnelEvent::Offers { conn, offers });
    send(
        &mut s,
        TunnelEvent::Entries { pair, ports: [("ssh".into(), 52001), ("port-5173".into(), 52002), ("port-3000".into(), 52003)].into() },
    );
    s
}

fn settle(s: &mut Sim) {
    s.cmd(Command::Watch { viewing: None, device: None, service: Service::Screen, nearby: true }).unwrap();
    s.send(Event::MenuOpen { open: true });
    s.run(6_000);
}

fn open_on(s: &mut Sim, id: &str) {
    s.screen(id, Via::Best);
    s.run(200);
}

fn see(s: &mut Sim, list: &[(&str, u32)]) {
    let seen = list.iter().map(|(a, i)| Seen { service: Service::Screen, remote: ip(a), port: 5900, ifindex: *i }).collect();
    s.send(Event::Sessions { seen, app_running: true });
}

fn search() -> Sim {
    let mut s = home(&[]);
    s.cmd(Command::StartSearch).unwrap();
    s.cmd(Command::Watch { viewing: None, device: None, service: Service::Screen, nearby: true }).unwrap();
    s.ifaces(vec![wifi_iface(), usb_iface()]);
    s
}

fn many_devices() -> Sim {
    let mut s = home(&[
        MINI,
        ("study-imac", "书房 iMac", DeviceIcon::Imac),
        ("mac-studio", "Mac Studio", DeviceIcon::Studio),
        ("old-macbook", "旧 MacBook", DeviceIcon::Laptop),
        ("living-mini", "客厅 Mac mini", DeviceIcon::Mini),
    ]);
    s.ifaces(vec![wifi_iface(), usb_iface(), iface(TB, "bridge0", Link::Thunderbolt, "169.254.20.1")]);
    up(&mut s, MINI.0, MINI.1, USB, "169.254.10.2", 1);
    up(&mut s, "study-imac", "书房 iMac", WIFI, "192.0.2.31", 38);
    up(&mut s, "mac-studio", "Mac Studio", TB, "169.254.20.2", 1);
    up(&mut s, "meeting-mini", "会议室 Mac mini", WIFI, "192.0.2.60", 41);
    s.run(PLUG_VALID);
    settle(&mut s);
    open_on(&mut s, "mac-mini");
    open_on(&mut s, "study-imac");
    see(&mut s, &[("169.254.10.2", USB)]);
    // 刚出现，还没测出结论。
    s.found("old-macbook.local", "旧 MacBook", WIFI, "192.0.2.40");
    s
}

fn updating(update: UpdateState) -> Sim {
    let mut s = plugged();
    facts(&mut s, update);
    s
}

fn scenes() -> Vec<(&'static str, Sim)> {
    let version = || "1.1.0".to_string();
    vec![
        ("wired", plugged()),
        ("wifi", mini()),
        ("linking", {
            let mut s = mini();
            s.ifaces(vec![wifi_iface(), usb_iface()]);
            s.found("mac-mini.local", MINI.1, USB, "169.254.10.2");
            s.run(600);
            s
        }),
        ("upgrade", {
            let mut s = mini();
            open_on(&mut s, "mac-mini");
            see(&mut s, &[("192.0.2.24", WIFI)]);
            s.ifaces(vec![wifi_iface(), usb_iface()]);
            up(&mut s, MINI.0, MINI.1, USB, "169.254.10.2", 1);
            s.run(3_000);
            s
        }),
        ("dropped", {
            let mut s = plugged();
            open_on(&mut s, "mac-mini");
            see(&mut s, &[("169.254.10.2", USB)]);
            s.ifaces(vec![wifi_iface()]);
            s.run(3_000);
            s
        }),
        ("tunnel", tunneled()),
        ("tunnelBlocked", {
            let mut s = tunneled();
            let conn = 1;
            s.send(Event::Tunnel { event: TunnelEvent::Down { conn, reason: crate::tunnel::DownReason::Lost } });
            s.run(1_500);
            let conn = 2;
            s.send(Event::Tunnel { event: TunnelEvent::Down { conn, reason: crate::tunnel::DownReason::Denied } });
            s
        }),
        ("pairing", {
            let mut s = plugged();
            s.cmd(Command::Tunnel { action: TunnelCommand::Pair { device: MINI.0.into(), user: None } }).unwrap();
            s.send(Event::Tunnel { event: TunnelEvent::PairStep { device: MINI.0.into(), step: PairStep::AskInstall } });
            s
        }),
        ("pairLogin", {
            let mut s = plugged();
            for addr in ["169.254.10.2", "192.0.2.24"] {
                s.net.insert((ip(addr), 22), Outcome::Err(ProbeError::Refused));
            }
            s.cmd(Command::Refresh).unwrap();
            s.run(5_000);
            s.cmd(Command::Tunnel { action: TunnelCommand::Pair { device: MINI.0.into(), user: None } }).unwrap();
            s
        }),
        ("pairUser", {
            let mut s = plugged();
            s.cmd(Command::Tunnel { action: TunnelCommand::Pair { device: MINI.0.into(), user: None } }).unwrap();
            s.send(Event::Tunnel { event: TunnelEvent::PairFailed { device: MINI.0.into(), error: PairError::SignIn } });
            s
        }),
        ("pairFailed", {
            let mut s = plugged();
            s.cmd(Command::Tunnel { action: TunnelCommand::Pair { device: MINI.0.into(), user: None } }).unwrap();
            s.send(Event::Tunnel { event: TunnelEvent::PairFailed { device: MINI.0.into(), error: PairError::NotVerified } });
            s
        }),
        ("offline", {
            let mut s = home(&[MINI]);
            up(&mut s, "study-imac", "书房 iMac", WIFI, "192.0.2.31", 38);
            settle(&mut s);
            s
        }),
        ("failed", {
            let mut s = plugged();
            for (addr, port) in ["169.254.10.2", "192.0.2.24"].into_iter().flat_map(|a| [(a, 5900), (a, 445)]) {
                s.net.insert((ip(addr), port), Outcome::Err(ProbeError::Refused));
            }
            s.run(PLUG_VALID);
            s.screen("mac-mini", Via::Best);
            s.run(5_000);
            s
        }),
        ("noSsh", {
            let mut s = plugged();
            for addr in ["169.254.10.2", "192.0.2.24"] {
                s.net.insert((ip(addr), 22), Outcome::Err(ProbeError::Refused));
            }
            s.cmd_from(Source::Window, Command::Connect { device: "mac-mini".into(), service: Service::Ssh, via: Via::Best }).unwrap();
            s.run(5_000);
            s
        }),
        ("identity", {
            let mut s = home(&[("mac-mini", "Mac mini", DeviceIcon::Mini)]);
            up(&mut s, "mac-mini-2", "Mac mini", WIFI, "192.0.2.25", 46);
            settle(&mut s);
            s
        }),
        ("changed", {
            let mut s = plugged();
            s.fingerprint = Some(fp("a"));
            s.cmd(Command::ScanFingerprint { device: "mac-mini".into() }).unwrap();
            s.run(200);
            s.cmd(Command::TrustFingerprint { device: "mac-mini".into(), fingerprint: fp("a") }).unwrap();
            s.fingerprint = Some(fp("b"));
            s.cmd(Command::ScanFingerprint { device: "mac-mini".into() }).unwrap();
            s.run(200);
            s.e.fingerprint = None;
            s
        }),
        ("many", many_devices()),
        ("first", home(&[])),
        ("searching", {
            let mut s = search();
            s.run(1_000);
            s
        }),
        ("found", {
            let mut s = search();
            up(&mut s, "mac-mini", "Mac mini", USB, "169.254.10.2", 1);
            settle(&mut s);
            s
        }),
        ("list", {
            let mut s = search();
            up(&mut s, "mac-mini", "Mac mini", USB, "169.254.10.2", 1);
            up(&mut s, "study-imac", "书房 iMac", WIFI, "192.0.2.31", 38);
            up(&mut s, "mac-mini-2", "Mac mini", WIFI, "192.0.2.25", 46);
            settle(&mut s);
            s
        }),
        ("denied", {
            let mut s = search();
            s.send(Event::Access { access: Access::Denied });
            s
        }),
        ("update", updating(UpdateState::Available { version: version() })),
        ("downloading", updating(UpdateState::Downloading { version: version(), percent: Some(62) })),
        ("ready", updating(UpdateState::Ready { version: version() })),
        ("rejected", updating(UpdateState::Rejected)),
    ]
}

#[test]
fn demo_scenes_match_the_engine() {
    let lines: Vec<String> = scenes()
        .into_iter()
        .map(|(name, s)| {
            let diagnoses: Map<String, Value> = (s.e.prefs().devices.iter())
                .map(|d| (d.id.clone(), json!(Service::ALL.map(|service| s.e.diagnose(&d.id, service, s.now)))))
                .collect();
            format!("{}: {}", json!(name), json!({ "snapshot": s.snap(), "diagnoses": diagnoses }))
        })
        .collect();
    up_to_date("src/dev/scenes.json", &format!("{{\n{}\n}}\n", lines.join(",\n")));
}
