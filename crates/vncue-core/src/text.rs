//! 菜单、通知和命令行的中英文文案。窗口也会用到的部分由 `contract.rs` 生成给前端。

use crate::model::{Link, Service};
use crate::select::Reason;
use crate::tunnel::{TunnelProblem, TunnelState};
use crate::view::FailReason;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Lang {
    #[default]
    Zh,
    En,
}

macro_rules! texts {
    ($($key:ident: $zh:literal, $en:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum T { $($key),* }
        impl Lang {
            pub fn t(self, key: T) -> &'static str {
                match (self, key) { $((Lang::Zh, T::$key) => $zh, (Lang::En, T::$key) => $en,)* }
            }
        }
        #[cfg(test)]
        const ALL: &[T] = &[$(T::$key),*];
    };
}

texts! {
    OpenScreen: "打开屏幕共享", "Open Screen Sharing";
    Opening: "正在打开…", "Opening…";
    RetryExpiry: "正在重新连接 · 取消", "Reconnecting… Cancel";
    ExpiryArmed: "到期可自动重连", "Ready to reconnect on expiry";
    ExpiryManual: "需手动重连", "Manual reconnect";
    ExpiryWaiting: "正在核对共享", "Checking session";
    ExpirySent: "请在屏幕共享中继续", "Continue in Screen Sharing";
    ExpiryMedia: "已观测到双向 UDP", "Bidirectional UDP observed";
    OpenWhenReady: "接好后自动打开", "Open When Connected";
    OpenWhenWired: "插线后自动打开", "Open When Plugged In";
    Waiting: "停止等待", "Stop Waiting";
    ReturnToScreen: "查看屏幕共享", "View Screen Sharing";
    Recover: "恢复屏幕共享", "Restore Screen Sharing";
    ConfirmClosed: "已关闭原窗口，重新连接", "I Closed the Window, Reconnect";
    SearchAgain: "重新查找", "Search Again";
    TryAgain: "再试一次", "Try Again";
    WhichOne: "选是哪一台…", "Choose Which Mac…";
    VerifyFingerprint: "核对指纹…", "Verify Fingerprint…";
    ShowReason: "查看原因…", "Show Reason…";
    CopyAddress: "复制地址", "Copy Address";
    SshTerminal: "SSH 终端", "SSH Terminal";
    SharedFolders: "共享文件夹", "Shared Folders";
    Route: "线路", "Route";
    More: "更多", "More";
    Automatic: "自动选择", "Automatic";
    WiredOnly: "仅限有线", "Wired Only";
    NotConnected: "未连接", "Not Connected";
    AddDevice: "添加设备…", "Add Mac…";
    ManageDevices: "管理设备…", "Manage Macs…";
    Diagnose: "诊断…", "Diagnostics…";
    Settings: "设置…", "Settings…";
    Quit: "退出 VNCue", "Quit VNCue";
    FindMac: "查找 Mac", "Find a Mac";
    NeedsAccess: "需要本地网络权限", "Local Network Access Needed";
    OpenSystemSettings: "去系统设置打开…", "Open System Settings…";
    ReopenWindow: "重新打开管理窗口", "Reopen Window";
    WaitingTunnel: "等待隧道恢复", "Waiting for the tunnel";
    MediaUnknown: "媒体状态未确认", "Media activity unconfirmed";
    FilesReady: "可接收文件", "Accepting files";
    FilesUnavailable: "暂不可接收文件", "File reception unavailable";
    InUse: "使用中", "In Use";
    WatchedTitle: "正在控制这台 Mac", "Controlling This Mac";
    Watching: "控制中", "Active";
    ViaTunnel: "经隧道连接的 Mac", "A Mac via tunnel";
    SharingSettings: "共享设置…", "Sharing Settings…";
    HandedOff: "已交给屏幕共享", "Sent to Screen Sharing";
    Offline: "离线", "Offline";
    Identifying: "识别中", "Identifying";
    NeedsAttention: "要处理", "Needs Attention";
    WiredReady: "有线已接好", "Wired connection ready";
    PickOne: "选一台", "Choose";
    Open: "打开", "Open";
    View: "查看", "View";
    ShowInFinder: "在访达中显示", "Show in Finder";
    ShowProgress: "显示进度", "Show Progress";
    Cancel: "取消", "Cancel";
    NotAccepting: "不接收", "Not Accepting";
    CancelSending: "取消传输", "Cancel Transfer";
    CliNoDevice: "还没有收藏设备。打开 VNCue 查找 Mac。", "No saved Macs yet. Open VNCue to find one.";
    CliPick: "有多台，选一台：", "Several Macs match. Choose one:";
    CliNoApp: "VNCue 没有响应。", "VNCue is not responding.";
    CliMissing: "VNCue 里缺少命令行程序，请重新安装 VNCue。", "The command line tool is missing. Reinstall VNCue.";
    LocalNetwork: "本地网络", "Local Network";
    About: "关于 VNCue", "About VNCue";
    Hide: "隐藏 VNCue", "Hide VNCue";
    HideOthers: "隐藏其他", "Hide Others";
    Edit: "编辑", "Edit";
    Undo: "撤销", "Undo";
    Redo: "重做", "Redo";
    Cut: "剪切", "Cut";
    Copy: "拷贝", "Copy";
    Paste: "粘贴", "Paste";
    SelectAll: "全选", "Select All";
    Window: "窗口", "Window";
    Minimize: "最小化", "Minimize";
    DevServices: "开发服务", "Dev Servers";
    Pair: "配对", "Pair";
    PairTerminal: "正在登录另一台 Mac，用来与 VNCue 配对。密码只交给系统的 ssh，VNCue 看不到。", "Signing in to the other Mac to pair it with VNCue. Your password goes only to ssh; VNCue never sees it.";
    TunnelOff: "已关闭", "Off";
    TunnelWaiting: "等待连接", "Waiting";
    TunnelConnecting: "正在连接", "Connecting";
    TunnelUp: "已连通", "Connected";
    TunnelSwitching: "正在换线路", "Switching Routes";
    TunnelBackoff: "稍后重试", "Retrying Soon";
    TunnelNone: "还没有配对的设备。在 VNCue 的设备页点“配对”。", "No paired Macs yet. Click Pair on a Mac’s page in VNCue.";
    CloseWindow: "关闭窗口", "Close Window";
}

