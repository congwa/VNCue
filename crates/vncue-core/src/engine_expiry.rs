//! 只有两端都观察到的同一条直连才能参与。编号只在当前已验证的控制流内有效。
//! 时间只用来淘汰过时证据，永远不会因为计时满八小时主动断开或打开。
use super::*;
use crate::{tunnel::ConnId, tunnel_wire::Expiry};

const WINDOW: Millis = 10_000;
const GAP: Millis = 7_000;
const HISTORY: Millis = 15_000; // 长于被控端读取系统日志的窗口

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbound {
    pub daemon: u32,
    pub ifindex: u32,
    pub flow: ScreenFlow,
    pub watching: bool,
}

#[derive(Default)]
pub(super) struct Recovery {
    client: Option<Client>,
    inbound: Option<(Inbound, Millis)>,
    host: Option<Host>,
}

#[derive(Clone, Copy, PartialEq)]
struct Binding {
    conn: ConnId,
    generation: u64,
}

struct Host {
    binding: Binding,
    screen: Inbound,
    since: Millis,
    phase: Serving,
}

enum Serving {
    Watching,
    Reading { ticket: u64, until: Millis },
    Reported { until: Millis },
    Confirmed { until: Millis },
}

struct Client {
    device: DeviceId,
    phase: Phase,
}

enum Phase {
    // 明确从 VNCue 发起，或用户在使用中开启。不能仅凭系统里已有连接自动接管。
    Intent { until: Millis },
    Tracking(Tracking),
}

struct Tracking {
    path: Path,
    epoch: u64,
    flow: ScreenFlow,
    binding: Binding,
    last: Millis,
    media_until: Millis,
    owner: i32,
    foreground: bool,
    media: bool,
    state: State,
}

#[derive(Clone, Copy)]
enum State {
    Offering { retry: Millis },
    Armed,
    // 掉线与对方的消息可能乱序，二者的有效期共用最早的截止时间。
    Ending { until: Millis, overdue: bool, first_empty: Option<Millis> },
    Checking { until: Millis },
    Verifying { request: u64, until: Millis },
}

impl State {
    fn deadline(self) -> Option<Millis> {
        match self {
            Self::Ending { until, .. } | Self::Checking { until } | Self::Verifying { until, .. } => Some(until),
            _ => None,
        }
    }
}

impl Engine {
    fn send_expiry(&mut self, binding: Binding, message: Expiry) {
        self.effects.push(Effect::Tunnel(TunnelEffect::Expiry { conn: binding.conn, generation: binding.generation, message }));
    }

    fn permitted(&self, conn: ConnId, host: bool) -> Option<&Device> {
        if self.locked || self.access != Access::Granted {
            return None;
        }
        self.prefs.devices.iter().find(|d| {
            self.control_conn(d) == Some(conn) && d.tunnel.as_ref().is_some_and(|t| if host { t.allow_reconnect } else { t.auto_reconnect })
        })
    }

    fn unique_screen(&self, ip: IpAddr, index: u32) -> Option<&Device> {
        if ip.is_loopback() || ip.is_unspecified() || index == 0 {
            return None;
        }
        let mut possible = self
            .prefs
            .devices
            .iter()
            .filter(|d| Service::ALL.into_iter().any(|s| self.all_paths(d, s).iter().any(|p| p.addr == ip && p.ifindex == index)));
        let d = possible.next()?;
        possible.next().is_none().then_some(d)
    }

    fn host_matches(&self, conn: ConnId, s: Inbound, now: Millis) -> bool {
        let Some(d) = self.permitted(conn, true) else { return false };
        s.watching
            && s.flow.host.port() == 5900
            && s.flow.viewer.port() != 0
            && self.usable_iface(s.ifindex).is_some_and(|i| i.addrs.contains(&s.flow.host.ip()))
            && self.unique_screen(s.flow.viewer.ip(), s.ifindex) == Some(d)
            && self.identity_problem(d, now).is_none()
    }

    fn revoke_host(&mut self) {
        if let Some(h) = self.expiry.host.take() {
            self.send_expiry(h.binding, Expiry::Revoked)
        }
    }

    pub(super) fn reset_expiry(&mut self) {
        self.revoke_host();
        self.expiry.inbound = None;
        self.stop_expiry();
    }

