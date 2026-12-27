//! 界面只读的快照。能否连接、推荐哪条线路、为什么，都在这里给出结论。

use crate::command::Command;
use crate::model::{DeviceId, Link, Millis, ProbeError, RoutePolicy, Service};
use crate::prefs::{Device, DeviceIcon, Settings};
use crate::select::Reason;
use crate::text::Lang;
use serde::{Deserialize, Serialize};

/// 菜单栏图标的七种状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Glyph {
    Wired,
    Wireless,
    Identifying,
    Opening,
    Dropped,
    #[default]
    Offline,
    Attention,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Access {
    #[default]
    Unknown,
    Granted,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum FailReason {
    /// 系统没能启动对应的应用。
    AppFailed,
    /// 对方没有打开这项服务。
    ServiceOff,
    /// 找到了设备，但没有回应。
    Silent,
    /// 有线在限定时间内没有就绪。
    WireTimeout,
    NoRoute,
    NeedsWire,
    ChosenDown,
    /// 只有带接口作用域的 IPv6 地址，需要手动处理。
    ManualOnly,
    IdentityUnknown,
    IdentityChanged,
    Canceled,
}

/// 单台设备当前最合适的动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Primary {
    Open,
    Opening,
    OpenWhenReady {
        armed: bool,
    },
    Return,
    SwitchToWired {
        link: Link,
    },
    ContinueOn {
        link: Link,
    },
    OpenWhenWired {
        armed: bool,
    },
    Search,
    Retry,
    PickIdentity,
    /// SSH 指纹和保存的不同，核对前不连接。
    VerifyIdentity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Secondary {
    UseNow { link: Link },
    UseOnce { link: Link },
    ShowReason,
    CopyAddress,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SessionView {
    #[default]
    None,
    /// 只知道系统应用接收了请求。
    HandedOff { link: Link },
    /// 在系统连接中实际看到了。
    Observed { link: Link },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum RouteState {
    Up,
    Checking,
    Down,
    Absent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RouteView {
    pub link: Link,
    pub state: RouteState,
    pub latency_ms: Option<f64>,
    pub iface: Option<String>,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub error: Option<ProbeError>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub measured_at: Option<Millis>,
    pub chosen: bool,
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct IdentityCandidate {
    pub host: String,
    pub name: String,
    pub link: Option<Link>,
    pub known: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ServiceFailure {
    pub service: Service,
    pub reason: FailReason,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub config: Device,
    /// 有同名设备时，用来区分的主机名。
    pub alias: Option<String>,
    pub is_default: bool,
    /// 实际生效的线路设置（设备自己的，或默认线路）。
    pub policy: RoutePolicy,
    pub glyph: Glyph,
    pub link: Option<Link>,
    pub latency_ms: Option<f64>,
    pub primary: Primary,
    /// 主按钮要执行的操作，菜单和窗口共用。正在打开时为空。
    pub action: Option<Command>,
    pub secondary: Option<Secondary>,
    pub alternative: Option<Command>,
    pub session: SessionView,
    pub failure: Option<FailReason>,
    /// 最近一次打开终端或文件夹失败的原因。
    pub service_failure: Option<ServiceFailure>,
    /// 正在打开的终端或文件夹。
    pub opening: Vec<Service>,
    pub identity: Vec<IdentityCandidate>,
    /// 现在可以打开的服务。界面据此启用按钮，不自行判断。
    pub services: Vec<Service>,
    /// 与保存的不同时，新读到的 SSH 指纹。
    pub changed_fingerprint: Option<String>,
    /// 开了自动打开，但还没核对指纹：只会提醒，不会自动打开。
    pub auto_open_needs_trust: bool,
    /// 屏幕共享的三条线路，供菜单和设备页使用。
    pub routes: Vec<RouteView>,
    pub reason: Reason,
}

impl DeviceView {
    /// 菜单和命令行里怎么称呼它。
    pub fn label(&self) -> String {
        labeled(&self.config.name, self.alias.as_deref())
    }
}

/// 写成“名称 (主机名)”。
pub fn labeled(name: &str, alias: Option<&str>) -> String {
    alias.map_or_else(|| name.to_owned(), |a| format!("{name} ({a})"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NearbyView {
    pub host: String,
    pub name: String,
    pub icon: DeviceIcon,
    pub link: Option<Link>,
    pub latency_ms: Option<f64>,
    pub services: Vec<Service>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Point {
    #[cfg_attr(test, ts(type = "number"))]
    pub at: Millis,
    pub link: Link,
    /// 接口或网络变化后换段，曲线不跨段相连。
    #[cfg_attr(test, ts(type = "number"))]
    pub segment: u64,
    pub ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ServiceCheck {
    pub service: Service,
    /// `None` 表示还在检测。
    pub ok: Option<bool>,
    pub error: Option<ProbeError>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub device: DeviceId,
    pub service: Service,
    pub routes: Vec<RouteView>,
    pub reason: Reason,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub measured_at: Option<Millis>,
    pub points: Vec<Point>,
    pub checks: Vec<ServiceCheck>,
    pub problem: Option<FailReason>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum UpdateState {
    /// 没有配置可信更新源，只提供手动升级。
    #[default]
    ManualOnly,
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    Ready {
        version: String,
    },
    /// 签名不符。继续使用当前版本。
    Rejected,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum LoginState {
    #[default]
    Off,
    On,
    /// 用户在系统设置里关掉了，需要去那里允许。
    NeedsApproval,
    Unavailable,
}

/// 由应用层提供的事实，和网络状态放在同一份快照里。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub version: String,
    pub lang: Lang,
    pub update: UpdateState,
    pub login: LoginState,
    pub shortcut_taken: bool,
    pub cli_path: Option<String>,
    pub window_failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TailnetNode {
    pub id: String,
    pub name: String,
    pub address: String,
    pub online: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind", content = "nodes")]
pub enum TailnetState {
    #[default]
    NotInstalled,
    SignedOut,
    Stopped,
    Running(Vec<TailnetNode>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum FingerprintView {
    Scanning {
        device: DeviceId,
    },
    Found {
        device: DeviceId,
        fingerprint: String,
        matches_saved: Option<bool>,
        /// 之前读到不同指纹的那条线路已经不在，这次是在别的线路上读到的。
        elsewhere: bool,
    },
    Failed {
        device: DeviceId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[cfg_attr(test, ts(type = "number"))]
    pub version: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub now: Millis,
    pub access: Access,
    pub searching: bool,
    pub icon: Glyph,
    pub icon_latency_ms: Option<f64>,
    pub devices: Vec<DeviceView>,
    pub default_device: Option<DeviceId>,
    pub nearby: Vec<NearbyView>,
    pub settings: Settings,
    pub facts: Facts,
    pub tailnet: TailnetState,
    pub fingerprint: Option<FingerprintView>,
    pub diagnosis: Option<Diagnosis>,
}

pub fn to_ms(micros: u64) -> f64 {
    (micros as f64 / 100.0).round() / 10.0
}

/// 发给管理窗口的一条消息。窗口据此丢弃旧实例或不连续的消息。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Push {
    #[cfg_attr(test, ts(type = "number"))]
    pub window: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub seq: u64,
    pub body: PushBody,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum PushBody {
    Snapshot {
        snapshot: Box<Snapshot>,
    },
    Navigate {
        page: crate::command::Page,
        device: Option<DeviceId>,
    },
    /// 有未保存的编辑，请用户决定后再关闭。
    AskClose {
        quit: bool,
    },
}
