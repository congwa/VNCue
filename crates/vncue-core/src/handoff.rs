//! 输入校验，以及交给系统应用的地址。
//!
//! 主机名、用户名和共享名都来自网络或用户输入，只有通过这里的检查才能进入 URL。

use crate::model::{Path, Service, is_link_local_v6, normalize_host};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// 在对方 Mac 上运行，用来核对 SSH 指纹。
pub const KEY_COMMAND: &str = "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum InvalidInput {
    Name,
    Host,
    User,
    Port,
    Share,
    Fingerprint,
    Shortcut,
}

pub fn check_name(name: &str) -> Result<String, InvalidInput> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(InvalidInput::Name);
    }
    Ok(name.to_owned())
}

/// 接受 IP 地址或主机名，不接受 URL、端口、空白和命令片段。
pub fn check_host(host: &str) -> Result<String, InvalidInput> {
    let host = host.trim();
    if let Ok(ip) = host.parse::<IpAddr>() {
        let canonical = ip.to_canonical();
        let bad = canonical.is_loopback() || canonical.is_unspecified() || canonical.is_multicast();
        return if bad { Err(InvalidInput::Host) } else { Ok(ip.to_string()) };
    }
    let host = normalize_host(host);
    let label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    };
    // 全是数字和点却不是合法 IPv4，多半是输错了地址。
    let numeric = host.chars().all(|c| c.is_ascii_digit() || c == '.');
    if host.is_empty() || host.len() > 253 || numeric || host == "localhost" || !host.split('.').all(label) {
        return Err(InvalidInput::Host);
    }
    Ok(host)
}

pub fn check_user(user: &str) -> Result<Option<String>, InvalidInput> {
    let user = user.trim();
    if user.is_empty() {
        return Ok(None);
    }
    let ok = user.len() <= 64 && !user.starts_with('-') && user.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok { Ok(Some(user.to_owned())) } else { Err(InvalidInput::User) }
}

pub fn check_port(port: u32) -> Result<u16, InvalidInput> {
    u16::try_from(port).ok().filter(|p| *p != 0).ok_or(InvalidInput::Port)
}

/// 共享名可带子目录，逐段检查。
pub fn check_share(share: &str) -> Result<Option<String>, InvalidInput> {
    let share = share.trim().trim_matches('/');
    if share.is_empty() {
        return Ok(None);
    }
    let segment = |s: &str| !s.is_empty() && s != "." && s != ".." && !s.chars().any(|c| c.is_control() || c == '\\');
    if share.len() > 255 || !share.split('/').all(segment) {
        return Err(InvalidInput::Share);
    }
    Ok(Some(share.to_owned()))
}

/// OpenSSH 的 `SHA256:` 指纹，43 位无填充 base64。
pub fn check_fingerprint(fp: &str) -> Result<String, InvalidInput> {
    let body = fp.trim().strip_prefix("SHA256:").ok_or(InvalidInput::Fingerprint)?;
    let ok = body.len() == 43 && body.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/');
    if ok { Ok(format!("SHA256:{body}")) } else { Err(InvalidInput::Fingerprint) }
}

