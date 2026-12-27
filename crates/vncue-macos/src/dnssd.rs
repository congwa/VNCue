//! 系统 DNS-SD 的小范围封装。
//!
//! 所有调用和回调都在同一条串行队列上，释放句柄后不会再有回调，
//! 因此回调上下文只需活到句柄释放为止。

use dispatch2::{DispatchQueue, DispatchRetained, DispatchTime};
use libc::{sockaddr, sockaddr_in, sockaddr_in6};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{CStr, CString, c_char, c_void};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vncue_core::engine::Event;
use vncue_core::model::{Record, RecordKey, Service, normalize_host};
use vncue_core::view::Access;

type Ref = *mut c_void;
type Flags = u32;
type ErrorCode = i32;

const ADD: Flags = 0x2;
const MORE_COMING: Flags = 0x1;
const NO_ERROR: ErrorCode = 0;
const NO_SUCH_RECORD: ErrorCode = -65554;
const POLICY_DENIED: ErrorCode = -65570;
const IPV4_AND_IPV6: u32 = 0x3;
/// 重新查找后，这么久还没再次出现的记录视为已经消失。
const SWEEP: Duration = Duration::from_secs(3);

/// 请求失败后，过这么久整体重建。
const RETRY: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(5) };

type BrowseReply = extern "C" fn(Ref, Flags, u32, ErrorCode, *const c_char, *const c_char, *const c_char, *mut c_void);
type ResolveReply = extern "C" fn(Ref, Flags, u32, ErrorCode, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);
type AddrReply = extern "C" fn(Ref, Flags, u32, ErrorCode, *const c_char, *const sockaddr, u32, *mut c_void);

unsafe extern "C" {
    fn DNSServiceBrowse(
        r: *mut Ref,
        f: Flags,
        i: u32,
        ty: *const c_char,
        dom: *const c_char,
        cb: BrowseReply,
        ctx: *mut c_void,
    ) -> ErrorCode;
    fn DNSServiceResolve(
        r: *mut Ref,
        f: Flags,
        i: u32,
        name: *const c_char,
        ty: *const c_char,
        dom: *const c_char,
        cb: ResolveReply,
        ctx: *mut c_void,
    ) -> ErrorCode;
    fn DNSServiceGetAddrInfo(r: *mut Ref, f: Flags, i: u32, proto: u32, host: *const c_char, cb: AddrReply, ctx: *mut c_void) -> ErrorCode;
    fn DNSServiceSetDispatchQueue(r: Ref, q: *const DispatchQueue) -> ErrorCode;
    fn DNSServiceRefDeallocate(r: Ref);
}

type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// 一个活动的系统请求及其上下文。
struct Op {
    r: Ref,
    ctx: *mut Ctx,
}

impl Drop for Op {
    fn drop(&mut self) {
        // 只在串行队列上释放，见模块说明。
        unsafe {
            DNSServiceRefDeallocate(self.r);
            drop(Box::from_raw(self.ctx));
        }
    }
}

struct Ctx {
    shared: Arc<Shared>,
    target: Target,
}

enum Target {
    Browse(Service),
    Resolve(RecordKey),
    RecordAddrs(RecordKey),
    HostAddrs(String),
}

#[derive(Default)]
struct Entry {
    /// 持有句柄即持续接收更新，释放即取消。
    _resolve: Option<Op>,
    addrs_op: Option<Op>,
    host: String,
    port: u16,
    addrs: BTreeSet<IpAddr>,
    /// 上一轮查找留下的，这一轮还没见到。
    stale: bool,
}

#[derive(Default)]
struct HostEntry {
    _op: Option<Op>,
    /// 单播 DNS 的结果不带接口，记为 0，由路由确定。
    addrs: BTreeSet<(u32, IpAddr)>,
}

#[derive(Default)]
struct State {
    browsers: Vec<Op>,
    entries: BTreeMap<RecordKey, Entry>,
    hosts: HashMap<String, HostEntry>,
    retry_armed: bool,
}

