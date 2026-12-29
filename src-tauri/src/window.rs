//! 管理窗口的生命周期：未创建、创建中、已打开、关闭中。始终最多一个。

use crate::runtime::Handle;
use crate::terminate::{self, Answer};
use crate::tray::on_main;
use crate::{socket, updater};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{ActivationPolicy, AppHandle, Manager, Theme, TitleBarStyle, WebviewUrl, WebviewWindow, WebviewWindowBuilder, async_runtime};
use vncue_core::command::Page;
use vncue_core::model::DeviceId;
use vncue_core::prefs::Appearance;
use vncue_core::view::PushBody;

pub const LABEL: &str = "main";
const READY_LIMIT: Duration = Duration::from_secs(10);
/// 关窗后过这么久才从程序坞移除。来回切换太快时，程序坞会留下多余的图标。
const DOCK_LINGER: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    None,
    Creating,
    Open,
    Closing,
}

type Target = (Page, Option<DeviceId>);

#[derive(Default)]
struct State {
    phase: Phase,
    /// 每次创建都换一个编号，旧窗口的迟到消息据此丢弃。
    instance: u64,
    target: Target,
    last: Target,
    dirty: bool,
    reopen: bool,
    leaving: bool,
    /// 这次退出是为了安装更新并重新打开。
    relaunch: bool,
    /// 系统正等着答复能不能退出。
    awaited: bool,
    theme: Option<Theme>,
    /// 正显示在程序坞里。
    docked: bool,
}

#[derive(Debug, PartialEq)]
enum Leave {
    Already,
    /// 有未保存的编辑，先问用户。
    Ask,
    Go,
}

impl State {
    /// 要求退出。用户可能在询问时取消，所以每次都以最近一次的意图为准。
    fn leave(&mut self, relaunch: bool) -> Leave {
        if self.leaving {
            return Leave::Already;
        }
        self.relaunch = relaunch;
        if self.dirty && self.phase == Phase::Open {
            return Leave::Ask;
        }
        self.leaving = true;
        Leave::Go
    }

    /// 系统要求退出。注销、重启和关机不因未保存的编辑而拦下。
    fn terminate(&mut self, session_ending: bool) -> Leave {
        if session_ending {
            self.dirty = false;
        }
        let next = self.leave(false);
        self.awaited = next != Leave::Ask;
        next
    }

    /// 窗口要显示。返回真表示需要放进程序坞。
    fn dock(&mut self) -> bool {
        !std::mem::replace(&mut self.docked, true)
    }

    /// 编号为 `instance` 的窗口没有按时打开。返回假表示它已经打开，或已被新的窗口取代。
    fn fail(&mut self, instance: u64) -> bool {
        let pending = self.instance == instance && self.phase == Phase::Creating;
        if pending {
            self.phase = Phase::None;
        }
        pending
    }

    /// 编号为 `instance` 的窗口关闭后，没有重新打开过。
    fn idle(&self, instance: u64) -> bool {
        self.phase == Phase::None && self.instance == instance
    }

    /// 编号为 `instance` 的窗口关闭已有一阵。期间没有重新打开时返回真，表示可以从程序坞移除。
    fn undock(&mut self, instance: u64) -> bool {
        self.idle(instance) && std::mem::take(&mut self.docked)
    }
}

#[derive(Clone)]
pub struct Windows {
    app: AppHandle,
    handle: Handle,
    dir: PathBuf,
    state: Arc<Mutex<State>>,
}

impl Windows {
    pub fn new(app: &AppHandle, handle: Handle, dir: PathBuf) -> Self {
        Self { app: app.clone(), handle, dir, state: Arc::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(LABEL)
    }

    pub fn show_last(&self) {
        let (page, device) = self.lock().last.clone();
        self.show(page, device);
    }

    /// 合并重复请求，以最后一次明确选择的页面和设备为准。
    pub fn show(&self, page: Page, device: Option<DeviceId>) {
        let mut s = self.lock();
        s.target = (page, device.clone());
        match s.phase {
            Phase::Open => {
                drop(s);
                self.handle.push(PushBody::Navigate { page, device });
                let this = self.clone();
                on_main(move || this.focus());
            }
            Phase::Creating => {}
            Phase::Closing => s.reopen = true,
            Phase::None => {
                s.phase = Phase::Creating;
                s.instance += 1;
                s.dirty = false;
                let (instance, theme) = (s.instance, s.theme);
                drop(s);
                let this = self.clone();
                on_main(move || this.create(instance, theme));
            }
        }
    }

    fn create(&self, instance: u64, theme: Option<Theme>) {
        let built = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("index.html".into()))
            .title("VNCue")
            .inner_size(880.0, 640.0)
            .min_inner_size(760.0, 520.0)
            .title_bar_style(TitleBarStyle::Overlay)
            .hidden_title(true)
            .theme(theme)
            .visible(false)
            .build();
        if let Err(error) = built {
            tracing::warn!(%error, "管理窗口没有创建");
            return self.failed(instance);
        }
        let this = self.clone();
        async_runtime::spawn(async move {
            tokio::time::sleep(READY_LIMIT).await;
            this.failed(instance);
        });
    }

