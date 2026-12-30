//! 隧道在引擎里的部分：为每个配对准备现状、执行状态机的结论，以及配对、开放的服务和入口端口。

use super::*;
use crate::parcel::{Target, targets};
use crate::prefs::{AllowedPort, Tunnel};
use crate::tunnel::{Act, ConnId, DownReason, Machine, Now, TunnelProblem, TunnelState};
use crate::tunnel_wire::{Card, DROP, FORWARDED, Offer, Served, TUNNEL_PROTOCOL, check_offers, entry_id, forward_port, port_id, system_id};

/// 交换信息后，隧道专用密钥要在这段时间内连通，否则撤销。
const TRIAL_LIMIT: Millis = 120_000;

/// 同时核对几台附近的 Mac，每台读不到时最多试几次。
const MAX_FINDS: usize = 4;
const FIND_TRIES: u8 = 3;
const FIND_GAP: Millis = 5_000;
/// 等对方打开远程登录时，先这么频繁地检测。过了一阵还没打开就只靠广播和平时的检测。
const LOGIN_POLL: Millis = 2_000;
const LOGIN_POLL_FOR: Millis = 600_000;

/// 核对附近的一台 Mac 是不是失联的那台。
#[derive(Default)]
struct Find {
    running: Option<Spot>,
    fails: u8,
    next: Millis,
    /// 有结论了，或不再尝试。
    done: bool,
}

/// 一次配对里要记住的事，只在内存里。
#[derive(Clone, Debug, Default)]
struct Attempt {
    /// 用户填写的登录用户名。
    user: Option<String>,
    /// 从什么时候开始等对方打开远程登录。
    since: Millis,
}

/// 正在传的文件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sending {
    pub pair: String,
    pub percent: u8,
    pub state: SendState,
    /// 后面还排着几批。
    pub queued: usize,
}

/// 还没有连通过的配对，只在内存里。
#[derive(Clone, Debug)]
struct Trial {
    /// 发起配对时选的设备。对方发起时为空，连通后再找或新建。
    device: Option<DeviceId>,
    tunnel: Tunnel,
    name: String,
    host: String,
    until: Millis,
}

#[derive(Default)]
pub(super) struct Tunnels {
    machines: BTreeMap<String, Machine>,
    trials: BTreeMap<String, Trial>,
    next: ConnId,
    offers: HashMap<String, Vec<Offer>>,
    /// 已经告诉执行层的内容，没变就不重复。
    served: HashMap<String, Vec<Served>>,
    wanted: HashMap<String, Vec<String>>,
    /// 正在监听的入口端口。
    entries: HashMap<String, BTreeMap<String, u16>>,
    pub(super) local: LocalServices,
    pairing: HashMap<DeviceId, PairingView>,
    attempts: HashMap<DeviceId, Attempt>,
    sending: Option<Sending>,
    /// 接口丢了地址或睡眠过，之前经过它的连接都不再可信。
    epochs: HashMap<u32, u64>,
    sleeps: u64,
    /// 按设备和主机名记录。网络变化后重新核对。
    finds: BTreeMap<(DeviceId, String), Find>,
    finds_gen: u64,
}

impl Tunnels {
    pub(super) fn woke(&mut self, now: Millis) {
        self.sleeps += 1;
        self.kick(now);
    }

    pub(super) fn kick(&mut self, now: Millis) {
        self.machines.values_mut().for_each(|m| m.kick(now));
    }

    pub(super) fn iface_lost(&mut self, index: u32) {
        *self.epochs.entry(index).or_default() += 1;
    }

    /// 这个主机名的广播有变化，之前的结论不再算数。
    pub(super) fn recheck(&mut self, host: &str) {
        self.finds.retain(|(_, h), _| h != host);
    }

    pub(super) fn recheck_all(&mut self) {
        self.finds.clear();
    }

    fn epoch(&self, index: u32) -> u64 {
        // 睡眠后所有接口都换代。
        self.epochs.get(&index).copied().unwrap_or(0) + (self.sleeps << 32)
    }

    fn owner(&self, conn: ConnId) -> Option<String> {
        self.machines.iter().find(|(_, m)| m.owns(conn)).map(|(pair, _)| pair.clone())
    }
}

impl Engine {
    pub(super) fn control_conn(&self, device: &Device) -> Option<ConnId> {
        let t = device.tunnel.as_ref().filter(|t| t.auto)?;
        self.tunnels.machines.get(&t.pair)?.used()
    }

    pub fn machine(&self) -> &str {
        &self.prefs.machine
    }

    /// 需要持续留意本机打开了哪些服务。
    pub fn wants_local(&self) -> bool {
        self.prefs.devices.iter().any(|d| d.tunnel.is_some()) || !self.tunnels.trials.is_empty() || !self.tunnels.pairing.is_empty()
    }

    /// 仍在使用的配对。其余留下的密钥和授权都可以清理。
    pub fn pairs(&self) -> Vec<String> {
        let saved = self.prefs.devices.iter().filter_map(|d| d.tunnel.as_ref()).map(|t| t.pair.clone());
        saved.chain(self.tunnels.trials.keys().cloned()).collect()
    }

    fn device_of(&self, pair: &str) -> Option<&Device> {
        self.prefs.devices.iter().find(|d| d.tunnel.as_ref().is_some_and(|t| t.pair == pair))
    }

    // ---- 输入 ----

