//! 管理窗口与 Rust 之间的类型契约。
//!
//! 前端类型由这里生成。类型变了而文件没更新时测试失败，更新方法：
//! `UPDATE_CONTRACT=1 cargo test -p vncue-core contract`

use crate::{command::*, handoff::*, model::*, prefs::*, select::*, text::*, view::*};
use ts_rs::TS;

macro_rules! decls {
    ($($t:ty),* $(,)?) => { vec![$(<$t as TS>::decl()),*] };
}

fn generated() -> String {
    let decls = decls![
        Service,
        Link,
        RoutePolicy,
        ProbeError,
        InvalidInput,
        DeviceIcon,
        Tailnet,
        Device,
        DeviceDraft,
        Appearance,
        Language,
        Terminal,
        Settings,
        SettingChange,
        Via,
        Page,
        Command,
        CommandError,
        Reason,
        Lang,
        Glyph,
        Access,
        FailReason,
        Primary,
        Secondary,
        SessionView,
        RouteState,
        RouteView,
        IdentityCandidate,
        DeviceView,
        NearbyView,
        Point,
        ServiceCheck,
        Diagnosis,
        UpdateState,
        LoginState,
        Facts,
        TailnetNode,
        TailnetState,
        FingerprintView,
        Snapshot,
        Push,
        PushBody,
    ];
    let mut out = String::from("// 由 crates/vncue-core/src/contract.rs 生成，请勿手动修改。\n");
    for d in decls {
        out.push_str("\nexport ");
        out.push_str(&d);
        out.push('\n');
    }
    out
}

#[test]
fn contract_is_up_to_date() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/lib/contract.ts");
    let expected = generated();
    if std::env::var_os("UPDATE_CONTRACT").is_some() {
        std::fs::write(file, &expected).unwrap();
    }
    let actual = std::fs::read_to_string(file).unwrap_or_default();
    assert!(actual == expected, "前端类型已过期，运行 UPDATE_CONTRACT=1 cargo test -p vncue-core contract");
}
