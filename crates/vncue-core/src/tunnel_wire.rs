//! 隧道里的消息，以及配对时交换的内容。都来自对方，只有通过这里的检查才能使用。

use crate::handoff::{check_host, check_name, check_user};
use crate::model::Service;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// 主版本不同的两台不能建立隧道。
pub const TUNNEL_PROTOCOL: u32 = 1;
pub const MAX_LINE: usize = 64 * 1024;
/// 对方最多同时开放这么多服务。
pub const MAX_OFFERS: usize = 64;
/// 控制通道的名称，不会与服务标识重复。
pub const CONTROL: &str = "control";
/// 接收拖过来的文件。不对应端口，由 VNCue 自己收下。
pub const DROP: &str = "drop";

/// 一项可以访问的服务。端口号只在提供它的那台上有意义，不发给对方。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub id: String,
    /// 系统服务的种类，开发服务为空。
    pub service: Option<Service>,
    pub name: String,
}

/// 提供给对方的服务和它在本机的端口。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub offer: Offer,
    pub port: u16,
}

pub fn system_id(service: Service) -> &'static str {
    match service {
        Service::Screen => "screen",
        Service::Ssh => "ssh",
        Service::Files => "files",
    }
}

/// 协议 1 仍可解码旧端的 screen，但不再为它分配入口。
pub const FORWARDED: [Service; 2] = [Service::Ssh, Service::Files];

pub fn forward_port(port: u16) -> bool {
    !matches!(port, 0 | 5900..=5902)
}

pub fn entry_id(id: &str) -> bool {
    FORWARDED.iter().any(|s| system_id(*s) == id)
        || id.strip_prefix("port-").and_then(|p| p.parse::<u16>().ok()).is_some_and(|p| forward_port(p) && port_id(p) == id)
}

pub fn port_id(port: u16) -> String {
    format!("port-{port}")
}

/// 每条流的第一行，写明要连接什么。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Open {
    pub open: String,
}

/// 从观看者到共享端的 TCP 四元组，仅用于和本机观测比对，不能用来打开连接。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenFlow {
    pub viewer: std::net::SocketAddr,
    pub host: std::net::SocketAddr,
}

/// 仅在原配对控制流内有效。每次绑定都有新的编号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Expiry {
    Query,
    Available,
    Stop,
    Bind { flow: ScreenFlow },
    Bound,
    Overdue,
    Check,
    Confirmed,
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Control {
    Hello {
        protocol: u32,
        version: String,
        machine: String,
        /// 配对时还没有主机公钥的，之后在这里补上。
        host_key: Option<String>,
    },
    Services {
        offers: Vec<Offer>,
    },
    /// 自己现在的主机名和电脑名称。连通后发一次，改名后再发。
    Host {
        host: String,
        name: String,
    },
    ExpiryV1 {
        generation: u64,
        message: Expiry,
    },
    Ping,
    Unpair,
    Bye,
    /// 更新的版本可能有这里不认识的消息，忽略即可。
    #[serde(other)]
    Unknown,
}

/// 对方发来的服务列表。去掉不合法和重复的。
pub fn check_offers(offers: Vec<Offer>) -> Vec<Offer> {
    let mut seen = HashSet::new();
    offers
        .into_iter()
        .filter(|o| match o.service {
            Some(s) => FORWARDED.contains(&s) && o.id == system_id(s),
            None if o.id == DROP => true,
            None => o.id.starts_with("port-") && entry_id(&o.id),
        })
        .filter_map(|o| Some(Offer { name: check_name(&o.name).ok()?, ..o }))
        .filter(|o| seen.insert(o.id.clone()))
        .take(MAX_OFFERS)
        .collect()
}

/// 配对时互相告诉对方的内容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub protocol: u32,
    pub pair: String,
    pub machine: String,
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: u16,
    /// 隧道专用公钥。
    pub key: String,
    /// 从未打开过远程登录的 Mac 可能还没有主机公钥。
    pub host_key: Option<String>,
}

