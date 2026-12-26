//! macOS 适配层。每个模块只封装一项系统能力，决策都留给 `vncue-core`。

#![cfg(target_os = "macos")]

pub mod clock;
pub mod dnssd;
pub mod keyscan;
pub mod login;
pub mod net;
pub mod notify;
pub mod open;
pub mod power;
pub mod probe;
pub mod sessions;
pub mod tailscale;