    pub(super) fn inbound_sample(&mut self, flows: Option<Vec<Inbound>>, now: Millis) {
        let last = self.expiry.inbound.take();
        let Some(flows) = flows else {
            self.revoke_host();
            return;
        };
        if let [screen] = flows.as_slice() {
            self.expiry.inbound = Some((*screen, now))
        }
        let Some(h) = &mut self.expiry.host else { return };
        // 复核 RFB 会短暂建立一条只有几字节的连接，不得当成另一位观看者。
        if matches!(h.phase, Serving::Confirmed { .. }) && flows.iter().all(|f| !f.watching) {
            return;
        }
        if !matches!(h.phase, Serving::Watching) {
            if !flows.is_empty() {
                self.revoke_host()
            }
            return;
        }
        if !matches!(last,Some((s,at)) if s==h.screen && now<=at+GAP) {
            self.revoke_host();
        } else if flows.is_empty() && now >= h.since + HISTORY {
            self.next_ticket += 1;
            let ticket = self.next_ticket;
            h.phase = Serving::Reading { ticket, until: now + WINDOW };
            self.effects.push(Effect::ReadExpiry { ticket, daemon: h.screen.daemon });
        } else if flows.as_slice() != [h.screen] {
            self.revoke_host()
        }
    }

    pub(super) fn expiry_read(&mut self, ticket: u64, confirmed: bool, now: Millis) {
        let Some(h) = &self.expiry.host else { return };
        let Serving::Reading { ticket: expected, until } = h.phase else { return };
        if ticket != expected {
            return;
        }
        if !confirmed || now >= until || !self.host_matches(h.binding.conn, h.screen, now) {
            self.revoke_host();
            return;
        }
        let binding = h.binding;
        if let Some(h) = &mut self.expiry.host {
            h.phase = Serving::Reported { until }
        }
        self.send_expiry(binding, Expiry::Overdue);
    }