    /// 前端没有按时就绪：释放残留窗口，由菜单提供重试。
    fn failed(&self, instance: u64) {
        if !self.lock().fail(instance) {
            return;
        }
        self.handle.facts(|f| f.window_failed = true);
        match self.window() {
            Some(w) => drop(w.destroy()),
            // 没有窗口可关，不会再收到关闭的通知；上一个窗口留下的图标由这里移除。
            None => self.undock_later(instance),
        }
    }

    /// 前端已就绪。返回窗口编号和要显示的页面。
    pub fn ready(&self) -> Option<(u64, Target)> {
        let (instance, target) = {
            let mut s = self.lock();
            // 刷新页面时窗口已经是打开状态，同样重新订阅。
            if !matches!(s.phase, Phase::Creating | Phase::Open) {
                return None;
            }
            let target = if s.phase == Phase::Open { s.last.clone() } else { s.target.clone() };
            s.phase = Phase::Open;
            s.dirty = false;
            (s.instance, target)
        };
        let this = self.clone();
        on_main(move || this.focus());
        Some((instance, target))
    }

    fn focus(&self) {
        let Some(w) = self.window() else { return };
        // 有窗口时才出现在程序坞和应用切换器中。
        if self.lock().dock() {
            let _ = self.app.set_activation_policy(ActivationPolicy::Regular);
        }
        // 上次关窗时可能隐藏了应用。
        let _ = self.app.show();
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }

    pub fn set_dirty(&self, dirty: bool) {
        self.lock().dirty = dirty;
    }

    pub fn remember(&self, page: Page, device: Option<DeviceId>) {
        self.lock().last = (page, device);
    }

    /// 返回真表示先不要关：有未保存的编辑，交给用户决定。
    pub fn close_requested(&self) -> bool {
        let mut s = self.lock();
        if s.dirty && s.phase == Phase::Open {
            drop(s);
            self.handle.push(PushBody::AskClose { quit: false });
            return true;
        }
        s.phase = Phase::Closing;
        false
    }

    /// 用户已处理完未保存的编辑。
    pub fn close(&self, quit: bool) {
        self.set_dirty(false);
        if quit {
            let relaunch = self.lock().relaunch;
            return self.leave(relaunch);
        }
        self.lock().phase = Phase::Closing;
        if let Some(w) = self.window() {
            let _ = w.destroy();
        }
    }

    /// 用户切回了管理窗口。
    pub fn focused(&self) {
        self.handle.focused();
    }

    pub fn destroyed(&self) {
        let (instance, reopen, target) = {
            let mut s = self.lock();
            // 创建失败时已经处理过。
            if s.phase != Phase::Creating {
                s.phase = Phase::None;
            }
            (s.instance, std::mem::take(&mut s.reopen), s.target.clone())
        };
        self.handle.detach(instance);
        if reopen {
            let this = self.clone();
            // 等旧窗口完全移除后再创建。
            on_main(move || this.show(target.0, target.1));
        } else {
            let this = self.clone();
            // 等窗口完全移除后再看还有没有别的窗口。
            on_main(move || this.step_back(instance));
            self.undock_later(instance);
        }
    }

