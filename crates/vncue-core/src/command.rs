//! 菜单、快捷键、窗口、命令行和通知共用的操作请求。

use crate::handoff::InvalidInput;
use crate::model::{DeviceId, Link, RoutePolicy, Service};
use crate::prefs::{Device, DeviceDraft, SettingChange};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Menu,
    Shortcut,
    Window,
    Cli,
    Notification,
    Expiry,
    Plug,
}

/// 这次连接怎么选线。除 `Best` 外都只对这一次生效，不改已保存的设置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind", content = "link")]
pub enum Via {
    /// 按设备的线路设置；正在识别有线时先等它。
    #[default]
    Best,
    /// 只走有线。
    Wired,
    /// 走指定的一种线路。
    Once(Link),
    /// 等插线后自动打开。
    WhenWired,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Page {
    /// 有设备时是设备页，没有时是查找页。
    #[default]
    Home,
    Find,
    All,
    Device,
    Diagnose,
    Settings,
    About,
}

/// 与隧道和配对有关的操作。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum TunnelCommand {
    /// `user` 是登录没成功后用户填写的登录用户名。
    Pair {
        device: DeviceId,
        #[serde(default)]
        user: Option<String>,
    },
    /// 取消进行中的配对，或收起失败的提示。
    CancelPair {
        device: DeviceId,
    },
    /// 同意把 VNCue 装到对方。
    InstallPeer {
        device: DeviceId,
    },
    Unpair {
        device: DeviceId,
    },
    Auto {
        device: DeviceId,
        on: bool,
    },
    Retry {
        device: DeviceId,
    },
    /// 是否向对方开放一项系统服务。
    Share {
        device: DeviceId,
        service: Service,
        on: bool,
    },
    /// 是否自动开放识别出来的网页开发服务。
    Web {
        device: DeviceId,
        on: bool,
    },
    /// 是否允许对方访问其他端口。
    Allow {
        device: DeviceId,
        port: u16,
        program: String,
        on: bool,
    },
    Open {
        device: DeviceId,
        offer: String,
    },
    Copy {
        device: DeviceId,
        offer: String,
    },
    /// 控制端、被控端分别授权。
    AutoReconnect {
        device: DeviceId,
        on: bool,
    },
    AllowReconnect {
        device: DeviceId,
        on: bool,
    },
    /// 是否收下对方拖过来的文件。
    Receive {
        device: DeviceId,
        on: bool,
    },
    /// 重新显示正在传的卡片。
    ShowSend,
    RetrySend,
    CancelSend,
    /// 在访达中显示最近收到的文件。
    ShowReceived,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Command {
    Connect {
        device: DeviceId,
        service: Service,
        #[serde(default)]
        via: Via,
    },
    /// 打开默认设备的屏幕共享。
    ConnectDefault,
    ConfirmClosed {
        device: DeviceId,
    },
    Cancel {
        device: DeviceId,
        service: Service,
    },
    /// 开始查找。首次会触发系统的本地网络授权。
    StartSearch,
    Refresh,
    CopyAddress {
        device: DeviceId,
        service: Service,
    },
    CopySshCommand {
        device: DeviceId,
    },
    /// 添加附近的一台，并打开它的屏幕共享。
    AddDevice {
        host: String,
    },
    /// 按填写的主机名或地址添加，并打开屏幕共享。
    AddManual {
        host: String,
        name: String,
    },
    SaveDevice {
        device: DeviceId,
        base_rev: u32,
        draft: DeviceDraft,
    },
    SetDefault {
        device: DeviceId,
    },
    SetAutoOpen {
        device: DeviceId,
        on: bool,
    },
    SetRoute {
        device: DeviceId,
        route: Option<RoutePolicy>,
    },
    Rename {
        device: DeviceId,
        name: String,
    },
    Remove {
        device: DeviceId,
    },
    /// 用户确认哪台是自己的设备。
    ConfirmIdentity {
        device: DeviceId,
        host: String,
    },
    /// 候选里没有自己的设备，这次运行期间不再询问。
    RejectIdentity {
        device: DeviceId,
    },
    /// 复制在对方 Mac 上查看指纹的命令。
    CopyKeyCommand,
    ScanFingerprint {
        device: DeviceId,
    },
    TrustFingerprint {
        device: DeviceId,
        fingerprint: String,
    },
    Change {
        change: SettingChange,
    },
    ResetSettings,
    /// 窗口正在看哪台设备的哪项服务，决定是否短时采样。
    /// `nearby` 为真时，附近设备也测一次延迟，仅在查找和添加时使用。
    Watch {
        #[serde(default)]
        viewing: Option<DeviceId>,
        device: Option<DeviceId>,
        service: Service,
        nearby: bool,
    },
    OpenWindow {
        page: Page,
        device: Option<DeviceId>,
    },
    OpenPrivacySettings,
    OpenLoginSettings,
    /// 打开系统设置里的“共享”。
    OpenSharingSettings,
    InstallCli,
    Tunnel {
        action: TunnelCommand,
    },
    RefreshTailnet,
    CheckUpdate,
    DownloadUpdate,
    InstallUpdate {
        now: bool,
    },
    CancelUpdate,
    ManualDownload,
    Quit,
}

impl Command {
    /// 会打开屏幕共享。执行前要先看一眼现有的会话：定时查看有间隔，用户可能刚关掉窗口，也可能刚自己打开。
    pub fn opens_screen(&self) -> bool {
        matches!(self, Command::ConfirmClosed { .. } | Command::ConnectDefault | Command::Connect { service: Service::Screen, .. })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum CommandError {
    UnknownDevice,
    Invalid {
        field: InvalidInput,
    },
    /// 别处已改过同一设备。附上当前保存的内容。
    Conflict {
        current: Box<Device>,
    },
    AlreadyAdded,
    NoAddress,
    SaveFailed,
    ShortcutTaken,
    NotAllowed,
    Failed {
        message: String,
    },
}

impl From<InvalidInput> for CommandError {
    fn from(field: InvalidInput) -> Self {
        CommandError::Invalid { field }
    }
}
