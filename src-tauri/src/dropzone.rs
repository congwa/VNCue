//! 拖文件到菜单栏图标：卡片从图标流出，落在卡片上就传给另一台，并显示进度。只在主线程使用。

mod card;
mod paint;

use block2::RcBlock;
use card::{Card, PANEL, Phase};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSDragOperation, NSDraggingDestination,
    NSDraggingInfo, NSEvent, NSImage, NSPanel, NSPasteboardTypeFileURL, NSScreen, NSStatusBarButton, NSStatusWindowLevel, NSView,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer, NSURL};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::time::Instant;

use crate::courier::Courier;

thread_local! {
    /// 只在主线程访问，与图标同寿命。
    static ZONE: OnceCell<Zone> = const { OnceCell::new() };
}

struct Zone {
    button: Retained<NSStatusBarButton>,
    over_icon: Retained<IconView>,
    panel: Retained<NSPanel>,
    view: Retained<CardView>,
    card: RefCell<Card>,
    image: RefCell<Option<Retained<NSImage>>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    last: Cell<Instant>,
    shown: Cell<bool>,
    /// 图标有没有画成按下的样子。
    lit: Cell<bool>,
    courier: OnceCell<Courier>,
    /// 用户在卡片上点了“配对”。
    pair: OnceCell<Box<dyn Fn()>>,
}

fn with<T>(f: impl FnOnce(&Zone) -> T) -> Option<T> {
    ZONE.with(|z| z.get().map(f))
}

define_class!(
    /// 盖在图标上：接收拖拽，并把传输进度画进图标。
    #[unsafe(super(NSView))]
    #[name = "VNCueDropIcon"]
    struct IconView;

    unsafe impl NSObjectProtocol for IconView {}

    impl IconView {
        /// 鼠标事件一律让给下面的视图，点击仍由原来的代码处理。
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            with(|z| {
                let Some(cell) = z.button.cell() else { return };
                paint::icon_line(&z.card.borrow(), theme(self), cell.imageRectForBounds(self.bounds()));
            });
        }
    }

    unsafe impl NSDraggingDestination for IconView {
        #[unsafe(method(draggingEntered:))]
        fn entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            with(|z| z.entered(true, &files(info))).unwrap_or(NSDragOperation::None)
        }

        #[unsafe(method(draggingUpdated:))]
        fn updated(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            with(|z| z.operation(true)).unwrap_or(NSDragOperation::None)
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn perform(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            with(|z| z.dropped(true, files(info))).unwrap_or(false)
        }
    }
);

define_class!(
    /// 卡片所在的小窗口的内容。
    #[unsafe(super(NSView))]
    #[name = "VNCueDropCard"]
    struct CardView;

    unsafe impl NSObjectProtocol for CardView {}

    impl CardView {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            with(|z| paint::paint(&z.card.borrow(), theme(self), z.image.borrow().as_deref()));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            with(|z| z.clicked((at.x, at.y)));
        }
    }

    unsafe impl NSDraggingDestination for CardView {
        #[unsafe(method(draggingEntered:))]
        fn entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            with(|z| z.entered(false, &files(info))).unwrap_or(NSDragOperation::None)
        }

        #[unsafe(method(draggingUpdated:))]
        fn updated(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            with(|z| z.operation(false)).unwrap_or(NSDragOperation::None)
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn perform(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            with(|z| z.dropped(false, files(info))).unwrap_or(false)
        }
    }
);

impl Zone {
    fn entered(&self, on_icon: bool, files: &[PathBuf]) -> NSDragOperation {
        let Some(courier) = self.courier.get().filter(|_| !files.is_empty()) else { return NSDragOperation::None };
        if !self.shown.get() {
            self.place(true);
        }
        self.change(|c| {
            let (lang, targets) = courier.targets();
            c.aim(lang, targets);
            c.reach(&files.iter().map(|f| name(f)).collect::<Vec<_>>());
        });
        self.operation(on_icon)
    }