struct Shared {
    queue: DispatchRetained<DispatchQueue>,
    state: Mutex<State>,
    /// 第几轮查找。只有最近一轮负责清理。
    round: AtomicU64,
    sink: Sink,
    /// 模拟系统的发现服务没有运行。
    #[cfg(test)]
    down: std::sync::atomic::AtomicBool,
}

// 句柄只在串行队列上使用。
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

pub struct Discovery(Arc<Shared>);

impl Discovery {
    pub fn new(sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let queue = DispatchQueue::new("app.vncue.dnssd", None);
        Self(Arc::new(Shared {
            queue,
            state: Mutex::default(),
            round: AtomicU64::new(0),
            sink: Arc::new(sink),
            #[cfg(test)]
            down: Default::default(),
        }))
    }

    /// 开始浏览。已有的浏览和主机名监听会重新建立。首次调用会触发系统的本地网络授权。
    pub fn browse(&self) {
        let s = self.0.clone();
        self.0.queue.exec_async(move || {
            let hosts: Vec<String> = s.lock().hosts.keys().cloned().collect();
            s.browse();
            hosts.into_iter().for_each(|h| s.watch_host(h));
        });
    }

    pub fn watch_host(&self, host: String) {
        let s = self.0.clone();
        self.0.queue.exec_async(move || s.watch_host(host));
    }

    pub fn unwatch_host(&self, host: String) {
        let s = self.0.clone();
        self.0.queue.exec_async(move || {
            let gone = s.lock().hosts.remove(&host);
            drop(gone);
        });
    }

    /// 网络变化后，按新的路由重新确认手动地址属于哪个接口。
    pub fn refresh_hosts(&self) {
        let s = self.0.clone();
        self.0.queue.exec_async(move || {
            let hosts: Vec<String> = s.lock().hosts.keys().cloned().collect();
            hosts.iter().for_each(|h| s.report_host(h));
        });
    }

