//! 自检：在真实窗口里走一遍主要流程。设置 `VNCUE_SELFTEST=输出目录` 后运行，结果写入 `result.txt`。
//! 需要预置至少一台收藏设备。

use crate::runtime::Parts;
use crate::tray::on_main;
use crate::window::{LABEL, Windows};
use objc2::rc::Retained;
use objc2::rc::autoreleasepool;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::NSApplication;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions, NSDictionary, NSError};
use objc2_web_kit::WKWebView;
use std::fmt::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow, async_runtime};
use tokio::sync::oneshot;
use tokio::time::sleep;
use vncue_core::command::Page;

const LIMIT: Duration = Duration::from_secs(4);

pub fn start(parts: &Parts) {
    let Some(out) = std::env::var_os("VNCUE_SELFTEST").map(PathBuf::from) else { return };
    let mut test = Test { app: parts.app.clone(), windows: parts.windows.clone(), out, log: String::new(), failed: 0 };
    async_runtime::spawn(async move {
        sleep(Duration::from_secs(2)).await;
        test.run().await;
        let _ = writeln!(test.log, "failed: {}", test.failed);
        let _ = std::fs::write(test.out.join("result.txt"), &test.log);
        // 最后模拟注销：有未保存的编辑也直接退出。进程应在几秒内结束，数据目录里不留 `vncue.sock`。
        test.windows.show(Page::Settings, None);
        test.until("document.querySelectorAll('main [role=radio]').length === 3").await;
        test.windows.set_dirty(true);
        system_quit(Some(*b"rlgo"));
    });
}

/// 给自己发一个系统的退出事件。带原因的是注销，不带的相当于从程序坞退出。
fn system_quit(reason: Option<[u8; 4]>) {
    on_main(move || unsafe {
        let code = u32::from_be_bytes;
        let target = NSAppleEventDescriptor::currentProcessDescriptor();
        let event: Retained<NSAppleEventDescriptor> = msg_send![
            objc2::class!(NSAppleEventDescriptor),
            appleEventWithEventClass: code(*b"aevt"), eventID: code(*b"quit"), targetDescriptor: &*target,
            returnID: -1_i16, transactionID: 0_i32,
        ];
        if let Some(reason) = reason {
            let reason = NSAppleEventDescriptor::descriptorWithTypeCode(code(reason));
            let _: () = msg_send![&*event, setAttributeDescriptor: &*reason, forKeyword: code(*b"why?")];
        }
        let _ = event.sendEventWithOptions_timeout_error(NSAppleEventSendOptions::NoReply, 5.0);
    });
}

/// 应用菜单里的全部文字。
async fn menu_titles() -> String {
    let (tx, rx) = oneshot::channel();
    on_main(move || {
        let mtm = MainThreadMarker::new().expect("在主线程");
        let mut out = vec![];
        if let Some(menu) = NSApplication::sharedApplication(mtm).mainMenu() {
            for sub in (0..menu.numberOfItems()).filter_map(|i| menu.itemAtIndex(i)?.submenu()) {
                out.push(sub.title().to_string());
                out.extend((0..sub.numberOfItems()).filter_map(|i| Some(sub.itemAtIndex(i)?.title().to_string())));
            }
        }
        let _ = tx.send(out.join("|"));
    });
    rx.await.unwrap_or_default()
}

/// VNCue 是不是当前应用。
async fn active() -> bool {
    let (tx, rx) = oneshot::channel();
    on_main(move || {
        let mtm = MainThreadMarker::new().expect("在主线程");
        let _ = tx.send(NSApplication::sharedApplication(mtm).isActive());
    });
    rx.await.unwrap_or_default()
}

struct Test {
    app: AppHandle,
    windows: Windows,
    out: PathBuf,
    log: String,
    failed: usize,
}

impl Test {
    fn check(&mut self, name: &str, ok: bool) {
        let _ = writeln!(self.log, "{} {name}", if ok { "ok  " } else { "FAIL" });
        self.failed += usize::from(!ok);
        // 逐条写出，中途停住时也能看到进度。
        let _ = std::fs::write(self.out.join("result.txt"), &self.log);
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(LABEL)
    }

