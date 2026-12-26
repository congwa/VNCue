//! 全局快捷键：打开默认设备的屏幕共享。

use crate::runtime::Handle;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use vncue_core::command::{Command, Source};

fn parse(text: &str) -> Option<Shortcut> {
    let shortcut: Shortcut = text.parse().ok()?;
    // 只有 Shift 或没有修饰键的组合会挡住正常输入。
    let strong = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER;
    shortcut.mods.intersects(strong).then_some(shortcut)
}

/// 换用新的快捷键。登记失败时恢复原来的，返回假。
pub fn replace(app: &AppHandle, old: Option<&str>, new: Option<&str>) -> bool {
    let keys = app.global_shortcut();
    let old = old.and_then(parse).filter(|s| keys.is_registered(*s));
    let Some(text) = new else {
        return old.is_none_or(|o| keys.unregister(o).is_ok());
    };
    let Some(new) = parse(text) else { return false };
    if old == Some(new) {
        return true;
    }
    if register(app, new).is_err() {
        return false;
    }
    if let Some(old) = old {
        let _ = keys.unregister(old);
    }
    true
}

fn register(app: &AppHandle, shortcut: Shortcut) -> Result<(), tauri_plugin_global_shortcut::Error> {
    app.global_shortcut().on_shortcut(shortcut, |app, _, event| {
        if event.state() == ShortcutState::Pressed {
            app.state::<Handle>().command(Source::Shortcut, Command::ConnectDefault);
        }
    })
}