    pub(super) fn on_tunnel(&mut self, event: TunnelEvent, now: Millis) {
        match event {
            TunnelEvent::Expiry { conn, generation, message } => self.expiry_message(conn, generation, message, now),
            TunnelEvent::Local { local } => self.tunnels.local = local,
            TunnelEvent::Incoming { conn, pair } => {
                let expected = self.tunnels.trials.get(&pair).map(|t| &t.tunnel);
                let expected = expected.or_else(|| self.device_of(&pair)?.tunnel.as_ref().filter(|t| t.auto));
                match expected.map(|t| t.peer.clone()) {
                    Some(peer) => {
                        self.tunnels.machines.entry(pair.clone()).or_default().incoming(conn, now);
                        self.effects.push(Effect::Tunnel(TunnelEffect::Accept { conn, pair, peer }));
                    }
                    None => self.effects.push(Effect::Tunnel(TunnelEffect::Close { conn, drain: false })),
                }
            }
            TunnelEvent::Up { conn, host_key } => {
                let Some(pair) = self.tunnels.owner(conn) else { return };
                if self.tunnels.trials.contains_key(&pair) {
                    self.adopt(&pair, now);
                }
                if let Some(m) = self.tunnels.machines.get_mut(&pair) {
                    m.up(conn, now);
                }
                // 配对时对方还没有主机公钥的，补上。已经有的不改。
                if let Some(key) = host_key {
                    self.edit_tunnel(&pair, |t| {
                        t.host_key.get_or_insert(key);
                    });
                }
            }
            TunnelEvent::Down { conn, reason } => {
                if let Some(m) = self.tunnels.owner(conn).and_then(|p| self.tunnels.machines.get_mut(&p)) {
                    m.down(conn, reason, now);
                }
            }
            TunnelEvent::Offers { conn, offers } => {
                if let Some(pair) = self.tunnels.owner(conn) {
                    self.tunnels.offers.insert(pair, check_offers(offers));
                }
            }
            TunnelEvent::Host { conn, host, name } => {
                if let Some(pair) = self.tunnels.owner(conn) {
                    self.on_host(&pair, &host, &name);
                }
            }
            TunnelEvent::Checked { device, host, spot, same, fingerprint } => {
                self.on_checked(&device, &host, &spot, same, fingerprint, now)
            }
            TunnelEvent::Entries { pair, mut ports } => {
                ports.retain(|id, p| entry_id(id) && forward_port(*p));
                let keep = ports.clone();
                self.edit_tunnel(&pair, |t| t.entries.extend(keep));
                if self.device_of(&pair).is_some() {
                    self.tunnels.entries.insert(pair, ports);
                }
            }
            TunnelEvent::Unpaired { pair } => {
                if let Some(id) = self.device_of(&pair).map(|d| d.id.clone()) {
                    let _ = self.unpair(&id, false);
                }
            }
            TunnelEvent::PairStep { device, step } => {
                if let Some(p) = self.tunnels.pairing.get_mut(&device).filter(|p| p.error.is_none()) {
                    p.step = step;
                }
            }
            TunnelEvent::PairFailed { device, error: PairError::LoginOff } => self.wait_login(&device, now),
            TunnelEvent::PairFailed { device, error } => self.pair_failed(&device, error),
            TunnelEvent::Trial { device, card } => self.on_trial(device, card, now),
            TunnelEvent::Sending { now } => self.tunnels.sending = now,
            TunnelEvent::Received { pair, name, count } => {
                let Some(id) = self.device_of(&pair).map(|d| d.id.clone()) else { return };
                let lang = self.facts.lang;
                let notice = Notice {
                    id: format!("received-{id}"),
                    title: lang.received(&self.name(&id), &name, count),
                    button: lang.t(T::ShowInFinder).into(),
                    command: Command::Tunnel { action: TunnelCommand::ShowReceived },
                };
                self.notify(Cause::Received(id), notice);
            }
        }
    }

    fn on_trial(&mut self, device: Option<DeviceId>, card: Card, now: Millis) {
        if let Some(id) = &device {
            // 已经取消，或设备已经移除。
            if self.prefs.device(id).is_none() || !self.tunnels.pairing.get(id).is_some_and(|p| p.error.is_none()) {
                self.effects.push(Effect::Tunnel(TunnelEffect::Forget { pair: card.pair, tell: false }));
                return;
            }
            self.tunnels.pairing.insert(id.clone(), PairingView { step: PairStep::Verifying, error: None });
        }
        let tunnel = Tunnel {
            pair: card.pair.clone(),
            peer: card.machine,
            user: card.user,
            port: card.port,
            host_key: card.host_key,
            ..Default::default()
        };
        let trial = Trial { device, tunnel, name: card.name, host: card.host, until: now + TRIAL_LIMIT };
        self.tunnels.trials.insert(card.pair, trial);
    }

    /// 第一次连通，配对正式生效。
    fn adopt(&mut self, pair: &str, _: Millis) {
        let Some(trial) = self.tunnels.trials.remove(pair) else { return };
        let mut prefs = self.prefs.clone();
        let peer = trial.tunnel.peer.clone();
        let known = |d: &Device| d.tunnel.as_ref().is_some_and(|t| t.peer == peer);
        let id = trial.device.clone().or_else(|| prefs.devices.iter().find(|d| known(d)).map(|d| d.id.clone())).or_else(|| {
            let mut same = prefs.devices.iter().filter(|d| d.knows_host(&trial.host));
            same.next().map(|d| d.id.clone())
        });
        let id = id.unwrap_or_else(|| {
            let device = Device {
                name: trial.name.clone(),
                icon: DeviceIcon::guess(&trial.name),
                hosts: vec![trial.host.clone()],
                ..Default::default()
            };
            push_device(&mut prefs, device)
        });
        // 同一台 Mac 只保留一个配对。
        let mut old = vec![];
        let first = prefs.device(&id).is_some_and(|d| d.tunnel.is_none());
        for d in &mut prefs.devices {
            if (d.id == id || known(d))
                && let Some(t) = d.tunnel.take()
            {
                old.push(t.pair);
            }
        }
        if let Some(d) = prefs.device_mut(&id) {
            d.tunnel = Some(trial.tunnel);
            // 只有发起配对的一方自动打开对方的屏幕，否则插线后两台会互相打开。
            d.auto_open |= first && trial.device.is_some();
        }
        if self.commit_new(prefs).is_err() {
            if let Some(id) = &trial.device {
                self.pair_failed(id, PairError::Failed);
            }
            self.forget_pair(pair, true);
            return;
        }
        for pair in old {
            self.forget_pair(&pair, false);
        }
        if trial.device.is_some() {
            self.tunnels.pairing.remove(&id);
            self.tunnels.attempts.remove(&id);
        } else {
            let lang = self.facts.lang;
            let notice = Notice {
                id: format!("paired-{id}"),
                title: lang.paired(&self.name(&id)),
                button: lang.t(T::View).into(),
                command: Command::OpenWindow { page: Page::Device, device: Some(id.clone()) },
            };
            self.notify(Cause::Paired(id), notice);
        }
    }

    pub(super) fn is_paired(&self, id: &str) -> bool {
        self.prefs.device(id).is_some_and(|d| d.tunnel.is_some())
    }

    fn pair_failed(&mut self, id: &str, error: PairError) {
        if let Some(p) = self.tunnels.pairing.get_mut(id).filter(|p| p.error.is_none()) {
            p.error = Some(error);
        }
    }

    /// 改隧道自己的记录，不算用户编辑，不影响正在填写的表单。
    pub(super) fn edit_tunnel(&mut self, pair: &str, change: impl FnOnce(&mut Tunnel)) {
        let mut prefs = self.prefs.clone();
        let tunnel = prefs.devices.iter_mut().filter_map(|d| d.tunnel.as_mut()).find(|t| t.pair == pair);
        if let Some(t) = tunnel {
            change(t);
            // 没存上也不影响使用，下次变化时会再存。
            let _ = self.commit(prefs);
        }
    }

    // ---- 认出同一台 ----

