//! VNCue 桌面应用入口。启动时只有菜单栏图标，没有窗口和 WebView。

mod app_menu;
mod cli_install;
mod commands;
mod courier;
mod dropzone;
mod glyph;
mod pairing;
mod parcel;
mod pill;
mod runtime;
#[cfg(feature = "selftest")]
mod selftest;
mod shortcut;
mod socket;
mod store;
mod terminate;
mod tray;
mod tunnel;
mod updater;
mod window;

use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use std::path::PathBuf;
use tauri::{ActivationPolicy, AppHandle, Manager, RunEvent, WindowEvent, async_runtime};
use vncue_core::command::{Command, Source};
use vncue_core::engine::Event;
use vncue_macos::power::{self, Signal};

/// 命令行唤起时带上，不打开窗口。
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
            commands::remember
        ])
        .on_menu_event(move |_, event| {
            // 菜单条目的标识就是要执行的操作，解析不了的一律忽略。
            if let Ok(command) = serde_json::from_str::<Command>(&event.id().0) {
                let option = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option);
                let command = if option { vncue_core::menu::alternate(command) } else { command };
                menu_handle.command(Source::Menu, command);
            }
        })
        .on_window_event(|window, event| {
            let windows = window.state::<window::Windows>();
            match event {
                WindowEvent::CloseRequested { .. } => windows.closing(),
                WindowEvent::Destroyed => windows.destroyed(),
                WindowEvent::Focused(true) => windows.focused(),
                _ => {}
            }
        })
        .setup(move |app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let app = app.handle().clone();
            let dir = data_dir(&app)?;
            let (store, mut prefs) = store::Store::open(dir.clone())?;
            if prefs.machine.is_empty() {
                prefs.machine = pairing::random_id();
                store.save(&prefs);
            }
            app_menu::install(&app, runtime::language(&prefs.settings))?;
            let windows = window::Windows::new(&app, handle.clone(), dir.clone());
            app.manage(windows.clone());
            terminate::install(windows.clone());
            let leaving = windows.clone();
            terminate::on_signal(move || leaving.quit());
            let tray = tray::Tray::new(&app, handle.clone())?;
            observe_power(&handle, &tray);
            let parts = runtime::Parts { app, handle: handle.clone(), dir: dir.clone(), store, prefs, tray, windows };
            #[cfg(feature = "selftest")]
            selftest::start(&parts);
            let quiet = std::env::args().any(|a| a == BACKGROUND);
            async_runtime::spawn(runtime::run(parts, quiet, receiver));
            let (agents, tunnel_path) = (handle.clone(), socket::tunnel_path(&dir));
            async_runtime::spawn(async move {
                if let Err(error) = socket::serve_tunnels(tunnel_path, agents).await {
                    tracing::warn!(%error, "隧道入口不可用");
                }
            });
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
        // 关闭最后一个窗口引发的退出请求没有退出码，一律拦下：平时继续常驻，正在退出时由收尾流程结束应用。
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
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
            // 刚唤醒时硬件可能还没登记好，之后不一定再有通知，补读几次。内容没变时不会有动作。
            let handle = handle.clone();
            async_runtime::spawn(async move {
                for wait in [2, 3, 5, 10] {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                    handle.event(Event::Ifaces { ifaces: vncue_macos::net::snapshot() });
                }
            });
        }
        Signal::Locked(locked) => {
            tray.set_locked(locked);
            handle.event(Event::Locked { locked });
        }
        Signal::DisplayOptions => {
            tray.motion_changed();
            handle.event(Event::Tick);
        }
    });
    // 与应用同寿命。
    std::mem::forget(subscription);
}
