//! 管理窗口可以调用的命令。只列在这里和权限清单中的才可用。

use crate::runtime::Handle;
use crate::tray::on_main;
use crate::window::{LABEL, Windows};
use tauri::ipc::Channel;
use tauri::{State, WebviewWindow};
use tokio::sync::oneshot;
use vncue_core::command::{Command, CommandError, Page, Source};
use vncue_core::model::DeviceId;
use vncue_core::view::{Push, PushBody};

type Result<T> = std::result::Result<T, CommandError>;

fn check(window: &WebviewWindow) -> Result<()> {
    if window.label() == LABEL { Ok(()) } else { Err(CommandError::NotAllowed) }
}

/// 建立订阅：先发送要显示的页面，再发送完整快照，之后按变化推送。
#[tauri::command]
pub async fn attach(window: WebviewWindow, handle: State<'_, Handle>, windows: State<'_, Windows>, channel: Channel<Push>) -> Result<u64> {
    check(&window)?;
    let (id, (page, device)) = windows.ready().ok_or(CommandError::NotAllowed)?;
    handle.attach(id, channel);
    handle.push(PushBody::Navigate { page, device });
    Ok(id)
}

#[tauri::command]
pub async fn resync(window: WebviewWindow, handle: State<'_, Handle>) -> Result<()> {
    check(&window)?;
    handle.resync();
    Ok(())
}

#[tauri::command]
pub async fn run(window: WebviewWindow, handle: State<'_, Handle>, command: Command) -> Result<()> {
    check(&window)?;
    handle.run(Source::Window, command).await
}

#[tauri::command]
pub async fn report(window: WebviewWindow, handle: State<'_, Handle>, full: bool) -> Result<String> {
    check(&window)?;
    Ok(handle.report(full).await)
}

/// 用户选好位置并写完，或取消后才返回。
#[tauri::command]
pub async fn save_report(window: WebviewWindow, handle: State<'_, Handle>, full: bool) -> Result<()> {
    check(&window)?;
    let text = handle.report(full).await;
    let (tx, rx) = oneshot::channel();
    on_main(move || {
        vncue_macos::open::save_text("VNCue-diagnostics.txt", text, |ok| {
            let _ = tx.send(ok);
        });
    });
    if rx.await.unwrap_or(false) { Ok(()) } else { Err(CommandError::SaveFailed) }
}

#[tauri::command]
pub async fn set_dirty(window: WebviewWindow, windows: State<'_, Windows>, dirty: bool) -> Result<()> {
    check(&window)?;
    windows.set_dirty(dirty);
    Ok(())
}

#[tauri::command]
pub async fn remember(window: WebviewWindow, windows: State<'_, Windows>, page: Page, device: Option<DeviceId>) -> Result<()> {
    check(&window)?;
    windows.remember(page, device);
    Ok(())
}

#[tauri::command]
pub async fn close(window: WebviewWindow, windows: State<'_, Windows>, quit: bool) -> Result<()> {
    check(&window)?;
    windows.close(quit);
    Ok(())
}