fn encode(segment: &str) -> String {
    let mut out = String::new();
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn authority(addr: &IpAddr, port: u16, default: u16) -> String {
    let host = match addr {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    if port == default { host } else { format!("{host}:{port}") }
}

/// 可交给系统的直连目的地。设备归属、路由政策和本机地址还须由 Engine 核对。
pub struct ScreenTarget<'a>(&'a Path);

impl<'a> ScreenTarget<'a> {
    pub fn new(path: &'a Path) -> Option<Self> {
        use crate::model::Link;
        let ip = path.addr.to_canonical();
        (path.service == Service::Screen
            && matches!(path.link, Link::Usb | Link::Thunderbolt | Link::Ethernet | Link::Wifi)
            && path.ifindex != 0
            && path.port != 0
            && !crate::model::is_tailnet(&ip)
            && !ip.is_loopback()
            && !ip.is_unspecified()
            && !ip.is_multicast()
            && !is_link_local_v6(&ip)
            && !matches!(ip,IpAddr::V4(a) if a.is_broadcast())
            && ip == path.addr)
            .then_some(Self(path))
    }
    fn url(self) -> String {
        format!("vnc://{}", authority(&self.0.addr, self.0.port, Service::Screen.default_port()))
    }
}

/// 生成交给系统应用的 URL。带接口作用域的 IPv6 无法可靠传递，返回 `None`。
pub fn url(path: &Path, user: Option<&str>, share: Option<&str>) -> Option<String> {
    if is_link_local_v6(&path.addr) {
        return None;
    }
    let host = authority(&path.addr, path.port, path.service.default_port());
    let user = user.map(|u| format!("{}@", encode(u))).unwrap_or_default();
    Some(match path.service {
        Service::Screen => ScreenTarget::new(path)?.url(),
        Service::Ssh => format!("ssh://{user}{host}"),
        Service::Files => {
            let share = share.map(|s| s.split('/').map(encode).collect::<Vec<_>>().join("/")).unwrap_or_default();
            format!("smb://{host}/{share}")
        }
    })
}

/// 供用户手动使用的地址，IPv6 链路本地地址保留作用域。
pub fn display_address(path: &Path, ifname: Option<&str>) -> String {
    match (is_link_local_v6(&path.addr), ifname) {
        (true, Some(name)) => format!("{}%{name}", path.addr),
        _ => path.addr.to_string(),
    }
}

pub fn ssh_command(path: &Path, user: Option<&str>, ifname: Option<&str>) -> String {
    let host = display_address(path, ifname);
    let target = user.map(|u| format!("{u}@{host}")).unwrap_or(host);
    if path.port == 22 { format!("ssh {target}") } else { format!("ssh -p {} {target}", path.port) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Link;

    fn path(service: Service, addr: &str, port: u16) -> Path {
        Path { service, link: Link::Usb, ifindex: 4, addr: addr.parse().unwrap(), port }
    }

    #[test]
    fn rejects_hostile_hosts() {
        for bad in [
            "",
            "a b",
            "vnc://x",
            "x;rm -rf",
            "-oProxyCommand=x",
            "x/../y",
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "0.0.0.0",
            "999.1.1.1",
            "$(id)",
            "a..b",
            "localhost",
        ] {
            assert_eq!(check_host(bad), Err(InvalidInput::Host), "{bad}");
        }
        assert_eq!(check_host(" Mac-Mini.local. ").unwrap(), "mac-mini.local");
        assert_eq!(check_host("fe80::1").unwrap(), "fe80::1");
        assert_eq!(check_host("工作室.local").unwrap(), "工作室.local");
    }

    #[test]
    fn rejects_hostile_users_and_shares() {
        for bad in ["-l", "a b", "a@b", "a;b", "a/b"] {
            assert_eq!(check_user(bad), Err(InvalidInput::User), "{bad}");
        }
        assert_eq!(check_user("  ").unwrap(), None);
        for bad in ["..", "a/../b", "a//b", "a\nb", "a\\b"] {
            assert_eq!(check_share(bad), Err(InvalidInput::Share), "{bad:?}");
        }
        assert_eq!(check_share("/公共/影片 1/").unwrap().as_deref(), Some("公共/影片 1"));
    }

    #[test]
    fn urls_are_explicit_and_encoded() {
        assert_eq!(url(&path(Service::Screen, "169.254.10.2", 5900), None, None).unwrap(), "vnc://169.254.10.2");
        assert_eq!(url(&path(Service::Screen, "10.0.0.2", 5901), None, None).unwrap(), "vnc://10.0.0.2:5901");
        assert_eq!(url(&path(Service::Ssh, "fd00::2", 2222), Some("me"), None).unwrap(), "ssh://me@[fd00::2]:2222");
        assert_eq!(url(&path(Service::Files, "10.0.0.2", 445), None, Some("影/a b")).unwrap(), "smb://10.0.0.2/%E5%BD%B1/a%20b");
        assert_eq!(url(&path(Service::Screen, "fe80::1", 5900), None, None), None);
    }

    #[test]
    fn manual_command_keeps_the_scope() {
        assert_eq!(ssh_command(&path(Service::Ssh, "fe80::1", 22), Some("me"), Some("en4")), "ssh me@fe80::1%en4");
        assert_eq!(ssh_command(&path(Service::Ssh, "10.0.0.2", 2222), None, None), "ssh -p 2222 10.0.0.2");
    }

    #[test]
    fn fingerprint_shape() {
        let good = format!("SHA256:{}", "a".repeat(43));
        assert_eq!(check_fingerprint(&good).unwrap(), good);
        assert!(check_fingerprint("MD5:aa").is_err());
        assert!(check_fingerprint("SHA256:短").is_err());
    }
}
