//! 应用更新。只有构建时配置了可信更新源和公钥才启用，否则只提供手动升级。

use crate::runtime::Handle;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, async_runtime};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use vncue_core::view::UpdateState;

pub const DOWNLOAD: &str = "https://www.npmjs.com/package/@cong_wa/vncue";
const SOURCE: Option<(&str, &str)> = match (option_env!("VNCUE_UPDATE_URL"), option_env!("VNCUE_UPDATE_PUBKEY")) {
    // 发布流程没有配置时，变量存在但是空的。
    (Some(url), Some(key)) if !url.is_empty() && !key.is_empty() => Some((url, key)),
    _ => None,
};

pub fn configured() -> bool {
    SOURCE.is_some()
}

pub fn initial() -> UpdateState {
    if configured() { UpdateState::Idle } else { UpdateState::ManualOnly }
}

#[derive(Default)]
pub struct Updates(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    found: Option<Update>,
    /// 已通过签名校验、等待安装的内容。
    ready: Option<(Update, Vec<u8>)>,
    task: Option<async_runtime::JoinHandle<()>>,
    /// 用户选了退出时安装。
    on_quit: bool,
}

fn with<T>(app: &AppHandle, f: impl FnOnce(&mut Inner) -> T) -> T {
    f(&mut app.state::<Updates>().0.lock().unwrap_or_else(|e| e.into_inner()))
}

fn report(handle: &Handle, state: UpdateState) {
    handle.facts(move |f| f.update = state);
}

/// 用户主动检查，每一步都让用户看到。
pub fn check(app: &AppHandle, handle: &Handle) {
    if configured() {
        report(handle, UpdateState::Checking);
        look(app, handle, false);
    }
}

/// 在后台检查，有新版本就下载好，只等用户点一次。没有新版本或没连上时不打扰。
pub fn refresh(app: &AppHandle, handle: &Handle, now: &UpdateState) {
    let resting = matches!(now, UpdateState::Idle | UpdateState::UpToDate | UpdateState::Failed | UpdateState::Available { .. });
    if configured() && resting {
        look(app, handle, true);
    }
}

fn look(app: &AppHandle, handle: &Handle, quiet: bool) {
    let Some((url, key)) = SOURCE else { return };
    let (app, handle) = (app.clone(), handle.clone());
    async_runtime::spawn(async move {
        let result = async {
            let endpoint = url.parse().map_err(Error::UrlParse)?;
            app.updater_builder().endpoints(vec![endpoint])?.pubkey(key).build()?.check().await
        }
        .await;
        let state = match result {
            Ok(Some(update)) => {
                let version = update.version.clone();
                with(&app, |i| i.found = Some(update));
                if quiet {
                    return download(&app, &handle);
                }
                UpdateState::Available { version }
            }
            _ if quiet => return,
            Ok(None) => UpdateState::UpToDate,
            Err(_) => UpdateState::Failed,
        };
        report(&handle, state);
    });
}

pub fn download(app: &AppHandle, handle: &Handle) {
    let Some(update) = with(app, |i| i.found.clone()) else { return };
    let version = update.version.clone();
    report(handle, UpdateState::Downloading { version: version.clone(), percent: None });
    let (owner, handle) = (app.clone(), handle.clone());
    let task = async_runtime::spawn(async move {
        let (mut got, mut shown) = (0u64, None);
        let progress = |chunk: usize, total: Option<u64>| {
            got += chunk as u64;
            let percent = total.filter(|t| *t > 0).map(|t| (got * 100 / t).min(100) as u8);
            if percent != shown {
                shown = percent;
                report(&handle, UpdateState::Downloading { version: version.clone(), percent });
            }
        };
        // 下载完成后插件先校验签名，不符时不返回内容。
        let state = match update.download(progress, || {}).await {
            Ok(bytes) => {
                with(&owner, |i| i.ready = Some((update, bytes)));
                UpdateState::Ready { version: version.clone() }
            }
            Err(Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_)) => UpdateState::Rejected,
            Err(_) => UpdateState::Failed,
        };
        report(&handle, state);
    });
    with(app, |i| i.task = Some(task));
}

pub fn cancel(app: &AppHandle, handle: &Handle) {
    with(app, |i| {
        if let Some(task) = i.task.take() {
            task.abort();
        }
        i.ready = None;
        i.on_quit = false;
    });
    report(handle, initial());
}

pub fn ready(app: &AppHandle) -> bool {
    with(app, |i| i.ready.is_some())
}

/// 用户选了退出时安装。
pub fn install_on_quit(app: &AppHandle) {
    with(app, |i| i.on_quit = i.ready.is_some());
}

/// 退出前安装已确认的更新。`relaunch` 表示这次退出就是为了更新，返回真表示需要重新打开。
pub fn finish(app: &AppHandle, relaunch: bool) -> bool {
    let (ready, on_quit) = with(app, |i| (i.ready.take(), i.on_quit));
    let Some((update, bytes)) = ready.filter(|_| relaunch || on_quit) else { return false };
    // 安装失败时插件会恢复原来的版本。
    update.install(bytes).inspect_err(|error| tracing::warn!(%error, "更新没有安装")).is_ok() && relaunch
}
