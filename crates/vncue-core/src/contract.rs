//! 管理窗口与 Rust 之间的类型契约。
//!
//! 前端类型和共用文案由这里生成。内容变了而文件没更新时测试失败，更新方法：
//! `UPDATE_CONTRACT=1 cargo test -p vncue-core`

use crate::{command::*, handoff::*, model::*, prefs::*, select::*, text::*, tunnel::*, view::*};
use serde::Serialize;
use serde_json::{Value, json};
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
        ChangedFingerprint,
        AllowedPort,
        Tunnel,
        Device,
        DeviceDraft,
        Appearance,
        Language,
        Terminal,
        Settings,
        SettingChange,
        Via,
        Page,
        TunnelCommand,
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
        ServiceFailure,
        TunnelProblem,
        TunnelState,
        OfferView,
        ShareView,
        PortView,
        TunnelView,
        SendingView,
        PairStep,
        PairError,
        PairingView,
        AutoConnection,
        MediaActivity,
        SendState,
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
        out.push_str(&d.replace(" \n", "\n"));
        out.push('\n');
    }
    out
}

/// 比对仓库里的生成文件。设置 `UPDATE_CONTRACT` 时改为写入。
pub fn up_to_date(file: &str, expected: &str) {
    let path = format!("{}/../../{file}", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("UPDATE_CONTRACT").is_some() {
        std::fs::write(&path, expected).unwrap();
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(actual == expected, "{file} 已过期，运行 UPDATE_CONTRACT=1 cargo test -p vncue-core");
}

#[test]
fn contract_is_up_to_date() {
    up_to_date("src/lib/contract.ts", &generated());
}

/// 菜单、通知、命令行和窗口都会用到的文案。只在窗口里出现的留在 `i18n.ts`。
/// 少列一项时，前端的类型检查会报错。
fn shared(lang: Lang) -> Value {
    const LINKS: [Link; 6] = [Link::Usb, Link::Thunderbolt, Link::Ethernet, Link::Wifi, Link::Other, Link::Tailscale];
    const REASONS: [Reason; 12] = [
        Reason::Direct,
        Reason::Wired,
        Reason::WifiNoWire,
        Reason::WifiWireDown,
        Reason::Tailscale,
        Reason::OtherNetwork,
        Reason::Chosen,
        Reason::Identifying,
        Reason::NeedsWire,
        Reason::ChosenDown,
        Reason::ServiceSilent,
        Reason::NoPath,
    ];
    const FAILURES: [FailReason; 13] = [
        FailReason::AppFailed,
        FailReason::ServiceOff,
        FailReason::Silent,
        FailReason::CheckWindow,
        FailReason::RouteMismatch,
        FailReason::WireTimeout,
        FailReason::NoRoute,
        FailReason::NeedsWire,
        FailReason::ChosenDown,
        FailReason::ManualOnly,
        FailReason::IdentityUnknown,
        FailReason::IdentityChanged,
        FailReason::Canceled,
    ];
    const TUNNEL_STATES: [TunnelState; 7] = [
        TunnelState::Off,
        TunnelState::Waiting,
        TunnelState::Connecting,
        TunnelState::Up,
        TunnelState::Switching,
        TunnelState::Backoff,
        TunnelState::Blocked,
    ];
    const TUNNEL_PROBLEMS: [TunnelProblem; 4] =
        [TunnelProblem::HostKey, TunnelProblem::Denied, TunnelProblem::Version, TunnelProblem::LoginOff];
    fn table<K: Copy + Serialize>(keys: &[K], text: impl Fn(K) -> Value) -> Value {
        let name = |k: &K| serde_json::to_value(k).unwrap().as_str().unwrap().to_owned();
        Value::Object(keys.iter().map(|k| (name(k), text(*k))).collect())
    }
    json!({
        "words": {
            "open": lang.t(T::Open),
            "openScreen": lang.t(T::OpenScreen),
            "opening": lang.t(T::Opening),
            "openWhenReady": lang.t(T::OpenWhenReady),
            "openWhenWired": lang.t(T::OpenWhenWired),
            "waiting": lang.t(T::Waiting),
            "returnToScreen": lang.t(T::ReturnToScreen),
            "recover": lang.t(T::Recover),
            "confirmClosed": lang.t(T::ConfirmClosed),
            "searchAgain": lang.t(T::SearchAgain),
            "tryAgain": lang.t(T::TryAgain),
            "whichOne": lang.t(T::WhichOne),
            "verifyFingerprint": lang.t(T::VerifyFingerprint),
            "copyAddress": lang.t(T::CopyAddress),
            "sshTerminal": lang.t(T::SshTerminal),
            "sharedFolders": lang.t(T::SharedFolders),
            "route": lang.t(T::Route),
            "automatic": lang.t(T::Automatic),
            "wiredOnly": lang.t(T::WiredOnly),
            "notConnected": lang.t(T::NotConnected),
            "localNetwork": lang.t(T::LocalNetwork),
            "inUse": lang.t(T::InUse),
            "handedOff": lang.t(T::HandedOff),
            "offline": lang.t(T::Offline),
            "identifying": lang.t(T::Identifying),
            "needsAttention": lang.t(T::NeedsAttention),
            "pair": lang.t(T::Pair),
            "devServices": lang.t(T::DevServices),
        },
        "links": table(&LINKS, |l| lang.link(l).into()),
        "tunnelStates": table(&TUNNEL_STATES, |s| lang.tunnel_state(s).into()),
        "tunnelProblems": table(&TUNNEL_PROBLEMS, |p| lang.tunnel_problem(p).into()),
        "useNow": table(&LINKS, |l| lang.use_now(l).into()),
        "useOnce": table(&LINKS, |l| lang.use_once(l).into()),
        "continueOn": table(&LINKS, |l| lang.continue_on(l).into()),
        "services": table(&Service::ALL, |s| lang.service(s).into()),
        "reasons": table(&REASONS, |r| lang.reason(r).into()),
        "failures": table(&Service::ALL, |s| table(&FAILURES, |r| lang.failure(s, r).into())),
    })
}

#[test]
fn shared_texts_are_up_to_date() {
    let all = json!({ "zh": shared(Lang::Zh), "en": shared(Lang::En) });
    let text = serde_json::to_string_pretty(&all).unwrap();
    let out = format!("// 由 crates/vncue-core/src/contract.rs 从 text.rs 生成，请勿手动修改。\n\nexport const shared = {text};\n");
    up_to_date("src/lib/shared.ts", &out);
}
