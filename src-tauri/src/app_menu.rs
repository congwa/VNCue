//! 窗口打开时屏幕顶部的应用菜单，提供标准的编辑和窗口快捷键。

use tauri::menu::{AboutMetadata, Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Wry};
use vncue_core::command::{Command, Page};
use vncue_core::text::{Lang, T};

/// 按所选语言换上应用菜单。须在主线程调用。
pub fn install(app: &AppHandle, lang: Lang) -> tauri::Result<()> {
    app.set_menu(build(app, lang)?).map(drop)
}

/// 每个条目都写明文字，否则组件会用自带的英文。
fn build(app: &AppHandle, lang: Lang) -> tauri::Result<Menu<Wry>> {
    let t = |key| lang.t(key);
    let id = |c: &Command| serde_json::to_string(c).expect("操作总能序列化");
    let settings = id(&Command::OpenWindow { page: Page::Settings, device: None });
    let settings = MenuItemBuilder::with_id(settings, t(T::Settings)).accelerator("Super+Comma").build(app)?;
    let quit = MenuItemBuilder::with_id(id(&Command::Quit), t(T::Quit)).accelerator("Super+KeyQ").build(app)?;
    let main = SubmenuBuilder::new(app, "VNCue")
        .about_with_text(t(T::About), Some(AboutMetadata::default()))
        .separator()
        .item(&settings)
        .separator()
        .hide_with_text(t(T::Hide))
        .hide_others_with_text(t(T::HideOthers))
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, t(T::Edit))
        .undo_with_text(t(T::Undo))
        .redo_with_text(t(T::Redo))
        .separator()
        .cut_with_text(t(T::Cut))
        .copy_with_text(t(T::Copy))
        .paste_with_text(t(T::Paste))
        .select_all_with_text(t(T::SelectAll))
        .build()?;
    let window =
        SubmenuBuilder::new(app, t(T::Window)).minimize_with_text(t(T::Minimize)).close_window_with_text(t(T::CloseWindow)).build()?;
    MenuBuilder::new(app).items(&[&main, &edit, &window]).build()
}
