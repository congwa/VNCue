//! 从外面发来的退出请求：程序坞的“退出”、其他应用要求退出，注销、重启和关机，以及结束信号。
//!
//! tao 的应用委托没有处理 `applicationShouldTerminate:`，系统会直接结束应用。
//! 这里给它补上，让这些请求和菜单里的退出走同一套流程。

use crate::window::Windows;
use block2::RcBlock;
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopCommonModes};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
use std::cell::RefCell;
use tauri::async_runtime;
use tokio::signal::unix::{SignalKind, signal};

/// 退出事件里说明原因的字段（`kAEQuitReason`）。只有注销、重启和关机时才有。
const REASON: u32 = u32::from_be_bytes(*b"why?");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// 先不退出，由用户处理未保存的编辑。
    Cancel,
    /// 收尾后再退出，完成时调用 [`proceed`]。
    Later,
}

thread_local! {
    /// 系统只在主线程询问。
    static WINDOWS: RefCell<Option<Windows>> = const { RefCell::new(None) };
}

/// 须在主线程、应用委托就绪后调用。
pub fn install(windows: Windows) {
    let mtm = MainThreadMarker::new().expect("在主线程启动");
    WINDOWS.set(Some(windows));
    let Some(delegate) = NSApplication::sharedApplication(mtm).delegate() else {
        return tracing::warn!("没有应用委托，系统退出时不会先询问");
    };
    let object: &AnyObject = (*delegate).as_ref();
    let class = std::ptr::from_ref(object.class()).cast_mut();
    let handler: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply = should_terminate;
    // 类型编码：返回 NSUInteger，参数为对象、选择子和对象。
    let added = unsafe {
        let imp = std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply, Imp>(handler);
        class_addMethod(class, sel!(applicationShouldTerminate:), imp, c"Q@:@".as_ptr())
    };
    if !added.as_bool() {
        tracing::warn!("应用委托已经处理退出请求，系统退出时不会先询问");
    }
}

/// 收到结束信号（SIGTERM）时调用 `quit`，不再由系统直接结束。用 npm 更新和移除时会发送它。
pub fn on_signal(quit: impl Fn() + Send + 'static) {
    // 返回前就已登记，之后到的信号都能收到。
    match async_runtime::block_on(async { signal(SignalKind::terminate()) }) {
        Ok(mut signals) => drop(async_runtime::spawn(async move {
            while signals.recv().await.is_some() {
                quit();
            }
        })),
        Err(error) => tracing::warn!(%error, "收到结束信号时不会先询问"),
    }
}

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> NSApplicationTerminateReply {
    let Some(windows) = WINDOWS.with_borrow(Clone::clone) else { return NSApplicationTerminateReply::TerminateNow };
    match windows.terminate(session_ending()) {
        Answer::Cancel => NSApplicationTerminateReply::TerminateCancel,
        Answer::Later => NSApplicationTerminateReply::TerminateLater,
    }
}

/// 是不是因为注销、重启或关机而退出。
fn session_ending() -> bool {
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
    let reason: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![&*event, attributeDescriptorForKeyword: REASON] };
    reason.is_some_and(|r| r.typeCodeValue() != 0)
}

/// 在主运行循环上执行。系统等答复时主队列可能停在当前任务上，排进主队列的不会执行。
pub fn on_main_loop(f: impl Fn() + 'static + Send) {
    let Some(main) = CFRunLoop::main() else { return };
    unsafe { main.perform_block(kCFRunLoopCommonModes.map(|m| m.as_ref()), Some(&RcBlock::new(f))) };
    main.wake_up();
}

/// 收尾完成，答复系统可以退出。须在主线程调用。
pub fn proceed() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_termination_signal_asks_to_quit_every_time() {
        let (tx, rx) = mpsc::channel();
        on_signal(move || tx.send(()).expect("还在等"));
        // 询问时可能取消，之后再收到信号仍要处理。
        for _ in 0..2 {
            assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
            rx.recv_timeout(Duration::from_secs(5)).expect("没有收到结束信号");
        }
    }
}
