//! 睡眠唤醒与锁屏状态。

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, NSWorkspaceDidWakeNotification};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName, NSString};
use std::ptr::NonNull;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Woke,
    Locked(bool),
    /// “减弱动态效果”等显示选项变了。
    DisplayOptions,
}

type Token = (Retained<NSNotificationCenter>, Retained<ProtocolObject<dyn NSObjectProtocol>>);

/// 订阅在释放时取消。只在主线程创建和释放。
pub struct Subscription(Vec<Token>);

impl Drop for Subscription {
    fn drop(&mut self) {
        for (center, token) in &self.0 {
            unsafe { center.removeObserver(token.as_ref()) };
        }
    }
}

pub fn subscribe(handler: impl Fn(Signal) + Send + Sync + 'static) -> Subscription {
    let handler = Arc::new(handler);
    let observe = |center: Retained<NSNotificationCenter>, name: &NSNotificationName, signal: Signal| -> Token {
        let handler = handler.clone();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| handler(signal));
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
        (center, token)
    };
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    let distributed = Retained::into_super(NSDistributedNotificationCenter::defaultCenter());
    Subscription(vec![
        observe(workspace.clone(), unsafe { NSWorkspaceDidWakeNotification }, Signal::Woke),
        observe(workspace, unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification }, Signal::DisplayOptions),
        observe(distributed.clone(), &NSString::from_str("com.apple.screenIsLocked"), Signal::Locked(true)),
        observe(distributed, &NSString::from_str("com.apple.screenIsUnlocked"), Signal::Locked(false)),
    ])
}

/// 启动时的锁屏状态。读不到时按已锁定处理，避免自动打开。
pub fn locked() -> bool {
    let Some(session) = CGSessionCopyCurrentDictionary() else { return true };
    let session: &CFDictionary = &session;
    let key = CFString::from_static_str("CGSSessionScreenIsLocked");
    let value = unsafe { session.value((&*key as *const CFString).cast()) }.cast::<CFType>();
    unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<CFBoolean>()).is_some_and(|b| b.as_bool())
}