    /// 隧道连着时对方报来的主机名。身份已经由密钥确认，直接更新。
    fn on_host(&mut self, pair: &str, host: &str, name: &str) {
        let Ok(host) = handoff::check_host(host) else { return };
        let Some(id) = self.device_of(pair).map(|d| d.id.clone()) else { return };
        // 已经属于另一台设备的不抢。
        let taken = self.prefs.devices.iter().any(|d| d.id != id && d.knows_host(&host));
        if !is_local_name(&host) || host == self.local_host || taken {
            return;
        }
        let mut prefs = self.prefs.clone();
        if let Some(d) = prefs.device_mut(&id) {
            d.hosts.retain(|h| !is_local_name(h));
            d.hosts.insert(0, host);
            d.instance = handoff::check_name(name).ok().or(d.instance.take());
        }
        // 不是用户的编辑，不改 rev。没存上时，下次连通会再收到。
        let _ = self.commit(prefs);
    }

    /// 附近广播里这个主机名或 IP 是哪台，返回主机名和电脑名称。对应不唯一时不算。
    pub(super) fn listed(&self, host: &str) -> Option<(String, String)> {
        let addr = host.parse::<IpAddr>().ok();
        self.only(|r| addr.map_or(r.host == host, |a| r.addrs.contains(&a)))
    }

    fn only(&self, pick: impl Fn(&Record) -> bool) -> Option<(String, String)> {
        let usable = |r: &Record| self.usable_iface(r.key.ifindex).is_some() && is_local_name(&r.host) && !self.is_self(&r.host, &r.addrs);
        let mut all = self.records.values().filter(|r| usable(r) && pick(r));
        let first = all.next()?;
        all.all(|r| r.host == first.host).then(|| (first.host.clone(), first.key.instance.clone()))
    }

    /// 连上没有配对的设备后，记下以后能认出它的依据。配对过的由隧道更新。
    pub(super) fn remember(&mut self, id: &str, path: &Path, now: Millis) {
        let spot = self.spot(path);
        self.learn_host(id, &spot, now);
        let Some(device) = self.prefs.device(id).filter(|d| d.tunnel.is_none()) else { return };
        // 只有 IP 的，先确认这个 IP 后面还是它，才能补主机名。
        let unnamed = !device.hosts.iter().any(|h| is_local_name(h)) && device.hosts.iter().any(|h| is_lan_address(h));
        let mark = (id.to_owned(), spot);
        if (device.known_fingerprint().is_none() || unnamed) && !self.trusted.contains(&mark) {
            let port = self.ssh_port(device, &mark.1);
            if self.scanning.insert(mark.clone()) {
                self.effects.push(Effect::ScanFingerprint { device: mark.0, spot: mark.1, port });
            }
        }
    }

    /// 只有 IP 或域名的设备，连上后按附近的广播补上主机名。保存过指纹的，要先在这个位置核对一致。
    pub(super) fn learn_host(&mut self, id: &str, spot: &Spot, now: Millis) {
        let Some(device) = self.prefs.device(id) else { return };
        let doubtful = device.known_fingerprint().is_some() && !self.trusted.contains(&(id.to_owned(), spot.clone()));
        if doubtful || self.mismatched.contains_key(id) || device.hosts.iter().any(|h| is_local_name(h)) {
            return;
        }
        let Some((host, instance)) = self.only(|r| r.key.ifindex == spot.ifindex && r.addrs.contains(&spot.addr)) else { return };
        if self.prefs.devices.iter().any(|d| d.knows_host(&host)) {
            return;
        }
        let addrs: HashSet<IpAddr> = self.records.values().filter(|r| r.host == host).flat_map(|r| r.addrs.iter().copied()).collect();
        self.note(id, now, |d| {
            // 同一个 IP 以后可能分给别的设备，不再需要。
            d.hosts.retain(|h| h.parse::<IpAddr>().map_or(true, |ip| !addrs.contains(&ip)));
            d.hosts.insert(0, host);
            d.instance = Some(instance);
        });
    }

    /// 第一次连上时记下指纹。已经有的绝不替换。
    pub(super) fn learn_fingerprint(&mut self, id: &str, spot: &Spot, found: &str, now: Millis) {
        let Some(device) = self.prefs.device(id).filter(|d| d.known_fingerprint().is_none()) else { return };
        // 读取期间用户可能改选了另一台。
        let here = |s: Service| self.all_paths(device, s).iter().any(|p| (p.ifindex, p.addr) == (spot.ifindex, spot.addr));
        if !Service::ALL.into_iter().any(here) {
            return;
        }
        self.note(id, now, |d| d.ssh_fingerprint = Some(found.to_owned()));
        if self.prefs.device(id).is_some_and(|d| d.ssh_fingerprint.is_some()) {
            self.trusted.insert((id.to_owned(), spot.clone()));
        }
    }

    /// 自动记下的内容，不是用户的编辑，不改 rev。没存上时过一会儿或下次连接再记。
    fn note(&mut self, id: &str, now: Millis, change: impl FnOnce(&mut Device)) {
        if now < self.resave_at {
            return;
        }
        let mut prefs = self.prefs.clone();
        if let Some(d) = prefs.device_mut(id) {
            change(d);
        }
        if self.commit(prefs).is_err() {
            self.resave_at = now + RESAVE;
        }
    }

    /// 屏幕共享还开着时，对方的广播可能晚一点才到。
    fn learn_live_hosts(&mut self, now: Millis) {
        let live = self.sessions.iter().filter_map(|((id, _), s)| match s {
            Session::Live { path, lost_at: None, .. } => Some((id.clone(), self.spot(path))),
            _ => None,
        });
        for (id, spot) in live.collect::<Vec<_>>() {
            self.learn_host(&id, &spot, now);
        }
    }

    /// 有了主机名，之前手动填的同一个地址就不再需要。它以后可能分给别的设备。
    fn drop_known_addresses(&mut self, now: Millis) {
        let mut prefs = self.prefs.clone();
        for d in prefs.devices.iter_mut().filter(|d| d.tunnel.is_some() && d.hosts.len() > 1) {
            let names: Vec<String> = d.hosts.iter().filter(|h| is_local_name(h)).cloned().collect();
            let found = self.records.values().filter(|r| names.contains(&r.host)).flat_map(|r| &r.addrs);
            let looked = names.iter().filter_map(|h| self.host_addrs.get(h)).flatten().map(|(_, a)| a);
            let addrs: HashSet<IpAddr> = found.chain(looked).copied().collect();
            d.hosts.retain(|h| h.parse::<IpAddr>().map_or(true, |ip| !addrs.contains(&ip)));
        }
        if prefs != self.prefs && now >= self.resave_at && self.commit(prefs).is_err() {
            self.resave_at = now + RESAVE;
        }
    }

    /// 原来的位置出现了别的机器。
    fn replaced(&self, device: &Device) -> bool {
        let machine = device.tunnel.as_ref().and_then(|t| self.tunnels.machines.get(&t.pair));
        self.mismatched.contains_key(&device.id) || machine.and_then(Machine::problem) == Some(TunnelProblem::HostKey)
    }

