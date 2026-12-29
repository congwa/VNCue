//! 本机打开了哪些服务：系统的三项共享，以及当前用户的程序监听的端口。只查看，不连接。

use crate::sessions;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use vncue_core::handoff::check_name;
use vncue_core::model::Service;
use vncue_core::view::{LocalPort, LocalServices};

/// 从这里开始是系统临时分配的端口，重启就变，不列出。
const EPHEMERAL: u16 = 49152;
const TCP_LISTEN: u32 = 1;
/// `<sys/proc_info.h>`：按用户列出进程。
const PROC_UID_ONLY: u32 = 4;

pub fn local() -> LocalServices {
    let system = listening_ports().unwrap_or_default();
    let on = |s: Service| system.contains(&s.default_port());
    LocalServices { login: on(Service::Ssh), screen: on(Service::Screen), files: on(Service::Files), ports: own_ports() }
}

/// 整台 Mac 正在监听的 TCP 端口，与 `netstat` 的来源相同，不需要权限。
fn listening_ports() -> Option<BTreeSet<u16>> {
    let raw = pcblist()?;
    let int = |at: usize| Some(u32::from_ne_bytes(raw.get(at..at + 4)?.try_into().ok()?));
    // 开头是一段说明，之后每个连接由几条记录组成，每条都写明长度和种类，按 8 字节对齐。
    let mut at = (int(0)? as usize).next_multiple_of(8);
    let mut port = 0;
    let mut found = BTreeSet::new();
    while let (Some(len), Some(kind)) = (int(at), int(at + 4)) {
        if len < 24 || at + len as usize > raw.len() {
            break;
        }
        match kind {
            // xinpcb_n：本地端口。
            0x10 => port = u16::from_be_bytes([raw[at + 18], raw[at + 19]]),
            // xtcpcb_n：连接状态。
            0x20 if int(at + 36) == Some(TCP_LISTEN) => drop(found.insert(port)),
            _ => {}
        }
        at += (len as usize).next_multiple_of(8);
    }
    Some(found)
}

fn pcblist() -> Option<Vec<u8>> {
    let name = c"net.inet.tcp.pcblist_n".as_ptr();
    let mut len = 0;
    if unsafe { libc::sysctlbyname(name, std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    // 两次调用之间可能多出连接，留些余量。
    len += len / 4 + 4096;
    let mut raw = vec![0u8; len];
    if unsafe { libc::sysctlbyname(name, raw.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    raw.truncate(len);
    Some(raw)
}

fn own_ports() -> Vec<LocalPort> {
    let me = std::process::id() as i32;
    let mut found = BTreeSet::new();
    for pid in own_pids().into_iter().filter(|p| *p != me) {
        let ports: BTreeSet<u16> = sessions::sockets(pid)
            .iter()
            .filter_map(sessions::Raw::listening)
            .filter(|(ip, port)| (ip.is_unspecified() || ip.is_loopback()) && (1..EPHEMERAL).contains(port))
            .map(|(_, port)| port)
            .collect();
        if ports.is_empty() {
            continue;
        }
        if let Some(program) = program(pid) {
            found.extend(ports.into_iter().map(|port| (port, program.clone())));
        }
    }
    found.into_iter().map(|(port, program)| LocalPort { port, program }).collect()
}

fn own_pids() -> Vec<i32> {
    let mut pids = vec![0i32; 8192];
    let bytes = (pids.len() * size_of::<i32>()) as i32;
    let got = unsafe { libc::proc_listpids(PROC_UID_ONLY, libc::getuid(), pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(got).unwrap_or(0) / size_of::<i32>());
    pids.retain(|p| *p > 0);
    pids
}

fn program(pid: i32) -> Option<String> {
    let mut raw = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let got = unsafe { libc::proc_pidpath(pid, raw.as_mut_ptr().cast(), raw.len() as u32) };
    let path = Path::new(OsStr::from_bytes(raw.get(..usize::try_from(got).ok()?)?));
    check_name(path.file_name()?.to_str()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::process::Command;

    #[test]
    fn system_ports_match_netstat() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let own = listener.local_addr().unwrap().port();
        let ports = listening_ports().unwrap();
        assert!(ports.contains(&own));
        let out = Command::new("/usr/sbin/netstat").args(["-an", "-p", "tcp"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // 状态一栏后面有补齐的空格，按列比较。
        let shown = |port: u16| {
            text.lines()
                .map(|l| l.split_whitespace().collect::<Vec<_>>())
                .any(|c| c.get(5) == Some(&"LISTEN") && c[3].rsplit_once('.').is_some_and(|(_, p)| p == port.to_string()))
        };
        // macOS 27 会向一部分程序隐藏其他进程的连接，这时输出为空。只要有输出，就必须认出自己的端口。
        assert!(text.is_empty() || shown(own), "{text}");
        for s in Service::ALL {
            let port = s.default_port();
            assert_eq!(ports.contains(&port), shown(port), "{s:?}");
        }
    }

    #[test]
    fn finds_another_program_by_port() {
        let port = (20000..EPHEMERAL).find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap();
        let mut nc = Command::new("/usr/bin/nc").args(["-l", "127.0.0.1", &port.to_string()]).spawn().unwrap();
        let wanted = LocalPort { port, program: "nc".into() };
        let seen = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            own_ports().contains(&wanted)
        });
        nc.kill().unwrap();
        nc.wait().unwrap();
        assert!(seen);
    }
}
