//! 用户偏好。只由用户的明确操作修改，选路结果不写回这里。

use crate::handoff::{self, InvalidInput};
use crate::model::{DeviceId, RoutePolicy, Service, normalize_host};
use crate::tunnel_wire::{check_id, check_key, fingerprint_of};
use crate::view::labeled;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 偏好的格式版本。新增旧版读不懂的内容时必须加一，例如给选项增加新的取值：
/// 旧版据此知道文件来自更新的版本，会原样保留。
pub const SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum DeviceIcon {
    #[default]
    Mini,
    Imac,
    Studio,
    Laptop,
}

impl DeviceIcon {
    /// 名称只用来挑图标，不参与身份判断。
    pub fn guess(name: &str) -> Self {
        let name = name.to_lowercase();
        if name.contains("imac") {
            Self::Imac
        } else if name.contains("studio") || name.contains("mac pro") {
            Self::Studio
        } else if name.contains("book") {
            Self::Laptop
        } else {
            Self::Mini
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Tailnet {
    /// 用户从 Tailscale 节点列表中明确关联。
    Node {
        id: String,
        name: String,
    },
    Address {
        address: String,
    },
}

/// 允许对方访问的开发服务。换成别的程序占用这个端口时不开放。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AllowedPort {
    pub port: u16,
    pub program: String,
}

/// 与一台设备的配对。私钥单独存放，不在这里。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Tunnel {
    pub pair: String,
    /// 对方设备的标识。
    pub peer: String,
    pub user: String,
    pub port: u16,
    pub host_key: Option<String>,
    pub auto: bool,
    /// 不开放给对方的系统服务。
    pub hidden: Vec<Service>,
    /// 自动开放识别出来的网页开发服务。
    pub web: bool,
    pub allowed: Vec<AllowedPort>,
    /// 是否收下对方拖过来的文件。
    pub auto_reconnect: bool,
    pub allow_reconnect: bool,
    pub receive: bool,
    /// 每项服务上次用的入口端口。
    pub entries: BTreeMap<String, u16>,
}

impl Default for Tunnel {
    fn default() -> Self {
        Self {
            pair: String::new(),
            peer: String::new(),
            user: String::new(),
            port: 22,
            host_key: None,
            auto: true,
            hidden: vec![],
            web: true,
            allowed: vec![],
            auto_reconnect: false,
            allow_reconnect: false,
            receive: true,
            entries: BTreeMap::new(),
        }
    }
}

impl Tunnel {
    /// 文件可能被手动改过。标识、用户名或公钥不合法时视为没有配对。
    fn sanitized(mut self) -> Option<Self> {
        self.pair = check_id(&self.pair)?;
        self.peer = check_id(&self.peer)?;
        self.user = handoff::check_user(&self.user).ok()??;
        self.host_key = match self.host_key {
            Some(k) => Some(check_key(&k)?),
            None => None,
        };
        self.entries.retain(|id, port| crate::tunnel_wire::entry_id(id) && crate::tunnel_wire::forward_port(*port));
        self.hidden.retain(|s| crate::tunnel_wire::FORWARDED.contains(s));
        self.allowed.retain(|a| crate::tunnel_wire::forward_port(a.port) && handoff::check_name(&a.program).is_ok());
        (self.port != 0).then_some(self)
    }
}

/// 与保存的不同的指纹，以及在哪个地址读到。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChangedFingerprint {
    pub fingerprint: String,
    #[cfg_attr(test, ts(type = "string"))]
    pub address: std::net::IpAddr,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub id: DeviceId,
    /// 编辑冲突检查用，每次修改加一。
    pub rev: u32,
    pub name: String,
    pub icon: DeviceIcon,
    /// 用户确认过的主机名或地址。
    pub hosts: Vec<String>,
    /// 广播中的电脑名称，仅用于发现同名冲突。
    pub instance: Option<String>,
    /// `None` 表示跟随默认线路。
    pub route: Option<RoutePolicy>,
    pub auto_open: bool,
    pub ssh_user: Option<String>,
    pub ssh_port: Option<u16>,
    pub ssh_fingerprint: Option<String>,
    /// 读到过与保存的不同的指纹，核对前不连接。重启后仍然有效。
    pub changed_fingerprint: Option<ChangedFingerprint>,
    pub share: Option<String>,
    /// 为空时按名称自动对应，见 [`crate::engine::Engine`]。
    pub tailnet: Option<Tailnet>,
    /// 不用 Tailscale 连接这台设备，也不自动对应。
    pub tailnet_off: bool,
    pub tunnel: Option<Tunnel>,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            id: String::new(),
            rev: 0,
            name: String::new(),
            icon: DeviceIcon::Mini,
            hosts: vec![],
            instance: None,
            route: None,
            auto_open: false,
            ssh_user: None,
            ssh_port: None,
            ssh_fingerprint: None,
            changed_fingerprint: None,
            share: None,
            tailnet: None,
            tailnet_off: false,
            tunnel: None,
        }
    }
}

