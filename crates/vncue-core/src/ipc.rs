//! 命令行与主进程之间的消息。每行一个 JSON，只接受这里列出的动作。

use crate::model::Service;
use crate::prefs::Device;
use crate::tunnel::{TunnelProblem, TunnelState};
use crate::tunnel_wire::Card;
use crate::view::OfferView;
use serde::{Deserialize, Serialize};

pub const PROTOCOL: u32 = 1;
pub const MAX_LINE: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub protocol: u32,
    pub id: String,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Action {
    Status,
    Connect {
        service: Service,
        device: Option<String>,
        wired: bool,
        print_only: bool,
    },
    Diagnose {
        device: Option<String>,
    },
    Tunnel {
        device: Option<String>,
    },
    /// 只由配对流程经 SSH 调用。
    Pair {
        card: Box<Card>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub protocol: u32,
    pub id: String,
    pub reply: Reply,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Reply {
    Status {
        devices: Vec<StatusLine>,
        lang: crate::text::Lang,
    },
    /// 已交给系统应用。不代表登录成功。
    HandedOff {
        #[serde(default)]
        observed: bool,
        device: String,
        link: crate::model::Link,
        lang: crate::text::Lang,
    },
    Address {
        address: String,
    },
    Diagnosis {
        #[serde(default)]
        session: crate::view::SessionView,
        #[serde(default)]
        media: Option<Box<crate::view::MediaActivity>>,
        device: String,
        checks: Vec<Check>,
        reason: String,
        lang: crate::text::Lang,
    },
    Tunnels {
        devices: Vec<TunnelLine>,
        lang: crate::text::Lang,
    },
    Paired {
        card: Box<Card>,
    },
    /// 名称匹配到多台。
    Ambiguous {
        candidates: Vec<String>,
        lang: crate::text::Lang,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelLine {
    #[serde(default)]
    pub accepts: bool,
    pub name: String,
    pub state: TunnelState,
    pub problem: Option<TunnelProblem>,
    pub link: Option<crate::model::Link>,
    pub offers: Vec<OfferView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    Protocol,
    NoDevice,
    NotFound,
    Unavailable,
    NeedsIdentity,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusLine {
    #[serde(default)]
    pub reconnect: crate::view::ReconnectState,
    #[serde(default)]
    pub session: crate::view::SessionView,
    pub name: String,
    pub is_default: bool,
    pub link: Option<crate::model::Link>,
    pub latency_ms: Option<f64>,
    pub state: crate::view::Glyph,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub label: String,
    pub ok: bool,
    pub detail: Option<String>,
}

/// 用名称找设备，每台写成（称呼，设备），称呼见 `DeviceView::label`。
/// 名称可只写一部分。称呼完全相同优先，其次是名称、主机名相同，最后是名称包含。
pub fn match_name<'a>(devices: &'a [(String, &'a Device)], query: &str) -> Vec<&'a (String, &'a Device)> {
    let query = query.trim().to_lowercase();
    // 数字越小越吻合。
    let rank = |label: &str, d: &Device| {
        let name = d.name.to_lowercase();
        let ways = [label.to_lowercase() == query, name == query, d.knows_host(&query), name.contains(&query)];
        ways.iter().position(|hit| *hit)
    };
    let Some(best) = devices.iter().filter_map(|(label, d)| rank(label, d)).min() else { return Vec::new() };
    devices.iter().filter(|(label, d)| rank(label, d) == Some(best)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    #[test]
    fn names_match_partially_but_exact_wins() {
        let all = [device("1", "我的 Mac mini", "a.local"), device("2", "书房 iMac", "b.local"), device("3", "Mac mini", "c.local")];
        assert_eq!(ids(&all, "书房"), ["2"]);
        assert_eq!(ids(&all, "mac MINI"), ["3"]);
        assert_eq!(ids(&all, "mini"), ["1", "3"]);
        assert!(ids(&all, "studio").is_empty());
    }

    #[test]
    fn same_names_can_be_told_apart_by_host() {
        let all = [device("1", "Mac mini", "a.local"), device("2", "mac mini", "b.local"), device("3", "我的 Mac mini", "c.local")];
        let labels: Vec<String> = named(&all).into_iter().map(|(label, _)| label).collect();
        assert_eq!(labels, ["Mac mini (a.local)", "mac mini (b.local)", "我的 Mac mini"]);
        assert_eq!(ids(&all, "Mac mini"), ["1", "2"]);
        // 从候选里选了哪一台，再问一次就只剩那一台。
        for (d, label) in all.iter().zip(&labels) {
            assert_eq!(ids(&all, label), [d.id.as_str()]);
        }
        assert_eq!(ids(&all, "B.local"), ["2"]);
    }

    fn device(id: &str, name: &str, host: &str) -> Device {
        Device { id: id.into(), name: name.into(), hosts: vec![host.into()], ..Default::default() }
    }

    fn named(all: &[Device]) -> Vec<(String, &Device)> {
        let prefs = Prefs { devices: all.to_vec(), ..Default::default() };
        all.iter().map(|d| (prefs.label(d), d)).collect()
    }

    fn ids(all: &[Device], query: &str) -> Vec<String> {
        match_name(&named(all), query).into_iter().map(|(_, d)| d.id.clone()).collect()
    }

    #[test]
    fn unknown_actions_are_rejected() {
        assert!(serde_json::from_str::<Request>(r#"{"protocol":1,"id":"a","action":{"type":"run","command":"id"}}"#).is_err());
    }
}
