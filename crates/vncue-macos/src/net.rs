//! 网络接口快照、硬件类型识别与变化通知。

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_system_configuration::{SCDynamicStore, SCDynamicStoreContext, SCNetworkInterface, SCPreferences};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_void};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::ptr::{NonNull, null_mut};
use std::sync::Mutex;
use vncue_core::model::{Iface, Link, is_tailnet};

type IoObject = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOBSDNameMatching(port: u32, options: u32, name: *const c_char) -> *const c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *const c_void) -> IoObject;
    fn IORegistryEntryGetParentEntry(entry: IoObject, plane: *const c_char, parent: *mut IoObject) -> i32;
    fn IORegistryEntryGetRegistryEntryID(entry: IoObject, id: *mut u64) -> i32;
    fn IOObjectGetClass(object: IoObject, name: *mut c_char) -> i32;
    fn IOObjectRelease(object: IoObject) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: IoObject, key: &CFString, allocator: *const c_void, options: u32) -> *const CFType;
}

/// 接口向上的驱动层级，以及途经的 USB 产品信息。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ancestry {
    pub classes: Vec<String>,
    pub usb_product: Option<String>,
    pub usb_vendor: Option<i64>,
}

/// 按系统登记的硬件编号记住查过的结果。同一个接口名和索引，睡眠唤醒后可能已经是另一次登记。
#[derive(Default)]
struct Hardware(HashMap<u64, Ancestry>);

impl Hardware {
    /// 硬件还没登记好时返回空结果，但不记住，下次再查。
    fn get(&mut self, bsd_name: &str, seen: &mut HashSet<u64>) -> Ancestry {
        let Ok(name) = CString::new(bsd_name) else { return Ancestry::default() };
        let entry = unsafe { IOServiceGetMatchingService(0, IOBSDNameMatching(0, 0, name.as_ptr())) };
        if entry == 0 {
            return Ancestry::default();
        }
        let mut id = 0;
        if unsafe { IORegistryEntryGetRegistryEntryID(entry, &mut id) } != 0 {
            return ancestry(entry);
        }
        seen.insert(id);
        if let Some(known) = self.0.get(&id) {
            unsafe { IOObjectRelease(entry) };
            return known.clone();
        }
        let found = ancestry(entry);
        self.0.insert(id, found.clone());
        found
    }
}

/// 从接口向上读取。用完后释放 `entry`。
fn ancestry(mut entry: IoObject) -> Ancestry {
    let mut out = Ancestry::default();
    unsafe {
        for _ in 0..24 {
            if entry == 0 {
                break;
            }
            let mut class = [0 as c_char; 128];
            if IOObjectGetClass(entry, class.as_mut_ptr()) == 0 {
                out.classes.push(CStr::from_ptr(class.as_ptr()).to_string_lossy().into_owned());
            }
            if out.usb_product.is_none() {
                out.usb_product = property(entry, "USB Product Name").and_then(|v| v.downcast::<CFString>().ok()).map(|s| s.to_string());
            }
            if out.usb_vendor.is_none() {
                out.usb_vendor = property(entry, "idVendor").and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_i64());
            }
            let mut parent = 0;
            let ok = IORegistryEntryGetParentEntry(entry, c"IOService".as_ptr(), &mut parent) == 0;
            IOObjectRelease(entry);
            entry = if ok { parent } else { 0 };
        }
        if entry != 0 {
            IOObjectRelease(entry);
        }
    }
    out
}

unsafe fn property(entry: IoObject, key: &str) -> Option<CFRetained<CFType>> {
    let p = unsafe { IORegistryEntryCreateCFProperty(entry, &CFString::from_str(key), std::ptr::null(), 0) };
    NonNull::new(p.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) })
}

/// 系统报告的接口类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ethernet,
    Wifi,
    Bridge,
    Unknown,
}

const APPLE_VENDOR: i64 = 0x05ac;

