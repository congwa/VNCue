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
            let args = args(pid);
            found.extend(ports.into_iter().map(|port| (port, program.clone(), web(&program, &args, port))));
        }
    }
    found.into_iter().map(|(port, program, web)| LocalPort { port, program, web }).collect()
}

/// 常见的网页开发工具，以及命令行里出现哪个词就是它。
const TOOLS: [(&str, &str); 27] = [
    ("vite", "vite"),
    ("next", "next"),
    ("next-server", "next"),
    ("nuxt", "nuxt"),
    ("nuxi", "nuxt"),
    ("astro", "astro"),
    ("remix", "remix"),
    ("react-router", "react-router"),
    ("react-scripts", "react-scripts"),
    ("webpack", "webpack"),
    ("webpack-dev-server", "webpack"),
    ("vue-cli-service", "vue"),
    ("ng", "angular"),
    ("parcel", "parcel"),
    ("storybook", "storybook"),
    ("gatsby", "gatsby"),
    ("docusaurus", "docusaurus"),
    ("eleventy", "eleventy"),
    ("wrangler", "wrangler"),
    ("hugo", "hugo"),
    ("jekyll", "jekyll"),
    ("rails", "rails"),
    ("runserver", "django"),
    ("flask", "flask"),
    ("uvicorn", "uvicorn"),
    ("streamlit", "streamlit"),
    ("http.server", "python"),
];
/// 不认识的脚本，要同时用这些语言运行、并监听常用的开发端口才算。
const RUNTIMES: [&str; 5] = ["node", "bun", "deno", "ruby", "php"];
/// 调试端口能执行任意代码，热更新端口单独打开没有用，都不算。
const NOT_WEB: [u16; 13] = [9222, 9229, 9230, 9231, 9232, 9233, 9234, 9235, 9236, 9237, 9238, 9239, 24678];

fn dev_port(port: u16) -> bool {
    matches!(port, 3000..=3010 | 4200 | 4321 | 5173..=5180 | 8000 | 8080)
}

/// 认出网页开发服务，返回给人看的名称。拿不准就不认，由用户在“其他端口”里自己打开。
fn web(program: &str, args: &[String], port: u16) -> Option<String> {
    if NOT_WEB.contains(&port) {
        return None;
    }
    // 解释器要看它运行哪个脚本，别的程序只看自己的名称，后面的参数可能是文件名或别的内容。
    let script = RUNTIMES.contains(&program) || program.to_lowercase().starts_with("python");
    let words = args.iter().filter(|a| !a.starts_with('-')).take(if script { 4 } else { 1 });
    let known = words.flat_map(|a| a.split_whitespace().take(3)).find_map(|word| {
        let name = Path::new(word).file_name()?.to_str()?;
        let name = [".js", ".mjs", ".cjs"].iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name);
        TOOLS.iter().find(|(key, _)| *key == name).map(|(_, tool)| *tool).or_else(|| packaged(word))
    });
    if let Some(tool) = known {
        return Some(tool.into());
    }
    let php = program == "php" && args.iter().any(|a| a == "-S");
    (php || RUNTIMES.contains(&program) && dev_port(port)).then(|| program.to_owned())
}

/// 从 `node_modules/<包名>/` 里认出工具，入口脚本不一定与包同名。
fn packaged(path: &str) -> Option<&'static str> {
    let package = path.rsplit_once("/node_modules/")?.1.split('/').next()?;
    TOOLS.iter().find(|(key, _)| *key == package).map(|(_, tool)| *tool)
}

/// 进程的命令行。读不到时为空。
fn args(pid: i32) -> Vec<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut raw = vec![0u8; 64 * 1024];
    let mut len = raw.len();
    let got = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, raw.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if got != 0 { vec![] } else { parse_args(&raw[..len.min(raw.len())]) }
}

/// 开头是参数个数，接着是程序路径和补齐的零，再往后每个参数以零结尾。之后的环境变量不读。
fn parse_args(raw: &[u8]) -> Vec<String> {
    let Some((count, rest)) = raw.split_first_chunk::<4>() else { return vec![] };
    let count = usize::try_from(i32::from_ne_bytes(*count)).unwrap_or(0);
    let Some(end) = rest.iter().position(|b| *b == 0) else { return vec![] };
    let Some(start) = rest[end..].iter().position(|b| *b != 0) else { return vec![] };
    rest[end + start..].split(|b| *b == 0).take(count).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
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
    fn recognizes_web_servers_and_leaves_the_rest_alone() {
        let named = |line: &str, port| {
            let args: Vec<String> = line.split(' ').map(str::to_owned).collect();
            web(args[0].rsplit('/').next().unwrap(), &args, port)
        };
        for (line, port, want) in [
            ("node /a/node_modules/.bin/vite --port 5199", 5199, Some("vite")),
            ("node /a/node_modules/vite/bin/vite.js", 5173, Some("vite")),
            ("node /a/node_modules/react-scripts/scripts/start.js", 3999, Some("react-scripts")),
            ("next-server (v15.1.0)", 3000, Some("next")),
            ("python3 -m http.server 8000", 8000, Some("python")),
            ("python3 manage.py runserver", 8000, Some("django")),
            ("node server.js", 3000, Some("node")),
            ("php -S 0.0.0.0:47001", 47001, Some("php")),
            ("node server.js", 47000, None),
            ("node /a/node_modules/vite/bin/vite.js", 9229, None),
            ("node --inspect server.js", 9229, None),
            ("postgres -D /data/vite", 5432, None),
            ("python3 -m jupyter lab", 8888, None),
            ("redis-server", 6379, None),
        ] {
            assert_eq!(named(line, port).as_deref(), want, "{line} {port}");
        }
    }

    #[test]
    fn reads_the_arguments_of_a_running_program() {
        let mut child = Command::new("/bin/sleep").args(["30"]).spawn().unwrap();
        let found = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            args(child.id() as i32) == ["/bin/sleep", "30"]
        });
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found);
        assert!(parse_args(&[]).is_empty() && parse_args(&[1, 0, 0, 0, b'a']).is_empty());
    }

    #[test]
    fn finds_another_program_by_port() {
        let port = (20000..EPHEMERAL).find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap();
        let mut nc = Command::new("/usr/bin/nc").args(["-l", "127.0.0.1", &port.to_string()]).spawn().unwrap();
        let wanted = LocalPort { port, program: "nc".into(), web: None };
        let seen = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            own_ports().contains(&wanted)
        });
        nc.kill().unwrap();
        nc.wait().unwrap();
        assert!(seen);
    }
}