impl Device {
    pub fn knows_host(&self, host: &str) -> bool {
        let host = normalize_host(host);
        self.hosts.iter().any(|h| normalize_host(h) == host)
    }

    /// 登录对方用的名称。没有填时用配对时得知的。
    pub fn login_user(&self) -> Option<&str> {
        self.ssh_user.as_deref().or(self.tunnel.as_ref().map(|t| t.user.as_str()))
    }

    /// 核对用的指纹：用户确认过的，或配对时得到的主机公钥。
    pub fn known_fingerprint(&self) -> Option<String> {
        self.ssh_fingerprint.clone().or_else(|| fingerprint_of(self.tunnel.as_ref()?.host_key.as_deref()?))
    }

    /// 对方没有公布端口时用哪个。
    pub fn login_port(&self) -> u16 {
        self.ssh_port.or(self.tunnel.as_ref().map(|t| t.port)).unwrap_or(Service::Ssh.default_port())
    }
}

/// 设备“更多”页提交的内容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DeviceDraft {
    pub name: String,
    pub route: Option<RoutePolicy>,
    /// 用户在这份草稿里打开了“设为默认”。只能设为默认，不能取消。
    pub make_default: bool,
    pub ssh_user: String,
    pub ssh_port: Option<u32>,
    pub share: String,
    pub tailnet: Option<Tailnet>,
    pub tailnet_off: bool,
}

impl DeviceDraft {
    pub fn apply(&self, device: &mut Device) -> Result<(), InvalidInput> {
        let name = handoff::check_name(&self.name)?;
        let user = handoff::check_user(&self.ssh_user)?;
        let port = self.ssh_port.map(handoff::check_port).transpose()?.filter(|p| *p != 22);
        let share = handoff::check_share(&self.share)?;
        let tailnet = match &self.tailnet {
            Some(Tailnet::Address { address }) => Some(Tailnet::Address { address: handoff::check_host(address)? }),
            other => other.clone(),
        };
        device.name = name;
        device.route = self.route;
        device.ssh_user = user;
        device.ssh_port = port;
        device.share = share;
        device.tailnet = tailnet;
        device.tailnet_off = self.tailnet_off;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    Auto,
    Zh,
    En,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Terminal {
    #[default]
    Terminal,
    /// 用其他终端时只复制登录命令。
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub launch_at_login: bool,
    /// 登录时启动已经由用户决定过，或自动打开过一次，之后不再自动改。
    pub login_decided: bool,
    pub shortcut: Option<String>,
    pub appearance: Appearance,
    pub default_route: RoutePolicy,
    pub wired_wait_secs: u8,
    pub terminal: Terminal,
    pub icon_animation: bool,
    pub menu_bar_latency: bool,
    pub notify_changes: bool,
    pub language: Language,
    /// 自动检查和下载更新，只在构建时配置了更新源才有作用。
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            login_decided: false,
            shortcut: Some("Control+Super+KeyV".into()),
            appearance: Appearance::Auto,
            default_route: RoutePolicy::Auto,
            wired_wait_secs: 8,
            terminal: Terminal::Terminal,
            icon_animation: true,
            menu_bar_latency: false,
            notify_changes: true,
            language: Language::Auto,
            auto_update: true,
        }
    }
}

/// 一次只改一项，失败时界面能准确回退那一项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", tag = "key", content = "value")]
pub enum SettingChange {
    LaunchAtLogin(bool),
    Shortcut(Option<String>),
    Appearance(Appearance),
    DefaultRoute(RoutePolicy),
    WiredWaitSecs(u8),
    Terminal(Terminal),
    IconAnimation(bool),
    MenuBarLatency(bool),
    NotifyChanges(bool),
    Language(Language),
    AutoUpdate(bool),
}