    /// 释放全部句柄并等待完成。
    pub fn stop(&self) {
        let s = self.0.clone();
        self.0.queue.exec_sync(move || {
            let old = std::mem::take(&mut *s.lock());
            drop(old);
        });
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn start(self: &Arc<Self>, target: Target, call: impl FnOnce(*mut Ref, *mut c_void) -> ErrorCode) -> Result<Op, ErrorCode> {
        #[cfg(test)]
        if self.down.load(Ordering::Relaxed) {
            return Err(-65563);
        }
        let ctx = Box::into_raw(Box::new(Ctx { shared: self.clone(), target }));
        let mut r: Ref = null_mut();
        let code = call(&mut r, ctx.cast());
        if code != NO_ERROR {
            // 调用失败时系统不会保留上下文。
            drop(unsafe { Box::from_raw(ctx) });
            return Err(code);
        }
        let op = Op { r, ctx };
        match unsafe { DNSServiceSetDispatchQueue(r, &*self.queue) } {
            NO_ERROR => Ok(op),
            code => Err(code),
        }
    }

    fn browse(self: &Arc<Self>) {
        let old = {
            let mut state = self.lock();
            // 旧的浏览释放后不会再通知移除，先记下来，稍后清理没有再出现的。
            state.entries.values_mut().for_each(|e| e.stale = true);
            std::mem::take(&mut state.browsers)
        };
        drop(old);
        let round = self.round.fetch_add(1, Ordering::Relaxed) + 1;
        let s = self.clone();
        let at = DispatchTime::try_from(SWEEP).expect("固定时长");
        let _ = self.queue.after(at, move || s.sweep(round));
        for service in Service::ALL {
            let ty = CString::new(service.bonjour_type()).expect("固定文本");
            let result = self.start(Target::Browse(service), |r, ctx| unsafe {
                DNSServiceBrowse(r, 0, 0, ty.as_ptr(), c"local.".as_ptr(), on_browse, ctx)
            });
            match result {
                Ok(op) => self.lock().browsers.push(op),
                Err(code) => self.failed(code),
            }
        }
    }

    /// 清理上一轮有、这一轮没有再出现的记录和地址。
    fn sweep(&self, round: u64) {
        if self.round.load(Ordering::Relaxed) != round {
            return;
        }
        let (gone, missing, hosts) = {
            let mut state = self.lock();
            let stale: Vec<RecordKey> = state.entries.iter().filter(|(_, e)| e.stale).map(|(k, _)| k.clone()).collect();
            let gone: Vec<(RecordKey, Entry)> = stale.into_iter().filter_map(|k| state.entries.remove(&k).map(|e| (k, e))).collect();
            // 重新出现了，但一直没解析出地址。之后解析到会再次报告。
            let missing: Vec<RecordKey> = state.entries.iter().filter(|(_, e)| e.addrs.is_empty()).map(|(k, _)| k.clone()).collect();
            let hosts: Vec<String> = state.hosts.keys().cloned().collect();
            (gone, missing, hosts)
        };
        for key in gone.iter().map(|(k, _)| k).chain(&missing) {
            (self.sink)(Event::Lost { key: key.clone() });
        }
        drop(gone);
        hosts.iter().for_each(|h| self.report_host(h));
    }

    fn failed(self: &Arc<Self>, code: ErrorCode) {
        if code == POLICY_DENIED {
            (self.sink)(Event::Access { access: Access::Denied });
            return;
        }
        tracing::warn!(code, "DNS-SD 请求失败，稍后重试");
        // mDNSResponder 重启后旧句柄全部失效，整体重建。
        if std::mem::replace(&mut self.lock().retry_armed, true) {
            return;
        }
        let s = self.clone();
        let at = DispatchTime::try_from(RETRY).expect("固定时长");
        let _ = self.queue.after(at, move || {
            let old = {
                let mut state = s.lock();
                state.retry_armed = false;
                std::mem::take(&mut *state)
            };
            for key in old.entries.keys() {
                (s.sink)(Event::Lost { key: key.clone() });
            }
            let hosts: Vec<String> = old.hosts.keys().cloned().collect();
            drop(old);
            s.browse();
            hosts.into_iter().for_each(|h| s.watch_host(h));
        });
    }

    fn resolve(self: &Arc<Self>, key: RecordKey) {
        let (Ok(name), Ok(ty), Ok(domain)) =
            (CString::new(key.instance.clone()), CString::new(key.service.bonjour_type()), CString::new(key.domain.clone()))
        else {
            return;
        };
        let result = self.start(Target::Resolve(key.clone()), |r, ctx| unsafe {
            DNSServiceResolve(r, 0, key.ifindex, name.as_ptr(), ty.as_ptr(), domain.as_ptr(), on_resolve, ctx)
        });
        match result {
            Ok(op) => {
                let old = self.lock().entries.insert(key, Entry { _resolve: Some(op), ..Entry::default() });
                drop(old);
            }
            Err(code) => self.failed(code),
        }
    }

    fn resolved(self: &Arc<Self>, key: &RecordKey, host: &CStr, port: u16) {
        let result = self.start(Target::RecordAddrs(key.clone()), |r, ctx| unsafe {
            DNSServiceGetAddrInfo(r, 0, key.ifindex, IPV4_AND_IPV6, host.as_ptr(), on_addr, ctx)
        });
        match result {
            Ok(op) => {
                let old = {
                    let mut state = self.lock();
                    let Some(entry) = state.entries.get_mut(key) else { return };
                    entry.host = normalize_host(&host.to_string_lossy());
                    entry.port = port;
                    entry.addrs.clear();
                    entry.addrs_op.replace(op)
                };
                drop(old);
            }
            Err(code) => self.failed(code),
        }
    }

    fn report(&self, key: &RecordKey) {
        let event = {
            let state = self.lock();
            let Some(entry) = state.entries.get(key) else { return };
            if entry.addrs.is_empty() {
                Event::Lost { key: key.clone() }
            } else {
                let record =
                    Record { key: key.clone(), host: entry.host.clone(), port: entry.port, addrs: entry.addrs.clone(), generation: 0 };
                Event::Found { record }
            }
        };
        (self.sink)(event);
    }

    fn watch_host(self: &Arc<Self>, host: String) {
        if let Ok(ip) = host.parse::<IpAddr>() {
            self.lock().hosts.insert(host.clone(), HostEntry { _op: None, addrs: [(0, ip)].into() });
            self.report_host(&host);
            return;
        }
        let Ok(name) = CString::new(host.clone()) else { return };
        let result = self.start(Target::HostAddrs(host.clone()), |r, ctx| unsafe {
            DNSServiceGetAddrInfo(r, 0, 0, IPV4_AND_IPV6, name.as_ptr(), on_addr, ctx)
        });
        match result {
            Ok(op) => {
                let old = self.lock().hosts.insert(host, HostEntry { _op: Some(op), addrs: BTreeSet::new() });
                drop(old);
            }
            Err(code) => {
                // 先记下来，重建时才知道还要监听它。
                self.lock().hosts.entry(host).or_default();
                self.failed(code)
            }
        }
    }

    fn report_host(&self, host: &str) {
        let Some(addrs) = self.lock().hosts.get(host).map(|h| h.addrs.clone()) else { return };
        let addrs = addrs
            .into_iter()
            .filter_map(|(index, addr)| if index == 0 { crate::net::route_index(addr).map(|i| (i, addr)) } else { Some((index, addr)) })
            .collect();
        (self.sink)(Event::HostAddrs { host: host.to_owned(), addrs });
    }
}

/// 回调里不允许 panic 穿过 C 边界。
fn guarded(ctx: *mut c_void, f: impl FnOnce(&Ctx)) {
    let ctx = unsafe { &*ctx.cast::<Ctx>() };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(ctx))).is_err() {
        tracing::error!("DNS-SD 回调出错");
    }
}

