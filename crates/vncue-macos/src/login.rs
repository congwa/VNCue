//! 登录时启动，由系统的 SMAppService 管理。

use objc2_foundation::NSBundle;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use vncue_core::view::LoginState;

/// 只有从 .app 启动时才能注册登录项。
fn bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

pub fn state() -> LoginState {
    if !bundled() {
        return LoginState::Unavailable;
    }
    match unsafe { SMAppService::mainAppService().status() } {
        SMAppServiceStatus::Enabled => LoginState::On,
        SMAppServiceStatus::RequiresApproval => LoginState::NeedsApproval,
        _ => LoginState::Off,
    }
}

pub fn set(on: bool) -> bool {
    if !bundled() {
        return false;
    }
    let service = unsafe { SMAppService::mainAppService() };
    let result = unsafe { if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
    if let Err(error) = &result {
        tracing::warn!(code = error.code(), "登录项没有更新");
    }
    // 用户在系统设置里关过时，注册会成功但仍需批准。
    result.is_ok() || (on && state() == LoginState::NeedsApproval)
}

pub fn open_settings() {
    unsafe { SMAppService::openSystemSettingsLoginItems() }
}