    /// 按原来的主机名或地址找不到这台设备了。
    fn is_lost(&self, device: &Device, now: Millis) -> bool {
        let machine = device.tunnel.as_ref().and_then(|t| self.tunnels.machines.get(&t.pair));
        if machine.is_some_and(|m| m.used().is_some()) || self.searching(now).is_some() {
            return false;
        }
        let named = self.records.values().any(|r| device.knows_host(&r.host) && self.usable_iface(r.key.ifindex).is_some());
        let paths = self.paths(device, Service::Ssh);
        let present = device.hosts.iter().any(|h| match h.parse::<IpAddr>() {
            // 地址总能解析，要看有没有回应。
            Ok(ip) => paths.iter().any(|p| p.addr == ip && self.status(p) != Status::Down),
            Err(_) => self.host_addrs.get(h).is_some_and(|a| !a.is_empty()),
        });
        self.replaced(device) || !(named || present)
    }

    /// 附近打开了远程登录、又不属于任何设备的 Mac，以及它们的地址，合适的在前。
    fn strangers(&self, device: &Device) -> BTreeMap<String, Vec<(Spot, u16)>> {
        let policy = self.policy(device);
        let mut out: BTreeMap<String, Vec<(Spot, u16)>> = BTreeMap::new();
        for r in self.records.values().filter(|r| r.key.service == Service::Ssh) {
            let taken = self.prefs.devices.iter().any(|d| d.knows_host(&r.host));
            let rejected = self.rejected.contains(&(device.id.clone(), r.host.clone()));
            let iface = self.usable_iface(r.key.ifindex).filter(|i| policy.allows(i.link));
            let Some(iface) = iface.filter(|_| !taken && !rejected && !self.is_self(&r.host, &r.addrs)) else { continue };
            let generation = self.iface_gen.get(&iface.index).copied().unwrap_or(0);
            let port = device.tunnel.as_ref().map(|t| t.port).or(device.ssh_port).unwrap_or(r.port);
            let spots = r.addrs.iter().map(|addr| (Spot { ifindex: iface.index, generation, addr: *addr }, port));
            out.entry(r.host.clone()).or_default().extend(spots);
        }
        out.retain(|_, spots| !spots.is_empty());
        let tier = |s: &Spot| self.ifaces.get(&s.ifindex).map(|i| i.link.tier());
        for spots in out.values_mut() {
            spots.sort_by_key(|(s, _)| (tier(s), is_link_local_v6(&s.addr), s.addr.is_ipv6()));
        }
        out
    }

    /// 这台附近的 Mac 马上会有核对结果，先不问用户。
    pub(super) fn unchecked(&self, device: &Device, host: &str) -> bool {
        let find = self.tunnels.finds.get(&(device.id.clone(), host.to_owned()));
        proof(device).is_some() && find.is_none_or(|f| f.fails == 0 && !f.done) && self.strangers(device).contains_key(host)
    }

    /// 有可靠依据的设备失联后，逐台核对附近的 Mac。
    pub(super) fn settle_hosts(&mut self, now: Millis) {
        self.learn_live_hosts(now);
        self.drop_known_addresses(now);
        if self.tunnels.finds_gen != self.generation {
            self.tunnels.finds_gen = self.generation;
            self.tunnels.finds.clear();
        }
        let mut wanted = vec![];
        for d in self.prefs.devices.iter().filter(|d| self.is_lost(d, now)) {
            let Some(proof) = proof(d) else { continue };
            wanted.extend(self.strangers(d).into_iter().map(|(host, spots)| (d.id.clone(), host, spots, proof.clone())));
        }
        let mut running = self.tunnels.finds.values().filter(|f| f.running.is_some()).count();
        for (device, host, spots, proof) in wanted {
            let find = self.tunnels.finds.entry((device.clone(), host.clone())).or_default();
            if find.done || find.running.is_some() || running >= MAX_FINDS {
                continue;
            }
            if now < find.next {
                let at = find.next;
                self.arm(at);
                continue;
            }
            // 上一个地址读不到时换一个。
            let (spot, port) = spots[usize::from(find.fails) % spots.len()].clone();
            find.running = Some(spot.clone());
            running += 1;
            self.effects.push(Effect::Tunnel(TunnelEffect::Find { device, host, spot, port, proof }));
        }
    }

    fn on_checked(&mut self, id: &str, host: &str, spot: &Spot, same: Option<bool>, fingerprint: Option<String>, now: Millis) {
        let key = (id.to_owned(), host.to_owned());
        let Some(find) = self.tunnels.finds.get_mut(&key).filter(|f| f.running.as_ref() == Some(spot)) else { return };
        find.running = None;
        match same {
            Some(false) => find.done = true,
            None => {
                find.fails += 1;
                find.done = find.fails >= FIND_TRIES;
                find.next = now + FIND_GAP * Millis::from(find.fails).pow(2);
            }
            Some(true) => {
                self.tunnels.finds.remove(&key);
                self.found_again(id, host, spot, fingerprint, now);
            }
        }
    }

    /// 主机密钥与配对时的相同，就是原来那台。
    fn found_again(&mut self, id: &str, host: &str, spot: &Spot, fingerprint: Option<String>, now: Millis) {
        let Some(device) = self.prefs.device(id).cloned() else { return };
        // 核对期间可能已经连上，或这个地址换了机器。
        let current = self.strangers(&device).get(host).is_some_and(|spots| spots.iter().any(|(s, _)| s == spot));
        if !current || !self.is_lost(&device, now) {
            return;
        }
        let Ok(host) = handoff::check_host(host) else { return };
        let replaced = self.replaced(&device);
        let instance = self.records.values().find(|r| r.host == host).map(|r| r.key.instance.clone());
        let mut prefs = self.prefs.clone();
        if let Some(d) = prefs.device_mut(&device.id) {
            // 局域网地址会分给别的设备，失效后不留。用户填的域名和公网地址另有用处。
            d.hosts.retain(|h| !replaced && !is_local_name(h) && !is_lan_address(h));
            d.hosts.insert(0, host.clone());
            d.instance = instance.or(d.instance.take());
        }
        if self.commit(prefs).is_err() {
            // 没存上，过一会儿重新核对。
            let find = Find { next: now + RESAVE, ..Default::default() };
            self.tunnels.finds.insert((id.to_owned(), host), find);
            return;
        }
        // 对不上的是另一台机器，不再与这台设备有关。
        if fingerprint.is_some() && fingerprint == device.known_fingerprint() {
            self.mismatched.remove(&device.id);
        }
        self.sessions.retain(|(d, _), s| *d != device.id || !matches!(s, Session::Failed { .. }));
        if let Some(m) = device.tunnel.as_ref().and_then(|t| self.tunnels.machines.get_mut(&t.pair))
            && replaced
        {
            m.unblock(now);
        }
        self.tunnels.kick(now);
    }

    // ---- 操作 ----