extern "C" fn on_browse(
    _: Ref,
    flags: Flags,
    ifindex: u32,
    code: ErrorCode,
    name: *const c_char,
    ty: *const c_char,
    domain: *const c_char,
    ctx: *mut c_void,
) {
    guarded(ctx, |ctx| {
        // 回调可能释放自己所属的句柄，先取出需要的内容。
        let shared = ctx.shared.clone();
        if code != NO_ERROR {
            return shared.failed(code);
        }
        let Target::Browse(service) = ctx.target else { return };
        let text = |p: *const c_char| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        if Service::from_bonjour(&text(ty)) != Some(service) {
            return;
        }
        let key = RecordKey { service, instance: text(name), domain: text(domain), ifindex };
        if flags & ADD != 0 {
            (shared.sink)(Event::Access { access: Access::Granted });
            shared.resolve(key);
        } else {
            let old = shared.lock().entries.remove(&key);
            drop(old);
            (shared.sink)(Event::Lost { key });
        }
    });
}

extern "C" fn on_resolve(
    _: Ref,
    _: Flags,
    _: u32,
    code: ErrorCode,
    _: *const c_char,
    host: *const c_char,
    port: u16,
    _: u16,
    _: *const u8,
    ctx: *mut c_void,
) {
    guarded(ctx, |ctx| {
        let shared = ctx.shared.clone();
        if code != NO_ERROR {
            return shared.failed(code);
        }
        // TXT 内容一律忽略，不让对方指定任何行为。
        if let Target::Resolve(key) = &ctx.target {
            shared.resolved(&key.clone(), unsafe { CStr::from_ptr(host) }, u16::from_be(port));
        }
    });
}