    /// 指针在能接收的位置才接收，窗口四周的留白不算。
    fn operation(&self, on_icon: bool) -> NSDragOperation {
        let mut card = self.card.borrow_mut();
        card.point(self.mouse());
        if card.takes(on_icon) { NSDragOperation::Copy } else { NSDragOperation::None }
    }

    fn dropped(&self, on_icon: bool, files: Vec<PathBuf>) -> bool {
        let (Some(courier), Some(first)) = (self.courier.get(), files.first()) else { return false };
        let to = {
            let mut card = self.card.borrow_mut();
            card.point(self.mouse());
            if !card.takes(on_icon) {
                return false;
            }
            card.target(on_icon)
        };
        let what = courier.targets().0.items(&files.iter().map(|f| name(f)).collect::<Vec<_>>());
        self.image.replace(Some(NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&first.to_string_lossy()))));
        match to {
            Some(to) => courier.start(&to, files, what),
            None => courier.hold(files, what),
        }
        self.change(|c| {
            c.hold(courier.holding());
            c.hear(courier.status());
            c.catch();
        });
        true
    }

    fn clicked(&self, at: (f64, f64)) {
        let Some(courier) = self.courier.get() else { return };
        let on = self.card.borrow().clicked(at);
        match on {
            Some(Phase::Send) => courier.cancel(),
            Some(Phase::Fail) => courier.retry(),
            Some(Phase::Pair) => drop(self.pair.get().map(|f| f())),
            _ => {}
        }
    }

    /// 改动卡片。要给用户看时，确保动画在跑。
    fn change(&self, f: impl FnOnce(&mut Card)) {
        let (visible, dragging) = {
            let mut card = self.card.borrow_mut();
            f(&mut card);
            (card.visible(), card.phase == Phase::Drag)
        };
        self.over_icon.setNeedsDisplay(true);
        if self.timer.borrow().is_some() || !visible {
            return;
        }
        if !self.shown.get() && !dragging {
            self.place(false);
        }
        self.last.set(Instant::now());
        let block = RcBlock::new(|_: NonNull<NSTimer>| {
            with(Zone::tick);
        });
        let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(1.0 / 120.0, true, &block) };
        // 菜单展开和拖拽期间也要继续走。
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer.replace(Some(timer));
    }

    fn tick(&self) {
        let dt = self.last.replace(Instant::now()).elapsed().as_secs_f64().min(0.04);
        let (visible, dragging, hover) = {
            let mut card = self.card.borrow_mut();
            if let Some(courier) = self.courier.get() {
                let (lang, targets) = courier.targets();
                card.aim(lang, targets);
                card.hold(courier.holding());
                card.hear(courier.status());
            }
            card.point(self.mouse());
            card.step(dt, NSEvent::pressedMouseButtons() & 1 == 1, vncue_macos::open::reduce_motion());
            (card.visible(), card.phase == Phase::Drag, card.hover())
        };
        if self.lit.replace(dragging) != dragging {
            self.button.highlight(dragging);
        }
        // 只有指针在卡片上才接管点击，四周的留白和阴影让给下面的窗口。
        self.panel.setIgnoresMouseEvents(!dragging && !hover);
        if self.shown.replace(visible) != visible {
            if visible { self.panel.orderFrontRegardless() } else { self.panel.orderOut(None) }
        }
        self.view.setNeedsDisplay(true);
        self.over_icon.setNeedsDisplay(true);
        if !visible && let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }

    /// 指针在小窗口里的位置，向下为正。
    fn mouse(&self) -> (f64, f64) {
        let (at, frame) = (NSEvent::mouseLocation(), self.panel.frame());
        (at.x - frame.origin.x, frame.origin.y + frame.size.height - at.y)
    }

    /// 把小窗口摆到图标正下方，紧贴菜单栏。`dragging` 表示指针正在图标上。
    fn place(&self, dragging: bool) {
        let icon = self.button.window().map(|w| w.convertRectToScreen(self.button.convertRect_toView(self.button.bounds(), None)));
        let middle = icon.map(|r| NSPoint::new(r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height / 2.0));
        let near = middle.filter(|_| !dragging).unwrap_or_else(NSEvent::mouseLocation);
        let screens = NSScreen::screens(self.button.mtm());
        let screen = screens.iter().find(|s| within(near, s.frame())).or_else(|| screens.iter().next());
        let Some(screen) = screen else { return };
        let (frame, visible) = (screen.frame(), screen.visibleFrame());
        // 副屏上的图标是系统画的替身，位置只能按指针算。
        let icon = icon.filter(|r| within(near, *r));
        let x = icon.map_or(near.x, |r| r.origin.x + r.size.width / 2.0);
        let bar = icon.map_or(f64::MAX, |r| r.origin.y).min(visible.origin.y + visible.size.height);
        // 卡片两边至少离屏幕边缘 8 点，颈部仍要连得上卡片。
        let half = (card::CARD[2] - card::CARD[0]) / 2.0 + 8.0;
        let middle = x.clamp(frame.origin.x + half, frame.origin.x + frame.size.width - half).clamp(x - 105.0, x + 105.0);
        let left = (middle - card::CX).round();
        self.panel.setFrame_display(NSRect::new(NSPoint::new(left, bar - PANEL.1), NSSize::new(PANEL.0, PANEL.1)), false);
        self.card.borrow_mut().icon_x = x - left;
    }
}

