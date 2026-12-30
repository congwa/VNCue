//! 终端里的排版。名称按显示宽度对齐，中文占两列。

use vncue_core::ipc::{Check, StatusLine, TunnelLine};
use vncue_core::text::{Lang, T, format_ms};
use vncue_core::view::Glyph;

const GREEN: &str = "\x1b[32m";
const DIM: &str = "\x1b[2m";
const RESET: &str = "\x1b[0m";
const BAR: usize = 12;

fn width(s: &str) -> usize {
    s.chars()
        .map(|c| match c as u32 {
            0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF => 2,
            0x200B..=0x200F | 0x2060 | 0xFE00..=0xFE0F => 0,
            _ => 1,
        })
        .sum()
}

fn pad(s: &str, to: usize) -> String {
    format!("{s}{}", " ".repeat(to.saturating_sub(width(s))))
}

fn picture(state: Glyph) -> &'static str {
    match state {
        Glyph::Wired | Glyph::Opening | Glyph::UsingWired => "●───▭",
        Glyph::Wireless | Glyph::UsingWireless => "●···▭",
        Glyph::Identifying => "●·· ▭",
        Glyph::Dropped => "●─ ─▭",
        Glyph::Offline => "●   ▭",
        Glyph::Attention => "●  !▭",
        Glyph::WatchedWired => "▭───●",
        Glyph::WatchedWireless => "▭···●",
    }
}

pub fn status(devices: &[StatusLine], lang: Lang, color: bool) -> String {
    let names: Vec<String> = devices.iter().map(|d| if d.is_default { format!("{} ★", d.name) } else { d.name.clone() }).collect();
    let name_width = names.iter().map(|n| width(n)).max().unwrap_or(0);
    let mut out = String::new();
    for (d, name) in devices.iter().zip(&names) {
        let (value, bar) = match (d.state, d.link, d.latency_ms) {
            (Glyph::Offline | Glyph::Dropped, ..) => (lang.t(T::Offline).to_owned(), 0),
            (Glyph::Attention, ..) => (lang.t(T::NeedsAttention).to_owned(), 0),
            (Glyph::Identifying, ..) => (lang.t(T::Identifying).to_owned(), 0),
            (_, Some(link), Some(ms)) => {
                (format!("{}  {}", pad(lang.link(link), 18), format_ms(ms)), ((ms / 80.0 * BAR as f64).ceil() as usize).clamp(1, BAR))
            }
            (_, Some(link), None) => (lang.link(link).to_owned(), 0),
            _ => (String::new(), 0),
        };
        let (on, off) = match (color, d.state) {
            (false, _) => ("", ""),
            (_, Glyph::Wired | Glyph::Opening) => (GREEN, RESET),
            _ => (DIM, RESET),
        };
        let line = format!("{on}{}{off}  {}  {}  {on}{}{off}", picture(d.state), pad(name, name_width), pad(&value, 27), "▇".repeat(bar));
        out.push_str(line.trim_end());
        use vncue_core::view::SessionView;
        match d.session {
            SessionView::Observed { .. } => out.push_str(&format!("  {}", lang.t(T::InUse))),
            SessionView::HandedOff { .. } => out.push_str(&format!("  {}", lang.t(T::HandedOff))),
            SessionView::None => {}
        }
        use vncue_core::view::ReconnectState as R;
        let state = match d.reconnect {
            R::Off => None,
            R::Manual => Some(T::ExpiryManual),
            R::Waiting => Some(T::ExpiryWaiting),
            R::Armed => Some(T::ExpiryArmed),
            R::Reconnecting => Some(T::RetryExpiry),
            R::HandedOff => Some(T::ExpirySent),
            R::Media => Some(T::ExpiryMedia),
        };
        if let Some(state) = state {
            out.push_str(&format!("  {}", lang.t(state)))
        }
        out.push('\n');
    }
    out
}

pub fn tunnels(devices: &[TunnelLine], lang: Lang) -> String {
    let offers = || devices.iter().flat_map(|d| &d.offers);
    let name_width = offers().map(|o| width(&o.name)).max().unwrap_or(0);
    let mut out = String::new();
    for d in devices {
        let state = d.problem.map_or_else(|| lang.tunnel_state(d.state), |p| lang.tunnel_problem(p));
        let link = d.link.map(|l| format!("  {}", lang.link(l))).unwrap_or_default();
        out.push_str(&format!("{}  {state}{link}  {}\n", d.name, lang.t(if d.accepts { T::FilesReady } else { T::FilesUnavailable })));
        for o in &d.offers {
            out.push_str(&format!("  {}  {}\n", pad(&o.name, name_width), o.address.as_deref().unwrap_or("-")));
        }
    }
    out
}

pub fn checks(checks: &[Check], color: bool) -> String {
    let label_width = checks.iter().map(|c| width(&c.label)).max().unwrap_or(0);
    checks
        .iter()
        .map(|c| {
            let mark = if c.ok { "✓" } else { "✗" };
            let mark = if color && c.ok { format!("{GREEN}{mark}{RESET}") } else { mark.into() };
            format!("{mark} {}  {}", pad(&c.label, label_width), c.detail.as_deref().unwrap_or_default()).trim_end().to_owned() + "\n"
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vncue_core::model::Link;

    #[test]
    fn columns_line_up_with_chinese_names() {
        let line = |name: &str, link, ms| StatusLine {
            reconnect: Default::default(),
            session: Default::default(),
            name: name.into(),
            is_default: false,
            link: Some(link),
            latency_ms: Some(ms),
            state: Glyph::Wired,
        };
        let text = status(&[line("我的 Mac mini", Link::Usb, 1.0), line("iMac", Link::Wifi, 38.0)], Lang::Zh, false);
        let at: Vec<usize> = text.lines().zip(["USB", "Wi"]).map(|(l, w)| width(&l[..l.find(w).unwrap()])).collect();
        assert_eq!(at[0], at[1], "{text}");
        assert!(!text.contains('\x1b'));
    }
}