    async fn js(&self, code: &str) -> String {
        let (tx, rx) = oneshot::channel();
        let tx = std::sync::Mutex::new(Some(tx));
        let Some(w) = self.window() else { return String::new() };
        let _ = w.eval_with_callback(code, move |r| {
            if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(r);
            }
        });
        tokio::time::timeout(Duration::from_secs(2), rx).await.ok().and_then(Result::ok).unwrap_or_default()
    }

    async fn until(&self, code: &str) -> bool {
        let end = Instant::now() + LIMIT;
        while Instant::now() < end {
            if self.js(code).await == "true" {
                return true;
            }
            sleep(Duration::from_millis(30)).await;
        }
        false
    }

    async fn closed(&self) -> bool {
        let end = Instant::now() + LIMIT;
        while Instant::now() < end {
            if self.window().is_none() {
                return true;
            }
            sleep(Duration::from_millis(20)).await;
        }
        false
    }

    /// 截取网页内容，不需要屏幕录制权限。
    async fn shot(&self, name: &str) {
        sleep(Duration::from_millis(700)).await;
        let path = self.out.join(format!("{name}.png"));
        let (tx, rx) = oneshot::channel::<()>();
        let Some(w) = self.window() else { return };
        let _ = w.with_webview(move |view| {
            autoreleasepool(|_| {
                let tx = std::cell::Cell::new(Some(tx));
                let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
                    let png = unsafe { image.as_ref() }
                        .and_then(|i| i.TIFFRepresentation())
                        .and_then(|t| NSBitmapImageRep::imageRepWithData(&t))
                        .and_then(|r| unsafe { r.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) });
                    if let Some(png) = png {
                        let _ = std::fs::write(&path, png.to_vec());
                    }
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(());
                    }
                });
                let view = unsafe { &*view.inner().cast::<WKWebView>() };
                unsafe { view.takeSnapshotWithConfiguration_completionHandler(None, &done) };
            })
        });
        let _ = tokio::time::timeout(LIMIT, rx).await;
    }

    async fn click(&self, scope: &str, index: isize) {
        self.js(&format!("[...document.querySelectorAll('{scope}')].at({index})?.click()")).await;
    }

    async fn run(&mut self) {
        self.check("启动后没有窗口", self.app.webview_windows().is_empty());

        let t = Instant::now();
        self.windows.show(Page::Home, None);
        let ready = self.until("!!document.querySelector('main h1')").await;
        let _ = writeln!(self.log, "first open: {} ms", t.elapsed().as_millis());
        self.check("窗口打开并收到快照", ready);
        self.shot("1-home").await;

        self.windows.show(Page::Diagnose, None);
        let chart = self.until("document.querySelectorAll('main svg[tabindex] path[stroke-width=\"2\"]').length > 0").await;
        self.check("诊断页有延迟曲线", chart);
        sleep(Duration::from_secs(4)).await;
        self.shot("2-diagnose").await;
        self.click("main button", -1).await;
        let table = self.until("document.querySelectorAll('main tbody tr').length >= 3").await;
        self.check("详细信息有线路表", table);
        self.shot("3-details").await;
        self.windows.show(Page::Settings, None);
        self.until("document.querySelectorAll('main [role=radio]').length === 3").await;
        self.shot("4-settings").await;
        self.click("main button", -1).await;
        self.until("document.querySelectorAll('main [role=combobox]').length === 4").await;
        self.shot("5-advanced").await;
        self.windows.show(Page::About, None);
        self.until("!!document.querySelector('main [role=img]')").await;
        self.shot("6-about").await;

        self.languages().await;
        self.permissions().await;
        self.unsaved().await;
        self.rounds().await;
    }

    async fn languages(&mut self) {
        self.windows.show(Page::Settings, None);
        for (lang, title, items) in [
            ("en", "Settings", ["About VNCue", "Hide VNCue", "Hide Others", "Undo", "Redo", "Select All", "Close Window"]),
            ("zh", "设置", ["关于 VNCue", "隐藏 VNCue", "隐藏其他", "撤销", "重做", "全选", "关闭窗口"]),
        ] {
            self.js(&format!(
                "window.__TAURI_INTERNALS__.invoke('run',{{command:{{type:'change',change:{{key:'language',value:'{lang}'}}}}}});0"
            ))
            .await;
            let page = self.until(&format!("document.querySelector('main h1')?.innerText === '{title}'")).await;
            sleep(Duration::from_millis(200)).await;
            let titles = menu_titles().await;
            let menu = items.iter().all(|i| titles.split('|').any(|t| t == *i));
            self.check(&format!("改成 {lang} 后窗口和应用菜单一起换 {titles}"), page && menu);
        }
    }

    async fn permissions(&mut self) {
        self.js(
            "window.r={};const go=(k,p)=>p.then(()=>r[k]='allowed',()=>r[k]='denied');const i=window.__TAURI_INTERNALS__.invoke;\
             go('destroy',i('plugin:window|destroy',{label:'main'}));go('create',i('plugin:webview|create_webview_window',{options:{label:'x'}}));\
             go('event',i('plugin:event|emit',{event:'x'}));go('tray',i('plugin:tray|new',{options:{}}));\
             go('bad',i('run',{command:{type:'openUrl',url:'vnc://example.invalid'}}));go('fetch',fetch('https://example.invalid/'));go('ok',i('resync'));0",
        )
        .await;
        self.until("Object.keys(window.r).length === 7").await;
        let r = self.js("Object.entries(window.r).map(e=>e.join(':')).sort().join(' ')").await;
        self.check(&format!("越权命令和外部地址被拒绝 {r}"), r.matches("denied").count() == 6 && r.contains("ok:allowed"));
    }

    async fn unsaved(&mut self) {
        self.windows.show(Page::Device, None);
        self.until("document.querySelectorAll('main section button').length >= 2").await;
        self.click("main section button", -1).await;
        self.until("!!document.querySelector('form input')").await;
        self.js("{const e=document.querySelector('form input');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,'改过的名称');e.dispatchEvent(new Event('input',{bubbles:true}))}").await;
        self.until("!!document.querySelector('form button[type=submit]')").await;
        sleep(Duration::from_millis(100)).await;
        let _ = self.window().map(|w| w.close());
        let asked = self.until("!!document.querySelector('[role=dialog]')").await;
        self.check("有改动时先询问，不直接关闭", asked && self.window().is_some());
        self.shot("7-unsaved").await;
        // 取消后从程序坞退出，同样先询问。
        self.click("[role=dialog] button", 1).await;
        let canceled = self.until("!document.querySelector('[role=dialog]')").await;
        system_quit(None);
        let asked = self.until("!!document.querySelector('[role=dialog]')").await;
        sleep(Duration::from_secs(1)).await;
        self.check("从程序坞退出时先询问，应用仍在", canceled && asked && self.window().is_some());
        self.click("[role=dialog] button", 1).await;
        self.until("!document.querySelector('[role=dialog]')").await;
        let _ = self.window().map(|w| w.close());
        self.until("!!document.querySelector('[role=dialog]')").await;
        // 放弃改动
        self.click("[role=dialog] button", 0).await;
        let closed = self.closed().await;
        self.check("放弃后窗口销毁", closed);
    }

    async fn rounds(&mut self) {
        let pages = [Page::Home, Page::Diagnose, Page::Settings, Page::About];
        let (mut most, mut good, mut times) = (0, 0, vec![]);
        for i in 0..20 {
            let t = Instant::now();
            // 连续请求以最后一次为准。
            self.windows.show(pages[(i + 1) % 4], None);
            self.windows.show(pages[i % 4], None);
            let want = [
                "!!document.querySelector('main h1')",
                "!!document.querySelector('main svg[tabindex]')",
                "document.querySelectorAll('main [role=radio]').length === 3",
                "!!document.querySelector('main p[role=status]')",
            ][i % 4];
            let ok = self.until(want).await;
            if !ok {
                let page = self.js("location.href + ' ' + document.body.innerText.slice(0, 80)").await;
                self.check(&format!("第 {i} 轮，窗口 {:?}，内容 {page}", self.window().is_some()), false);
            }
            good += usize::from(ok);
            times.push(t.elapsed().as_millis());
            most = most.max(self.app.webview_windows().len());
            if i % 2 == 0 {
                let _ = self.window().map(|w| w.close());
                self.closed().await;
            } else {
                // 关闭途中立即重开。
                self.windows.close(false);
            }
        }
        sleep(Duration::from_millis(500)).await;
        times.sort_unstable();
        let _ = writeln!(self.log, "reopen: median {} ms, max {} ms", times[10], times[19]);
        self.check(&format!("20 轮开关页面正确 {good}/20，窗口最多 {most} 个"), good == 20 && most == 1);
        let before = active().await;
        let _ = self.window().map(|w| w.close());
        let closed = self.closed().await;
        self.check("全部关闭后没有残留窗口", closed && self.app.webview_windows().is_empty());
        // 图标还没从程序坞移除，前台应已让出。
        sleep(Duration::from_millis(500)).await;
        self.check(&format!("关窗后马上让出前台，关窗前在前台 {before}"), !active().await);
    }
}