    pub(super) fn run_tunnel(&mut self, command: TunnelCommand, now: Millis) -> Result<(), CommandError> {
        match command {
            TunnelCommand::Pair { device, user } => self.start_pair(&device, user.as_deref(), now)?,
            TunnelCommand::CancelPair { device } => {
                self.tunnels.pairing.remove(&device);
                self.tunnels.attempts.remove(&device);
                self.effects.push(Effect::Tunnel(TunnelEffect::PairCancel { device: device.clone() }));
                let trials: Vec<String> =
                    self.tunnels.trials.iter().filter(|(_, t)| t.device.as_ref() == Some(&device)).map(|(p, _)| p.clone()).collect();
                for pair in trials {
                    self.tunnels.trials.remove(&pair);
                    self.forget_pair(&pair, true);
                }
            }
            TunnelCommand::InstallPeer { device } => {
                if self.tunnels.pairing.get(&device).is_none_or(|p| p.step != PairStep::AskInstall || p.error.is_some()) {
                    return Err(CommandError::NotAllowed);
                }
                self.tunnels.pairing.insert(device.clone(), PairingView { step: PairStep::Installing, error: None });
                self.effects.push(Effect::Tunnel(TunnelEffect::PairInstall { device }));
            }
            TunnelCommand::Unpair { device } => self.unpair(&device, true)?,
            TunnelCommand::Auto { device, on } => {
                let pair = self.change_tunnel(&device, |t| t.auto = on)?;
                if let Some(m) = self.tunnels.machines.get_mut(&pair) {
                    m.unblock(now);
                }
            }
            TunnelCommand::Retry { device } => {
                let pair = self.change_tunnel(&device, |_| {})?;
                if let Some(m) = self.tunnels.machines.get_mut(&pair) {
                    m.unblock(now);
                }
            }
            TunnelCommand::Share { device, service, on } => {
                if !FORWARDED.contains(&service) {
                    return Err(CommandError::NoAddress);
                }
                self.change_tunnel(&device, |t| {
                    t.hidden.retain(|s| *s != service);
                    if !on {
                        t.hidden.push(service);
                    }
                })?;
            }
            TunnelCommand::Web { device, on } => drop(self.change_tunnel(&device, |t| t.web = on)?),
            TunnelCommand::Allow { device, port, program, on } => {
                let program = handoff::check_name(&program)?;
                if on && !self.forwardable(port) {
                    return Err(handoff::InvalidInput::Port.into());
                }
                self.change_tunnel(&device, |t| {
                    t.allowed.retain(|a| a.port != port);
                    if on {
                        t.allowed.push(AllowedPort { port, program });
                    }
                })?;
            }
            TunnelCommand::Open { device, offer } => {
                let (offer, port) = self.entry(&device, &offer)?;
                self.open_entry(&device, offer.service, port);
            }
            TunnelCommand::Copy { device, offer } => {
                let (_, port) = self.entry(&device, &offer)?;
                self.effects.push(Effect::Copy(entry_address(port)));
            }
            TunnelCommand::AutoReconnect { device, on } => {
                self.change_tunnel(&device, |t| t.auto_reconnect = on)?;
                self.adopt_screen(&device, on, now);
            }
            TunnelCommand::AllowReconnect { device, on } => drop(self.change_tunnel(&device, |t| t.allow_reconnect = on)?),
            TunnelCommand::Receive { device, on } => drop(self.change_tunnel(&device, |t| t.receive = on)?),
            TunnelCommand::ShowSend => self.effects.push(Effect::Tunnel(TunnelEffect::ShowSend)),
            TunnelCommand::RetrySend => self.effects.push(Effect::Tunnel(TunnelEffect::RetrySend)),
            TunnelCommand::CancelSend => self.effects.push(Effect::Tunnel(TunnelEffect::CancelSend)),
            TunnelCommand::ShowReceived => self.effects.push(Effect::Tunnel(TunnelEffect::ShowReceived)),
        }
        Ok(())
    }

    fn change_tunnel(&mut self, id: &str, change: impl FnOnce(&mut Tunnel)) -> Result<String, CommandError> {
        let mut prefs = self.prefs.clone();
        let device = prefs.device_mut(id).ok_or(CommandError::UnknownDevice)?;
        let tunnel = device.tunnel.as_mut().ok_or(CommandError::NotAllowed)?;
        change(tunnel);
        let pair = tunnel.pair.clone();
        self.commit(prefs)?;
        Ok(pair)
    }

    fn start_pair(&mut self, id: &str, user: Option<&str>, now: Millis) -> Result<(), CommandError> {
        let user = user.map(handoff::check_user).transpose()?.flatten();
        self.device(id)?;
        if self.tunnels.pairing.get(id).is_some_and(|p| p.error.is_none()) {
            return Ok(());
        }
        let attempt = self.tunnels.attempts.entry(id.to_owned()).or_default();
        attempt.user = user.or(attempt.user.take());
        self.sign_in(id, now)
    }

    fn sign_in(&mut self, id: &str, now: Millis) -> Result<(), CommandError> {
        let device = self.device(id)?.clone();
        let mut view = PairingView { step: PairStep::SigningIn, error: None };
        let path = self.ssh_path(&device, now).or_else(|| {
            let open = |p: &Path| self.policy(&device).allows(p.link) && self.status(p) != Status::Down;
            self.paths(&device, Service::Ssh).into_iter().filter(open).min_by_key(|p| p.link.tier())
        });
        match path {
            _ if self.identity_problem(&device, now).is_some() => view.error = Some(PairError::HostKey),
            Some(path) => {
                // 用户以前多半用主机名登录过，按它去核对已知的主机公钥。
                let host = device.hosts.iter().find(|h| h.parse::<IpAddr>().is_err()).or(device.hosts.first()).cloned();
                let typed = self.tunnels.attempts.get(id).and_then(|a| a.user.clone());
                self.effects.push(Effect::Tunnel(TunnelEffect::Pair {
                    device: id.to_owned(),
                    host: host.unwrap_or_else(|| path.addr.to_string()),
                    path,
                    user: typed.or_else(|| device.login_user().map(str::to_owned)),
                    fingerprint: device.known_fingerprint(),
                }));
            }
            None if self.login_refused(&device) => {
                self.tunnels.attempts.entry(id.to_owned()).or_default().since = now;
                view.step = PairStep::WaitingLogin;
            }
            None => view.error = Some(PairError::Unreachable),
        }
        self.tunnels.pairing.insert(id.to_owned(), view);
        Ok(())
    }

    /// 登录时才发现对方没有打开远程登录，改为等待。
    fn wait_login(&mut self, id: &str, now: Millis) {
        let Some(p) = self.tunnels.pairing.get_mut(id).filter(|p| p.error.is_none()) else { return };
        p.step = PairStep::WaitingLogin;
        self.tunnels.attempts.entry(id.to_owned()).or_default().since = now;
        // 之前测通的结论已经过时。
        let Some(device) = self.prefs.device(id).cloned() else { return };
        for path in self.paths(&device, Service::Ssh) {
            self.health.remove(&path);
        }
    }

