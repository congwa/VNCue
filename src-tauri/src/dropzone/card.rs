//! 卡片的状态和动画，不碰 AppKit。坐标以小窗口左上角为原点、向下为正，窗口上沿就是菜单栏下沿。

use crate::courier::{Stage, Status};
use vncue_core::parcel::{Ready, Say, Target};
use vncue_core::text::{Lang, T};

/// 小窗口的大小。四周留白给阴影和回弹，高度放得下最多的几行。
pub const PANEL: (f64, f64) = (416.0, 336.0);
/// 卡片完全展开后的左、上、右、下。列出几台设备时会更高。
pub const CARD: [f64; 4] = [48.0, 12.0, 368.0, 152.0];
/// 卡片中线。
pub const CX: f64 = 208.0;
/// 左侧圆点，文件缩进这里。
pub const DOT: (f64, f64) = (82.0, 54.0);
/// 按钮的左、上、右、下。
pub const BUTTON: [f64; 4] = [278.0, 94.0, 350.0, 126.0];
/// 最多列出这么多台。
const MAX_ROWS: usize = 5;
const ROW: f64 = 46.0;
/// 离开卡片附近这么久才收起，手抖滑出去不算放弃。
const LINGER: f64 = 1.2;
/// 松开鼠标后等系统送来文件的时间，过了就当作取消。
const DROP_WAIT: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Drag,
    Catch,
    Send,
    Done,
    Fail,
    /// 收下了，等用户配对。
    Pair,
}

