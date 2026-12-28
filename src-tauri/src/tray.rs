//! 菜单栏图标与原生菜单。菜单展开期间不重排，只在原位更新文字。

use crate::glyph;
use crate::runtime::Handle;
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, ContextMenu, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSMenu, NSMenuDidBeginTrackingNotification,
    NSMenuDidEndTrackingNotification, NSMenuItem, NSMenuItemBadge,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSNotification, NSNotificationCenter, NSString};
use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::image::Image;
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, async_runtime};
use vncue_core::engine::Event;
use vncue_core::menu::{self, Entry, Item};
use vncue_core::text::format_ms;
use vncue_core::view::{Glyph, Snapshot};

/// 菜单动作处理完之后再替换菜单，避免释放正在派发事件的条目。
const REBUILD_DELAY: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Shown {
    /// 正在显示的菜单。
    model: Vec<Entry>,
    /// 等着换上的菜单。
    waiting: Option<Vec<Entry>>,
    icon: Option<(Glyph, bool)>,
    title: Option<String>,
    tooltip: String,
    animation: Option<async_runtime::JoinHandle<()>>,
}

#[derive(Debug, PartialEq)]
enum Next {
    Nothing,
    /// 菜单正展开着，条目和动作都没变，原位更新文字。
    Decorate,
    Replace,
}

impl Shown {
    /// 收到新的菜单内容。`open` 表示菜单正展开着。
    fn receive(&mut self, model: &[Entry], open: bool) -> Next {
        if self.waiting.as_deref().unwrap_or(&self.model) == model {
            return Next::Nothing;
        }
        if open && same_shape(&self.model, model) {
            self.model = model.to_vec();
            self.waiting = None;
            return Next::Decorate;
        }
        self.waiting = Some(model.to_vec());
        if open { Next::Nothing } else { Next::Replace }
    }

    /// 取出等着换上的菜单。展开期间不取，等收起后再换。
    fn take(&mut self, open: bool) -> Option<Vec<Entry>> {
        let next = self.waiting.take_if(|_| !open)?;
        self.model = next.clone();
        Some(next)
    }
}

pub struct Tray {
    icon: TrayIcon,
    shown: Mutex<Shown>,
    tracking: AtomicBool,
    reduce_motion: AtomicBool,
}

thread_local! {
    /// 当前菜单，只在主线程访问。
    static CURRENT: RefCell<Option<(Menu, Retained<NSMenu>)>> = const { RefCell::new(None) };
}

