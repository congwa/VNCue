//! 在候选路径中选出推荐线路。

use crate::health::{Health, Status};
use crate::model::{Path, RoutePolicy, is_link_local_v6};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// 直连优先。
    Direct,
    /// 没有直连，用局域网有线。
    Wired,
    /// 没有插线，用 Wi-Fi。
    WifiNoWire,
    /// 插了线，但有线不通。
    WifiWireDown,
    /// 局域网都不可用，用 Tailscale。
    Tailscale,
    /// 接口类型无法确认。
    OtherNetwork,
    /// 用户指定。
    Chosen,
    Identifying,
    /// 仅限有线，但没有可用的有线线路。
    NeedsWire,
    /// 指定的线路不可用。
    ChosenDown,
    /// 找到了设备，但服务没有回应。
    ServiceSilent,
    NoPath,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub path: Option<Path>,
    pub reason: Reason,
}

/// 同一级内，新线路要明显更好才切换，避免因一次慢响应来回跳。
fn clearly_better(new: u64, current: u64) -> bool {
    new.saturating_add(current / 4).saturating_add(500) < current
}

pub fn choose(paths: &[Path], health: &HashMap<Path, Health>, policy: RoutePolicy, current: Option<&Path>, identifying: bool) -> Choice {
    let status = |p: &Path| health.get(p).map_or(Status::Checking, Health::status);
    let score = |p: &Path| health.get(p).map_or(u64::MAX, Health::score);
    let allowed: Vec<&Path> = paths.iter().filter(|p| policy.allows(p.link)).collect();
    let up: Vec<&Path> = allowed.iter().copied().filter(|p| status(p) == Status::Up).collect();

    if let Some(tier) = up.iter().map(|p| p.link.tier()).min() {
        let peers: Vec<&Path> = up.into_iter().filter(|p| p.link.tier() == tier).collect();
        // 能交给系统应用的地址优先，IPv4 最稳妥，带接口作用域的 IPv6 只作后备。
        let form = |p: &Path| if is_link_local_v6(&p.addr) { 2 } else { u8::from(p.addr.is_ipv6()) };
        let rank = |p: &Path| (form(p), score(p), p.clone());
        let best = peers.iter().copied().min_by_key(|p| rank(p)).expect("同级至少有一条");
        let path = match current.filter(|c| peers.contains(c)) {
            Some(c) if form(c) == form(best) && !clearly_better(score(best), score(c)) => c,
            _ => best,
        };
        let wire_present = paths.iter().any(|p| p.link.is_wired());
        let reason = match policy {
            RoutePolicy::Only(_) => Reason::Chosen,
            _ if path.link.is_direct() => Reason::Direct,
            _ if path.link.is_wired() => Reason::Wired,
            _ => match path.link {
                crate::model::Link::Wifi if wire_present => Reason::WifiWireDown,
                crate::model::Link::Wifi => Reason::WifiNoWire,
                crate::model::Link::Tailscale => Reason::Tailscale,
                _ => Reason::OtherNetwork,
            },
        };
        return Choice { path: Some(path.clone()), reason };
    }

    let checking = allowed.iter().any(|p| status(p) == Status::Checking);
    let reason = if identifying || checking {
        Reason::Identifying
    } else if !allowed.is_empty() {
        Reason::ServiceSilent
    } else {
        match policy {
            RoutePolicy::WiredOnly => Reason::NeedsWire,
            RoutePolicy::Only(_) => Reason::ChosenDown,
            RoutePolicy::Auto => Reason::NoPath,
        }
    };
    Choice { path: None, reason }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Link, Outcome, ProbeError, Service};

    fn path(link: Link, last: u8) -> Path {
        Path { service: Service::Screen, link, ifindex: last as u32, addr: [10, 0, 0, last].into(), port: 5900 }
    }

    fn health(entries: &[(&Path, Outcome)]) -> HashMap<Path, Health> {
        let mut map: HashMap<Path, Health> = HashMap::new();
        for (p, o) in entries {
            for i in 0..2 {
                map.entry((*p).clone()).or_default().record(i, *o);
            }
        }
        map
    }

    const FAST: Outcome = Outcome::Ok { micros: 500 };
    const SLOW: Outcome = Outcome::Ok { micros: 46_000 };
    const LOST: Outcome = Outcome::Err(ProbeError::Timeout);

    #[test]
    fn direct_wins_even_when_wifi_is_faster() {
        let (usb, wifi) = (path(Link::Usb, 1), path(Link::Wifi, 2));
        let h = health(&[(&usb, SLOW), (&wifi, FAST)]);
        let c = choose(&[wifi, usb.clone()], &h, RoutePolicy::Auto, None, false);
        assert_eq!((c.path, c.reason), (Some(usb), Reason::Direct));
    }

    #[test]
    fn falls_back_with_the_right_reason() {
        let (usb, wifi, ts) = (path(Link::Usb, 1), path(Link::Wifi, 2), path(Link::Tailscale, 3));
        let h = health(&[(&usb, LOST), (&wifi, SLOW), (&ts, FAST)]);
        let c = choose(&[usb.clone(), wifi.clone(), ts.clone()], &h, RoutePolicy::Auto, None, false);
        assert_eq!((c.path, c.reason), (Some(wifi.clone()), Reason::WifiWireDown));
        let c = choose(&[wifi, ts.clone()], &health(&[(&ts, FAST), (&path(Link::Wifi, 2), LOST)]), RoutePolicy::Auto, None, false);
        assert_eq!((c.path, c.reason), (Some(ts), Reason::Tailscale));
    }

    #[test]
    fn wired_only_never_uses_wifi_or_vpn() {
        let (wifi, ts) = (path(Link::Wifi, 2), path(Link::Tailscale, 3));
        let h = health(&[(&wifi, FAST), (&ts, FAST)]);
        let c = choose(&[wifi, ts], &h, RoutePolicy::WiredOnly, None, false);
        assert_eq!((c.path, c.reason), (None, Reason::NeedsWire));
    }

    #[test]
    fn a_chosen_link_that_fails_is_explained_not_replaced() {
        let wifi = path(Link::Wifi, 2);
        let h = health(&[(&wifi, FAST)]);
        let c = choose(&[wifi], &h, RoutePolicy::Only(Link::Ethernet), None, false);
        assert_eq!((c.path, c.reason), (None, Reason::ChosenDown));
    }

    #[test]
    fn sticks_to_current_unless_peer_is_clearly_better() {
        let (a, b) = (path(Link::Ethernet, 1), path(Link::Ethernet, 2));
        let near = health(&[(&a, Outcome::Ok { micros: 2_000 }), (&b, Outcome::Ok { micros: 1_800 })]);
        assert_eq!(choose(&[a.clone(), b.clone()], &near, RoutePolicy::Auto, Some(&a), false).path, Some(a.clone()));
        let far = health(&[(&a, SLOW), (&b, FAST)]);
        assert_eq!(choose(&[a.clone(), b.clone()], &far, RoutePolicy::Auto, Some(&a), false).path, Some(b));
    }

    #[test]
    fn prefers_an_address_that_system_apps_accept() {
        let v4 = path(Link::Usb, 1);
        let v6 = Path { addr: "fe80::1".parse().unwrap(), ..v4.clone() };
        let h = health(&[(&v4, SLOW), (&v6, FAST)]);
        assert_eq!(choose(&[v6, v4.clone()], &h, RoutePolicy::Auto, None, false).path, Some(v4));
    }
}
