//! 命令行与主进程之间的消息。每行一个 JSON，只接受这里列出的动作。

use crate::model::Service;
use crate::prefs::Device;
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
    Connect { service: Service, device: Option<String>, wired: bool, print_only: bool },
    Diagnose { device: Option<String> },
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
        device: String,
        link: crate::model::Link,
        lang: crate::text::Lang,
    },
    Address {
        address: String,
    },
    Diagnosis {
        device: String,
        checks: Vec<Check>,
        reason: String,
        lang: crate::text::Lang,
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

/// 命令行里怎么称呼一台设备。有重名时加上主机名才分得清，原样写回来也能认出是哪一台。
pub fn label(devices: &[&Device], device: &Device) -> String {
    let same = devices.iter().filter(|d| d.name.to_lowercase() == device.name.to_lowercase()).count();
    if same > 1 { format!("{} ({})", device.name, device.hosts.first().unwrap_or(&device.id)) } else { device.name.clone() }
}

/// 设备名可只写一部分。完全相同优先，其次是主机名相同，最后是包含。
pub fn match_name<'a>(devices: &[&'a Device], query: &str) -> Vec<&'a Device> {
    let query = query.trim().to_lowercase();
    let pick = |f: &dyn Fn(&Device) -> bool| -> Vec<&'a Device> { devices.iter().filter(|d| f(d)).copied().collect() };
    let ways: [&dyn Fn(&Device) -> bool; 4] =
        [&|d| label(devices, d).to_lowercase() == query, &|d| d.name.to_lowercase() == query, &|d| d.knows_host(&query), &|d| {
            d.name.to_lowercase().contains(&query)
        }];
    ways.into_iter().map(pick).find(|found| !found.is_empty()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let list: Vec<&Device> = all.iter().collect();
        let labels: Vec<String> = all.iter().map(|d| label(&list, d)).collect();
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

    fn ids<'a>(all: &'a [Device], query: &str) -> Vec<&'a str> {
        match_name(&all.iter().collect::<Vec<_>>(), query).into_iter().map(|d| d.id.as_str()).collect()
    }

    #[test]
    fn unknown_actions_are_rejected() {
        assert!(serde_json::from_str::<Request>(r#"{"protocol":1,"id":"a","action":{"type":"run","command":"id"}}"#).is_err());
    }
}
