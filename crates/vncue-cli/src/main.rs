//! `vncue` 命令行。只向正在运行的 VNCue 提出请求，自己不做发现和选路。

mod client;
mod show;
mod tunnel;

use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;
use vncue_core::ipc::{Action, ErrorCode, Reply};
use vncue_core::model::Service;
use vncue_core::text::{Lang, T};

const HELP: &str = "\
vncue: open another Mac by name / 按名称连接另一台 Mac

  vncue status [--json]            Saved Macs and their routes / 收藏的 Mac 与线路
  vncue screen [NAME] [OPTIONS]    Screen Sharing / 屏幕共享
  vncue ssh    [NAME] [OPTIONS]    SSH in Terminal / 在终端中打开 SSH
  vncue files  [NAME] [OPTIONS]    Shared folders in Finder / 在访达中打开共享文件夹
  vncue tunnel [NAME] [--json]     Tunnels and local addresses / 隧道与本机访问地址
  vncue diagnose [NAME] [--json]   Check each service / 逐项检查

  -w, --wired     Wired connections only / 仅有线
  -a, --address   Print the address, don't connect / 只显示地址，不连接
  -h, --help      Show this help / 显示帮助
  -V, --version   Show the version / 显示版本

NAME can be part of the name. Without it, the default Mac is used.
名称可以只写一部分，不写时使用默认设备。

Exit codes / 退出码: 0 ok, 1 failed, 2 wrong usage or ambiguous name, 3 VNCue unavailable";

const FAILED: u8 = 1;
const USAGE: u8 = 2;
const UNAVAILABLE: u8 = 3;