impl Card {
    pub fn check(self) -> Option<Self> {
        let user = check_user(&self.user).ok()??;
        Some(Self {
            name: check_name(&self.name).ok()?,
            host: check_host(&self.host).ok()?,
            pair: check_id(&self.pair)?,
            machine: check_id(&self.machine)?,
            port: Some(self.port).filter(|p| *p != 0)?,
            key: check_key(&self.key)?,
            host_key: match self.host_key {
                Some(k) => Some(check_key(&k)?),
                None => None,
            },
            user,
            protocol: self.protocol,
        })
    }
}

/// 设备和配对的标识：32 位小写十六进制。会写进授权文件和文件名。
pub fn check_id(id: &str) -> Option<String> {
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| id.to_owned())
}

/// 只接受 ed25519 公钥的“类型 内容”两段，去掉注释。
pub fn check_key(key: &str) -> Option<String> {
    let mut parts = key.split(' ');
    let (kind, body) = (parts.next()?, parts.next()?);
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    // 固定长度的公钥，编码后开头总是相同。
    let ok = kind == "ssh-ed25519" && body.len() == 68 && body.starts_with("AAAAC3NzaC1lZDI1NTE5AAAAI") && body.bytes().all(base64);
    ok.then(|| format!("{kind} {body}"))
}

/// 主机公钥的 `SHA256:` 指纹，与 `ssh-keygen -l` 相同。
pub fn fingerprint_of(key: &str) -> Option<String> {
    let key = check_key(key)?;
    let raw = STANDARD.decode(key.split(' ').nth(1)?).ok()?;
    Some(format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(raw))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> String {
        format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}", "a".repeat(43))
    }

    fn card() -> Card {
        Card {
            protocol: 1,
            pair: "a".repeat(32),
            machine: "b".repeat(32),
            name: "Mac mini".into(),
            host: "mac-mini.local".into(),
            user: "me".into(),
            port: 22,
            key: key(),
            host_key: None,
        }
    }

    #[test]
    fn hostile_cards_are_rejected() {
        assert!(card().check().is_some());
        let bad: [fn(&mut Card); 9] = [
            |c| c.pair = "../../x".into(),
            |c| c.machine = "A".repeat(32),
            |c| c.name = "a\nb".into(),
            |c| c.host = "-oProxyCommand=x".into(),
            |c| c.user = "a b".into(),
            |c| c.user = String::new(),
            |c| c.port = 0,
            |c| c.key = format!("{}\nssh-rsa AAAA", key()),
            |c| c.host_key = Some("command=\"x\" ssh-ed25519 AAAA".into()),
        ];
        for (i, change) in bad.iter().enumerate() {
            let mut c = card();
            change(&mut c);
            assert_eq!(c.check(), None, "{i}");
        }
        // 注释不会带进授权文件。
        assert_eq!(check_key(&format!("{} me@mac", key())), Some(key()));
    }

    #[test]
    fn offers_must_match_their_kind() {
        let offer = |id: &str, service, name: &str| Offer { id: id.into(), service, name: name.into() };
        let list = vec![
            offer("ssh", Some(Service::Ssh), "SSH"),
            offer("ssh", Some(Service::Ssh), "again"),
            offer("ssh", Some(Service::Files), "wrong"),
            offer("screen", Some(Service::Screen), "legacy"),
            offer("screen", None, "legacy"),
            offer("port-5900", None, "vnc"),
            offer("port-5901", None, "web"),
            offer("port-5902", None, "dev"),
            offer("port-3000", None, "node"),
            offer(DROP, None, "drop"),
            offer("port-03000", None, "odd"),
            offer("port-0", None, "zero"),
            offer("control", None, "x"),
            offer("port-1", None, "a\u{7}"),
        ];
        let ids: Vec<String> = check_offers(list).into_iter().map(|o| o.id).collect();
        assert_eq!(ids, ["ssh", "port-3000", "drop"]);
    }

    #[test]
    fn newer_messages_are_ignored() {
        assert_eq!(serde_json::from_str::<Control>(r#"{"type":"later","x":1}"#).unwrap(), Control::Unknown);
    }

    #[test]
    fn fingerprints_match_ssh_keygen() {
        let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        assert_eq!(fingerprint_of(key).as_deref(), Some("SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU"));
        assert_eq!(fingerprint_of("ssh-rsa AAAA"), None);
    }
}
