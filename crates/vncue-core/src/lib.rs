//! VNCue 的决策核心：设备关联、选路、会话状态与菜单模型。
//!
//! 这里没有网络、文件和界面依赖。输入是 [`engine::Event`]，输出是
//! [`engine::Effect`] 与 [`view::Snapshot`]，同一组事件总能得到同一结果。

mod actions;
pub mod command;
pub mod engine;
pub mod handoff;
pub mod health;
pub mod ipc;
pub mod menu;
pub mod model;
pub mod parcel;
pub mod prefs;
pub mod report;
pub mod select;
pub mod text;
pub mod tunnel;
pub mod tunnel_wire;
pub mod view;

#[cfg(test)]
mod contract;