enum Parsed {
    Help,
    Version,
    Run(Action),
    /// 供脚本读取的格式。
    Json(Action),
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let (mut wired, mut print_only, mut json, mut words) = (false, false, false, vec![]);
    let mut literal = false;
    for a in args {
        match a.as_str() {
            _ if literal => words.push(a.as_str()),
            "--" => literal = true,
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "-w" | "--wired" => wired = true,
            "-a" | "--address" => print_only = true,
            "--json" => json = true,
            flag if flag.starts_with('-') => return Err(format!("Unknown option / 未知选项: {flag}")),
            word => words.push(word),
        }
    }
    let Some((command, rest)) = words.split_first() else { return Ok(Parsed::Help) };
    if json && !matches!(*command, "status" | "diagnose" | "tunnel") {
        return Err(format!("Unexpected argument for {command} / {command} 不接受这个参数"));
    }
    // 名称里可能有空格，不加引号也能用。
    let device = (!rest.is_empty()).then(|| rest.join(" "));
    let connect = |service| Action::Connect { service, device: device.clone(), wired, print_only };
    let action = match *command {
        "screen" => connect(Service::Screen),
        "ssh" => connect(Service::Ssh),
        "files" => connect(Service::Files),
        "status" if device.is_none() && !wired && !print_only => Action::Status,
        "diagnose" if !wired && !print_only => Action::Diagnose { device },
        "tunnel" if !wired && !print_only => Action::Tunnel { device },
        "status" | "diagnose" | "tunnel" => return Err(format!("Unexpected argument for {command} / {command} 不接受这个参数")),
        other => return Err(format!("Unknown command / 未知命令: {other}")),
    };
    Ok(if json { Parsed::Json(action) } else { Parsed::Run(action) })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // 这几条由 sshd、配对流程和卸载脚本调用，不对用户列出。
    if let Some(code) = tunnel::internal(&args) {
        return code.into();
    }
    let action = match parse(&args) {
        Ok(Parsed::Help) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Version) => {
            println!("vncue {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Run(action)) => action,
        Ok(Parsed::Json(action)) => return tunnel::json(&action).into(),
        Err(message) => {
            eprintln!("{message}\n\n{HELP}");
            return USAGE.into();
        }
    };
    run(action).into()
}

fn run(action: Action) -> u8 {
    let reply = match client::ask(&action) {
        Ok(reply) => reply,
        Err(problem) => {
            eprintln!("{problem}");
            return UNAVAILABLE;
        }
    };
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    match reply {
        Reply::Status { devices, lang } => {
            if devices.is_empty() {
                println!("{}", lang.t(T::CliNoDevice));
            }
            print!("{}", show::status(&devices, lang, color));
            0
        }
        Reply::HandedOff { device, link, lang, observed } => {
            if observed {
                println!("{device} · {} · {}", lang.link(link), lang.t(T::InUse));
            } else {
                println!("{}", lang.handed_to(&device, link));
            }
            0
        }
        Reply::Address { address } => {
            println!("{address}");
            0
        }
        Reply::Diagnosis { device, checks, reason, lang, session, media } => {
            println!("{device}");
            print!("{}", show::checks(&checks, color));
            println!("{reason}");
            use vncue_core::view::SessionView;
            match session {
                SessionView::Observed { link } => println!("TCP · {} · {}", lang.t(T::InUse), lang.link(link)),
                SessionView::HandedOff { .. } => println!("{}", lang.t(T::HandedOff)),
                SessionView::None => {}
            }
            if let Some(a) = media {
                println!("{} {} ↔ {} UDP {:?} ↓{} B ↑{} B", a.iface, a.local, a.remote, a.ports, a.received, a.sent);
            } else {
                println!("{}", lang.t(T::MediaUnknown));
            }
            if checks.iter().all(|c| c.ok) { 0 } else { FAILED }
        }
        Reply::Tunnels { devices, lang } => {
            if devices.is_empty() {
                println!("{}", lang.t(T::TunnelNone));
            }
            print!("{}", show::tunnels(&devices, lang));
            0
        }
        // 只在配对时出现。
        Reply::Paired { .. } => FAILED,
        Reply::Ambiguous { candidates, lang } => match choose(&candidates, lang) {
            Some(name) => run(renamed(action, name)),
            None => USAGE,
        },
        Reply::Error { code, message } => {
            eprintln!("{message}");
            if code == ErrorCode::Protocol { UNAVAILABLE } else { FAILED }
        }
    }
}

/// 能交互时让用户选一台，否则列出候选并返回错误。
fn choose(candidates: &[String], lang: Lang) -> Option<String> {
    eprintln!("{}", lang.t(T::CliPick));
    for (i, name) in candidates.iter().enumerate() {
        eprintln!("  {}  {name}", i + 1);
    }
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    eprint!("> ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).ok()?;
    let n: usize = line.trim().parse().ok()?;
    candidates.get(n.checked_sub(1)?).cloned()
}

fn renamed(action: Action, name: String) -> Action {
    match action {
        Action::Connect { service, wired, print_only, .. } => Action::Connect { service, device: Some(name), wired, print_only },
        Action::Diagnose { .. } => Action::Diagnose { device: Some(name) },
        Action::Tunnel { .. } => Action::Tunnel { device: Some(name) },
        other @ (Action::Status | Action::Pair { .. }) => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(line: &str) -> Option<Action> {
        match parse(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>()) {
            Ok(Parsed::Run(a)) => Some(a),
            _ => None,
        }
    }

    #[test]
    fn reads_names_and_options_in_any_order() {
        let expected = Action::Connect { service: Service::Screen, device: Some("书房 iMac".into()), wired: true, print_only: true };
        assert_eq!(action("screen 书房 iMac --wired -a"), Some(expected.clone()));
        assert_eq!(action("-a -w screen 书房 iMac"), Some(expected));
        assert_eq!(action("status"), Some(Action::Status));
        assert_eq!(action("diagnose"), Some(Action::Diagnose { device: None }));
    }

    #[test]
    fn rejects_anything_unknown() {
        for bad in ["screen --json", "tunnel -w", "run ls", "screen --exec x", "status --wired", "open vnc://x"] {
            assert!(parse(&bad.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).is_err(), "{bad}");
        }
    }
}
