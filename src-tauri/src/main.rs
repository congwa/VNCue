//! VNCue 桌面应用入口。启动时只有菜单栏图标，没有窗口和 WebView。

mod cli_install;
mod commands;
mod glyph;
mod runtime;
#[cfg(feature = "selftest")]
mod selftest;
mod shortcut;
mod socket;
mod store;
mod tray;
mod updater;
mod window;

use std::path::PathBuf;
use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{ActivationPolicy, AppHandle, Manager, RunEvent, WindowEvent, async_runtime};
use vncue_core::command::{Command, Page, Source};
use vncue_core::engine::Event;
use vncue_core::text::T;
use vncue_macos::power::{self, Signal};

/// 登录启动和命令行唤起时带上，不恢复窗口。
const BACKGROUND: &str = "--background";

fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    // 开发时可以换一个目录，避免动到正式偏好。
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("VNCUE_HOME")
    {
        return Ok(dir.into());
    }
    app.path().app_data_dir()
}

fn main() {
    tracing_subscriber::fmt().with_max_level(tracing::Level::WARN).with_writer(std::io::stderr).init();
    let (handle, receiver) = runtime::channel();
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == BACKGROUND) {
                app.state::<window::Windows>().show_last();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    if updater::configured() {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let menu_handle = handle.clone();
    let app = builder
        .manage(handle.clone())
        .manage(updater::Updates::default())
        .invoke_handler(tauri::generate_handler![
            commands::attach,
            commands::resync,
            commands::run,
            commands::report,
            commands::save_report,
            commands::set_dirty,
            commands::remember,
            commands::close
        ])
        .on_menu_event(move |_, event| {
            // 菜单条目的标识就是要执行的操作，解析不了的一律忽略。
            if let Ok(command) = serde_json::from_str::<Command>(&event.id().0) {
                menu_handle.command(Source::Menu, command);
            }
        })
        .on_window_event(|window, event| {
            let windows = window.state::<window::Windows>();
            match event {
                WindowEvent::CloseRequested { api, .. } if windows.close_requested() => api.prevent_close(),
                WindowEvent::Destroyed => windows.destroyed(),
                WindowEvent::Focused(true) => windows.focused(),
                _ => {}
            }
        })
        .setup(move |app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let app = app.handle().clone();
            let dir = data_dir(&app)?;
            let (store, prefs) = store::Store::open(dir.clone())?;
            app.set_menu(app_menu(&app)?)?;
            let windows = window::Windows::new(&app, handle.clone(), dir.clone());
            app.manage(windows.clone());
            let tray = tray::Tray::new(&app, handle.clone())?;
            observe_power(&handle, &tray);
            let parts = runtime::Parts { app, handle: handle.clone(), store, prefs, tray, windows };
            #[cfg(feature = "selftest")]
            selftest::start(&parts);
            async_runtime::spawn(runtime::run(parts, receiver));
            async_runtime::spawn(async move {
                if let Err(error) = socket::serve(socket::path(&dir), handle).await {
                    tracing::warn!(%error, "命令行入口不可用");
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("VNCue 无法启动");
    app.run(|app, event| match event {
        // 关闭最后一个窗口会引发退出请求；没有明确退出时继续常驻。
        RunEvent::ExitRequested { code: None, api, .. } if !app.state::<window::Windows>().leaving() => api.prevent_exit(),
        RunEvent::Reopen { .. } => app.state::<window::Windows>().show_last(),
        _ => {}
    });
}

fn observe_power(handle: &runtime::Handle, tray: &std::sync::Arc<tray::Tray>) {
    let (handle, tray) = (handle.clone(), tray.clone());
    let subscription = power::subscribe(move |signal| match signal {
        Signal::Woke => {
            handle.event(Event::Woke);
            handle.event(Event::Ifaces { ifaces: vncue_macos::net::snapshot() });
        }
        Signal::Locked(locked) => handle.event(Event::Locked { locked }),
        Signal::DisplayOptions => {
            tray.motion_changed();
            handle.event(Event::Tick);
        }
    });
    // 与应用同寿命。
    std::mem::forget(subscription);
}

/// 窗口打开时的应用菜单，提供标准的编辑和窗口快捷键。
fn app_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let lang = if vncue_macos::open::prefers_chinese() { vncue_core::text::Lang::Zh } else { vncue_core::text::Lang::En };
    let id = |c: &Command| serde_json::to_string(c).expect("操作总能序列化");
    let settings = id(&Command::OpenWindow { page: Page::Settings, device: None });
    let settings = MenuItemBuilder::with_id(settings, lang.t(T::Settings)).accelerator("Super+Comma").build(app)?;
    let quit = MenuItemBuilder::with_id(id(&Command::Quit), lang.t(T::Quit)).accelerator("Super+KeyQ").build(app)?;
    let main = SubmenuBuilder::new(app, "VNCue")
        .about(Some(AboutMetadata::default()))
        .separator()
        .item(&settings)
        .separator()
        .hide()
        .hide_others()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, lang.t(T::Edit)).undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, lang.t(T::Window)).minimize().close_window().build()?;
    MenuBuilder::new(app).items(&[&main, &edit, &window]).build()
}
