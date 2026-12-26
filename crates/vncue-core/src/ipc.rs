//! 命令行与主进程之间的消息。每行一个 JSON，只接受这里列出的动作。

use crate::model::Service;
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

/// 设备名可只写一部分。完全相同优先，其次是包含。
pub fn match_name<'a>(names: &[(&'a str, &'a str)], query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    let pick =
        |f: &dyn Fn(&str) -> bool| -> Vec<&'a str> { names.iter().filter(|(_, n)| f(&n.to_lowercase())).map(|(id, _)| *id).collect() };
    let exact = pick(&|n| n == query);
    if exact.is_empty() { pick(&|n| n.contains(&query)) } else { exact }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_partially_but_exact_wins() {
        let names = [("1", "我的 Mac mini"), ("2", "书房 iMac"), ("3", "Mac mini")];
        assert_eq!(match_name(&names, "书房"), ["2"]);
        assert_eq!(match_name(&names, "mac MINI"), ["3"]);
        assert_eq!(match_name(&names, "mini"), ["1", "3"]);
        assert!(match_name(&names, "studio").is_empty());
    }

    #[test]
    fn unknown_actions_are_rejected() {
        assert!(serde_json::from_str::<Request>(r#"{"protocol":1,"id":"a","action":{"type":"run","command":"id"}}"#).is_err());
    }
}
