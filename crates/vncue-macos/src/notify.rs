//! 一句话加一个按钮的系统通知。

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction, UNNotificationActionOptions,
    UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

type Handler = Box<dyn Fn(String) + Send + Sync>;

pub struct Ivars {
    handler: Handler,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "VNCueNotificationDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            // 点按钮和点通知正文一样；关掉它不触发动作。
            let action = response.actionIdentifier();
            if action.to_string() == ACTION || *action == *unsafe { UNNotificationDefaultActionIdentifier } {
                let info = response.notification().request().content().userInfo();
                let key = NSString::from_str(PAYLOAD);
                if let Some(text) = info.objectForKey(&key).and_then(|v| v.downcast::<NSString>().ok()) {
                    (self.ivars().handler)(text.to_string());
                }
            }
            done.call(());
        }
    }
);

const ACTION: &str = "run";
const PAYLOAD: &str = "command";

pub struct Notifier {
    center: Retained<UNUserNotificationCenter>,
    _delegate: Retained<Delegate>,
    buttons: Mutex<BTreeSet<String>>,
    /// 每个标识最近一次发送的序号。撤回或被新的替换后，还在等授权的那条不再发出。
    latest: Arc<Mutex<HashMap<String, u64>>>,
}

// 通知中心可以在任意线程使用，委托只读取不可变的回调。
unsafe impl Send for Notifier {}
unsafe impl Sync for Notifier {}

impl Notifier {
    /// 不在 .app 中运行时系统不提供通知，返回空。
    pub fn new(handler: impl Fn(String) + Send + Sync + 'static) -> Option<Self> {
        NSBundle::mainBundle().bundleIdentifier()?;
        let delegate = Delegate::alloc().set_ivars(Ivars { handler: Box::new(handler) });
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // 上次运行留下的通知已经没有对应的状态。
        center.removeAllDeliveredNotifications();
        Some(Self { center, _delegate: delegate, buttons: Mutex::default(), latest: Arc::default() })
    }

    /// 首次发送时系统会询问授权；被拒后系统不再询问，这里也不重复打扰。
    pub fn send(&self, id: &str, title: &str, button: &str, payload: &str) {
        self.register(button);
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setCategoryIdentifier(&NSString::from_str(button));
        let info = NSDictionary::from_slices(&[&*NSString::from_str(PAYLOAD)], &[&*NSString::from_str(payload)]);
        unsafe { content.setUserInfo(info.cast_unchecked()) };
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
        let center = self.center.clone();
        let serial = {
            let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
            let serial = latest.get(id).copied().unwrap_or(0) + 1;
            latest.insert(id.to_owned(), serial);
            serial
        };
        let (latest, id) = (self.latest.clone(), id.to_owned());
        let block = RcBlock::new(move |granted: Bool, _: *mut NSError| {
            // 持锁发出，撤回只会发生在它之前或之后。
            let latest = latest.lock().unwrap_or_else(|e| e.into_inner());
            if granted.as_bool() && latest.get(&id) == Some(&serial) {
                center.addNotificationRequest_withCompletionHandler(&request, None);
            }
        });
        self.center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &block);
    }

    /// 撤回一条通知，包括还没显示出来的。
    pub fn clear(&self, id: &str) {
        if let Some(serial) = self.latest.lock().unwrap_or_else(|e| e.into_inner()).get_mut(id) {
            *serial += 1;
        }
        let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
        self.center.removePendingNotificationRequestsWithIdentifiers(&ids);
        self.center.removeDeliveredNotificationsWithIdentifiers(&ids);
    }

    fn register(&self, button: &str) {
        let mut buttons = self.buttons.lock().unwrap_or_else(|e| e.into_inner());
        if !buttons.insert(button.to_owned()) {
            return;
        }
        let categories: Vec<Retained<UNNotificationCategory>> = buttons
            .iter()
            .map(|title| {
                let title = NSString::from_str(title);
                let action = UNNotificationAction::actionWithIdentifier_title_options(
                    &NSString::from_str(ACTION),
                    &title,
                    UNNotificationActionOptions::Foreground,
                );
                UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                    &title,
                    &NSArray::from_retained_slice(&[action]),
                    &NSArray::new(),
                    UNNotificationCategoryOptions::empty(),
                )
            })
            .collect();
        self.center.setNotificationCategories(&NSSet::from_retained_slice(&categories));
    }
}