impl Phase {
    /// 没有人碰时，卡片展开这么久后收起。
    fn stay(self) -> f64 {
        match self {
            Phase::Idle | Phase::Drag | Phase::Catch => 0.0,
            Phase::Send => 3.0,
            Phase::Done => 3.2,
            Phase::Fail | Phase::Pair => 10.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Spring {
    pub at: f64,
    speed: f64,
}

impl Spring {
    fn step(&mut self, target: f64, k: f64, c: f64, dt: f64, still: bool) {
        if still {
            *self = Self { at: target, speed: 0.0 };
            return;
        }
        for _ in 0..4 {
            self.speed += (k * (target - self.at) - c * self.speed) * dt / 4.0;
            self.at += self.speed * dt / 4.0;
        }
    }
}

/// 松手后缩进圆点的文件图标。
pub struct Ghost {
    from: (f64, f64),
    pub at: (f64, f64),
    pub scale: f64,
    t: f64,
}

pub struct Card {
    pub phase: Phase,
    pub open: Spring,
    pub neck: Spring,
    pub over: Spring,
    pub squash: Spring,
    /// 卡片的高度。
    pub tall: Spring,
    pub ghost: Option<Ghost>,
    /// 图标中线，靠近屏幕边缘时和卡片中线不重合。
    pub icon_x: f64,
    /// 正在画的进度，平滑地追上实际进度。
    pub progress: f64,
    pub clock: f64,
    /// 接住文件后经过的时间，用来画荡开的圆环。
    pub ring: Option<f64>,
    pub t: f64,
    /// 还在等文件落下，连线画成一串圆点。
    pub waiting: bool,
    lang: Lang,
    targets: Vec<Target>,
    what: String,
    status: Option<Status>,
    /// 有收下的文件在等配对。
    held: bool,
    mouse: (f64, f64),
    wanted: bool,
    away: f64,
    released: f64,
    stay: f64,
}

pub fn clamp(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn ease(t: f64) -> f64 {
    let t = clamp(t);
    t * t * (3.0 - 2.0 * t)
}

fn inside((x, y): (f64, f64), [l, t, r, b]: [f64; 4], margin: f64) -> bool {
    x > l - margin && x < r + margin && y > t - margin && y < b + margin
}

/// 第 `i` 行的左、上、右、下。
pub fn row(i: usize) -> [f64; 4] {
    let top = CARD[1] + 10.0 + ROW * i as f64;
    [CARD[0] + 10.0, top, CARD[2] - 10.0, top + ROW]
}

impl Default for Card {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            open: Spring::default(),
            neck: Spring { at: 1.0, speed: 0.0 },
            over: Spring::default(),
            squash: Spring::default(),
            tall: Spring { at: CARD[3] - CARD[1], speed: 0.0 },
            ghost: None,
            icon_x: CX,
            progress: 0.0,
            clock: 0.0,
            ring: None,
            t: 0.0,
            waiting: true,
            lang: Lang::Zh,
            targets: vec![],
            what: String::new(),
            status: None,
            held: false,
            mouse: (CX, -10.0),
            wanted: false,
            away: 0.0,
            released: 0.0,
            stay: 0.0,
        }
    }
}

impl Card {
    fn busy(&self) -> bool {
        self.status.as_ref().is_some_and(Status::busy)
    }

    /// 可以传给谁，以及用哪种语言说。
    pub fn aim(&mut self, lang: Lang, mut targets: Vec<Target>) {
        targets.truncate(MAX_ROWS);
        (self.lang, self.targets) = (lang, targets);
    }

    /// 文件碰到了图标。
    pub fn reach(&mut self, names: &[String]) {
        if self.phase != Phase::Drag {
            (self.phase, self.t, self.progress, self.ring) = (Phase::Drag, 0.0, 0.0, None);
            self.ghost = None;
        }
        self.what = self.lang.items(names);
        (self.waiting, self.wanted, self.away, self.released) = (true, true, 0.0, 0.0);
        if !self.visible_now() {
            self.tall = Spring { at: self.height(), speed: 0.0 };
        }
    }

    pub fn point(&mut self, mouse: (f64, f64)) {
        self.mouse = mouse;
    }

    /// 配对了几台时每台一行，落在哪一行就传给哪台。
    pub fn rows(&self) -> &[Target] {
        if self.waiting && self.targets.len() > 1 { &self.targets } else { &[] }
    }

    fn height(&self) -> f64 {
        match self.rows().len() {
            0 => CARD[3] - CARD[1],
            n => ROW * n as f64 + 20.0,
        }
    }

    fn area(&self) -> [f64; 4] {
        [CARD[0], CARD[1], CARD[2], CARD[1] + self.height()]
    }

    /// 指针指着第几台。卡片还在长大时就算数，动作快的人不用等。
    pub fn aimed(&self) -> Option<usize> {
        if self.phase != Phase::Drag || self.open.at <= 0.2 {
            return None;
        }
        let at = match self.rows().len() {
            0 => inside(self.mouse, CARD, 8.0).then_some(0),
            n => (0..n).find(|i| inside(self.mouse, row(*i), 0.0)),
        };
        at.filter(|i| self.targets.is_empty() || self.targets.get(*i).is_some_and(|t| t.ready == Ready::Yes))
    }

    /// 在这里松手会不会收下。还没有配对时也收下，等配对完再传。
    pub fn takes(&self, on_icon: bool) -> bool {
        self.target(on_icon).is_some() || self.targets.is_empty() && (on_icon || self.aimed().is_some())
    }

    /// 在这里松手会传给谁。直接落在图标上时，用排在最前面、能传的那台。
    pub fn target(&self, on_icon: bool) -> Option<Target> {
        let first = || self.targets.iter().position(|t| t.ready == Ready::Yes);
        self.targets.get(if on_icon { first() } else { self.aimed() }?).cloned()
    }

    /// 接住文件。落在图标上时指针在窗口上方。
    pub fn catch(&mut self) {
        (self.phase, self.t, self.progress, self.waiting) = (Phase::Catch, 0.0, 0.0, false);
        self.ghost = Some(Ghost { from: self.mouse, at: self.mouse, scale: 1.0, t: 0.0 });
    }

    /// 传输有了新情况。
    pub fn hear(&mut self, status: Option<Status>) {
        let stage = |s: &Option<Status>| s.as_ref().map(|s| std::mem::discriminant(&s.stage));
        let news = stage(&self.status) != stage(&status);
        self.status = status;
        // 接住的动画放完，或拖拽结束后再换画面。
        if news && !matches!(self.phase, Phase::Catch | Phase::Drag) {
            self.follow(true);
        }
    }

    /// 还有没有收下的文件在等配对。
    pub fn hold(&mut self, held: bool) {
        self.held = held;
        if !held && self.phase == Phase::Pair {
            self.follow(false);
        }
    }

    /// 画面跟上传输的状态。`tell` 表示要展开给用户看。
    fn follow(&mut self, tell: bool) {
        let next = match self.status.as_ref().map(|s| &s.stage) {
            _ if self.held && !self.busy() => Phase::Pair,
            None | Some(Stage::Canceled) => Phase::Idle,
            Some(Stage::Failed(_)) => Phase::Fail,
            Some(Stage::Done) if tell => Phase::Done,
            Some(Stage::Done) => Phase::Idle,
            Some(_) => Phase::Send,
        };
        (self.phase, self.t) = (next, 0.0);
        self.stay = if tell { next.stay() } else { 0.0 };
        self.waiting = next == Phase::Pair || self.waiting && !tell;
    }

    /// 重新展开，看看进度。
    pub fn reopen(&mut self) {
        if self.phase != Phase::Catch && self.status.as_ref().is_some_and(|s| s.busy() || s.failed()) {
            self.follow(true);
            self.progress = self.fraction();
            self.stay = self.stay.max(6.0);
        }
    }

    /// 实际传了多少。
    pub fn fraction(&self) -> f64 {
        match &self.status {
            Some(s) if s.stage == Stage::Done => 1.0,
            Some(s) if s.total > 0 => clamp(s.sent as f64 / s.total as f64),
            _ => 0.0,
        }
    }

    /// 指针在卡片上，卡片此时可以点。
    pub fn hover(&self) -> bool {
        self.phase != Phase::Drag && self.open.at > 0.5 && inside(self.mouse, self.area(), 0.0)
    }

    pub fn action(&self) -> Option<&'static str> {
        match self.phase {
            Phase::Send => Some(self.lang.t(T::Cancel)),
            Phase::Fail => Some(self.lang.t(T::TryAgain)),
            Phase::Pair => Some(self.lang.t(T::Pair)),
            _ => None,
        }
    }

    /// 点在按钮上时，返回当时按钮的作用。
    pub fn clicked(&self, at: (f64, f64)) -> Option<Phase> {
        (self.action().is_some() && self.open.at > 0.9 && inside(at, BUTTON, 0.0)).then_some(self.phase)
    }

    pub fn wants_open(&self) -> bool {
        match self.phase {
            Phase::Idle => false,
            Phase::Drag => self.wanted,
            Phase::Catch => true,
            _ => self.stay > 0.0 || self.hover(),
        }
    }

    fn visible_now(&self) -> bool {
        self.ghost.is_some() || self.open.at > 0.005
    }

    pub fn visible(&self) -> bool {
        self.wants_open() || self.visible_now()
    }

    /// `pressed` 表示鼠标左键还按着；`still` 表示系统要求减弱动态效果。
    pub fn step(&mut self, dt: f64, pressed: bool, still: bool) {
        self.clock += dt;
        self.t += dt;
        self.ring = self.ring.map(|t| t + dt);
        if let Some(g) = &mut self.ghost {
            g.t += dt;
            let k = if still { 1.0 } else { clamp(g.t / 0.34) };
            let e = k * k;
            g.at = (mix(g.from.0, DOT.0, e), mix(g.from.1, DOT.1, e) - (k * std::f64::consts::PI).sin() * 18.0);
            g.scale = mix(1.0, 0.12, e);
            if k >= 1.0 {
                self.ghost = None;
                self.squash.speed = 16.0;
                (self.t, self.ring) = (0.0, Some(0.0));
            }
        }
        match self.phase {
            Phase::Drag => {
                let [l, _, r, b] = self.area();
                let near = inside(self.mouse, [l, -30.0, r, b], 40.0);
                self.away = if near { 0.0 } else { self.away + dt };
                self.wanted &= self.away <= LINGER;
                self.released = if pressed { 0.0 } else { self.released + dt };
                if self.released > DROP_WAIT || !self.wanted {
                    // 没有放下。之前没传成的那一批还在，但不必再展开。
                    self.follow(false);
                }
            }
            Phase::Catch if self.ghost.is_none() && self.t > 0.75 => self.follow(true),
            Phase::Send | Phase::Done | Phase::Fail | Phase::Pair => {
                // 指针停在上面时不收，移开后也留一会儿。
                self.stay = if self.hover() { self.stay.max(1.5) } else { (self.stay - dt).max(0.0) };
                if self.phase == Phase::Done && self.stay <= 0.0 {
                    self.phase = Phase::Idle;
                }
            }
            _ => {}
        }
        if matches!(self.phase, Phase::Send | Phase::Fail | Phase::Done) {
            let goal = self.fraction();
            self.progress = if still { goal } else { self.progress + (goal - self.progress) * clamp(dt * 9.0) };
        }
        let open = self.wants_open();
        let (k, c) = if open { (72.0, 11.5) } else { (95.0, 19.0) };
        self.open.step(f64::from(open), k, c, dt, still);
        self.neck.step(f64::from(self.phase == Phase::Drag || !open), 130.0, 21.0, dt, still);
        self.over.step(f64::from(self.aimed().is_some() && self.rows().is_empty()), 320.0, 20.0, dt, still);
        self.squash.step(0.0, 340.0, 15.0, dt, still);
        self.tall.step(self.height(), 180.0, 24.0, dt, still);
    }

    /// 标题和说明。收起过程中保留最后的画面。
    pub fn text(&self) -> (String, String) {
        let say = if self.waiting {
            match self.targets.first() {
                None => Say::Unpaired,
                Some(t) if t.ready != Ready::Yes => Say::NotReady(t),
                Some(_) if self.aimed().is_some() && self.busy() => Say::Queue,
                Some(_) if self.aimed().is_some() => Say::Over,
                Some(t) => Say::Here(t),
            }
        } else if self.phase == Phase::Catch {
            Say::Caught
        } else if let Some(s) = &self.status {
            let (to, percent) = (s.to.as_str(), s.percent());
            match &s.stage {
                Stage::Preparing | Stage::Sending => Say::Sending { to, percent, left: s.left, queued: s.queued },
                Stage::Asking => Say::Asking { to },
                Stage::Paused => Say::Paused { percent },
                Stage::Done => Say::Done { to },
                Stage::Failed(trouble) => Say::Failed { to, trouble },
                Stage::Canceled => Say::Canceled,
            }
        } else {
            Say::Canceled
        };
        let what = self.status.as_ref().filter(|_| !self.waiting && self.phase != Phase::Catch).map_or(&self.what, |s| &s.what);
        self.lang.card(&say, what)
    }

    /// 一行右侧的说明：走哪条线，或为什么不能传。
    pub fn note(&self, t: &Target) -> &'static str {
        match (t.ready, t.link) {
            (Ready::Yes, Some(link)) => self.lang.link(link),
            (Ready::Yes, None) => "",
            (Ready::Off, _) => self.lang.t(T::NotAccepting),
            (Ready::Offline, _) => self.lang.t(T::Offline),
        }
    }

