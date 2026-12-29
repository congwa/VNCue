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
    NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSMenu,
    NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification, NSMenuItem, NSMenuItemBadge,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSNotification, NSNotificationCenter, NSSize, NSString};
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
    /// 锁屏时看不到菜单栏，动画暂停。
    locked: AtomicBool,
}

thread_local! {
    /// 当前菜单。这里的内容都只在主线程访问。
    static CURRENT: RefCell<Option<(Menu, Retained<NSMenu>)>> = const { RefCell::new(None) };
    /// 当前状态的一轮画面，只生成一次，播放时直接切换。
    static FRAMES: RefCell<Vec<Retained<NSImage>>> = const { RefCell::new(Vec::new()) };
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
            locked: AtomicBool::new(false),
        });
        tray.observe(handle);
        tray.with_button(|button| crate::dropzone::attach(button, MainThreadMarker::from(button)));
        Ok(tray)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn motion_changed(&self) {
        self.reduce_motion.store(vncue_macos::open::reduce_motion(), Ordering::Relaxed);
    }

    /// 下一次 [`Tray::apply`] 时生效。
    pub fn set_locked(&self, locked: bool) {
        self.locked.store(locked, Ordering::Relaxed);
    }

    /// 菜单、图标和提示文字都来自同一份快照。
    pub fn apply(self: &Arc<Self>, s: &Snapshot) {
        let model = menu::build(s);
        let moving = s.settings.icon_animation && !self.reduce_motion.load(Ordering::Relaxed) && !self.locked.load(Ordering::Relaxed);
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

    /// 每个状态都循环播放，直到状态改变。不播放时只显示静态图标，不创建计时器。
    fn animate(self: &Arc<Self>, glyph: Glyph, moving: bool) -> Option<async_runtime::JoinHandle<()>> {
        let frames = if moving { glyph::cycle(glyph) } else { vec![glyph::still(glyph)] };
        // 这里可能持有锁，所有主线程操作都只排队、不等待。
        let tray = self.clone();
        on_main(move || {
            FRAMES.set(frames.iter().map(|f| template(f)).collect());
            tray.show(0);
        });
        if !moving {
            return None;
        }
        let tray = self.clone();
        Some(async_runtime::spawn(async move {
            let mut clock = tokio::time::interval(glyph::frame(glyph));
            clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut n = 0_usize;
            loop {
                clock.tick().await;
                let tray = tray.clone();
                on_main(move || tray.show(n));
                n = n.wrapping_add(1);
            }
        }))
    }

    /// 切到第 `n` 帧，超出一轮时从头循环。只在主线程调用。
    fn show(&self, n: usize) {
        self.with_button(move |button| {
            let image = FRAMES.with_borrow(|frames| frames.get(n % frames.len().max(1)).cloned());
            if image.is_some() {
                button.setImage(image.as_deref());
            }
        });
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

/// 由系统配色的模板图片，尺寸与 [`image`] 一致。
fn template(pixels: &[u8]) -> Retained<NSImage> {
    let (w, h) = (glyph::WIDTH as isize, glyph::HEIGHT as isize);
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(glyph::POINTS.0 as f64, glyph::POINTS.1 as f64));
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, w * 4, 32,
        )
    };
    if let Some(rep) = rep {
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), rep.bitmapData(), pixels.len()) };
        image.addRepresentation(&rep);
    }
    image.setTemplate(true);
    image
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
    fn frames_reach_the_system_unchanged() {
        for pixels in glyph::cycle(Glyph::Wired) {
            let image = template(&pixels);
            assert!(image.isTemplate());
            assert_eq!((image.size().width, image.size().height), (32.0, 22.0));
            // 让系统编码再解码一遍，核对它实际读到的画面。
            let data = image.TIFFRepresentation().expect("图片有内容");
            let read = NSBitmapImageRep::imageRepWithData(&data).expect("系统能解码");
            for (i, pixel) in pixels.chunks(4).enumerate() {
                let (x, y) = (i as isize % glyph::WIDTH as isize, i as isize / glyph::WIDTH as isize);
                let alpha = read.colorAtX_y(x, y).expect("在画面内").alphaComponent();
                assert!((alpha * 255.0 - f64::from(pixel[3])).abs() < 1.5, "({x}, {y})");
            }
        }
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