    fn waits_login(&self, id: &str) -> bool {
        self.tunnels.pairing.get(id).is_some_and(|p| p.step == PairStep::WaitingLogin && p.error.is_none())
    }

    /// 正在等对方打开远程登录时，多久再测一次。
    pub(super) fn login_poll(&self, id: &str, now: Millis) -> Option<Millis> {
        let since = self.tunnels.attempts.get(id).filter(|_| self.waits_login(id))?.since;
        (now < since + LOGIN_POLL_FOR).then_some(LOGIN_POLL)
    }

    /// 对方打开了远程登录，接着配对。
    fn resume_pairing(&mut self, now: Millis) {
        let waiting: Vec<Device> = self.prefs.devices.iter().filter(|d| self.waits_login(&d.id)).cloned().collect();
        for device in waiting {
            if self.ssh_path(&device, now).is_some_and(|p| self.status(&p) == Status::Up) {
                let _ = self.sign_in(&device.id, now);
            }
        }
    }

    fn login_refused(&self, device: &Device) -> bool {
        let refused = |p: &Path| self.health.get(p).and_then(|h| h.last_error) == Some(ProbeError::Refused);
        self.paths(device, Service::Ssh).iter().any(refused)
    }

    fn unpair(&mut self, id: &str, tell: bool) -> Result<(), CommandError> {
        let mut prefs = self.prefs.clone();
        let device = prefs.device_mut(id).ok_or(CommandError::UnknownDevice)?;
        let Some(tunnel) = device.tunnel.take() else { return Ok(()) };
        self.commit(prefs)?;
        self.forget_pair(&tunnel.pair, tell);
        Ok(())
    }

    /// 关闭连接和入口，删除密钥和授权。`tell` 表示也通知对方。
    pub(super) fn forget_pair(&mut self, pair: &str, tell: bool) {
        self.tunnels.machines.remove(pair);
        self.tunnels.offers.remove(pair);
        self.tunnels.served.remove(pair);
        self.tunnels.wanted.remove(pair);
        self.tunnels.entries.remove(pair);
        self.effects.push(Effect::Tunnel(TunnelEffect::Forget { pair: pair.to_owned(), tell }));
    }

    pub(super) fn forget_pairing(&mut self, id: &str) {
        let _ = self.run_tunnel(TunnelCommand::CancelPair { device: id.to_owned() }, 0);
    }

    fn forwardable(&self, port: u16) -> bool {
        forward_port(port)
            && !self.records.values().any(|r| r.key.service == Service::Screen && r.port == port && self.is_self(&r.host, &r.addrs))
            && !self.tunnels.local.ports.iter().any(|p| {
                p.port == port && matches!(p.program.to_ascii_lowercase().as_str(), "screensharingd" | "applevncserver" | "ardagent")
            })
    }

    // 旧端可能把非标准 RFB 端口当作普通服务。对端稍后才发出 Bonjour
    // 记录时也要重算，撤掉已建立的入口，保留同一条隧道上的其他流。
    fn peer_offer(&self, device: &Device, offer: &Offer) -> bool {
        let Some(port) = offer.id.strip_prefix("port-").and_then(|s| s.parse::<u16>().ok()) else {
            return true;
        };
        !self.records.values().any(|r| r.key.service == Service::Screen && r.port == port && device.knows_host(&r.host))
    }

    fn entry(&self, id: &str, offer: &str) -> Result<(Offer, u16), CommandError> {
        let device = self.device(id)?;
        let pair = &device.tunnel.as_ref().ok_or(CommandError::NotAllowed)?.pair;
        let port = self.tunnels.entries.get(pair).and_then(|e| e.get(offer)).copied();
        let offer = self.tunnels.offers.get(pair).and_then(|o| o.iter().find(|o| o.id == offer)).cloned();
        offer
            .filter(|o| entry_id(&o.id) && self.peer_offer(device, o))
            .zip(port.filter(|p| forward_port(*p)))
            .ok_or(CommandError::NoAddress)
    }

    /// 用系统应用打开入口，与直连时用同样的用户名和共享文件夹。
    pub(super) fn open_entry(&mut self, id: &str, service: Option<Service>, port: u16) {
        if service == Some(Service::Screen) || !forward_port(port) {
            return;
        }
        let device = self.prefs.device(id);
        let url = match service {
            Some(s) => {
                let path = Path { service: s, link: Link::Other, ifindex: 0, addr: std::net::Ipv4Addr::LOCALHOST.into(), port };
                handoff::url(&path, device.and_then(Device::login_user), device.and_then(|d| d.share.as_deref()))
            }
            None => Some(format!("http://{}", entry_address(port))),
        };
        if let Some(url) = url {
            self.effects.push(Effect::Tunnel(TunnelEffect::Open { service, url }));
        }
    }

    /// 直连不可用时，经隧道打开这项服务所用的端口和线路。
    pub(super) fn through_tunnel(&self, device: &Device, service: Service) -> Option<(u16, Link)> {
        if !FORWARDED.contains(&service) {
            return None;
        }
        let (_, port) = self.entry(&device.id, system_id(service)).ok()?;
        let machine = self.tunnels.machines.get(&device.tunnel.as_ref()?.pair)?;
        machine.used()?;
        Some((port, machine.path().map_or(Link::Other, |p| p.link)))
    }

    // ---- 收尾 ----

    fn ssh_path(&self, device: &Device, now: Millis) -> Option<Path> {
        self.choice(device, Service::Ssh, self.policy(device), &[], now).path
    }

    pub(super) fn settle_tunnels(&mut self, now: Millis) {
        self.resume_pairing(now);
        let late: Vec<String> = self.tunnels.trials.iter().filter(|(_, t)| now >= t.until).map(|(p, _)| p.clone()).collect();
        for pair in late {
            if let Some(id) = self.tunnels.trials.remove(&pair).and_then(|t| t.device) {
                self.pair_failed(&id, PairError::NotVerified);
            }
            self.forget_pair(&pair, false);
        }
        let mut all: Vec<(Option<Device>, Tunnel, Option<bool>)> =
            self.prefs.devices.iter().filter_map(|d| Some((Some(d.clone()), d.tunnel.clone()?, None))).collect();
        for t in self.tunnels.trials.values() {
            let device = t.device.as_ref().and_then(|id| self.prefs.device(id)).cloned();
            all.push((device, t.tunnel.clone(), Some(t.device.is_some())));
        }
        let trials: Vec<Millis> = self.tunnels.trials.values().map(|t| t.until).collect();
        trials.into_iter().for_each(|at| self.arm(at));
        for (device, tunnel, trial) in all {
            self.settle_tunnel(device.as_ref(), &tunnel, trial, now);
        }
        self.settle_ports();
    }

