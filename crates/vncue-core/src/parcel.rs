//! 拖文件给另一台：传输时的消息，以及界面要用的目标和文案。
//!
//! 每批文件在隧道里占一条流。发送方先说明有多少内容，接收方回复从哪里开始，之后依次是每一项的说明和内容。
//! 断线后换一条流，用同一个标识接着传。对方发来的一切都要先通过这里的检查。

use crate::model::{DeviceId, Link};
use crate::text::Lang;
use crate::tunnel::TunnelState;
use crate::view::Snapshot;
use serde::{Deserialize, Serialize};

/// 内容每块最多这么大，前面是四字节的长度。长度为零表示发送方取消了。
pub const MAX_BLOCK: usize = 256 * 1024;
/// 一批最多这么多项，文件夹里的每一项都算。
pub const MAX_ITEMS: usize = 500_000;
/// 一层目录里的名称最长这么多字节，是文件系统的上限。
const MAX_NAME: usize = 255;
const MAX_DEPTH: usize = 128;

/// 发送方说的第一句。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Parcel {
    /// 断线后用同一个标识接着传。
    pub id: String,
    pub items: usize,
    pub bytes: u64,
}

/// 一项内容。路径从拖进来的那一层开始，每层一段。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Piece {
    Folder {
        path: Vec<String>,
    },
    File {
        path: Vec<String>,
        size: u64,
        mode: u32,
        /// 修改时间，1970 年以来的秒数。
        modified: i64,
        /// 从这里开始接着传。为零时重写整个文件。
        from: u64,
    },
    Link {
        path: Vec<String>,
        target: String,
    },
    /// 全部发完，可以放到最终位置了。
    End,
    /// 不传了，已经收到的也删掉。
    Cancel,
}

/// 接收方的回复。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum Answer {
    /// 系统正在问用户能不能使用“下载”文件夹。
    Asking,
    /// 从第 `item` 项的 `offset` 字节开始。
    Go {
        item: usize,
        offset: u64,
    },
    Refused {
        reason: Refusal,
    },
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// 没有写入“下载”文件夹的权限。
    Denied,
    /// 磁盘空间不够。
    Space,
    #[serde(other)]
    Failed,
}

/// 路径的每一段都只能是普通的名称，拼起来不会离开目标文件夹。
pub fn check_path(path: &[String]) -> bool {
    let plain = |s: &String| !s.is_empty() && s.len() <= MAX_NAME && s != "." && s != ".." && !s.contains(['/', '\0']);
    (1..=MAX_DEPTH).contains(&path.len()) && path.iter().all(plain)
}

/// 重名时在后面加数字，扩展名不变。`n` 从 2 开始。
pub fn numbered(name: &str, folder: bool, n: u32) -> String {
    match name.rsplit_once('.') {
        // 名称里带点的普通文件夹不算有扩展名，例如“v1.2”。
        Some((stem, ext)) if !stem.is_empty() && !ext.contains(' ') && (!folder || ext.chars().all(|c| c.is_ascii_alphabetic())) => {
            format!("{stem} {n}.{ext}")
        }
        _ => format!("{name} {n}"),
    }
}

/// 没有传成的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// 断开后一直没有重新连上。
    Offline,
    Refused(Refusal),
    /// 对方中途关掉了接收。
    Off,
    /// 这一项读不出来。
    Unreadable(String),
    /// 这一项在传的过程中被改动。
    Changed(String),
    TooMany,
}

/// 可以传给哪台。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub device: DeviceId,
    pub pair: String,
    pub name: String,
    pub link: Option<Link>,
    pub ready: Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ready {
    Yes,
    /// 对方不接收，或版本太旧。
    Off,
    Offline,
}

/// 配对过的设备，能传的在前。没有配对的不能传，不列出。配对标识不在快照里，由 `pair` 给出。
pub fn targets(s: &Snapshot, pair: impl Fn(&str) -> Option<String>) -> Vec<Target> {
    let mut all: Vec<Target> = s
        .devices
        .iter()
        .filter_map(|d| {
            let tunnel = d.tunnel.as_ref()?;
            let up = matches!(tunnel.state, TunnelState::Up | TunnelState::Switching);
            Some(Target {
                device: d.config.id.clone(),
                pair: pair(&d.config.id)?,
                name: d.label(),
                link: tunnel.link,
                ready: match (up, tunnel.accepts) {
                    (true, true) => Ready::Yes,
                    (true, false) => Ready::Off,
                    _ => Ready::Offline,
                },
            })
        })
        .collect();
    all.sort_by_key(|t| t.ready);
    all
}

