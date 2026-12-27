//! 管理窗口的生命周期：未创建、创建中、已打开、关闭中。始终最多一个。

use crate::runtime::Handle;
use crate::tray::on_main;
use crate::{socket, updater};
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
    theme: Option<Theme>,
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
        {
            let mut s = self.lock();
            if s.instance != instance || s.phase != Phase::Creating {
                return;
            }
            s.phase = Phase::None;
        }
        self.handle.facts(|f| f.window_failed = true);
        if let Some(w) = self.window() {
            let _ = w.destroy();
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
        let _ = self.app.set_activation_policy(ActivationPolicy::Regular);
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
            let _ = self.app.set_activation_policy(ActivationPolicy::Accessory);
        }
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

    pub fn leaving(&self) -> bool {
        self.lock().leaving
    }

    /// 退出应用。有未保存的编辑时先问用户。
    pub fn quit(&self) {
        self.leave(false);
    }

    /// 安装更新后重新打开。
    pub fn relaunch(&self) {
        self.leave(true);
    }

    fn leave(&self, relaunch: bool) {
        let next = self.lock().leave(relaunch);
        match next {
            Leave::Already => return,
            Leave::Ask => {
                self.handle.push(PushBody::AskClose { quit: true });
                let this = self.clone();
                on_main(move || this.focus());
                return;
            }
            Leave::Go => {}
        }
        let this = self.clone();
        async_runtime::spawn(async move {
            this.handle.stop().await;
            let _ = std::fs::remove_file(socket::path(&this.dir));
            let restart = updater::finish(&this.app, relaunch);
            on_main(move || if restart { this.app.restart() } else { this.app.exit(0) });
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
}
