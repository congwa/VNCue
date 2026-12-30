//! 正在进行的屏幕共享：谁在控制这台 Mac，以及正在用的连接的实时延迟。

use super::*;

/// 断开后这么久以内又连上，算同一次，不再通知。
const RETURN: Millis = 60_000;
/// 连续这么多次没读到，不再相信之前看到的。
const MISSES: u32 = 3;
/// 某一次没有测到时，之前的延迟还能用多久。
const FRESH: Millis = 10_000;

/// 正在看这台 Mac 屏幕的一条连接。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewer {
    pub remote: IpAddr,
    pub ifindex: u32,
}

/// 测到的一次往返耗时。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Echo {
    pub addr: IpAddr,
    pub ifindex: u32,
    pub micros: u64,
}

#[derive(Default)]
pub(super) struct Live {
    viewers: Vec<Viewer>,
    misses: u32,
    echoes: HashMap<(IpAddr, u32), (u64, Millis)>,
    /// 刚离开的，以及离开的时间。
    left: HashMap<IpAddr, Millis>,
}

impl Engine {
    /// `viewers` 为空表示这次没能读到，不代表没有人。
    pub(super) fn on_live(&mut self, viewers: Option<Vec<Viewer>>, echoes: Vec<Echo>, now: Millis) {
        for e in echoes {
            let slot = self.live.echoes.entry((e.addr, e.ifindex)).or_insert((e.micros, now));
            // 单次起伏大，与上一次各取一半，数字不会来回跳。
            *slot = ((slot.0 + e.micros) / 2, now);
        }
        self.live.echoes.retain(|_, (_, at)| now < *at + FRESH);
        self.live.misses = if viewers.is_some() { 0 } else { self.live.misses + 1 };
        let next = match viewers {
            Some(viewers) => viewers,
            None if self.live.misses >= MISSES => vec![],
            None => return,
        };
        let before = std::mem::replace(&mut self.live.viewers, next);
        self.live.left.retain(|_, at| now < *at + RETURN);
        for v in &before {
            if !self.watched_by(v.remote) {
                self.live.left.insert(v.remote, now);
            }
        }
        let known: HashSet<IpAddr> = before.iter().map(|v| v.remote).chain(self.live.left.keys().copied()).collect();
        let mut told = HashSet::new();
        for v in self.live.viewers.clone() {
            self.live.left.remove(&v.remote);
            if !known.contains(&v.remote) && told.insert(v.remote) {
                self.tell_watched(&v);
            }
        }
    }

    pub(super) fn watched_by(&self, remote: IpAddr) -> bool {
        self.live.viewers.iter().any(|v| v.remote == remote)
    }

    /// 被控制与线路提醒无关，总是告诉用户。
    fn tell_watched(&mut self, viewer: &Viewer) {
        let (view, lang) = (self.viewer_view(viewer), self.facts.lang);
        let (button, command) = match &view.device {
            Some(id) => (T::View, Command::OpenWindow { page: Page::Device, device: Some(id.clone()) }),
            None => (T::SharingSettings, Command::OpenSharingSettings),
        };
        let notice = Notice {
            id: format!("watched-{}", viewer.remote),
            title: lang.watched(&view.name, view.link),
            button: lang.t(button).into(),
            command,
        };
        self.notify(Cause::Watched(viewer.remote), notice);
    }

    /// 正在使用的连接最近测到的延迟。
    pub(super) fn live_latency(&self, addr: IpAddr, ifindex: u32) -> Option<f64> {
        self.live.echoes.get(&(addr, ifindex)).map(|(micros, _)| to_ms(*micros))
    }

    /// 每台一行。同一台有几条连接时，只列最好的那条。
    pub(super) fn viewers(&self) -> Vec<ViewerView> {
        let mut out: Vec<ViewerView> = vec![];
        for view in self.live.viewers.iter().map(|v| self.viewer_view(v)) {
            let same = out.iter_mut().find(|o| o.name == view.name && o.device == view.device);
            let tier = |v: &ViewerView| v.link.map_or(u8::MAX, Link::tier);
            match same {
                Some(old) if tier(&view) < tier(old) => *old = view,
                Some(_) => {}
                None => out.push(view),
            }
        }
        out
    }

    fn viewer_view(&self, viewer: &Viewer) -> ViewerView {
        let link = self.ifaces.get(&viewer.ifindex).map(|i| i.link).or(is_tailnet(&viewer.remote).then_some(Link::Tailscale));
        let latency_ms = self.live_latency(viewer.remote, viewer.ifindex);
        let here = |d: &&Device| Service::ALL.into_iter().any(|s| self.all_paths(d, s).iter().any(|p| p.addr == viewer.remote));
        if let Some(d) = self.prefs.devices.iter().find(here) {
            return ViewerView { name: self.prefs.label(d), device: Some(d.id.clone()), icon: d.icon, link, latency_ms };
        }
        if viewer.remote.is_loopback() {
            let name = self.facts.lang.t(T::ViaTunnel).into();
            return ViewerView { name, device: None, icon: DeviceIcon::default(), link: None, latency_ms: None };
        }
        let nearby = self.records.values().find(|r| r.addrs.contains(&viewer.remote)).map(|r| r.key.instance.clone());
        let node = || match &self.tailnet {
            TailnetState::Running(nodes) => nodes.iter().find(|n| n.address.parse() == Ok(viewer.remote)).map(|n| n.name.clone()),
            _ => None,
        };
        let name = nearby.or_else(node);
        let icon = name.as_deref().map(DeviceIcon::guess).unwrap_or_default();
        ViewerView { name: name.unwrap_or_else(|| viewer.remote.to_string()), device: None, icon, link, latency_ms }
    }

    /// 这台 Mac 正在控制的位置，要持续测量延迟。
    pub fn live_targets(&self) -> Vec<(IpAddr, u32)> {
        let live = |s: &Session| match s {
            Session::Live { path, observed: true, lost_at: None, .. } => Some((path.addr, path.ifindex)),
            _ => None,
        };
        self.sessions.iter().filter(|((_, service), _)| *service == Service::Screen).filter_map(|(_, s)| live(s)).collect()
    }

    /// 还有内容要更新或清掉。
    pub fn is_live(&self) -> bool {
        !self.live.viewers.is_empty() || !self.live.echoes.is_empty() || !self.live_targets().is_empty()
    }

    /// 已经有本地网络权限，主动发包不会让系统弹出授权。
    pub fn may_ping(&self) -> bool {
        self.access == Access::Granted
    }
}