/// 卡片上要说的话。
#[derive(Clone, Debug, PartialEq)]
pub enum Say<'a> {
    /// 还没有配对。松手后先收着，配对完接着传。
    Unpaired,
    NotReady(&'a Target),
    Here(&'a Target),
    Over,
    Caught,
    /// 上一批还在传，松手后排在后面。
    Queue,
    Asking {
        to: &'a str,
    },
    Sending {
        to: &'a str,
        percent: u8,
        left: Option<u64>,
        queued: usize,
    },
    Paused {
        percent: u8,
    },
    Done {
        to: &'a str,
    },
    Failed {
        to: &'a str,
        trouble: &'a Trouble,
    },
    Canceled,
}

impl Lang {
    /// 标题和说明。`what` 是正在传的东西。
    pub fn card(self, say: &Say, what: &str) -> (String, String) {
        let zh = self == Lang::Zh;
        match say {
            Say::Unpaired if zh => ("先配对，再传过去".into(), format!("配对完接着传“{what}”")),
            Say::Unpaired => ("Pair First, Then Send".into(), format!("“{what}” will be sent after pairing")),
            Say::NotReady(Target { name, ready: Ready::Off, .. }) if zh => {
                (format!("{name} 不接收文件"), "在那台 Mac 上打开接收，或更新 VNCue".into())
            }
            Say::NotReady(Target { name, ready: Ready::Off, .. }) => {
                (format!("{name} Isn’t Accepting Files"), "Turn it on there, or update VNCue".into())
            }
            Say::NotReady(t) if zh => (format!("{} 还没有连上", t.name), "连上后再拖过来".into()),
            Say::NotReady(t) => (format!("{} Isn’t Connected", t.name), "Try again once it’s connected".into()),
            Say::Here(t) if zh => {
                let link = t.link.map(|l| format!("，走 {}", self.link(l))).unwrap_or_default();
                ("放到这里".into(), format!("传到 {}{link}", t.name))
            }
            Say::Here(t) => {
                let link = t.link.map(|l| format!(" via {}", self.link(l))).unwrap_or_default();
                ("Drop Here".into(), format!("Send to {}{link}", t.name))
            }
            Say::Over => (if zh { "松手就传" } else { "Release to Send" }.into(), what.into()),
            Say::Caught => (if zh { "接住了" } else { "Got It" }.into(), what.into()),
            Say::Queue => (if zh { "松手就排上" } else { "Release to Queue" }.into(), what.into()),
            Say::Asking { to } if zh => (format!("请在 {to} 上点“允许”"), "VNCue 要把文件放进那里的“下载”".into()),
            Say::Asking { to } => (format!("Click Allow on {to}"), "VNCue needs its Downloads folder".into()),
            Say::Sending { to, percent, left, queued } => {
                let title = if zh { format!("正在传到 {to}") } else { format!("Sending to {to}") };
                let note = match left.filter(|_| *queued == 0) {
                    Some(s) if zh => format!("{percent}%，还要 {}", self.span(s)),
                    Some(s) => format!("{percent}%, {} left", self.span(s)),
                    None => self.progress(*percent, *queued),
                };
                (title, note)
            }
            Say::Paused { percent } if zh => ("断开了，连上后接着传".into(), format!("已传 {percent}%")),
            Say::Paused { percent } => ("Disconnected, Will Resume".into(), format!("{percent}% sent")),
            Say::Done { to } if zh => (format!("已传到 {to}"), format!("{what}，在“下载”里")),
            Say::Done { to } => (format!("Sent to {to}"), format!("{what}, in Downloads")),
            Say::Canceled => (if zh { "已取消" } else { "Canceled" }.into(), what.into()),
            Say::Failed { to, trouble } => self.trouble(to, trouble),
        }
    }

    fn trouble(self, to: &str, trouble: &Trouble) -> (String, String) {
        let zh = self == Lang::Zh;
        let kept = if zh { "文件还在这台 Mac 上" } else { "Your files are still on this Mac" };
        let title = match trouble {
            Trouble::Offline if zh => format!("连不上 {to}"),
            Trouble::Offline => format!("Can’t Reach {to}"),
            Trouble::Off if zh => format!("{to} 不再接收文件"),
            Trouble::Off => format!("{to} Stopped Accepting Files"),
            Trouble::Refused(Refusal::Space) if zh => format!("{to} 的磁盘空间不够"),
            Trouble::Refused(Refusal::Space) => format!("{to} Is Out of Space"),
            Trouble::Refused(Refusal::Denied) if zh => {
                return ("不能写入对方的“下载”".into(), "在对方的系统设置里允许 VNCue".into());
            }
            Trouble::Refused(Refusal::Denied) => {
                return ("Can’t Write to Downloads".into(), "Allow VNCue in System Settings there".into());
            }
            Trouble::Refused(Refusal::Failed) if zh => format!("{to} 没能存下文件"),
            Trouble::Refused(Refusal::Failed) => format!("{to} Couldn’t Save the Files"),
            Trouble::Unreadable(name) => {
                return if zh { ("有文件读不出来".into(), name.clone()) } else { ("Can’t Read a File".into(), name.clone()) };
            }
            Trouble::Changed(name) => {
                return if zh {
                    ("有文件在传的时候变了".into(), name.clone())
                } else {
                    ("A File Changed While Sending".into(), name.clone())
                };
            }
            Trouble::TooMany => {
                return if zh {
                    ("文件太多了".into(), "先压缩成一个文件再拖".into())
                } else {
                    ("Too Many Files".into(), "Compress them into one file first".into())
                };
            }
        };
        (title, kept.into())
    }

    fn span(self, seconds: u64) -> String {
        let (n, zh, en) = match seconds {
            s @ 0..60 => (s.max(1), "秒", "sec"),
            s @ 60..3600 => (s.div_ceil(60), "分钟", "min"),
            s => (s.div_ceil(3600), "小时", "hr"),
        };
        if self == Lang::Zh { format!("{n} {zh}") } else { format!("{n} {en}") }
    }

    /// 拖着的是什么：一项写名称，多项写数量。
    pub fn items(self, names: &[String]) -> String {
        match names {
            [one] => one.clone(),
            many if self == Lang::Zh => format!("{} 项", many.len()),
            many => format!("{} items", many.len()),
        }
    }

    pub fn received(self, from: &str, name: &str, count: usize) -> String {
        match (self, count) {
            (Lang::Zh, 1) => format!("收到 {from} 传来的“{name}”"),
            (Lang::En, 1) => format!("Received “{name}” from {from}"),
            (Lang::Zh, n) => format!("收到 {from} 传来的 {n} 项"),
            (Lang::En, n) => format!("Received {n} items from {from}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_leave_the_folder() {
        let path = |p: &[&str]| check_path(&p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert!(path(&["照片", "一月", "a.b.jpg"]) && path(&[".env"]) && path(&["..."]));
        for bad in [&[][..], &[""], &["."], &[".."], &["a", "..", "b"], &["a/b"], &["/etc"], &["a\0"]] {
            assert!(!path(bad), "{bad:?}");
        }
        assert!(!path(&["x".repeat(256).as_str()]) && !path(&["a"; 200]));
    }

    #[test]
    fn numbers_go_before_the_extension() {
        let cases = [
            ("合同.pdf", false, "合同 2.pdf"),
            ("a.tar.gz", false, "a.tar 2.gz"),
            ("README", false, "README 2"),
            (".env", false, ".env 2"),
            ("v1.2", true, "v1.2 2"),
            ("照片", true, "照片 2"),
            ("VNCue.app", true, "VNCue 2.app"),
        ];
        for (name, folder, want) in cases {
            assert_eq!(numbered(name, folder, 2), want);
        }
    }

    #[test]
    fn unknown_refusals_still_mean_refused() {
        let answer: Answer = serde_json::from_str(r#"{"type":"refused","reason":"later"}"#).unwrap();
        assert_eq!(answer, Answer::Refused { reason: Refusal::Failed });
    }

    #[test]
    fn time_left_is_never_zero() {
        assert_eq!(Lang::Zh.span(0), "1 秒");
        assert_eq!(Lang::Zh.span(61), "2 分钟");
        assert_eq!(Lang::En.span(7_200), "2 hr");
    }
}