    pub(super) fn expiry_message(&mut self, conn: ConnId, generation: u64, message: Expiry, now: Millis) {
        let b = Binding { conn, generation };
        match message {
            Expiry::Query => {
                if self.permitted(conn, true).is_some() {
                    self.send_expiry(b, Expiry::Available)
                }
            }
            Expiry::Stop => {
                if self.expiry.host.as_ref().is_some_and(|h| h.binding == b) {
                    self.expiry.host = None
                }
            }
            Expiry::Bind { flow } => {
                let Some((s, at)) = self.expiry.inbound else { return };
                if now > at + GAP || flow != s.flow || !self.host_matches(conn, s, now) {
                    return;
                }
                if let Some(h) = &self.expiry.host
                    && (h.binding.conn != conn || generation <= h.binding.generation || !matches!(h.phase, Serving::Watching))
                {
                    return;
                }
                self.expiry.host = Some(Host { binding: b, screen: s, since: now, phase: Serving::Watching });
                self.send_expiry(b, Expiry::Bound);
            }
            Expiry::Check => {
                if let Some(h) = &self.expiry.host
                    && h.binding == b
                    && matches!(h.phase,Serving::Reported{until} if now<until)
                    && self.host_matches(conn, h.screen, now)
                {
                    // 到交接前仍接受撤销，重复的 Check 不会再产生确认。
                    if let Some(h) = &mut self.expiry.host {
                        h.phase = Serving::Confirmed { until: now + WINDOW }
                    }
                    self.send_expiry(b, Expiry::Confirmed);
                }
            }
            _ => {
                let Some(Client { device, phase: Phase::Tracking(t) }) = &mut self.expiry.client else { return };
                if t.binding != b {
                    return;
                }
                match (message, t.state) {
                    (Expiry::Available, State::Offering { .. }) => {
                        let flow = t.flow;
                        if self.permitted(conn, false).is_some() {
                            self.send_expiry(b, Expiry::Bind { flow })
                        }
                    }
                    (Expiry::Revoked, _) => self.stop_expiry(),
                    (Expiry::Bound, State::Offering { .. }) => t.state = State::Armed,
                    (Expiry::Overdue, State::Armed) => t.state = State::Ending { until: now + WINDOW, overdue: true, first_empty: None },
                    (Expiry::Overdue, State::Ending { until, first_empty, .. }) => {
                        t.state = State::Ending { until, overdue: true, first_empty }
                    }
                    (Expiry::Confirmed, State::Checking { until }) if now < until => {
                        let key = (device.clone(), Service::Screen);
                        let path = t.path.clone();
                        let mut request = self.new_request(Source::Expiry, Via::Best, now);
                        request.by = Some(until.min(now + VERIFY_LIMIT));
                        if let Some(Client { phase: Phase::Tracking(t), .. }) = &mut self.expiry.client {
                            t.state = State::Verifying { request: request.id, until };
                        }
                        self.suppress_plugs(&key);
                        self.verify(key, request, path, vec![], now);
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn adopt_screen(&mut self, id: &str, on: bool, now: Millis) {
        if !on {
            if self.expiry.client.as_ref().is_some_and(|c| c.device == id) {
                self.stop_expiry()
            }
            return;
        }
        if self.prefs.device(id).and_then(|d| d.tunnel.as_ref()).is_some_and(|t| t.auto_reconnect) {
            self.expiry.client = Some(Client { device: id.into(), phase: Phase::Intent { until: now + HANDOFF_LIMIT } });
        }
    }

    pub(super) fn screen_intent(&mut self, id: &str, now: Millis) {
        if self.expiry.client.as_ref().is_some_and(|c| c.device != id)
            || self.is_reconnecting(id) && !matches!(self.sessions.get(&(id.into(), Service::Screen)), Some(Session::Verifying { .. }))
        {
            self.stop_expiry()
        }
        if self.observed_screen(id).is_some() && self.expiry.client.is_none() {
            self.adopt_screen(id, true, now)
        }
    }

    pub(super) fn consume_expiry(&mut self) -> Option<i32> {
        match self.expiry.client.take()?.phase {
            Phase::Tracking(t) => {
                self.send_expiry(t.binding, Expiry::Stop);
                Some(t.owner)
            }
            _ => None,
        }
    }

    pub(super) fn stop_expiry(&mut self) {
        let Some(c) = self.expiry.client.take() else { return };
        if let Phase::Tracking(t) = c.phase {
            self.send_expiry(t.binding, Expiry::Stop);
        }
        let key = (c.device, Service::Screen);
        if let Some(Session::Verifying { request, path, .. }) = self.sessions.get(&key)
            && request.source == Source::Expiry
        {
            let (id, path) = (request.id, path.clone());
            self.sessions.insert(key.clone(), Session::Recovering { path, request: None });
            self.finish(id, Err(FailReason::Canceled));
        }
        self.suppress_plugs(&key);
    }

    pub(super) fn is_reconnecting(&self, id: &str) -> bool {
        let Some(Client { device, phase: Phase::Tracking(t) }) = &self.expiry.client else { return false };
        device == id && matches!(t.state, State::Ending { overdue: true, .. } | State::Checking { .. } | State::Verifying { .. })
    }

    fn track(&mut self, id: &str, flow: ScreenFlow, owner: i32, active: bool, now: Millis) -> Option<Tracking> {
        let d = self.prefs.device(id)?;
        let conn = self.control_conn(d)?;
        let Session::Live { path, observed: true, lost_at: None, .. } = self.sessions.get(&(id.into(), Service::Screen))? else {
            return None;
        };
        if self.permitted(conn, false) != Some(d)
            || self.unique_screen(path.addr, path.ifindex) != Some(d)
            || flow.host != (path.addr, path.port).into()
            || path.port != 5900
            || flow.viewer.port() == 0
            || !self.usable_iface(path.ifindex)?.addrs.contains(&flow.viewer.ip())
        {
            return None;
        }
        let path = path.clone();
        self.next_ticket += 1;
        let binding = Binding { conn, generation: self.next_ticket };
        self.send_expiry(binding, Expiry::Query);
        Some(Tracking {
            epoch: self.path_gen(&path),
            path,
            flow,
            binding,
            last: now,
            media_until: now + HANDOFF_LIMIT,
            owner,
            foreground: active,
            media: false,
            state: State::Offering { retry: now + WINDOW },
        })
    }

    pub(super) fn screen_sample(&mut self, flow: Option<ScreenFlow>, owner: Option<i32>, foreground: Option<i32>, now: Millis) {
        let Some(mut c) = self.expiry.client.take() else { return };
        match &mut c.phase {
            Phase::Intent { until } => {
                if now >= *until {
                    return;
                }
                if let (Some(flow), Some(owner)) = (flow, owner)
                    && let Some(t) = self.track(&c.device, flow, owner, foreground == Some(owner), now)
                {
                    c.phase = Phase::Tracking(t)
                }
            }
            Phase::Tracking(t) => {
                if now > t.last + GAP || !self.app_running || now >= t.media_until && !t.media {
                    self.expiry.client = Some(c);
                    self.stop_expiry();
                    return;
                }
                if self.seen.is_empty() && foreground == Some(t.owner) && t.foreground && t.media {
                    match t.state {
                        State::Armed => t.state = State::Ending { first_empty: Some(now), until: now + WINDOW, overdue: false },
                        State::Ending { first_empty, overdue, until } => {
                            if overdue && first_empty.is_some_and(|at| now >= at + 1000) && now < until {
                                t.state = State::Checking { until };
                                self.send_expiry(t.binding, Expiry::Check);
                            } else {
                                t.state = State::Ending { first_empty: first_empty.or(Some(now)), overdue, until };
                            }
                        }
                        State::Checking { .. } | State::Verifying { .. } => {}
                        State::Offering { .. } => return,
                    }
                } else if owner == Some(t.owner) && flow == Some(t.flow) && matches!(t.state, State::Offering { .. } | State::Armed) {
                    t.foreground = foreground == Some(t.owner);
                    if matches!(t.state,State::Offering{retry} if now>=retry) {
                        t.state = State::Offering { retry: now + 30_000 };
                        self.send_expiry(t.binding, Expiry::Query);
                    }
                } else {
                    self.expiry.client = Some(c);
                    self.stop_expiry();
                    return;
                }
                t.last = now;
            }
        }
        self.expiry.client = Some(c);
    }

    pub(super) fn expiry_media_target(&self) -> Option<(DeviceId, Spot)> {
        let Client { device, phase: Phase::Tracking(t) } = self.expiry.client.as_ref()? else { return None };
        if t.media {
            return None;
        }
        Some((device.clone(), self.observed_screen(device)?))
    }

    pub(super) fn check_media(&mut self, id: &str, activity: Option<&MediaActivity>, now: Millis) {
        if let Some(Client { device, phase: Phase::Tracking(t) }) = &mut self.expiry.client
            && device == id
            && now <= t.last + GAP
            && activity.is_some_and(|a| {
                a.received > 0 && a.sent > 0 && a.local.parse() == Ok(t.flow.viewer.ip()) && a.remote.parse() == Ok(t.flow.host.ip())
            })
        {
            t.media = true
        }
    }

    fn eligible(&self, id: &str, t: &Tracking, now: Millis) -> bool {
        let Some(d) = self.permitted(t.binding.conn, false) else { return false };
        d.id == id
            && (t.media || now < t.media_until)
            && self.path_gen(&t.path) == t.epoch
            && now <= t.last + GAP
            && t.state.deadline().is_none_or(|until| now < until)
            && self.policy(d).allows(t.path.link)
            && self.identity_problem(d, now).is_none()
            && self.unique_screen(t.path.addr, t.path.ifindex) == Some(d)
            && self.paths(d, Service::Screen).contains(&t.path)
            && !self.sessions.iter().any(|((other, s), session)| {
                *s == Service::Screen
                    && other != id
                    && (session.pending().is_some() || matches!(session, Session::Live { lost_at: None, .. }))
            })
    }

    pub(super) fn can_reopen(&self, d: &Device, request: u64, path: &Path, now: Millis) -> bool {
        let Some(Client { device, phase: Phase::Tracking(t) }) = &self.expiry.client else { return false };
        device == &d.id
            && self.eligible(device, t, now)
            && &t.path == path
            && matches!(t.state,State::Verifying{request:r,..} if r==request)
            && t.foreground
            && self.app_running
            && self.seen.is_empty()
            && t.media
    }

    pub(super) fn settle_expiry(&mut self, now: Millis) {
        if let Some(h) = &self.expiry.host {
            let until = match h.phase {
                Serving::Watching => self.expiry.inbound.map_or(now, |(_, at)| at + GAP),
                Serving::Reading { until, .. } | Serving::Reported { until } | Serving::Confirmed { until } => until,
            };
            if now >= until || !self.host_matches(h.binding.conn, h.screen, now) { self.revoke_host() } else { self.arm(until) }
        }
        let Some(c) = &self.expiry.client else { return };
        let until = match &c.phase {
            Phase::Intent { until } => *until,
            Phase::Tracking(t) => {
                let key = (c.device.clone(), Service::Screen);
                let verifying = match t.state {
                    State::Verifying { request, .. } => self.sessions.get(&key).and_then(Session::pending) == Some(request),
                    _ => true,
                };
                if !verifying || !self.eligible(&c.device, t, now) {
                    self.stop_expiry();
                    return;
                }
                t.state.deadline().unwrap_or(u64::MAX).min(t.last + GAP)
            }
        };
        if now >= until || self.locked { self.stop_expiry() } else { self.arm(until) }
    }

    pub(super) fn reconnect_state(&self, d: &Device) -> ReconnectState {
        use ReconnectState::*;
        if !d.tunnel.as_ref().is_some_and(|t| t.auto_reconnect) {
            return Off;
        }
        match self.expiry.client.as_ref().filter(|c| c.device == d.id).map(|c| &c.phase) {
            Some(Phase::Intent { .. })
                if matches!(self.sessions.get(&(d.id.clone(), Service::Screen)), Some(Session::Live { observed: false, .. })) =>
            {
                HandedOff
            }
            Some(Phase::Intent { .. }) => Waiting,
            Some(Phase::Tracking(_)) if self.is_reconnecting(&d.id) => Reconnecting,
            Some(Phase::Tracking(t)) if matches!(t.state, State::Armed) && t.media => Armed,
            Some(Phase::Tracking(t)) if t.media => Media,
            Some(_) => Waiting,
            None => Manual,
        }
    }
}