impl Tray {
    pub fn new(app: &AppHandle, handle: Handle) -> tauri::Result<Arc<Self>> {
        let icon = TrayIconBuilder::with_id("main")
            .icon_templated(image(glyph::still(Glyph::Offline)))
            .show_menu_on_left_click(true)
            .tooltip("VNCue")
            .build(app)?;
        let tray = Arc::new(Self {
            icon,
            shown: Mutex::default(),
            tracking: AtomicBool::new(false),
            reduce_motion: AtomicBool::new(vncue_macos::open::reduce_motion()),
        });
        tray.observe(handle);
        Ok(tray)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn motion_changed(&self) {
        self.reduce_motion.store(vncue_macos::open::reduce_motion(), Ordering::Relaxed);
        self.lock().icon = None;
    }

    /// 菜单、图标和提示文字都来自同一份快照。
    pub fn apply(self: &Arc<Self>, s: &Snapshot) {
        let model = menu::build(s);
        let moving = s.settings.icon_animation && !self.reduce_motion.load(Ordering::Relaxed);
        let title = s.settings.menu_bar_latency.then_some(s.icon_latency_ms).flatten().map(|ms| format!(" {}", format_ms(ms)));
        let tooltip = menu::tooltip(s);
        let mut shown = self.lock();
        if shown.icon != Some((s.icon, moving)) {
            shown.icon = Some((s.icon, moving));
            if let Some(old) = shown.animation.take() {
                old.abort();
            }
            shown.animation = self.animate(s.icon, moving);
        }
        if shown.title != title {
            shown.title = title.clone();
            let icon = self.icon.clone();
            on_main(move || drop(icon.set_title(title)));
        }
        if shown.tooltip != tooltip {
            shown.tooltip = tooltip.clone();
            let tray = self.clone();
            on_main(move || {
                let _ = tray.icon.set_tooltip(Some(&tooltip));
                tray.with_button(move |button| {
                    use objc2_app_kit::NSAccessibility;
                    button.setAccessibilityLabel(Some(&NSString::from_str(&tooltip)));
                });
            });
        }
        match shown.receive(&model, self.tracking.load(Ordering::Acquire)) {
            Next::Nothing => {}
            Next::Decorate => on_main(move || CURRENT.with_borrow(|c| c.iter().for_each(|(_, ns)| decorate(ns, &model)))),
            Next::Replace => {
                let tray = self.clone();
                on_main(move || tray.replace());
            }
        }
    }

    /// 静止的状态不创建计时器；动画结束后任务自行退出。
    fn animate(&self, glyph: Glyph, moving: bool) -> Option<async_runtime::JoinHandle<()>> {
        // 这里可能持有锁，所有主线程操作都只排队、不等待。
        let icon = self.icon.clone();
        let show = move |pixels: Vec<u8>| {
            let icon = icon.clone();
            on_main(move || drop(icon.set_icon_templated(Some(image(pixels)))));
        };
        let Some(motion) = glyph::motion(glyph).filter(|_| moving) else {
            show(glyph::still(glyph));
            return None;
        };
        Some(async_runtime::spawn(async move {
            let mut clock = tokio::time::interval(motion.frame);
            let mut n = 0;
            loop {
                clock.tick().await;
                let Some(pixels) = glyph::frame(glyph, n) else { break };
                show(pixels);
                n = n.wrapping_add(1);
            }
            show(glyph::still(glyph));
        }))
    }

    fn with_button(&self, f: impl FnOnce(&objc2_app_kit::NSStatusBarButton) + Send + 'static) {
        let _ = self.icon.with_inner_tray_icon(move |inner| {
            let mtm = MainThreadMarker::new()?;
            f(&*inner.ns_status_item()?.button(mtm)?);
            Some(())
        });
    }

    /// 换上等着的菜单。排队期间菜单可能刚展开，这时换掉会让它突然收起，所以留到收起后。
    fn replace(&self) {
        let next = self.lock().take(self.tracking.load(Ordering::Acquire));
        if let Some(model) = next {
            self.install(&model);
        }
    }

    /// 只在菜单收起时、在主线程调用。
    fn install(&self, model: &[Entry]) {
        let model = model.to_vec();
        let _ = self.icon.with_inner_tray_icon(move |inner| {
            let menu = build(&model);
            let Some(ns) = (unsafe { Retained::retain(menu.ns_menu().cast::<NSMenu>()) }) else { return };
            decorate(&ns, &model);
            inner.set_menu(Some(Box::new(menu.clone())));
            // 同时交给状态项，键盘和旁白才能从菜单栏打开它。
            if let Some(item) = inner.ns_status_item() {
                item.setMenu(Some(&ns));
            }
            // 旧菜单在取用结束后才释放，释放时可能触发菜单通知。
            drop(CURRENT.replace(Some((menu, ns))));
        });
    }

    fn observe(self: &Arc<Self>, handle: Handle) {
        let center = NSNotificationCenter::defaultCenter();
        for (name, open) in [(unsafe { NSMenuDidBeginTrackingNotification }, true), (unsafe { NSMenuDidEndTrackingNotification }, false)] {
            let (tray, handle) = (self.clone(), handle.clone());
            let block = RcBlock::new(move |n: NonNull<NSNotification>| {
                let object = unsafe { n.as_ref() }.object();
                let ours = CURRENT.with_borrow(|c| {
                    c.as_ref().is_some_and(|(_, ns)| {
                        object.as_ref().is_some_and(|o| std::ptr::eq(Retained::as_ptr(o).cast(), Retained::as_ptr(ns)))
                    })
                });
                if !ours {
                    return;
                }
                tray.tracking.store(open, Ordering::Release);
                handle.event(Event::MenuOpen { open });
                if !open {
                    let tray = tray.clone();
                    let at = DispatchTime::try_from(REBUILD_DELAY).expect("固定时长");
                    let _ = DispatchQueue::main().after(at, move || tray.closed());
                }
            });
            // 图标与应用同寿命，不需要取消订阅。
            let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
            std::mem::forget(token);
        }
    }

    fn closed(&self) {
        if self.tracking.load(Ordering::Acquire) {
            return;
        }
        // 没有新内容也重装一次：点过的勾选项会自行切换，要恢复成实际的状态。
        let model = {
            let mut shown = self.lock();
            shown.take(false).unwrap_or_else(|| shown.model.clone())
        };
        self.install(&model);
    }
}

pub fn on_main(f: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(f);
}

fn image(pixels: Vec<u8>) -> Image<'static> {
    Image::new_owned(pixels, glyph::WIDTH, glyph::HEIGHT)
}