impl Lang {
    pub fn link(self, link: Link) -> &'static str {
        match (self, link) {
            (Lang::Zh, Link::Usb) => "USB 直连",
            (Lang::En, Link::Usb) => "USB Direct",
            (Lang::Zh, Link::Thunderbolt) => "雷雳网桥",
            (Lang::En, Link::Thunderbolt) => "Thunderbolt Bridge",
            (Lang::Zh, Link::Ethernet) => "有线网",
            (Lang::En, Link::Ethernet) => "Ethernet",
            (_, Link::Wifi) => "Wi‑Fi",
            (Lang::Zh, Link::Other) => "其他网络",
            (Lang::En, Link::Other) => "Other Network",
            (_, Link::Tailscale) => "Tailscale",
        }
    }

    pub fn service(self, service: Service) -> &'static str {
        match (self, service) {
            (Lang::Zh, Service::Screen) => "屏幕共享",
            (Lang::En, Service::Screen) => "Screen Sharing",
            (_, Service::Ssh) => "SSH",
            (Lang::Zh, Service::Files) => "共享文件夹",
            (Lang::En, Service::Files) => "Shared Folders",
        }
    }

    pub fn use_now(self, link: Link) -> String {
        match self {
            Lang::Zh => format!("现在用 {}", self.link(link)),
            Lang::En => format!("Use {} Now", self.link(link)),
        }
    }

    pub fn use_once(self, link: Link) -> String {
        match self {
            Lang::Zh => format!("这次用 {}", self.link(link)),
            Lang::En => format!("Use {} This Time", self.link(link)),
        }
    }

    pub fn use_link(self, link: Link) -> String {
        match self {
            Lang::Zh => format!("用 {}", self.link(link)),
            Lang::En => format!("Use {}", self.link(link)),
        }
    }

    pub fn update_to(self, version: &str) -> String {
        match self {
            Lang::Zh => format!("更新到 {version}"),
            Lang::En => format!("Update to {version}"),
        }
    }

    /// 传了多少，后面还排着几批。
    pub fn progress(self, percent: u8, queued: usize) -> String {
        match (self, queued) {
            (_, 0) => format!("{percent}%"),
            (Lang::Zh, n) => format!("{percent}%，后面还有 {n} 批"),
            (Lang::En, n) => format!("{percent}%, {n} more to go"),
        }
    }

    pub fn all_macs(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("全部 {n} 台"),
            Lang::En => format!("All {n} Macs"),
        }
    }

    pub fn ready(self, name: &str) -> String {
        match self {
            Lang::Zh => format!("{name} 已接好"),
            Lang::En => format!("{name} is connected"),
        }
    }

    /// 本来要自动打开，但没能核对指纹，改由用户决定。
    pub fn ready_unverified(self, name: &str) -> String {
        match self {
            Lang::Zh => format!("{name} 已接好，但没能核对指纹"),
            Lang::En => format!("{name} is connected, but its fingerprint couldn’t be verified"),
        }
    }

    pub fn many_ready(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 台 Mac 已接好"),
            Lang::En => format!("{n} Macs are connected"),
        }
    }

    pub fn watched(self, name: &str, link: Option<Link>) -> String {
        match (self, link) {
            (Lang::Zh, Some(l)) => format!("{name} 正在通过 {} 控制这台 Mac", self.link(l)),
            (Lang::Zh, None) => format!("{name} 正在控制这台 Mac"),
            (Lang::En, Some(l)) => format!("{name} is controlling this Mac over {}", self.link(l)),
            (Lang::En, None) => format!("{name} is controlling this Mac"),
        }
    }

    /// 正在用的线路和延迟，例如“USB 直连 · 0.5 ms”。
    pub fn live(self, link: Option<Link>, ms: Option<f64>) -> Option<String> {
        let parts: Vec<String> = link.map(|l| self.link(l).to_owned()).into_iter().chain(ms.map(format_ms)).collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    pub fn dropped(self, name: Option<&str>) -> String {
        match (self, name) {
            (Lang::Zh, Some(n)) => format!("{n} 断开了"),
            (Lang::Zh, None) => "有线断开了".into(),
            (Lang::En, Some(n)) => format!("{n} was disconnected"),
            (Lang::En, None) => "Wired connection lost".into(),
        }
    }

    pub fn not_ready(self, name: Option<&str>) -> String {
        match (self, name) {
            (Lang::Zh, Some(n)) => format!("{n} 的有线还没准备好"),
            (Lang::Zh, None) => "有线还没准备好".into(),
            (Lang::En, Some(n)) => format!("{n}: wired connection not ready"),
            (Lang::En, None) => "Wired connection not ready".into(),
        }
    }

    pub fn needs_attention(self, name: &str) -> String {
        match self {
            Lang::Zh => format!("{name} 要处理"),
            Lang::En => format!("{name} needs attention"),
        }
    }

    pub fn handed_to(self, device: &str, link: Link) -> String {
        match self {
            Lang::Zh => format!("{device}，已交给系统应用（{}）", self.link(link)),
            Lang::En => format!("{device}: handed off to the system app ({})", self.link(link)),
        }
    }

    /// 命令行的安装位置上已有别的程序。
    pub fn cli_taken(self, path: &str) -> String {
        match self {
            Lang::Zh => format!("{path} 已被其他程序占用"),
            Lang::En => format!("{path} is already used by another program"),
        }
    }

    pub fn cli_not_written(self, path: &str) -> String {
        match self {
            Lang::Zh => format!("无法写入 {path}"),
            Lang::En => format!("Couldn’t write {path}"),
        }
    }

    pub fn not_found(self, name: &str) -> String {
        match self {
            Lang::Zh => format!("没有名称包含“{name}”的设备。"),
            Lang::En => format!("No Mac matches “{name}”."),
        }
    }

    pub fn failure(self, service: Service, reason: FailReason) -> String {
        let s = self.service(service);
        match self {
            Lang::Zh => match (reason, service) {
                // 中文和英文之间留空格。
                (FailReason::AppFailed, Service::Ssh) => "SSH 没有打开".into(),
                (FailReason::ServiceOff, Service::Ssh) => "对方没有打开 SSH".into(),
                (FailReason::AppFailed, _) => format!("{s}没有打开"),
                (FailReason::ServiceOff, _) => format!("对方没有打开{s}"),
                (FailReason::Silent, _) => "对方没有回应".into(),
                (FailReason::CheckWindow, _) => "请先查看原窗口".into(),
                (FailReason::RouteMismatch, _) => "实际线路与所选线路不同".into(),
                (FailReason::WireTimeout, Service::Screen) => "直连尚未恢复，请检查线缆后重试".into(),
                (FailReason::NoRoute, Service::Screen) => "未找到可用的直连".into(),
                (FailReason::WireTimeout, _) => "有线还没准备好".into(),
                (FailReason::NoRoute, _) => "没有可用线路".into(),
                (FailReason::NeedsWire, _) => "没插线".into(),
                (FailReason::ChosenDown, _) => "指定的线路不可用".into(),
                (FailReason::ManualOnly, _) => "只有 IPv6 链路本地地址，请复制地址后手动连接".into(),
                (FailReason::IdentityUnknown, _) => "有同名设备，请先选是哪一台".into(),
                (FailReason::IdentityChanged, _) => "SSH 指纹和保存的不一样，请先核对".into(),
                (FailReason::Canceled, _) => "已取消".into(),
            },
            Lang::En => match reason {
                FailReason::AppFailed => format!("{s} didn’t open"),
                FailReason::ServiceOff => format!("{s} is off on the other Mac"),
                FailReason::Silent => "The other Mac didn’t respond".into(),
                FailReason::CheckWindow => "Check the original window first".into(),
                FailReason::RouteMismatch => "The active route differs from the selected route".into(),
                FailReason::WireTimeout if service == Service::Screen => "Check the cable and retry the direct connection".into(),
                FailReason::NoRoute if service == Service::Screen => "No direct connection available".into(),
                FailReason::WireTimeout => "Wired connection not ready".into(),
                FailReason::NoRoute => "No route available".into(),
                FailReason::NeedsWire => "No cable connected".into(),
                FailReason::ChosenDown => "The selected route is unavailable".into(),
                FailReason::ManualOnly => "Only a link-local IPv6 address is available. Copy it and connect manually".into(),
                FailReason::IdentityUnknown => "Several Macs share this name. Choose yours first".into(),
                FailReason::IdentityChanged => "The SSH fingerprint doesn’t match the saved one".into(),
                FailReason::Canceled => "Canceled".into(),
            },
        }
    }

    pub fn tunnel_state(self, state: TunnelState) -> &'static str {
        self.t(match state {
            TunnelState::Off => T::TunnelOff,
            TunnelState::Waiting => T::TunnelWaiting,
            TunnelState::Connecting => T::TunnelConnecting,
            TunnelState::Up => T::TunnelUp,
            TunnelState::Switching => T::TunnelSwitching,
            TunnelState::Backoff => T::TunnelBackoff,
            TunnelState::Blocked => T::NeedsAttention,
        })
    }

    pub fn tunnel_problem(self, problem: TunnelProblem) -> &'static str {
        match (self, problem) {
            (Lang::Zh, TunnelProblem::HostKey) => "对方的主机公钥和配对时不同。确认是同一台 Mac 后重新配对",
            (Lang::En, TunnelProblem::HostKey) => "The other Mac’s host key has changed. Make sure it’s the same Mac, then pair again",
            (Lang::Zh, TunnelProblem::Denied) => "配对已失效，请重新配对",
            (Lang::En, TunnelProblem::Denied) => "The pairing is no longer valid. Pair again",
            (Lang::Zh, TunnelProblem::Version) => "两台 Mac 上的 VNCue 版本不兼容，请都更新到最新版",
            (Lang::En, TunnelProblem::Version) => "The VNCue versions aren’t compatible. Update both Macs",
            (Lang::Zh, TunnelProblem::LoginOff) => "两台都没有打开远程登录，在任意一台打开即可",
            (Lang::En, TunnelProblem::LoginOff) => "Remote Login is off on both Macs. Turn it on for either one",
        }
    }

    pub fn paired(self, name: &str) -> String {
        match self {
            Lang::Zh => format!("{name} 已与这台 Mac 配对"),
            Lang::En => format!("{name} is now paired with this Mac"),
        }
    }

    pub fn port_taken(self, port: u16) -> String {
        match self {
            Lang::Zh => format!("端口 {port} 换成了别的程序，已停止向对方开放"),
            Lang::En => format!("Another program is using port {port}, so it’s no longer shared"),
        }
    }

    pub fn sending_to(self, name: &str, failed: bool) -> String {
        match (self, failed) {
            (Lang::Zh, false) => format!("正在传到 {name}"),
            (Lang::En, false) => format!("Sending to {name}"),
            (Lang::Zh, true) => format!("没能传到 {name}"),
            (Lang::En, true) => format!("Couldn’t Send to {name}"),
        }
    }

    pub fn reason(self, reason: Reason) -> &'static str {
        match (self, reason) {
            (Lang::Zh, Reason::Direct) => "已选有线，直连优先",
            (Lang::En, Reason::Direct) => "Wired: direct link comes first",
            (Lang::Zh, Reason::Wired) => "已选有线，没有直连",
            (Lang::En, Reason::Wired) => "Wired: no direct link",
            (Lang::Zh, Reason::WifiNoWire) => "已选 Wi‑Fi，没有插线",
            (Lang::En, Reason::WifiNoWire) => "Wi‑Fi: no cable connected",
            (Lang::Zh, Reason::WifiWireDown) => "已选 Wi‑Fi，有线不通",
            (Lang::En, Reason::WifiWireDown) => "Wi‑Fi: wired link is down",
            (Lang::Zh, Reason::Tailscale) => "已选 Tailscale，局域网不可用",
            (Lang::En, Reason::Tailscale) => "Tailscale: local network unavailable",
            (Lang::Zh, Reason::OtherNetwork) => "已选其他网络，类型无法确认",
            (Lang::En, Reason::OtherNetwork) => "Other network: type unknown",
            (Lang::Zh, Reason::Chosen) => "你指定的线路",
            (Lang::En, Reason::Chosen) => "Route chosen by you",
            (Lang::Zh, Reason::Identifying) => "正在识别线路",
            (Lang::En, Reason::Identifying) => "Identifying routes",
            (Lang::Zh, Reason::NeedsWire) => "仅限有线，没有插线",
            (Lang::En, Reason::NeedsWire) => "Wired only: no cable connected",
            (Lang::Zh, Reason::ChosenDown) => "指定的线路不可用",
            (Lang::En, Reason::ChosenDown) => "The selected route is unavailable",
            (Lang::Zh, Reason::ServiceSilent) => "找到了对方，但没回应",
            (Lang::En, Reason::ServiceSilent) => "Found, but not responding",
            (Lang::Zh, Reason::NoPath) => "没有可用线路",
            (Lang::En, Reason::NoPath) => "No route available",
        }
    }
}

pub fn format_ms(ms: f64) -> String {
    match ms {
        ..0.1 => "<0.1 ms".into(),
        // 插线时常常不到 1 ms，留一位小数才看得出变化。
        ..9.95 => format!("{ms:.1} ms"),
        _ => format!("{} ms", ms.round() as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_exists_in_both_languages() {
        for key in ALL {
            let (zh, en) = (Lang::Zh.t(*key), Lang::En.t(*key));
            assert!(!zh.is_empty() && !en.is_empty());
            assert!(en.is_ascii() || en.contains(['…', '’']), "{key:?}");
        }
    }

    #[test]
    fn latency_reads_naturally() {
        assert_eq!(format_ms(0.04), "<0.1 ms");
        assert_eq!(format_ms(0.4), "0.4 ms");
        assert_eq!(format_ms(9.96), "10 ms");
        assert_eq!(format_ms(45.6), "46 ms");
    }
}