    /// 有没有能传的，决定圆点和连线亮不亮。
    pub fn dim(&self) -> bool {
        self.waiting && !self.targets.iter().any(|t| t.ready == Ready::Yes)
    }

    pub fn is_done(&self) -> bool {
        !self.waiting && self.status.as_ref().is_some_and(|s| s.stage == Stage::Done)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use vncue_core::model::Link;
    use vncue_core::parcel::Trouble;

    const DT: f64 = 1.0 / 120.0;

    pub fn run(c: &mut Card, seconds: f64, pressed: bool) {
        for _ in 0..(seconds / DT).round() as usize {
            c.step(DT, pressed, false);
        }
    }

    pub fn target(name: &str, ready: Ready) -> Target {
        Target { device: name.into(), pair: name.into(), name: name.into(), link: Some(Link::Usb), ready }
    }

    pub fn reached(targets: Vec<Target>) -> Card {
        let mut c = Card::default();
        c.aim(Lang::Zh, targets);
        c.reach(&["合同.pdf".into()]);
        c
    }

    fn one() -> Vec<Target> {
        vec![target("Mac mini", Ready::Yes)]
    }

    pub fn at(stage: Stage, sent: u64) -> Option<Status> {
        let (pair, to, what) = ("Mac mini".into(), "Mac mini".into(), "合同.pdf".into());
        let left = (stage == Stage::Sending).then_some(8);
        Some(Status { pair, to, what, stage, sent, total: 100, left, queued: 0 })
    }

    /// 从图标滑到卡片中间再松手，然后把指针移开。
    pub fn caught() -> Card {
        let mut c = reached(one());
        run(&mut c, 0.3, true);
        c.point((240.0, 90.0));
        run(&mut c, 0.3, true);
        assert_eq!(c.target(false).unwrap().name, "Mac mini");
        c.hear(at(Stage::Preparing, 0));
        c.catch();
        c.point((900.0, 600.0));
        c
    }

    #[test]
    fn dropping_on_the_card_follows_the_transfer_to_the_end() {
        let mut c = caught();
        c.hear(at(Stage::Sending, 40));
        assert_eq!(c.phase, Phase::Catch, "先放完接住的动画");
        run(&mut c, 2.0, false);
        assert_eq!((c.phase, c.text().0.as_str()), (Phase::Send, "正在传到 Mac mini"));
        assert!((c.progress - 0.4).abs() < 0.01);
        c.hear(at(Stage::Done, 100));
        run(&mut c, 1.0, false);
        assert!(c.phase == Phase::Done && c.is_done() && c.progress > 0.99);
        run(&mut c, 5.0, false);
        assert!(!c.visible() && c.phase == Phase::Idle);
    }

    #[test]
    fn a_quick_drop_counts_while_the_card_is_still_growing() {
        let mut c = reached(one());
        run(&mut c, 0.15, true);
        c.point((CX, 60.0));
        assert!(c.aimed().is_some() && c.open.at < 1.0);
    }

    #[test]
    fn slipping_off_keeps_the_card_for_a_moment() {
        let mut c = reached(one());
        run(&mut c, 0.5, true);
        c.point((900.0, 600.0));
        run(&mut c, 1.0, true);
        assert!(c.wants_open() && c.aimed().is_none());
        c.point((CX, 80.0));
        run(&mut c, 0.1, true);
        assert!(c.aimed().is_some());
        c.point((900.0, 600.0));
        run(&mut c, 3.0, true);
        assert!(!c.visible());
    }

    #[test]
    fn letting_go_elsewhere_folds_the_card() {
        let mut c = reached(one());
        run(&mut c, 0.5, true);
        run(&mut c, 0.4, false);
        assert_eq!(c.phase, Phase::Drag, "系统可能稍后才送来文件");
        run(&mut c, 2.0, false);
        assert!(!c.visible());
    }

    #[test]
    fn a_long_transfer_folds_and_returns_with_news() {
        let mut c = caught();
        c.hear(at(Stage::Sending, 1));
        run(&mut c, 7.0, false);
        assert!(c.phase == Phase::Send && !c.visible());
        // 再拖东西上来时排在后面。
        c.reach(&["b".into()]);
        run(&mut c, 0.5, true);
        c.point((240.0, 90.0));
        run(&mut c, 0.1, true);
        assert!(c.text() == ("松手就排上".into(), "b".into()) && c.takes(true));
        c.catch();
        c.point((900.0, 600.0));
        c.hear(at(Stage::Sending, 42).map(|s| Status { queued: 1, ..s }));
        run(&mut c, 2.0, false);
        assert_eq!(c.text(), ("正在传到 Mac mini".into(), "42%，后面还有 1 批".into()));
        run(&mut c, 9.0, false);
        assert!(!c.visible());
        c.hear(at(Stage::Done, 100));
        run(&mut c, 0.5, false);
        assert!(c.phase == Phase::Done && c.visible());
    }

    #[test]
    fn a_failure_can_be_retried_from_the_card_or_later() {
        let mut c = caught();
        run(&mut c, 2.0, false);
        c.hear(at(Stage::Failed(Trouble::Offline), 46));
        run(&mut c, 1.0, false);
        assert_eq!((c.clicked((10.0, 10.0)), c.clicked((320.0, 110.0))), (None, Some(Phase::Fail)));
        run(&mut c, 12.0, false);
        assert!(!c.visible(), "没有人理会时收起");
        c.reopen();
        assert!(c.wants_open() && c.action() == Some("再试一次"));
        // 拖了新的又放弃，之前那一批还能重试。
        c.reach(&["b".into()]);
        run(&mut c, 3.0, false);
        assert!(c.phase == Phase::Fail && !c.visible());
    }

    #[test]
    fn cancelling_folds_the_card() {
        let mut c = caught();
        run(&mut c, 2.0, false);
        assert_eq!(c.clicked((320.0, 110.0)), Some(Phase::Send));
        c.hear(at(Stage::Canceled, 20));
        assert_eq!(c.text().0, "已取消");
        run(&mut c, 2.0, false);
        assert!(!c.visible());
    }

    #[test]
    fn each_mac_has_its_own_row() {
        let mut c = reached(vec![target("a", Ready::Yes), target("b", Ready::Yes), target("c", Ready::Offline)]);
        run(&mut c, 1.0, true);
        let mut on = |i: usize| {
            c.point((CX, row(i)[1] + 20.0));
            c.target(false).map(|t| t.name)
        };
        assert_eq!((on(0), on(1), on(2)), (Some("a".into()), Some("b".into()), None));
        assert_eq!(c.target(true).unwrap().name, "a");
    }

    #[test]
    fn nothing_is_taken_without_a_ready_mac() {
        for (targets, title) in [
            (vec![target("Mac mini", Ready::Offline)], "Mac mini 还没有连上"),
            (vec![target("Mac mini", Ready::Off)], "Mac mini 不接收文件"),
        ] {
            let mut c = reached(targets);
            run(&mut c, 0.6, true);
            c.point((CX, 80.0));
            assert!(!c.takes(true) && !c.takes(false) && c.wants_open());
            assert_eq!(c.text().0, title);
        }
    }

    #[test]
    fn files_wait_for_pairing() {
        let mut c = reached(vec![]);
        run(&mut c, 0.6, true);
        assert!(c.takes(true) && !c.takes(false));
        c.point((CX, 80.0));
        assert!(c.takes(false) && c.target(false).is_none());
        c.hold(true);
        c.catch();
        run(&mut c, 2.0, false);
        assert_eq!(c.text(), ("先配对，再传过去".into(), "配对完接着传“合同.pdf”".into()));
        assert_eq!((c.action(), c.clicked((320.0, 110.0))), (Some("配对"), Some(Phase::Pair)));
        c.point((900.0, 600.0));
        run(&mut c, 12.0, false);
        assert!(!c.visible());
        // 配对好了，接着传。
        c.aim(Lang::Zh, one());
        c.hold(false);
        c.hear(at(Stage::Preparing, 0));
        run(&mut c, 0.5, false);
        assert!(c.phase == Phase::Send && c.visible() && !c.waiting);
    }

    #[test]
    fn the_tallest_card_fits_the_window() {
        assert!(row(MAX_ROWS - 1)[3] + 10.0 + 40.0 <= PANEL.1);
    }
}