/// 按硬件证据判断线路种类。证据不足时归为其他网络，不靠名称或网段猜。
pub fn classify(kind: Kind, hw: &Ancestry, members: &[Link], addrs: &BTreeSet<IpAddr>, tunnel: bool) -> Link {
    let has = |needle: &str| hw.classes.iter().any(|c| c.contains(needle));
    if tunnel {
        return if addrs.iter().any(is_tailnet) { Link::Tailscale } else { Link::Other };
    }
    if kind == Kind::Wifi || has("IO80211") || has("WLAN") {
        return Link::Wifi;
    }
    if kind == Kind::Bridge {
        let all_thunderbolt = !members.is_empty() && members.iter().all(|m| *m == Link::Thunderbolt);
        return if all_thunderbolt { Link::Thunderbolt } else { Link::Other };
    }
    if has("AppleThunderboltIP") {
        return Link::Thunderbolt;
    }
    let product = hw.usb_product.as_deref().unwrap_or_default();
    // 手机和平板的共享网络到不了另一台 Mac。
    if ["iPhone", "iPad", "iPod", "Android"].iter().any(|p| product.contains(p)) || has("AppleUSBEthernetHost") {
        return Link::Other;
    }
    if has("NCM") {
        // 本机作为 USB 设备端，对面一定是主机；作为主机端时只认苹果设备。
        let device_side = has("AppleUSBDeviceNCM");
        if device_side || hw.usb_vendor == Some(APPLE_VENDOR) {
            return Link::Usb;
        }
        return if hw.usb_vendor.is_some() { Link::Ethernet } else { Link::Other };
    }
    if kind == Kind::Ethernet && (has("IOPCI") || has("IOUSB") || has("AVB")) {
        return Link::Ethernet;
    }
    Link::Other
}

fn ignored(name: &str) -> bool {
    ["lo", "awdl", "llw", "ap", "anpi", "gif", "stf", "nan", "pdp_ip", "vmenet", "feth"]
        .iter()
        .any(|p| name.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit())))
}

fn is_tunnel(name: &str) -> bool {
    ["utun", "ipsec", "ppp", "tun", "tap"].iter().any(|p| name.starts_with(p))
}

struct Raw {
    index: u32,
    flags: i32,
    addrs: BTreeSet<IpAddr>,
}

fn raw_interfaces() -> BTreeMap<String, Raw> {
    let mut out: BTreeMap<String, Raw> = BTreeMap::new();
    let mut head: *mut libc::ifaddrs = null_mut();
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return out;
        }
        let mut p = head;
        while !p.is_null() {
            let a = &*p;
            let name = CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned();
            let index = libc::if_nametoindex(a.ifa_name);
            let raw = out.entry(name).or_insert_with(|| Raw { index, flags: 0, addrs: BTreeSet::new() });
            raw.flags |= a.ifa_flags as i32;
            if let Some(ip) = crate::dnssd::to_ip(a.ifa_addr) {
                raw.addrs.insert(ip);
            }
            p = a.ifa_next;
        }
        libc::freeifaddrs(head);
    }
    out
}

fn dict_value<T: objc2_core_foundation::ConcreteType>(dict: &CFDictionary, key: &str) -> Option<CFRetained<T>> {
    let key = CFString::from_str(key);
    let value = unsafe { dict.value((&*key as *const CFString).cast()) };
    let value = NonNull::new(value.cast_mut().cast::<CFType>())?;
    unsafe { CFRetained::retain(value) }.downcast::<T>().ok()
}

/// 有明确链路状态的接口以系统报告为准，没有的看运行标志。
fn link_active(store: Option<&SCDynamicStore>, name: &str) -> Option<bool> {
    let key = CFString::from_str(&format!("State:/Network/Interface/{name}/Link"));
    let value = SCDynamicStore::value(store, &key)?;
    let dict = value.downcast::<CFDictionary>().ok()?;
    dict_value::<CFBoolean>(&dict, "Active").map(|b| b.as_bool())
}

fn system_kinds() -> HashMap<String, Kind> {
    let all = SCNetworkInterface::all();
    let mut out = HashMap::new();
    for i in 0..all.count() {
        let Some(p) = NonNull::new(unsafe { all.value_at_index(i) }.cast_mut().cast::<SCNetworkInterface>()) else { continue };
        let iface = unsafe { p.as_ref() };
        let Some(name) = iface.bsd_name() else { continue };
        let kind = match iface.interface_type().map(|t| t.to_string()).as_deref() {
            Some("IEEE80211") => Kind::Wifi,
            Some("Ethernet") => Kind::Ethernet,
            Some("Bridge") => Kind::Bridge,
            _ => Kind::Unknown,
        };
        out.insert(name.to_string(), kind);
    }
    out
}

