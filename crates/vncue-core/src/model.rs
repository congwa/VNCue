//! 网络与服务的基本类型。

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::net::IpAddr;

/// 毫秒时间戳，由调用方传入，核心不读系统时钟。
pub type Millis = u64;
pub type DeviceId = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Service {
    Screen,
    Ssh,
    Files,
}

impl Service {
    pub const ALL: [Service; 3] = [Service::Screen, Service::Ssh, Service::Files];

    pub fn bonjour_type(self) -> &'static str {
        match self {
            Service::Screen => "_rfb._tcp",
            Service::Ssh => "_ssh._tcp",
            Service::Files => "_smb._tcp",
        }
    }

    pub fn from_bonjour(kind: &str) -> Option<Self> {
        let kind = kind.trim_end_matches('.');
        Self::ALL.into_iter().find(|s| s.bonjour_type() == kind)
    }

    pub fn default_port(self) -> u16 {
        match self {
            Service::Screen => 5900,
            Service::Ssh => 22,
            Service::Files => 445,
        }
    }
}

/// 线路种类。命名只来自已核实的硬件类型，不根据接口名或延迟推断。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Link {
    Usb,
    Thunderbolt,
    Ethernet,
    Wifi,
    Other,
    Tailscale,
}

impl Link {
    /// 越小越优先。
    pub fn tier(self) -> u8 {
        match self {
            Link::Usb | Link::Thunderbolt => 0,
            Link::Ethernet => 1,
            Link::Wifi => 2,
            Link::Other => 3,
            Link::Tailscale => 4,
        }
    }

    pub fn is_direct(self) -> bool {
        self.tier() == 0
    }

    pub fn is_wired(self) -> bool {
        self.tier() <= 1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind", content = "link")]
pub enum RoutePolicy {
    #[default]
    Auto,
    WiredOnly,
    Only(Link),
}

impl RoutePolicy {
    pub fn allows(self, link: Link) -> bool {
        match self {
            RoutePolicy::Auto => true,
            RoutePolicy::WiredOnly => link.is_wired(),
            RoutePolicy::Only(only) => only == link,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Iface {
    pub index: u32,
    pub name: String,
    pub link: Link,
    pub active: bool,
    pub addrs: BTreeSet<IpAddr>,
}

impl Iface {
    pub fn usable(&self) -> bool {
        self.active && self.addrs.iter().any(|a| !a.is_loopback())
    }
}

/// 一条 Bonjour 服务记录。移除只影响对应接口。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordKey {
    pub service: Service,
    pub instance: String,
    pub domain: String,
    pub ifindex: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub key: RecordKey,
    /// 已规范化的主机名，形如 `mac-mini.local`。
    pub host: String,
    pub port: u16,
    pub addrs: BTreeSet<IpAddr>,
    pub generation: u64,
}

/// 一条可以尝试的具体路径。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Path {
    pub service: Service,
    pub link: Link,
    pub ifindex: u32,
    pub addr: IpAddr,
    pub port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ProbeError {
    Refused,
    Timeout,
    Unreachable,
    NoAddress,
    Denied,
    /// 端口有回应，但不是期望的协议。
    WrongService,
    /// 系统普通路由走了另一块网卡，系统应用不会按这条线路连接。
    RouteMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Ok { micros: u64 },
    Err(ProbeError),
}

pub fn is_link_local_v6(addr: &IpAddr) -> bool {
    matches!(addr, IpAddr::V6(v6) if (v6.segments()[0] & 0xffc0) == 0xfe80)
}

pub fn is_tailnet(addr: &IpAddr) -> bool {
    match addr {
        IpAddr::V4(v4) => v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]),
        IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// 主机名统一成小写、无尾点，便于比较。
pub fn normalize_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_lowercase()
}