impl Settings {
    pub fn apply(&mut self, change: SettingChange) {
        match change {
            SettingChange::LaunchAtLogin(v) => (self.launch_at_login, self.login_decided) = (v, true),
            SettingChange::Shortcut(v) => self.shortcut = v,
            SettingChange::Appearance(v) => self.appearance = v,
            SettingChange::DefaultRoute(v) => self.default_route = v,
            SettingChange::WiredWaitSecs(v) => self.wired_wait_secs = v.clamp(3, 30),
            SettingChange::Terminal(v) => self.terminal = v,
            SettingChange::IconAnimation(v) => self.icon_animation = v,
            SettingChange::MenuBarLatency(v) => self.menu_bar_latency = v,
            SettingChange::NotifyChanges(v) => self.notify_changes = v,
            SettingChange::Language(v) => self.language = v,
            SettingChange::AutoUpdate(v) => self.auto_update = v,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub schema: u32,
    /// 这台 Mac 的随机标识，只告诉配对的设备。
    pub machine: String,
    pub next_id: u32,
    pub devices: Vec<Device>,
    pub default_device: Option<DeviceId>,
    pub settings: Settings,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { schema: SCHEMA, machine: String::new(), next_id: 1, devices: vec![], default_device: None, settings: Settings::default() }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    Corrupt,
    /// 由更新的版本写入。原样保留，不覆盖。
    Newer,
}

impl Prefs {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn device_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    /// 有同名设备时，用来区分的主机名。
    pub fn alias(&self, device: &Device) -> Option<String> {
        let name = device.name.to_lowercase();
        let same = self.devices.iter().any(|d| d.id != device.id && d.name.to_lowercase() == name);
        same.then(|| device.hosts.first().unwrap_or(&device.id).clone())
    }

    pub fn label(&self, device: &Device) -> String {
        labeled(&device.name, self.alias(device).as_deref())
    }

    pub fn parse(text: &str) -> Result<Self, LoadError> {
        /// 先只看版本。更新的版本写的其余内容不一定读得懂。
        #[derive(Deserialize)]
        struct Head {
            #[serde(default)]
            schema: u64,
        }
        if serde_json::from_str::<Head>(text).is_ok_and(|h| h.schema > SCHEMA.into()) {
            return Err(LoadError::Newer);
        }
        let prefs: Prefs = serde_json::from_str(text).map_err(|_| LoadError::Corrupt)?;
        Ok(prefs.sanitized())
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).expect("偏好总能序列化")
    }

    /// 文件可能被手动改过。不合法的字段清空，不带入 URL。
    fn sanitized(mut self) -> Self {
        for d in &mut self.devices {
            d.hosts = d.hosts.iter().filter_map(|h| handoff::check_host(h).ok()).collect();
            d.ssh_user = d.ssh_user.take().and_then(|u| handoff::check_user(&u).ok().flatten());
            d.share = d.share.take().and_then(|s| handoff::check_share(&s).ok().flatten());
            d.ssh_fingerprint = d.ssh_fingerprint.take().and_then(|f| handoff::check_fingerprint(&f).ok());
            d.name = handoff::check_name(&d.name).unwrap_or_else(|_| "Mac".into());
            d.ssh_port = d.ssh_port.filter(|p| *p != 0);
            d.tunnel = d.tunnel.take().and_then(Tunnel::sanitized);
        }
        self.machine = check_id(&self.machine).unwrap_or_default();
        self.settings.wired_wait_secs = self.settings.wired_wait_secs.clamp(3, 30);
        let known = |id: &DeviceId| self.devices.iter().any(|d| &d.id == id);
        if !self.default_device.as_ref().is_some_and(known) {
            self.default_device = self.devices.first().map(|d| d.id.clone());
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_unknown_versions_untouched() {
        let mut p = Prefs::default();
        p.devices.push(Device { id: "d1".into(), name: "Mac".into(), hosts: vec!["a.local".into()], ..Default::default() });
        p.default_device = Some("d1".into());
        assert_eq!(Prefs::parse(&p.to_text()).unwrap(), p);
        assert_eq!(Prefs::parse(r#"{"schema":99}"#), Err(LoadError::Newer));
        // 更新的版本可能有这里不认识的选项或结构，仍然不算损坏。
        for text in [r#"{"schema":2,"settings":{"terminal":"someday"}}"#, r#"{"devices":{"d1":{}},"schema":99}"#] {
            assert_eq!(Prefs::parse(text), Err(LoadError::Newer));
        }
        assert_eq!(Prefs::parse(r#"{"schema":1,"settings":{"terminal":"someday"}}"#), Err(LoadError::Corrupt));
        assert_eq!(Prefs::parse("{"), Err(LoadError::Corrupt));
    }

    #[test]
    fn hand_edited_files_cannot_smuggle_bad_values() {
        let p = Prefs::parse(
            r#"{"devices":[{"id":"d1","name":"","hosts":["a;b","ok.local"],"sshUser":"-oX","share":"../x"}],"defaultDevice":"gone"}"#,
        )
        .unwrap();
        let d = &p.devices[0];
        assert_eq!((d.hosts.as_slice(), &d.ssh_user, &d.share), (&["ok.local".to_string()][..], &None, &None));
        assert_eq!(p.default_device.as_deref(), Some("d1"));
    }

    #[test]
    fn defaults_are_quiet() {
        let s = Settings::default();
        assert!(!s.launch_at_login);
        assert!(!Device::default().auto_open);
    }
}
