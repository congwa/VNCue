//! 可导出的诊断内容。默认不含设备名、主机名、用户名、完整地址和指纹。

use crate::model::Service;
use crate::text::{Lang, format_ms};
use crate::view::{RouteState, Snapshot};
use std::fmt::Write;

/// 只保留地址的形态，足够判断问题又不暴露网络。
fn mask(addr: &str) -> String {
    let addr = addr.split('%').next().unwrap_or(addr);
    match addr.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) if v4.is_link_local() => "169.254.x.x".into(),
        Ok(std::net::IpAddr::V4(_)) if crate::model::is_tailnet(&addr.parse().expect("刚解析过")) => "100.x.x.x".into(),
        Ok(std::net::IpAddr::V4(v4)) => format!("{}.x.x.x", v4.octets()[0]),
        Ok(ip) if crate::model::is_link_local_v6(&ip) => "fe80::x".into(),
        _ => "x::x".into(),
    }
}

/// `full` 只在用户勾选“包含完整地址和设备名”后为真。
pub fn build(s: &Snapshot, system: &str, full: bool) -> String {
    let lang = Lang::En;
    let mut out = String::new();
    let _ = writeln!(out, "VNCue {}  {system}", s.facts.version);
    let _ = writeln!(
        out,
        "local network: {:?}  tailscale: {}",
        s.access,
        match &s.tailnet {
            crate::view::TailnetState::Running(n) => format!("Running ({} Macs)", n.len()),
            other => format!("{other:?}"),
        }
    );
    let _ =
        writeln!(out, "default route: {:?}  wait: {} s  nearby: {}", s.settings.default_route, s.settings.wired_wait_secs, s.nearby.len());
    for (i, d) in s.devices.iter().enumerate() {
        let name = if full { format!(" {}", d.config.name) } else { String::new() };
        let _ = writeln!(out, "\nMac {}{name}{}", i + 1, if d.is_default { " (default)" } else { "" });
        let _ = writeln!(out, "  state: {:?}  route: {:?}  reason: {:?}", d.glyph, d.policy, d.reason);
        let _ = writeln!(
            out,
            "  session: {:?}  failure: {:?}  auto-open: {}  fingerprint saved: {}",
            d.session,
            d.failure,
            d.config.auto_open,
            d.config.ssh_fingerprint.is_some()
        );
        if let Some(t) = &d.tunnel {
            let route = t.link.map(|l| lang.link(l)).unwrap_or("-");
            let _ = writeln!(
                out,
                "  tunnel: {:?}  problem: {:?}  route: {route}  offered: {}  shared ports: {}",
                t.state,
                t.problem,
                t.offers.len(),
                t.ports.iter().filter(|p| p.allowed).count()
            );
        }
        if let Some(p) = &d.pairing {
            let _ = writeln!(out, "  pairing: {:?}  error: {:?}", p.step, p.error);
        }
        for r in &d.routes {
            let detail = match r.state {
                RouteState::Absent => "absent".into(),
                RouteState::Checking => "checking".into(),
                RouteState::Down => format!("down {:?}", r.error),
                RouteState::Up => format!("up {}", r.latency_ms.map(format_ms).unwrap_or_default()),
            };
            let place = r
                .iface
                .as_deref()
                .zip(r.address.as_deref())
                .map(|(i, a)| format!("  {i} {}", if full { a.to_owned() } else { mask(a) }))
                .unwrap_or_default();
            let _ = writeln!(out, "  {}{}: {detail}{place}", if r.chosen { "* " } else { "- " }, lang.link(r.link));
        }
    }
    if let Some(d) = &s.diagnosis {
        if d.service == Service::Screen {
            if let Some(m) = &d.media {
                let ends = if full { format!("{} ↔ {}", m.local, m.remote) } else { String::new() };
                let _ = writeln!(out, "  UDP {:?} {} {} rx +{} B tx +{} B", m.ports, m.iface, ends, m.received, m.sent);
            } else {
                let _ = writeln!(out, "  {}", lang.t(crate::text::T::MediaUnknown));
            }
        }
        let _ = writeln!(out, "\nchecks ({})", lang.service(d.service));
        for c in &d.checks {
            let result = match c.ok {
                Some(true) => "ok".into(),
                Some(false) => format!("failed {:?}", c.error),
                None => "checking".into(),
            };
            let port = if c.service == Service::Screen { 5900 } else { c.service.default_port() };
            let _ = writeln!(out, "  {} (default port {port}): {result}", lang.service(c.service));
        }
        let lost = d.points.iter().filter(|p| p.ms.is_none()).count();
        let _ = writeln!(out, "  samples: {}  no reply: {lost}", d.points.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_masked() {
        assert_eq!(mask("169.254.10.2"), "169.254.x.x");
        assert_eq!(mask("192.168.1.20"), "192.x.x.x");
        assert_eq!(mask("100.64.0.9"), "100.x.x.x");
        assert_eq!(mask("fe80::1%en4"), "fe80::x");
        assert_eq!(mask("2001:db8::1"), "x::x");
    }
}