fn bridge_members(name: &str) -> Vec<String> {
    let Some(prefs) = SCPreferences::new(None, &CFString::from_static_str("VNCue"), None) else { return vec![] };
    let Some(value) = prefs.path_get_value(&CFString::from_str(&format!("/VirtualNetworkInterfaces/Bridge/{name}"))) else { return vec![] };
    let Some(list) = dict_value::<CFArray>(&value, "Interfaces") else { return vec![] };
    (0..list.count())
        .filter_map(|i| NonNull::new(unsafe { list.value_at_index(i) }.cast_mut().cast::<CFType>()))
        .filter_map(|p| unsafe { CFRetained::retain(p) }.downcast::<CFString>().ok())
        .map(|s| s.to_string())
        .collect()
}

/// 当前全部可能通往另一台 Mac 的接口。
pub fn snapshot() -> Vec<Iface> {
    static HARDWARE: Mutex<Option<Hardware>> = Mutex::new(None);
    let raw = raw_interfaces();
    let kinds = system_kinds();
    let store = unsafe { SCDynamicStore::new(None, &CFString::from_static_str("VNCue"), None, null_mut()) };
    let mut cache = HARDWARE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_default();
    let mut seen = HashSet::new();
    let mut hardware = |name: &str| cache.get(name, &mut seen);
    let kind = |name: &str| match kinds.get(name) {
        Some(k) => *k,
        None if name.starts_with("bridge") => Kind::Bridge,
        None => Kind::Unknown,
    };
    let none = BTreeSet::new();
    let mut out = vec![];
    for (name, r) in raw.iter().filter(|(n, r)| r.index != 0 && !ignored(n)) {
        let up = r.flags & libc::IFF_UP != 0 && r.flags & libc::IFF_RUNNING != 0;
        let active = up && link_active(store.as_deref(), name).unwrap_or(true);
        let members: Vec<Link> = if kind(name) == Kind::Bridge {
            bridge_members(name).iter().map(|m| classify(kind(m), &hardware(m), &[], &none, false)).collect()
        } else {
            vec![]
        };
        let link = classify(kind(name), &hardware(name), &members, &r.addrs, is_tunnel(name));
        out.push(Iface { index: r.index, name: name.clone(), link, active, addrs: r.addrs.clone() });
    }
    // 已经移除的硬件不再记着。
    cache.0.retain(|id, _| seen.contains(id));
    out
}

