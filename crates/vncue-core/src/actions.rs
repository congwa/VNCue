//! 主动作与备选动作对应的操作，菜单和窗口共用同一份。

use crate::command::{Command, Page, Via};
use crate::model::Service;
use crate::view::{Primary, Secondary};

fn connect(device: &str, via: Via) -> Command {
    Command::Connect { device: device.to_owned(), service: Service::Screen, via }
}

pub fn primary(device: &str, primary: Primary) -> Option<Command> {
    Some(match primary {
        Primary::Opening => return None,
        Primary::Open | Primary::Return | Primary::Retry | Primary::OpenWhenReady { armed: false } => connect(device, Via::Best),
        Primary::OpenWhenWired { armed: false } => connect(device, Via::WhenWired),
        Primary::OpenWhenReady { armed: true } | Primary::OpenWhenWired { armed: true } => {
            Command::Cancel { device: device.to_owned(), service: Service::Screen }
        }
        Primary::SwitchToWired { .. } => connect(device, Via::Wired),
        Primary::ContinueOn { link } => connect(device, Via::Once(link)),
        Primary::Search => Command::Refresh,
        Primary::PickIdentity | Primary::VerifyIdentity => Command::OpenWindow { page: Page::Device, device: Some(device.to_owned()) },
    })
}

pub fn secondary(device: &str, secondary: Secondary) -> Command {
    match secondary {
        Secondary::UseNow { link } | Secondary::UseOnce { link } => connect(device, Via::Once(link)),
        Secondary::ShowReason => Command::OpenWindow { page: Page::Diagnose, device: Some(device.to_owned()) },
        Secondary::CopyAddress => Command::CopyAddress { device: device.to_owned(), service: Service::Screen },
    }
}