    /// 把前台还给之前的应用。程序坞里的图标要多留一会儿，不能等到移除时才让出。
    fn step_back(&self, instance: u64) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        // 还开着保存面板之类的窗口时不隐藏。
        if self.lock().idle(instance) && app.isActive() && app.keyWindow().is_none() {
            app.hide(None);
        }
    }

    fn undock_later(&self, instance: u64) {
        let this = self.clone();
        async_runtime::spawn(async move {
            tokio::time::sleep(DOCK_LINGER).await;
            on_main(move || {
                if this.lock().undock(instance) {
                    let _ = this.app.set_activation_policy(ActivationPolicy::Accessory);
                }
            });
        });
    }

    pub fn set_theme(&self, appearance: Appearance) {
        let theme = match appearance {
            Appearance::Auto => None,
            Appearance::Light => Some(Theme::Light),
            Appearance::Dark => Some(Theme::Dark),
        };
        self.lock().theme = theme;
        let app = self.app.clone();
        on_main(move || app.set_theme(theme));
    }

    /// 退出应用。有未保存的编辑时先问用户。
    pub fn quit(&self) {
        self.leave(false);
    }

    /// 安装更新后重新打开。
    pub fn relaunch(&self) {
        self.leave(true);
    }

    /// 系统要求退出，见 [`terminate`]。
    pub fn terminate(&self, session_ending: bool) -> Answer {
        let next = self.lock().terminate(session_ending);
        match next {
            Leave::Already => {}
            Leave::Ask => {
                self.ask();
                return Answer::Cancel;
            }
            // 系统等不了安装更新，中途被结束会损坏应用。
            Leave::Go => self.wind_down(false, !session_ending),
        }
        Answer::Later
    }

    fn leave(&self, relaunch: bool) {
        let next = self.lock().leave(relaunch);
        match next {
            Leave::Already => {}
            Leave::Ask => self.ask(),
            Leave::Go => self.wind_down(relaunch, true),
        }
    }

    fn ask(&self) {
        self.handle.push(PushBody::AskClose { quit: true });
        let this = self.clone();
        on_main(move || this.focus());
    }

    /// 收尾后结束应用。
    fn wind_down(&self, relaunch: bool, install: bool) {
        let this = self.clone();
        async_runtime::spawn(async move {
            this.handle.stop().await;
            let _ = std::fs::remove_file(socket::path(&this.dir));
            let _ = std::fs::remove_file(socket::tunnel_path(&this.dir));
            let restart = install && updater::finish(&this.app, relaunch);
            terminate::on_main_loop(move || {
                let awaited = this.lock().awaited;
                if restart {
                    this.app.restart()
                } else if awaited {
                    terminate::proceed()
                } else {
                    this.app.exit(0)
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canceled_relaunch_does_not_affect_the_next_quit() {
        let mut s = State { phase: Phase::Open, dirty: true, ..Default::default() };
        // 点了“重新打开”，询问是否保存时取消，之后正常退出。
        assert_eq!((s.leave(true), s.relaunch), (Leave::Ask, true));
        assert_eq!((s.leave(false), s.relaunch), (Leave::Ask, false));
        s.dirty = false;
        assert_eq!((s.leave(false), s.relaunch), (Leave::Go, false));
        assert_eq!(s.leave(true), Leave::Already);
        assert!(!s.relaunch, "已经在退出时不再改变");

        // 处理完未保存的编辑后，按原来的意图继续。
        let mut s = State { phase: Phase::Open, dirty: true, ..Default::default() };
        s.leave(true);
        s.dirty = false;
        let relaunch = s.relaunch;
        assert_eq!((s.leave(relaunch), s.relaunch), (Leave::Go, true));
    }

    #[test]
    fn reopening_soon_keeps_the_dock_icon() {
        let mut s = State { phase: Phase::Open, instance: 1, ..Default::default() };
        assert!(s.dock());
        assert!(!s.dock(), "已经在程序坞里就不再切换");
        // 第一个窗口关闭后马上打开第二个，再关闭。
        s.phase = Phase::None;
        (s.phase, s.instance) = (Phase::Creating, 2);
        assert!(!s.undock(1));
        assert!(!s.dock());
        s.phase = Phase::None;
        assert!(!s.undock(1), "由最后关闭的那个窗口决定");
        assert!(s.undock(2));
        assert!(!s.undock(2) && s.dock());
    }

    #[test]
    fn a_window_that_never_opens_still_leaves_the_dock() {
        // 第一个窗口关闭后马上重新打开，但没有成功。
        let mut s = State { phase: Phase::Creating, instance: 2, docked: true, ..Default::default() };
        assert!(!s.fail(1), "旧窗口的计时不影响新窗口");
        assert!(s.fail(2) && !s.fail(2));
        assert!(!s.undock(1));
        assert!(s.undock(2), "由失败的这一次移除图标");
        // 已经打开的窗口不算失败。
        let mut s = State { phase: Phase::Open, instance: 3, ..Default::default() };
        assert!(!s.fail(3) && !s.idle(3));
    }

    #[test]
    fn a_system_quit_asks_first_unless_the_session_is_ending() {
        let editing = || State { phase: Phase::Open, dirty: true, ..Default::default() };
        let mut s = editing();
        assert_eq!((s.terminate(false), s.awaited, s.leaving), (Leave::Ask, false, false));
        // 处理完编辑后由应用自己退出，系统已经不在等了。
        s.dirty = false;
        assert_eq!((s.leave(false), s.awaited), (Leave::Go, false));
        // 已经在退出时又收到系统的请求，收尾完成后要答复。
        assert_eq!((s.terminate(false), s.awaited), (Leave::Already, true));

        let mut s = editing();
        assert_eq!((s.terminate(true), s.awaited), (Leave::Go, true), "注销和关机不拦截");
        let mut s = State::default();
        assert_eq!((s.terminate(false), s.awaited), (Leave::Go, true));
    }
}
