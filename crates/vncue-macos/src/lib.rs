//! macOS 适配层。每个模块只封装一项系统能力，决策都留给 `vncue-core`。

#![cfg(target_os = "macos")]

pub mod clock;
pub mod dnssd;
pub mod expiry;
pub mod keyscan;
pub mod listeners;
pub mod live;
pub mod login;
pub mod media;
pub mod net;
pub mod notify;
pub mod open;
pub mod pair_ssh;
pub mod power;
pub mod probe;
pub mod sessions;
pub mod tailscale;
pub mod tunnel_ssh;