/// 系统普通路由到达该地址时使用的本地地址。UDP connect 不发送任何数据。
pub fn route_source(addr: IpAddr) -> Option<IpAddr> {
    let bind: SocketAddr = if addr.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
    let socket = UdpSocket::bind(bind).ok()?;
    socket.connect((addr, 9)).ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

/// 本机的这个地址在哪个接口上。
pub fn index_of(local: IpAddr) -> Option<u32> {
    raw_interfaces().into_values().find(|r| r.addrs.contains(&local)).map(|r| r.index)
}

pub fn route_index(addr: IpAddr) -> Option<u32> {
    index_of(route_source(addr)?)
}

/// 普通路由是否也会走这个接口。
pub fn route_matches(addr: IpAddr, ifindex: u32) -> bool {
    route_source(addr).is_some_and(|source| raw_interfaces().into_values().any(|r| r.index == ifindex && r.addrs.contains(&source)))
}

pub fn local_host() -> String {
    SCDynamicStore::local_host_name(None).map(|h| format!("{h}.local")).unwrap_or_default()
}

/// 用户在“共享”里给这台 Mac 起的名称。
pub fn computer_name() -> Option<String> {
    unsafe { SCDynamicStore::computer_name(None, std::ptr::null_mut()) }.map(|n| n.to_string())
}

/// 接口、链路、地址和默认路由变化的订阅。释放后不再回调。
pub struct Watcher {
    store: CFRetained<SCDynamicStore>,
    queue: DispatchRetained<DispatchQueue>,
    callback: *mut Callback,
}

type Callback = Box<dyn Fn() + Send + Sync>;

unsafe impl Send for Watcher {}
unsafe impl Sync for Watcher {}

unsafe extern "C-unwind" fn on_change(_: NonNull<SCDynamicStore>, _: NonNull<CFArray>, info: *mut c_void) {
    unsafe { (*info.cast::<Callback>())() }
}

impl Watcher {
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let callback: *mut Callback = Box::into_raw(Box::new(Box::new(changed)));
        let mut context = SCDynamicStoreContext { version: 0, info: callback.cast(), retain: None, release: None, copyDescription: None };
        let store = unsafe { SCDynamicStore::new(None, &CFString::from_static_str("VNCue"), Some(on_change), &mut context) };
        let Some(store) = store else {
            drop(unsafe { Box::from_raw(callback) });
            return None;
        };
        let patterns: Vec<_> = [
            "State:/Network/Interface",
            "State:/Network/Interface/.*/Link",
            "State:/Network/Interface/.*/IPv4",
            "State:/Network/Interface/.*/IPv6",
            "State:/Network/Global/IPv4",
            "State:/Network/Global/IPv6",
        ]
        .iter()
        .map(|p| CFString::from_static_str(p))
        .collect();
        let patterns = CFArray::from_retained_objects(&patterns);
        let queue = DispatchQueue::new("app.vncue.net", None);
        unsafe {
            store.set_notification_keys(None, Some(patterns.as_opaque()));
            store.set_dispatch_queue(Some(&queue));
        }
        Some(Self { store, queue, callback })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            self.store.set_dispatch_queue(None);
            // 等正在执行的回调结束后再释放上下文。
            self.queue.exec_sync(|| {});
            drop(Box::from_raw(self.callback));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(classes: &[&str], product: Option<&str>, vendor: Option<i64>) -> Ancestry {
        Ancestry { classes: classes.iter().map(|c| c.to_string()).collect(), usb_product: product.map(Into::into), usb_vendor: vendor }
    }

    fn link(kind: Kind, hw: Ancestry) -> Link {
        classify(kind, &hw, &[], &BTreeSet::new(), false)
    }

    #[test]
    fn hardware_decides_the_link() {
        let device = hw(&["IOEthernetInterface", "AppleUSBDeviceNCM11Data", "IOUSBDeviceInterface"], None, None);
        assert_eq!(link(Kind::Ethernet, device), Link::Usb);
        let host = hw(&["AppleUSBNCMData", "IOUSBHostInterface", "IOUSBHostDevice"], Some("Mac mini"), Some(APPLE_VENDOR));
        assert_eq!(link(Kind::Ethernet, host), Link::Usb);
        let dongle = hw(&["AppleUSBNCMData", "IOUSBHostDevice"], Some("USB 10/100/1G/2.5G LAN"), Some(0x0bda));
        assert_eq!(link(Kind::Ethernet, dongle), Link::Ethernet);
        let phone = hw(&["AppleUSBNCMData", "IOUSBHostDevice"], Some("iPhone"), Some(APPLE_VENDOR));
        assert_eq!(link(Kind::Ethernet, phone), Link::Other);
        assert_eq!(link(Kind::Ethernet, hw(&["AppleEthernetRL", "IOPCIDevice"], None, None)), Link::Ethernet);
        assert_eq!(link(Kind::Ethernet, hw(&["AppleThunderboltIPPort"], None, None)), Link::Thunderbolt);
        assert_eq!(link(Kind::Ethernet, hw(&[], None, None)), Link::Other);
    }

    #[test]
    fn bridges_count_only_when_every_member_is_thunderbolt() {
        let bridge = |m: &[Link]| classify(Kind::Bridge, &Ancestry::default(), m, &BTreeSet::new(), false);
        assert_eq!(bridge(&[Link::Thunderbolt, Link::Thunderbolt]), Link::Thunderbolt);
        assert_eq!(bridge(&[Link::Thunderbolt, Link::Ethernet]), Link::Other);
        assert_eq!(bridge(&[]), Link::Other);
    }

    #[test]
    fn tunnels_need_a_tailnet_address() {
        let tunnel = |a: &str| classify(Kind::Unknown, &Ancestry::default(), &[], &[a.parse().unwrap()].into(), true);
        assert_eq!(tunnel("100.101.2.3"), Link::Tailscale);
        assert_eq!(tunnel("10.8.0.2"), Link::Other);
    }

    #[test]
    fn hardware_that_is_not_ready_is_looked_up_again() {
        let (mut cache, mut seen) = (Hardware::default(), HashSet::new());
        assert_eq!(cache.get("vncue-none0", &mut seen), Ancestry::default());
        assert!(cache.0.is_empty() && seen.is_empty(), "查不到的不能记住");
        // 虚拟机里可能没有带硬件信息的接口。
        for name in raw_interfaces().keys() {
            let first = cache.get(name, &mut seen);
            assert_eq!(cache.get(name, &mut seen), first, "{name}");
        }
        assert_eq!(cache.0.keys().copied().collect::<HashSet<_>>(), seen);
        assert!(cache.0.values().all(|a| !a.classes.is_empty()));
    }

    #[test]
    fn this_mac_has_interfaces_and_no_loopback() {
        let list = snapshot();
        assert!(!list.is_empty());
        assert!(list.iter().all(|i| !i.name.starts_with("lo") && i.index != 0));
    }
}
