//! 把经过校验的地址交给指定的系统应用。

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSModalResponse, NSModalResponseOK, NSPasteboard, NSPasteboardTypeString, NSRunningApplication,
    NSSavePanel, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{
    NSArray, NSError, NSLocale, NSNumber, NSProcessInfo, NSString, NSURL, NSURLVolumeAvailableCapacityForImportantUsageKey,
};
use std::cell::Cell;
use std::sync::Mutex;
use vncue_core::model::Service;

pub fn bundle_id(service: Service) -> &'static str {
    match service {
        Service::Screen => "com.apple.ScreenSharing",
        Service::Ssh => "com.apple.Terminal",
        Service::Files => "com.apple.finder",
    }
}

fn scheme(service: Service) -> &'static str {
    match service {
        Service::Screen => "vnc://",
        Service::Ssh => "ssh://",
        Service::Files => "smb://",
    }
}

/// `done` 只说明系统应用有没有接收请求，不代表登录成功。
pub fn open(service: Service, url: &str, done: impl FnOnce(bool) + Send + 'static) {
    open_url(service, url, false, done)
}

/// 系统可能把普通打开合并到已结束的窗口，随后直接丢弃新请求。
/// 使用系统支持的新实例，不碰旧窗口，不携带登录信息。
pub fn reopen_screen(url: &str, done: impl FnOnce(bool) + Send + 'static) {
    open_url(Service::Screen, url, true, done)
}

fn open_url(service: Service, url: &str, fresh: bool, done: impl FnOnce(bool) + Send + 'static) {
    // 协议和目标应用一一对应，不接受其他组合。
    if !url.starts_with(scheme(service)) {
        return done(false);
    }
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id(service)));
    let (Some(url), Some(app)) = (NSURL::URLWithString(&NSString::from_str(url)), app) else {
        return done(false);
    };
    let done = Mutex::new(Some(done));
    let block = RcBlock::new(move |_: *mut NSRunningApplication, error: *mut NSError| {
        if let Some(error) = unsafe { error.as_ref() } {
            tracing::warn!(code = error.code(), "系统应用没有打开");
        }
        if let Some(done) = done.lock().ok().and_then(|mut d| d.take()) {
            done(error.is_null());
        }
    });
    let urls = NSArray::from_retained_slice(&[url]);
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setCreatesNewApplicationInstance(fresh);
    workspace.openURLs_withApplicationAtURL_configuration_completionHandler(&urls, &app, &config, Some(&block));
}

fn running(service: Service) -> Vec<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle_id(service))).to_vec()
}

pub fn activate(service: Service) -> bool {
    let apps = running(service);
    let target = if service == Service::Screen && apps.len() > 1 {
        let owner = crate::sessions::sample().and_then(|s| s.owner);
        apps.iter().find(|app| Some(app.processIdentifier()) == owner)
    } else {
        None
    };
    target.or_else(|| apps.first()).is_some_and(|app| app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows))
}

pub fn foreground_screen() -> Option<i32> {
    running(Service::Screen).iter().find(|app| app.isActive()).map(|app| app.processIdentifier())
}

pub fn running_pids(service: Service) -> Vec<i32> {
    running(service).iter().map(|a| a.processIdentifier()).filter(|p| *p > 0).collect()
}

pub fn copy(text: &str) -> bool {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
}

/// 在访达中显示并选中。
pub fn reveal(paths: &[std::path::PathBuf]) {
    let urls: Vec<_> = paths.iter().map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()))).collect();
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
}

/// 所在磁盘还能放下多少，包括系统会自动腾出的空间。读不到时为空。
pub fn free_space(at: &std::path::Path) -> Option<u64> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&at.to_string_lossy()));
    let mut value = None;
    unsafe { url.getResourceValue_forKey_error(&mut value, NSURLVolumeAvailableCapacityForImportantUsageKey) }.ok()?;
    // 有些磁盘不支持这一项，给出零。
    Some(value?.downcast::<NSNumber>().ok()?.unsignedLongLongValue()).filter(|n| *n > 0)
}

/// 系统设置中的固定页面。
#[derive(Clone, Copy, Debug)]
pub enum Pane {
    LocalNetwork,
    Sharing,
}

pub fn open_settings(pane: Pane) -> bool {
    let url = match pane {
        Pane::LocalNetwork => "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork",
        Pane::Sharing => "x-apple.systempreferences:com.apple.Sharing-Settings.extension",
    };
    NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// 用默认浏览器打开 VNCue 自己的发布页。
pub fn open_https(url: &str) -> bool {
    url.starts_with("https://")
        && NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// 在默认浏览器中打开隧道入口。只接受本机地址。
pub fn open_entry(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:")
        && NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// 用终端运行自己写的脚本文件。
pub fn open_script(file: &std::path::Path) -> bool {
    file.extension().is_some_and(|e| e == "command")
        && file.to_str().is_some_and(|f| NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(f))))
}

/// “减弱动态效果”是否打开。
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// 由用户选择位置后保存一份文本，结束时告诉 `done` 有没有出错。用户取消不算出错。须在主线程调用。
pub fn save_text(name: &str, text: String, done: impl FnOnce(bool) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return done(false) };
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    let target = panel.clone();
    let done = Cell::new(Some(done));
    let block = RcBlock::new(move |response: NSModalResponse| {
        let ok = response != NSModalResponseOK || target.URL().and_then(|u| u.path()).is_some_and(|p| write(&p.to_string(), &text));
        if let Some(done) = done.take() {
            done(ok);
        }
    });
    panel.beginWithCompletionHandler(&block);
}

fn write(path: &str, text: &str) -> bool {
    std::fs::write(path, text).inspect_err(|e| tracing::warn!(kind = ?e.kind(), "文件没有保存")).is_ok()
}

pub fn prefers_chinese() -> bool {
    NSLocale::preferredLanguages().firstObject().is_some_and(|l| l.to_string().starts_with("zh"))
}

/// 例如 `macOS 27.0 arm64`。
pub fn system() -> String {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    format!("macOS {}.{} {}", v.majorVersion, v.minorVersion, std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_was_not_written_is_reported() {
        let dir = std::env::temp_dir().join(format!("vncue-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        assert!(write(&at("ok.txt"), "内容"));
        assert_eq!(std::fs::read_to_string(at("ok.txt")).unwrap(), "内容");
        // 文件夹已经不在了，例如外接磁盘刚断开。
        assert!(!write(&at("gone/x.txt"), "内容"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