    fn settle_tunnel(&mut self, device: Option<&Device>, tunnel: &Tunnel, trial: Option<bool>, now: Millis) {
        let path = device
            .filter(|d| self.identity_problem(d, now).is_none())
            .and_then(|d| self.ssh_path(d, now))
            .map(|p| (Path { port: tunnel.port, ..p.clone() }, self.tunnels.epoch(p.ifindex)));
        let state = Now {
            at: now,
            on: tunnel.auto,
            trial,
            leads: self.prefs.machine < tunnel.peer,
            login: self.tunnels.local.login,
            known: tunnel.host_key.is_some(),
            path,
        };
        let policy = device.map_or(RoutePolicy::Auto, |d| self.policy(d));
        let ifaces = &self.ifaces;
        let epochs: HashMap<u32, u64> = ifaces.keys().map(|i| (*i, self.tunnels.epoch(*i))).collect();
        let alive = |p: &Path, epoch: u64| {
            policy.allows(p.link)
                && epochs.get(&p.ifindex) == Some(&epoch)
                && ifaces.get(&p.ifindex).is_some_and(|i| i.usable() && i.link == p.link)
        };
        let next = &mut self.tunnels.next;
        let machine = self.tunnels.machines.entry(tunnel.pair.clone()).or_default();
        let (acts, wake) = machine.step(&state, alive, || {
            *next += 1;
            *next
        });
        let (used, problem) = (machine.used(), machine.problem());
        if let Some(at) = wake {
            self.arm(at);
        }
        for act in acts {
            self.effects.push(Effect::Tunnel(match act {
                Act::Dial { conn, path } => TunnelEffect::Dial { conn, path, tunnel: Box::new(tunnel.clone()) },
                Act::Drop(conn) => TunnelEffect::Close { conn, drain: false },
                Act::Retire(conn) => TunnelEffect::Close { conn, drain: true },
                Act::Use(conn) => TunnelEffect::Use { pair: tunnel.pair.clone(), conn },
            }));
        }
        if trial.is_some() {
            // 配对时密钥就被拒绝，再等也不会好。
            if let (Some(problem), Some(Trial { device: Some(id), .. })) = (problem, self.tunnels.trials.get(&tunnel.pair).cloned()) {
                self.tunnels.trials.remove(&tunnel.pair);
                self.pair_failed(&id, if problem == TunnelProblem::Version { PairError::Incompatible } else { PairError::NotVerified });
                self.forget_pair(&tunnel.pair, false);
            }
            return;
        }
        self.sync_services(device, tunnel, used.is_some());
    }

    /// 自己开放什么、为对方的服务监听哪些入口，变了才通知执行层。
    fn sync_services(&mut self, device: Option<&Device>, tunnel: &Tunnel, up: bool) {
        let pair = &tunnel.pair;
        if !up {
            self.tunnels.offers.remove(pair);
        }
        let served = up.then(|| self.serving(tunnel));
        if self.tunnels.served.get(pair) != served.as_ref() {
            match &served {
                Some(s) => drop(self.tunnels.served.insert(pair.clone(), s.clone())),
                None => drop(self.tunnels.served.remove(pair)),
            }
            self.effects.push(Effect::Tunnel(TunnelEffect::Serve { pair: pair.clone(), served }));
        }
        let wanted: Vec<String> = self
            .tunnels
            .offers
            .get(pair)
            .into_iter()
            .flatten()
            .filter(|o| entry_id(&o.id) && device.is_none_or(|d| self.peer_offer(d, o)))
            .map(|o| o.id.clone())
            .collect();
        if self.tunnels.wanted.get(pair).map_or(!wanted.is_empty(), |w| *w != wanted) {
            let ports = wanted.iter().map(|id| (id.clone(), tunnel.entries.get(id).copied())).collect();
            self.tunnels.entries.entry(pair.clone()).or_default().retain(|id, _| wanted.contains(id));
            self.tunnels.wanted.insert(pair.clone(), wanted);
            self.effects.push(Effect::Tunnel(TunnelEffect::Listen { pair: pair.clone(), ports }));
        }
    }

    fn serving(&self, tunnel: &Tunnel) -> Vec<Served> {
        let local = &self.tunnels.local;
        let files = tunnel.receive.then(|| Served { offer: Offer { id: DROP.into(), service: None, name: DROP.into() }, port: 0 });
        let system = FORWARDED
            .into_iter()
            .filter(|s| local.on(*s) && self.forwardable(s.default_port()) && !tunnel.hidden.contains(s))
            .map(|s| Served {
                offer: Offer { id: system_id(s).into(), service: Some(s), name: self.facts.lang.service(s).into() },
                port: s.default_port(),
            });
        let mut seen = HashSet::new();
        let open = |p: &&LocalPort| {
            let allowed = tunnel.allowed.iter().any(|a| a.port == p.port && a.program == p.program);
            self.forwardable(p.port) && (allowed || tunnel.web && p.web.is_some())
        };
        let ports = local.ports.iter().filter(open).filter(move |p| seen.insert(p.port));
        let ports = ports.map(|p| Served { offer: Offer { id: port_id(p.port), service: None, name: p.label() }, port: p.port });
        files.into_iter().chain(system).chain(ports).collect()
    }

    /// 允许过的端口被别的程序占用了。
    pub(super) fn port_taken(&self, id: &str, port: u16) -> bool {
        let Some(tunnel) = self.prefs.device(id).and_then(|d| d.tunnel.as_ref()) else { return false };
        let mut now = self.tunnels.local.ports.iter().filter(|p| p.port == port).peekable();
        tunnel.allowed.iter().any(|a| a.port == port && now.peek().is_some() && !now.any(|p| p.program == a.program))
    }

    fn settle_ports(&mut self) {
        let mut taken = vec![];
        for d in &self.prefs.devices {
            for a in d.tunnel.iter().flat_map(|t| &t.allowed) {
                let notice = format!("port-{}-{}", d.id, a.port);
                if self.port_taken(&d.id, a.port) && !self.posted.contains_key(&notice) {
                    taken.push((notice, d.id.clone(), a.port));
                }
            }
        }
        for (notice, id, port) in taken {
            let lang = self.facts.lang;
            let command = Command::OpenWindow { page: Page::Device, device: Some(id.clone()) };
            let notice = Notice { id: notice, title: lang.port_taken(port), button: lang.t(T::View).into(), command };
            self.notify(Cause::Port(id, port), notice);
        }
    }

    // ---- 快照 ----