extern "C" fn on_addr(
    _: Ref,
    flags: Flags,
    ifindex: u32,
    code: ErrorCode,
    _: *const c_char,
    addr: *const sockaddr,
    _: u32,
    ctx: *mut c_void,
) {
    guarded(ctx, |ctx| {
        let shared = ctx.shared.clone();
        if code != NO_ERROR && code != NO_SUCH_RECORD {
            return shared.failed(code);
        }
        let ip = if code == NO_ERROR { unsafe { to_ip(addr) } } else { None };
        let add = flags & ADD != 0;
        match &ctx.target {
            Target::RecordAddrs(key) => {
                {
                    let mut state = shared.lock();
                    let Some(entry) = state.entries.get_mut(key) else { return };
                    if let Some(ip) = ip {
                        if add {
                            entry.addrs.insert(ip)
                        } else {
                            entry.addrs.remove(&ip)
                        };
                    }
                }
                if flags & MORE_COMING == 0 {
                    shared.report(key);
                }
            }
            Target::HostAddrs(host) => {
                {
                    let mut state = shared.lock();
                    let Some(entry) = state.hosts.get_mut(host) else { return };
                    if let Some(ip) = ip {
                        if add {
                            entry.addrs.insert((ifindex, ip))
                        } else {
                            entry.addrs.remove(&(ifindex, ip))
                        };
                    }
                }
                if flags & MORE_COMING == 0 {
                    shared.report_host(host);
                }
            }
            _ => {}
        }
    });
}

pub(crate) unsafe fn to_ip(addr: *const sockaddr) -> Option<IpAddr> {
    if addr.is_null() {
        return None;
    }
    match i32::from(unsafe { (*addr).sa_family }) {
        libc::AF_INET => {
            let a = unsafe { std::ptr::read_unaligned(addr.cast::<sockaddr_in>()) };
            Some(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)).into())
        }
        libc::AF_INET6 => {
            let a = unsafe { std::ptr::read_unaligned(addr.cast::<sockaddr_in6>()) };
            let mut octets = a.sin6_addr.s6_addr;
            // BSD 内核会把接口号嵌进链路本地地址，去掉后才是真实地址。
            if octets[0] == 0xfe && octets[1] & 0xc0 == 0x80 {
                octets[2] = 0;
                octets[3] = 0;
            }
            Some(Ipv6Addr::from(octets).into())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "vncue-test.local";

    /// 正在监听的主机名和浏览的数量。
    fn active(d: &Discovery) -> (bool, usize) {
        let state = d.0.lock();
        (state.hosts.get(HOST).is_some_and(|h| h._op.is_some()), state.browsers.len())
    }

    fn recovers(d: &Discovery) -> bool {
        (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            active(d) == (true, Service::ALL.len())
        })
    }

    #[test]
    fn hosts_are_watched_again_after_the_service_comes_back() {
        // 第一次监听就失败，故障持续到几次重试之后。
        let d = Discovery::new(|_| {});
        d.0.down.store(true, Ordering::Relaxed);
        d.watch_host(HOST.into());
        std::thread::sleep(RETRY * 4);
        assert_eq!(active(&d), (false, 0));
        d.0.down.store(false, Ordering::Relaxed);
        assert!(recovers(&d), "首次失败的主机名要重新监听");

        // 已经在监听，之后发生同样的故障。
        d.0.down.store(true, Ordering::Relaxed);
        let s = d.0.clone();
        d.0.queue.exec_sync(move || s.failed(-65563));
        std::thread::sleep(RETRY * 4);
        assert_eq!(active(&d), (false, 0));
        d.0.down.store(false, Ordering::Relaxed);
        assert!(recovers(&d), "故障较久时也要重新监听");

        // 故障期间不再需要的，恢复后不再监听。
        d.0.down.store(true, Ordering::Relaxed);
        let s = d.0.clone();
        d.0.queue.exec_sync(move || s.failed(-65563));
        d.unwatch_host(HOST.into());
        std::thread::sleep(RETRY * 2);
        d.0.down.store(false, Ordering::Relaxed);
        std::thread::sleep(RETRY * 4);
        assert_eq!(active(&d), (false, Service::ALL.len()));
        d.stop();
    }
}