fn same_shape(a: &[Entry], b: &[Entry]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Entry::Separator, Entry::Separator) => true,
            (Entry::Title(_), Entry::Title(_)) => true,
            (Entry::Item(a), Entry::Item(b)) => {
                a.command == b.command
                    && a.checked == b.checked
                    && a.shortcut == b.shortcut
                    && a.enabled() == b.enabled()
                    && same_shape(&a.children, &b.children)
            }
            _ => false,
        })
}

fn build(entries: &[Entry]) -> Menu {
    let menu = Menu::new();
    for item in entries.iter().map(native) {
        let _ = menu.append(&*item);
    }
    menu
}

/// 名称里的 `&` 会被当作助记符，写成两个。
fn plain(label: &str) -> String {
    label.replace('&', "&&")
}

fn native(entry: &Entry) -> Box<dyn IsMenuItem> {
    let item = match entry {
        Entry::Separator => return Box::new(PredefinedMenuItem::separator()),
        Entry::Title(item) => return Box::new(MenuItem::new(plain(&item.label), false, None)),
        Entry::Item(item) => item,
    };
    if !item.children.is_empty() {
        let menu = Submenu::new(plain(&item.label), true);
        for child in item.children.iter().map(native) {
            let _ = menu.append(&*child);
        }
        return Box::new(menu);
    }
    let id = item.command.as_ref().map(|c| serde_json::to_string(c).expect("操作总能序列化")).unwrap_or_default();
    let key: Option<Accelerator> = item.shortcut.as_deref().and_then(|s| s.parse().ok());
    match item.checked {
        Some(checked) => Box::new(CheckMenuItem::with_id(id, plain(&item.label), item.enabled(), checked, key)),
        None => Box::new(MenuItem::with_id(id, plain(&item.label), item.enabled(), key)),
    }
}

fn decorate(menu: &NSMenu, entries: &[Entry]) {
    let mtm = MainThreadMarker::from(menu);
    for (i, entry) in entries.iter().enumerate() {
        let Some(ns) = menu.itemAtIndex(i as isize) else { continue };
        match entry {
            Entry::Separator => {}
            Entry::Title(item) => {
                ns.setAttributedTitle(Some(&bold(&item.label)));
                dress(&ns, item, mtm);
            }
            Entry::Item(item) => {
                ns.setTitle(&NSString::from_str(&item.label));
                dress(&ns, item, mtm);
                if let Some(sub) = ns.submenu() {
                    decorate(&sub, &item.children);
                }
            }
        }
    }
}

fn bold(text: &str) -> Retained<NSAttributedString> {
    let font = NSFont::boldSystemFontOfSize(NSFont::systemFontSize());
    let color = NSColor::labelColor();
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values = [Retained::into_super(Retained::into_super(font)), Retained::into_super(Retained::into_super(color))];
    let attributes = NSDictionary::from_retained_objects(&keys, &values);
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(text), Some(&attributes)) }
}

fn dress(ns: &NSMenuItem, item: &Item, _: MainThreadMarker) {
    let image = item.symbol.and_then(|s| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(s), None));
    ns.setImage(image.as_deref());
    let badge = item
        .badge
        .as_deref()
        .filter(|b| !b.is_empty())
        .map(|b| NSMenuItemBadge::initWithString(NSMenuItemBadge::alloc(), &NSString::from_str(b)));
    ns.setBadge(badge.as_deref());
}

#[cfg(test)]
mod tests {
    use super::*;
    use vncue_core::command::Command;

    fn menu(label: &str, command: Command) -> Vec<Entry> {
        vec![Entry::Item(Item { label: label.into(), command: Some(command), ..Default::default() })]
    }

    #[test]
    fn an_open_menu_is_never_replaced() {
        let (old, new) = (menu("退出", Command::Quit), menu("重新查找", Command::Refresh));
        let mut s = Shown::default();
        assert_eq!(s.receive(&old, false), Next::Replace);
        assert_eq!(s.take(false), Some(old.clone()));

        // 排队等着替换时，用户刚好点开了菜单。
        assert_eq!(s.receive(&new, false), Next::Replace);
        assert_eq!(s.take(true), None);
        assert_eq!(s.model, old, "记录的仍是正在显示的那份");
        assert_eq!(s.receive(&new, true), Next::Nothing);
        // 又变回原来的条目时，在展开的菜单上直接更新文字。
        let renamed = menu("退出 VNCue", Command::Quit);
        assert_eq!(s.receive(&renamed, true), Next::Decorate);
        assert_eq!((&s.model, &s.waiting), (&renamed, &None));

        // 收起后换上最新的一份，只换一次。
        assert_eq!(s.receive(&new, true), Next::Nothing);
        assert_eq!(s.take(false), Some(new.clone()));
        assert_eq!((s.take(false), s.receive(&new, false)), (None, Next::Nothing));
    }
}