    pub(super) fn tunnel_view(&self, device: &Device, now: Millis) -> Option<TunnelView> {
        let tunnel = device.tunnel.as_ref()?;
        let machine = self.tunnels.machines.get(&tunnel.pair);
        let mut state = machine.map_or(TunnelState::Waiting, |m| m.state(tunnel.auto, now));
        let mut problem = machine.and_then(Machine::problem).filter(|_| state == TunnelState::Blocked);
        if state == TunnelState::Waiting && !self.tunnels.local.login && self.login_refused(device) {
            (state, problem) = (TunnelState::Blocked, Some(TunnelProblem::LoginOff));
        }
        let entries = self.tunnels.entries.get(&tunnel.pair);
        let offered = || self.tunnels.offers.get(&tunnel.pair).into_iter().flatten();
        let offers = offered().filter(|o| entry_id(&o.id) && self.peer_offer(device, o)).map(|o| OfferView {
            id: o.id.clone(),
            service: o.service,
            name: o.service.map_or_else(|| o.name.clone(), |s| self.facts.lang.service(s).into()),
            address: entries.and_then(|e| e.get(&o.id)).map(|p| entry_address(*p)),
        });
        let mut ports: Vec<PortView> = self
            .tunnels
            .local
            .ports
            .iter()
            .filter(|p| self.forwardable(p.port))
            .map(|p| PortView {
                port: p.port,
                program: p.program.clone(),
                allowed: tunnel.allowed.contains(&AllowedPort { port: p.port, program: p.program.clone() }),
                running: true,
                web: p.web.is_some(),
            })
            .collect();
        for a in &tunnel.allowed {
            if self.forwardable(a.port) && !ports.iter().any(|p| p.port == a.port && p.program == a.program) {
                ports.push(PortView { port: a.port, program: a.program.clone(), allowed: true, running: false, web: false });
            }
        }
        ports.sort_by(|a, b| (a.port, &a.program).cmp(&(b.port, &b.program)));
        let shared =
            FORWARDED.into_iter().map(|s| ShareView { service: s, on: !tunnel.hidden.contains(&s), available: self.tunnels.local.on(s) });
        Some(TunnelView {
            auto: tunnel.auto,
            state,
            problem,
            link: machine.and_then(Machine::path).map(|p| p.link),
            offers: offers.collect(),
            shared: shared.collect(),
            web: tunnel.web,
            ports,
            reconnect: self.reconnect_state(device),
            auto_reconnect: tunnel.auto_reconnect,
            allow_reconnect: tunnel.allow_reconnect,
            receive: tunnel.receive,
            accepts: offered().any(|o| o.id == DROP),
        })
    }

    /// 现在可以拖文件传给谁。
    pub fn targets(&self, s: &Snapshot) -> Vec<Target> {
        targets(s, |id| Some(self.device(id).ok()?.tunnel.as_ref()?.pair.clone()))
    }

    pub(super) fn sending_view(&self) -> Option<SendingView> {
        let Sending { pair, percent, state, queued } = self.tunnels.sending.clone()?;
        let id = self.device_of(&pair)?.id.clone();
        Some(SendingView { name: self.name(&id), percent, state, queued })
    }

    pub(super) fn pairing_view(&self, id: &str) -> Option<PairingView> {
        self.tunnels.pairing.get(id).cloned()
    }
}

fn proof(device: &Device) -> Option<Proof> {
    let key = device.tunnel.as_ref().and_then(|t| t.host_key.clone()).map(Proof::Key);
    key.or_else(|| device.ssh_fingerprint.clone().map(Proof::Fingerprint))
}

fn is_local_name(host: &str) -> bool {
    host.ends_with(".local")
}

fn is_lan_address(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => false,
    }
}

pub fn entry_address(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

/// 对方的协议版本能不能一起用。
pub fn compatible(protocol: u32) -> bool {
    protocol == TUNNEL_PROTOCOL
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum TunnelEvent {
    Expiry {
        conn: ConnId,
        generation: u64,
        message: crate::tunnel_wire::Expiry,
    },
    /// 本机打开的服务。
    Local {
        local: LocalServices,
    },
    /// 对方连过来，还没有打招呼。
    Incoming {
        conn: ConnId,
        pair: String,
    },
    /// 双方打过招呼，标识和版本都对。
    Up {
        conn: ConnId,
        host_key: Option<String>,
    },
    Down {
        conn: ConnId,
        reason: DownReason,
    },
    Offers {
        conn: ConnId,
        offers: Vec<Offer>,
    },
    /// 对方现在的主机名和电脑名称。
    Host {
        conn: ConnId,
        host: String,
        name: String,
    },
    /// 附近一台 Mac 的核对结果。`same` 为空表示没读到。
    Checked {
        device: DeviceId,
        host: String,
        spot: Spot,
        same: Option<bool>,
        fingerprint: Option<String>,
    },
    /// 入口已经在这些端口上监听。
    Entries {
        pair: String,
        ports: BTreeMap<String, u16>,
    },
    Unpaired {
        pair: String,
    },
    PairStep {
        device: DeviceId,
        step: PairStep,
    },
    PairFailed {
        device: DeviceId,
        error: PairError,
    },
    /// 双方已经交换信息，等隧道密钥连通。对方发起时 `device` 为空。
    Trial {
        device: Option<DeviceId>,
        card: Card,
    },
    /// 传文件的进度。没有在传时为空。
    Sending {
        now: Option<Sending>,
    },
    /// 收下了对方拖过来的一批文件。
    Received {
        pair: String,
        name: String,
        count: usize,
    },
}

/// 认出一台 Mac 的依据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// 配对时的主机公钥。
    Key(String),
    /// 用户核对过的指纹。
    Fingerprint(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TunnelEffect {
    Expiry {
        conn: ConnId,
        generation: u64,
        message: crate::tunnel_wire::Expiry,
    },
    Dial {
        conn: ConnId,
        path: Path,
        tunnel: Box<Tunnel>,
    },
    /// 接受对方的连接，并核对设备标识。
    Accept {
        conn: ConnId,
        pair: String,
        peer: String,
    },
    Close {
        conn: ConnId,
        drain: bool,
    },
    Use {
        pair: String,
        conn: Option<ConnId>,
    },
    /// 开放给对方的服务。为空表示断开着，与“连着但什么都不开放”不同：收到一半的文件要留着接着传。
    Serve {
        pair: String,
        served: Option<Vec<Served>>,
    },
    /// 只为这些服务监听入口，附上次用的端口。
    Listen {
        pair: String,
        ports: Vec<(String, Option<u16>)>,
    },
    Forget {
        pair: String,
        tell: bool,
    },
    /// 核对这个地址是不是原来那台，不登录。
    Find {
        device: DeviceId,
        host: String,
        spot: Spot,
        port: u16,
        proof: Proof,
    },
    Pair {
        device: DeviceId,
        path: Path,
        host: String,
        user: Option<String>,
        fingerprint: Option<String>,
    },
    PairInstall {
        device: DeviceId,
    },
    PairCancel {
        device: DeviceId,
    },
    /// 经入口打开。
    Open {
        service: Option<Service>,
        url: String,
    },
    ShowSend,
    RetrySend,
    CancelSend,
    ShowReceived,
}