fn within(p: NSPoint, r: NSRect) -> bool {
    p.x >= r.origin.x && p.x <= r.origin.x + r.size.width && p.y >= r.origin.y && p.y <= r.origin.y + r.size.height
}

fn theme(view: &NSView) -> &'static paint::Theme {
    if view.effectiveAppearance().name().to_string().contains("Dark") { &paint::DARK } else { &paint::LIGHT }
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// 拖进来的文件和文件夹。
fn files(info: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<PathBuf> {
    let Some(items) = info.draggingPasteboard().pasteboardItems() else { return vec![] };
    items
        .iter()
        .filter_map(|item| {
            let url = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
            // 访达给的是文件编号形式的地址，换成路径。
            Some(NSURL::URLWithString(&url)?.filePathURL()?.path()?.to_string().into())
        })
        .collect()
}

/// 须在主线程、图标建好之后调用。
pub fn attach(button: &NSStatusBarButton, mtm: MainThreadMarker) {
    let types = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
    let over_icon: Retained<IconView> = unsafe { msg_send![IconView::alloc(mtm), initWithFrame: button.bounds()] };
    over_icon.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    over_icon.registerForDraggedTypes(&types);

    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(PANEL.0, PANEL.1));
    let view: Retained<CardView> = unsafe { msg_send![CardView::alloc(mtm), initWithFrame: frame] };
    view.registerForDraggedTypes(&types);
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel =
        NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), frame, style, NSBackingStoreType::Buffered, false);
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setLevel(NSStatusWindowLevel);
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setHidesOnDeactivate(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setContentView(Some(&view));

    button.addSubview(&over_icon);
    let zone = Zone {
        button: button.into(),
        over_icon,
        panel,
        view,
        card: RefCell::default(),
        image: RefCell::default(),
        timer: RefCell::default(),
        last: Cell::new(Instant::now()),
        shown: Cell::default(),
        lit: Cell::default(),
        courier: OnceCell::new(),
        pair: OnceCell::new(),
    };
    ZONE.with(|z| drop(z.set(zone)));
}

/// 准备好传输之后才接收文件。`pair` 在用户点了卡片上的“配对”时调用。须在主线程调用。
pub fn connect(courier: Courier, pair: impl Fn() + 'static) {
    with(|z| {
        let _ = z.courier.set(courier);
        let _ = z.pair.set(Box::new(pair));
    });
}

/// 传输有了变化。须在主线程调用。
pub fn changed() {
    with(|z| {
        if let Some(courier) = z.courier.get() {
            let (status, (lang, targets)) = (courier.status(), courier.targets());
            z.change(|c| {
                c.aim(lang, targets);
                c.hold(courier.holding());
                c.hear(status);
            });
        }
    });
}

/// 从菜单重新展开卡片。须在主线程调用。
pub fn reopen() {
    changed();
    with(|z| z.change(Card::reopen));
}
