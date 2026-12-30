//! 界面只读的快照。能否连接、推荐哪条线路、为什么，都在这里给出结论。

use crate::command::Command;
use crate::model::{DeviceId, Link, Millis, ProbeError, RoutePolicy, Service};
use crate::prefs::{Device, DeviceIcon, Settings};
use crate::select::Reason;
use crate::text::Lang;
use crate::tunnel::{TunnelProblem, TunnelState};
use serde::{Deserialize, Serialize};

/// 菜单栏图标的状态。前七种也表示单台设备的状态，后四种只用在菜单栏。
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
    /// 正在控制另一台。
    UsingWired,
    UsingWireless,
    /// 这台正在被控制。
    WatchedWired,
    WatchedWireless,
}

impl Glyph {
    /// 有人正在使用屏幕共享，图标旁边总是显示延迟。
    pub fn is_live(self) -> bool {
        matches!(self, Glyph::UsingWired | Glyph::UsingWireless) || self.is_watched()
    }

    pub fn is_watched(self) -> bool {
        matches!(self, Glyph::WatchedWired | Glyph::WatchedWireless)
    }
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
    CheckWindow,
    RouteMismatch,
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
    Recover,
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
    ConfirmClosed,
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

/// 本机正在监听的一个端口。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPort {
    pub port: u16,
    pub program: String,
    /// 认出是网页开发服务时，它的名称，例如 `vite`。
    #[serde(default)]
    pub web: Option<String>,
}

impl LocalPort {
    /// 给人看的名称。
    pub fn label(&self) -> String {
        format!("{} {}", self.web.as_ref().unwrap_or(&self.program), self.port)
    }
}

/// 本机打开的服务。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalServices {
    pub login: bool,
    pub screen: bool,
    pub files: bool,
    /// 当前用户的程序监听的端口。
    pub ports: Vec<LocalPort>,
}

impl LocalServices {
    pub fn on(&self, service: Service) -> bool {
        match service {
            Service::Screen => self.screen,
            Service::Ssh => self.login,
            Service::Files => self.files,
        }
    }
}

/// 对方开放的一项服务，以及在本机访问它的地址。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub id: String,
    pub service: Option<Service>,
    pub name: String,
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ShareView {
    pub service: Service,
    pub on: bool,
    /// 系统里已经打开。
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PortView {
    pub port: u16,
    pub program: String,
    pub allowed: bool,
    pub running: bool,
    /// 认出是网页开发服务，由总开关决定开不开放。
    pub web: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ReconnectState {
    #[default]
    Off,
    Manual,
    Waiting,
    Armed,
    Reconnecting,
    HandedOff,
    Media,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TunnelView {
    pub auto: bool,
    pub state: TunnelState,
    pub problem: Option<TunnelProblem>,
    /// 走哪条线路。由对方连过来时不知道。
    pub link: Option<Link>,
    /// 对方开放的服务。
    pub offers: Vec<OfferView>,
    /// 向对方开放的系统服务。
    pub shared: Vec<ShareView>,
    /// 是否自动开放网页开发服务。
    pub web: bool,
    pub ports: Vec<PortView>,
    #[serde(default)]
    pub reconnect: ReconnectState,
    #[serde(default)]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub allow_reconnect: bool,
    /// 是否收下对方拖过来的文件。
    pub receive: bool,
    /// 现在可以拖文件给对方。
    pub accepts: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SendState {
    Sending,
    Paused,
    Failed,
}

/// 正在传给另一台的文件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SendingView {
    pub name: String,
    pub percent: u8,
    pub state: SendState,
    /// 后面还排着几批。
    pub queued: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum PairStep {
    SigningIn,
    /// 等用户在终端里登录。
    Terminal,
    Checking,
    /// 对方没有打开远程登录。打开后自动继续。
    WaitingLogin,
    /// 对方没有 VNCue，等用户决定要不要装上。
    AskInstall,
    Installing,
    Exchanging,
    Verifying,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum PairError {
    Unreachable,
    /// 对方没有打开远程登录。改为等待，不会显示给用户。
    LoginOff,
    /// 主机公钥和以前的不同。
    HostKey,
    SignIn,
    TimedOut,
    /// 对方没有用户登录到桌面。
    NoDesktop,
    /// 对方不是 Apple 芯片，或系统太旧。
    Unsupported,
    /// 这份 VNCue 不是安装包，没有可以复制的应用。
    NotPackaged,
    Install,
    Incompatible,
    /// 交换过信息，但隧道没有连通。
    NotVerified,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PairingView {
    pub step: PairStep,
    pub error: Option<PairError>,
}

/// 自动得到的连接信息，不写入偏好。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AutoConnection {
    /// 配对时得知的登录用户名。没有配对时为空，由系统决定。
    pub user: Option<String>,
    pub port: u16,
    /// 名称唯一对应的 Tailscale 节点。
    pub tailnet: Option<String>,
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
    /// 没有填写时自动采用的连接信息。
    pub auto: AutoConnection,
    /// 没有配对时为空。
    pub tunnel: Option<TunnelView>,
    pub pairing: Option<PairingView>,
    /// 屏幕共享的三条线路，供菜单和设备页使用。
    pub routes: Vec<RouteView>,
    pub reason: Reason,
}

impl DeviceView {
    /// 菜单和命令行里怎么称呼它。
    pub fn label(&self) -> String {
        labeled(&self.config.name, self.alias.as_deref())
    }

    /// 屏幕共享正连着，也没有要先处理的问题。
    pub fn in_use(&self) -> bool {
        matches!(self.session, SessionView::Observed { .. }) && matches!(self.glyph, Glyph::Wired | Glyph::Wireless)
    }
}

/// 写成“名称 (主机名)”。
pub fn labeled(name: &str, alias: Option<&str>) -> String {
    alias.map_or_else(|| name.to_owned(), |a| format!("{name} ({a})"))
}

/// 正在控制这台 Mac 的一台。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ViewerView {
    /// 认不出是哪台时为它的地址。
    pub name: String,
    /// 收藏过的设备。
    pub device: Option<DeviceId>,
    pub icon: DeviceIcon,
    pub link: Option<Link>,
    pub latency_ms: Option<f64>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MediaActivity {
    pub local: String,
    pub remote: String,
    pub iface: String,
    pub ports: Vec<u16>,
    pub received: u32,
    pub sent: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    /// 只有同一目标在同一采样窗口内有双向增量才有值。
    pub media: Option<MediaActivity>,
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
    /// 与这台 Mac 属于同一个 Tailscale 用户。
    pub mine: bool,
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
    /// 正在控制这台 Mac 的设备。
    pub viewers: Vec<ViewerView>,
    pub devices: Vec<DeviceView>,
    pub default_device: Option<DeviceId>,
    pub nearby: Vec<NearbyView>,
    pub settings: Settings,
    pub facts: Facts,
    pub tailnet: TailnetState,
    pub fingerprint: Option<FingerprintView>,
    pub diagnosis: Option<Diagnosis>,
    pub sending: Option<SendingView>,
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
    Snapshot { snapshot: Box<Snapshot> },
    Navigate { page: crate::command::Page, device: Option<DeviceId> },
}
