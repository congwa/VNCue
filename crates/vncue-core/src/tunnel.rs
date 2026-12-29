//! 一对设备之间隧道的状态机：由谁发起、何时重试、何时换线路、有两条时留哪一条。
//!
//! 不接触网络和时钟。[`Machine::step`] 根据现状给出要做的动作和下次查看的时间。

use crate::model::{Millis, Path};
use serde::{Deserialize, Serialize};

pub type ConnId = u64;

/// 从开始连接到双方打过招呼的时限。
const DIAL_LIMIT: Millis = 10_000;
/// 应该由对方发起时，等这么久还没来就自己试。
const PATIENCE: Millis = 8_000;
/// 更好的线路稳定这么久才换过去。
const STEADY: Millis = 3_000;
const RETRY_FIRST: Millis = 1_000;
const RETRY_MAX: Millis = 60_000;
/// 连着这么久才算稳定，之后断开从头计算重试间隔。
const SOLID: Millis = 30_000;

/// 需要人处理，不再自动重试。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum TunnelProblem {
    /// 主机公钥和配对时的不同。
    HostKey,
    /// 对方不再接受隧道密钥，多半已经解除配对。
    Denied,
    /// 两边的版本不兼容。
    Version,
    /// 两台都没有打开远程登录。
    LoginOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DownReason {
    /// 线路问题，可以重试。
    Lost,
    HostKey,
    Denied,
    Version,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum TunnelState {
    Off,
    #[default]
    Waiting,
    Connecting,
    Up,
    Switching,
    Backoff,
    Blocked,
}

/// 决定下一步所需的现状。
pub struct Now {
    pub at: Millis,
    /// 用户开着自动隧道。
    pub on: bool,
    /// 正在配对，由发起配对的一方连接。
    pub trial: Option<bool>,
    /// 按标识大小，应该由这台发起。
    pub leads: bool,
    /// 这台打开了远程登录，对方可以连过来。
    pub login: bool,
    /// 知道对方的主机公钥。
    pub known: bool,
    /// 连接对方 SSH 的最佳线路，以及它所在接口的代次。
    pub path: Option<(Path, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Dial {
        conn: ConnId,
        path: Path,
    },
    /// 马上关闭。
    Drop(ConnId),
    /// 不再接新的访问，已有的结束后关闭。
    Retire(ConnId),
    /// 新的访问走这一条，为空表示没有可用的。
    Use(Option<ConnId>),
}

#[derive(Clone, Debug)]
struct Conn {
    id: ConnId,
    /// 主动连出时所用的线路。
    path: Option<(Path, u64)>,
    since: Millis,
    up: bool,
}

#[derive(Debug, Default)]
pub struct Machine {
    conns: Vec<Conn>,
    used: Option<ConnId>,
    fails: u32,
    retry_at: Millis,
    problem: Option<TunnelProblem>,
    /// 最近一次看到的最佳线路，以及从何时开始没变。
    best: Option<((Path, u64), Millis)>,
}

impl Machine {
    pub fn owns(&self, conn: ConnId) -> bool {
        self.conns.iter().any(|c| c.id == conn)
    }

    pub fn is_empty(&self) -> bool {
        self.conns.is_empty()
    }

    pub fn used(&self) -> Option<ConnId> {
        self.used
    }

    pub fn problem(&self) -> Option<TunnelProblem> {
        self.problem
    }

    /// 正在使用的隧道走哪条线路。对方连过来的不知道。
    pub fn path(&self) -> Option<&Path> {
        self.conns.iter().find(|c| Some(c.id) == self.used)?.path.as_ref().map(|(p, _)| p)
    }

    /// 网络变化、唤醒、重新发现对方或用户要求时，马上再试。
    pub fn kick(&mut self, now: Millis) {
        self.fails = 0;
        self.retry_at = now;
    }

    /// 用户处理过问题了。
    pub fn unblock(&mut self, now: Millis) {
        self.problem = None;
        self.kick(now);
    }

    /// 对方连过来，等双方打过招呼。
    pub fn incoming(&mut self, conn: ConnId, now: Millis) {
        self.conns.push(Conn { id: conn, path: None, since: now, up: false });
    }

    pub fn up(&mut self, conn: ConnId, now: Millis) {
        if let Some(c) = self.conns.iter_mut().find(|c| c.id == conn) {
            (c.up, c.since) = (true, now);
            self.problem = None;
        }
    }

    pub fn down(&mut self, conn: ConnId, reason: DownReason, now: Millis) {
        let Some(at) = self.conns.iter().position(|c| c.id == conn) else { return };
        let gone = self.conns.remove(at);
        // 对方连过来没成功，不影响自己什么时候再试。
        if gone.path.is_none() && !gone.up {
            if reason == DownReason::Version {
                self.problem = Some(TunnelProblem::Version);
            }
            return;
        }
        match reason {
            DownReason::HostKey => self.problem = Some(TunnelProblem::HostKey),
            DownReason::Denied => self.problem = Some(TunnelProblem::Denied),
            DownReason::Version => self.problem = Some(TunnelProblem::Version),
            DownReason::Lost => {
                if gone.up && now >= gone.since + SOLID {
                    self.fails = 0;
                }
                self.back_off(now);
            }
        }
    }

    fn back_off(&mut self, now: Millis) {
        self.retry_at = now + (RETRY_FIRST << self.fails.min(6)).min(RETRY_MAX);
        self.fails += 1;
    }

    /// `alive` 判断一条线路是否还在，`next` 给出新连接的编号。
    pub fn step(&mut self, n: &Now, alive: impl Fn(&Path, u64) -> bool, mut next: impl FnMut() -> ConnId) -> (Vec<Act>, Option<Millis>) {
        let now = n.at;
        let mut acts = vec![];
        let mut wake: Option<Millis> = None;
        let mut arm = |at: Millis| wake = Some(wake.map_or(at, |w| w.min(at)));
        let trial = n.trial.is_some();
        if !n.on && !trial {
            acts.extend(self.conns.drain(..).map(|c| Act::Drop(c.id)));
            self.fails = 0;
            self.retry_at = 0;
            self.select(n.leads, &mut acts);
            return (acts, None);
        }
        if n.path != self.best.as_ref().map(|(p, _)| p.clone()) {
            // 换了线路，之前失败的不再算数。
            if n.path.is_some() {
                self.kick(now);
            }
            self.best = n.path.clone().map(|p| (p, now));
        }
        // 线路没了不用等超时。
        let mut late = false;
        self.conns.retain(|c| {
            let gone = c.path.as_ref().is_some_and(|(p, g)| !alive(p, *g));
            let slow = !c.up && now >= c.since + DIAL_LIMIT;
            late |= slow && c.path.is_some();
            if gone || slow {
                acts.push(Act::Drop(c.id));
            }
            !(gone || slow)
        });
        if late {
            self.back_off(now);
        }
        self.select(n.leads, &mut acts);
        for c in self.conns.iter().filter(|c| !c.up) {
            arm(c.since + DIAL_LIMIT);
        }
        let dialing = self.conns.iter().any(|c| !c.up && c.path.is_some());
        let (Some((best, since)), None, false, true) = (&self.best, self.problem, dialing, n.known) else {
            return (acts, wake);
        };
        let ready = match self.conns.iter().find(|c| Some(c.id) == self.used) {
            // 对方发起的由对方换线路。
            Some(Conn { path: None, .. }) => return (acts, wake),
            Some(Conn { path: Some((used, _)), .. }) => {
                if best.0.link.tier() >= used.link.tier() {
                    return (acts, wake);
                }
                since + STEADY
            }
            None => match n.trial {
                Some(false) => return (acts, wake),
                Some(true) => now,
                None if n.leads || !n.login => now,
                None => since + PATIENCE,
            },
        };
        let at = ready.max(self.retry_at);
        if now < at {
            arm(at);
            return (acts, wake);
        }
        let (conn, path) = (next(), best.clone());
        acts.push(Act::Dial { conn, path: path.0.clone() });
        self.conns.push(Conn { id: conn, path: Some(path), since: now, up: false });
        arm(now + DIAL_LIMIT);
        (acts, wake)
    }

    /// 选出一条使用，其余的收尾。两边按同样的规则选，结果一致：优先由标识较小的一方发起的，其次是最新的。
    fn select(&mut self, leads: bool, acts: &mut Vec<Act>) {
        let best = self.conns.iter().filter(|c| c.up).max_by_key(|c| (c.path.is_some() == leads, c.id)).map(|c| c.id);
        if best != self.used {
            self.used = best;
            acts.push(Act::Use(best));
        }
        self.conns.retain(|c| {
            let extra = c.up && Some(c.id) != best;
            if extra {
                acts.push(Act::Retire(c.id));
            }
            !extra
        });
    }

    pub fn state(&self, on: bool, now: Millis) -> TunnelState {
        let dialing = self.conns.iter().any(|c| !c.up);
        match (self.used.is_some(), dialing) {
            _ if !on => TunnelState::Off,
            (true, true) => TunnelState::Switching,
            (true, false) => TunnelState::Up,
            _ if self.problem.is_some() => TunnelState::Blocked,
            (false, true) => TunnelState::Connecting,
            _ if self.best.is_some() && now < self.retry_at => TunnelState::Backoff,
            _ => TunnelState::Waiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Link, Service};

    fn path(link: Link) -> (Path, u64) {
        let (ifindex, addr) = if link.is_wired() { (4, "169.254.1.2") } else { (1, "192.168.1.2") };
        (Path { service: Service::Ssh, link, ifindex, addr: addr.parse().unwrap(), port: 22 }, 1)
    }

    /// 一对设备中的一台。
    struct Side {
        m: Machine,
        now: Now,
        next: ConnId,
        wired: bool,
        wake: Option<Millis>,
    }

    impl Side {
        fn new(leads: bool) -> Self {
            let now = Now { at: 1_000, on: true, trial: None, leads, login: true, known: true, path: Some(path(Link::Wifi)) };
            Self { m: Machine::default(), now, next: 0, wired: true, wake: None }
        }

        fn step(&mut self) -> Vec<Act> {
            let wired = self.wired;
            let (acts, wake) = self.m.step(
                &self.now,
                |p, _| wired || !p.link.is_wired(),
                || {
                    self.next += 1;
                    self.next
                },
            );
            self.wake = wake;
            acts
        }

        fn at(&mut self, ms: Millis) -> Vec<Act> {
            self.now.at = ms;
            self.step()
        }

        fn state(&self) -> TunnelState {
            self.m.state(self.now.on, self.now.at)
        }
    }

    fn dialed(acts: &[Act]) -> Option<ConnId> {
        acts.iter().find_map(|a| match a {
            Act::Dial { conn, .. } => Some(*conn),
            _ => None,
        })
    }

    #[test]
    fn the_leader_dials_and_the_other_waits_a_while() {
        let mut a = Side::new(true);
        let conn = dialed(&a.step()).unwrap();
        assert_eq!(a.state(), TunnelState::Connecting);
        a.m.up(conn, 1_100);
        assert_eq!(a.at(1_100), [Act::Use(Some(conn))]);
        assert_eq!((a.state(), a.wake), (TunnelState::Up, None));

        let mut b = Side::new(false);
        assert_eq!(b.step(), []);
        assert_eq!(b.wake, Some(1_000 + PATIENCE));
        assert!(dialed(&b.at(1_000 + PATIENCE)).is_some());
        // 自己没开远程登录，对方连不过来，不用等。
        let mut b = Side::new(false);
        b.now.login = false;
        assert!(dialed(&b.step()).is_some());
    }

    #[test]
    fn both_sides_keep_the_same_connection() {
        // 两边都连上了：标识小的留自己发起的，另一边留对方发起的。
        for leads in [true, false] {
            let mut s = Side::new(leads);
            s.now.login = false;
            let out = dialed(&s.step()).unwrap();
            s.m.incoming(90, 1_010);
            s.m.up(90, 1_020);
            s.at(1_020);
            s.m.up(out, 1_030);
            let acts = s.at(1_030);
            let (keep, extra) = if leads { (out, 90) } else { (90, out) };
            assert_eq!(s.m.used(), Some(keep));
            assert!(acts.contains(&Act::Retire(extra)), "{acts:?}");
        }
    }

    #[test]
    fn retries_slow_down_and_start_over_when_the_network_changes() {
        let mut s = Side::new(true);
        let mut conn = dialed(&s.step()).unwrap();
        let mut gaps = vec![];
        for _ in 0..8 {
            let now = s.now.at;
            s.m.down(conn, DownReason::Lost, now);
            assert_eq!(s.step(), []);
            assert_eq!(s.state(), TunnelState::Backoff);
            let at = s.wake.unwrap();
            gaps.push((at - now) / 1000);
            conn = dialed(&s.at(at)).unwrap();
        }
        assert_eq!(gaps, [1, 2, 4, 8, 16, 32, 60, 60]);
        s.m.down(conn, DownReason::Lost, s.now.at);
        s.now.path = Some(path(Link::Usb));
        assert!(dialed(&s.step()).is_some());
    }

    #[test]
    fn a_silent_attempt_is_given_up() {
        let mut s = Side::new(true);
        let conn = dialed(&s.step()).unwrap();
        assert_eq!(s.wake, Some(1_000 + DIAL_LIMIT));
        assert_eq!(s.at(1_000 + DIAL_LIMIT), [Act::Drop(conn)]);
        assert_eq!(s.state(), TunnelState::Backoff);
    }

    #[test]
    fn a_better_route_replaces_the_old_one_without_a_gap() {
        let mut s = Side::new(true);
        let old = dialed(&s.step()).unwrap();
        s.m.up(old, 1_000);
        s.step();
        s.now.path = Some(path(Link::Usb));
        assert_eq!(s.at(2_000), []);
        assert_eq!(s.wake, Some(2_000 + STEADY));
        let new = dialed(&s.at(2_000 + STEADY)).unwrap();
        assert_eq!((s.state(), s.m.used()), (TunnelState::Switching, Some(old)));
        s.m.up(new, 5_100);
        assert_eq!(s.at(5_100), [Act::Use(Some(new)), Act::Retire(old)]);

        // 拔线：不等超时，马上用 Wi-Fi 重连。
        s.wired = false;
        s.now.path = Some(path(Link::Wifi));
        let acts = s.at(9_000);
        assert_eq!(acts[..2], [Act::Drop(new), Act::Use(None)]);
        assert!(dialed(&acts).is_some());
    }

    #[test]
    fn the_answering_side_leaves_switching_to_the_dialer() {
        let mut s = Side::new(false);
        s.m.incoming(5, 1_000);
        s.m.up(5, 1_000);
        s.step();
        s.now.path = Some(path(Link::Usb));
        assert_eq!(s.at(60_000), []);
        // 对方换了线路，新的一条接替旧的。
        s.m.incoming(6, 61_000);
        s.m.up(6, 61_000);
        assert_eq!(s.at(61_000), [Act::Use(Some(6)), Act::Retire(5)]);
    }

    #[test]
    fn problems_stop_retrying_until_someone_acts() {
        for (reason, problem) in [
            (DownReason::HostKey, TunnelProblem::HostKey),
            (DownReason::Denied, TunnelProblem::Denied),
            (DownReason::Version, TunnelProblem::Version),
        ] {
            let mut s = Side::new(true);
            let conn = dialed(&s.step()).unwrap();
            s.m.down(conn, reason, 1_100);
            assert_eq!(s.at(500_000), []);
            assert_eq!((s.state(), s.wake, s.m.problem()), (TunnelState::Blocked, None, Some(problem)));
            s.m.unblock(500_000);
            assert!(dialed(&s.step()).is_some());
        }
    }

    #[test]
    fn turning_it_off_leaves_nothing_behind() {
        let mut s = Side::new(true);
        let conn = dialed(&s.step()).unwrap();
        s.m.up(conn, 1_000);
        s.step();
        s.now.on = false;
        assert_eq!(s.at(2_000), [Act::Drop(conn), Act::Use(None)]);
        assert!(s.m.is_empty() && s.wake.is_none());
        assert_eq!(s.state(), TunnelState::Off);
    }

    #[test]
    fn only_the_one_who_asked_dials_while_pairing() {
        let mut a = Side::new(false);
        a.now.trial = Some(true);
        assert!(dialed(&a.step()).is_some());
        let mut b = Side::new(true);
        b.now.trial = Some(false);
        assert_eq!(b.at(100_000), []);
        assert_eq!(b.wake, None);
    }
}
