//! 正在进行的屏幕共享：谁在看这台 Mac，以及连接的往返耗时。
//!
//! 只看系统的连接统计，不读取内容。macOS 27 会向普通程序隐藏别的进程的连接，所以由系统的 `nettop` 代为读取。

use crate::open;
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::collections::HashSet;
use std::ffi::CString;
use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::process::Command;
use tokio::time::timeout;
use vncue_core::engine::Inbound;
use vncue_core::engine::{Echo, Viewer};
use vncue_core::model::{Service, is_link_local_v6};
use vncue_core::tunnel_wire::ScreenFlow;

/// 系统的屏幕共享服务。有人连接时才启动，最后一个离开后过一会儿退出。
const DAEMON: &str = "screensharingd";
/// 收发超过这么多才算在看屏幕。测线路只有十几个字节，登录前的握手只有几千，画面一开始传就远远超过。
const WATCHING: u64 = 16 * 1024;
const READ_LIMIT: Duration = Duration::from_secs(2);
const PING_LIMIT: Duration = Duration::from_millis(400);
/// 无线网络单次的耗时起伏很大，取几次的中位数。
const PINGS: usize = 3;

/// 看这台 Mac 的都有谁，以及每条线路的耗时。`viewers` 为空表示没能读到。
#[derive(Debug, Default)]
pub struct Reading {
    pub inbound: Option<Vec<Inbound>>,
    pub viewers: Option<Vec<Viewer>>,
    pub echoes: Vec<Echo>,
}

/// 屏幕共享服务是否在运行。只列进程，开销很小，用来决定要不要细看。
pub fn serving() -> bool {
    running(DAEMON)
}

/// 服务以 root 运行，普通权限用 `proc_name` 读不到它的名字，读得到路径。
fn running(process: &str) -> bool {
    let mut pids = vec![0i32; 8192];
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(pids.as_slice()) as i32) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    pids.into_iter().filter(|p| *p > 0).any(|pid| {
        let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        let path = usize::try_from(len).ok().and_then(|len| path.get(..len)).unwrap_or_default();
        path.rsplit(|b| *b == b'/').next() == Some(process.as_bytes())
    })
}

/// `targets` 是这台 Mac 正在控制的。`may_ping` 为假时不主动发包，免得系统弹出本地网络授权。
pub async fn read(targets: Vec<(IpAddr, u32)>, serving: bool, may_ping: bool) -> Reading {
    let pids = if targets.is_empty() { vec![] } else { open::running_pids(Service::Screen) };
    let flows = if serving || !pids.is_empty() { flows(&pids).await } else { Some(vec![]) };
    let viewers = flows.as_ref().map(|flows| viewers(flows));
    let watching = viewers.iter().flatten().map(|v| (v.remote, v.ifindex));
    // 经隧道来的连接两端都在本机，测出来的不是真正的耗时。
    let places: HashSet<(IpAddr, u32)> = targets.into_iter().chain(watching).filter(|(addr, _)| !addr.is_loopback()).collect();
    let mut tasks = tokio::task::JoinSet::new();
    for (addr, ifindex) in places {
        let rtt = flows.iter().flatten().find(|f| f.remote == addr && f.ifindex == ifindex).and_then(|f| f.micros);
        tasks.spawn(async move {
            let ping = if may_ping { ping(addr, ifindex).await } else { None };
            Some(Echo { addr, ifindex, micros: ping.or(rtt)? })
        });
    }
    let inbound = flows.map(|list| {
        list.into_iter()
            .filter_map(|f| f.inbound.map(|daemon| Inbound { daemon, flow: f.flow, ifindex: f.ifindex, watching: f.bytes >= WATCHING }))
            .collect()
    });
    Reading { inbound, viewers, echoes: tasks.join_all().await.into_iter().flatten().collect() }
}

/// 一条已经建立的连接。
#[derive(Debug, PartialEq)]
struct Flow {
    /// 是别人连到这台 Mac 的屏幕共享服务。
    inbound: Option<u32>,
    flow: ScreenFlow,
    remote: IpAddr,
    ifindex: u32,
    bytes: u64,
    micros: Option<u64>,
}

fn viewers(flows: &[Flow]) -> Vec<Viewer> {
    let mut out: Vec<Viewer> = vec![];
    for f in flows.iter().filter(|f| f.inbound.is_some() && f.bytes >= WATCHING) {
        let viewer = Viewer { remote: f.remote, ifindex: f.ifindex };
        if !out.contains(&viewer) {
            out.push(viewer);
        }
    }
    out
}

async fn flows(pids: &[i32]) -> Option<Vec<Flow>> {
    let mut command = Command::new("/usr/bin/nettop");
    command.args(["-m", "tcp", "-L", "1", "-n", "-J", "interface,state,bytes_in,bytes_out,rtt_avg", "-p", DAEMON]);
    for pid in pids {
        command.args(["-p", &pid.to_string()]);
    }
    let output = timeout(READ_LIMIT, command.stdin(std::process::Stdio::null()).kill_on_drop(true).output()).await.ok()?.ok()?;
    output.status.success().then(|| parse(&String::from_utf8_lossy(&output.stdout), index_of))?
}

fn index_of(name: &str) -> u32 {
    CString::new(name).map_or(0, |name| unsafe { libc::if_nametoindex(name.as_ptr()) })
}

/// 先是一行列名，之后每个进程一行，下面是它的各条连接。
fn parse(text: &str, index_of: impl Fn(&str) -> u32) -> Option<Vec<Flow>> {
    let mut lines = text.lines();
    let names: Vec<&str> = lines.next()?.split(',').collect();
    let column = |name: &str| names.iter().position(|n| *n == name);
    let (iface, state) = (column("interface")?, column("state")?);
    let (bytes_in, bytes_out, rtt) = (column("bytes_in")?, column("bytes_out")?, column("rtt_avg")?);
    let mut inbound = None;
    let mut out = vec![];
    for line in lines {
        let fields: Vec<&str> = line.split(',').collect();
        let field = |at: usize| fields.get(at).copied().unwrap_or_default();
        let Some(pair) = field(0).strip_prefix("tcp4 ").or_else(|| field(0).strip_prefix("tcp6 ")) else {
            inbound = match field(0).rsplit_once('.') {
                Some((DAEMON, pid)) => Some(pid.parse().ok()?),
                _ => None,
            };
            continue;
        };
        if field(state) != "Established" {
            continue;
        }
        let (here, there) = pair.split_once("<->")?;
        let (remote, port) = endpoint(there)?;
        let flow = ScreenFlow { host: endpoint(here)?.into(), viewer: (remote, port).into() };
        let bytes = |at| field(at).parse::<u64>().unwrap_or(0);
        out.push(Flow {
            flow,
            inbound,
            remote,
            ifindex: index_of(field(iface)),
            bytes: bytes(bytes_in).saturating_add(bytes(bytes_out)),
            micros: micros(field(rtt)),
        });
    }
    Some(out)
}

/// 形如 `16.53 ms`。
fn micros(text: &str) -> Option<u64> {
    let ms: f64 = text.strip_suffix(" ms")?.parse().ok()?;
    (ms > 0.0).then_some((ms * 1000.0) as u64)
}

/// `nettop` 写的地址：`192.0.2.1:5900` 或 `fe80::1%en0.5900`。
pub(crate) fn endpoint(text: &str) -> Option<(IpAddr, u16)> {
    let v6 = text.matches(':').count() > 1;
    let (ip, port) = text.rsplit_once(if v6 && !text.contains(']') { '.' } else { ':' })?;
    let ip: IpAddr = ip.trim_matches(['[', ']']).split('%').next()?.parse().ok()?;
    Some((ip.to_canonical(), port.parse().ok()?))
}

/// 与系统的 `ping` 相同，不需要权限，也不会在对方那边多出一条屏幕共享连接。对方不回应时为空。
async fn ping(addr: IpAddr, ifindex: u32) -> Option<u64> {
    let (socket, v6) = (icmp(addr, ifindex).ok()?, addr.is_ipv6());
    let mut times = vec![];
    for _ in 0..PINGS {
        let Some(time) = echo(&socket, v6).await else { break };
        times.push(time.as_micros() as u64);
    }
    times.sort_unstable();
    times.get(times.len() / 2).copied()
}

fn icmp(addr: IpAddr, ifindex: u32) -> std::io::Result<UdpSocket> {
    let index = NonZeroU32::new(ifindex);
    let to: SocketAddr = match addr {
        IpAddr::V6(v6) => SocketAddrV6::new(v6, 0, 0, if is_link_local_v6(&addr) { ifindex } else { 0 }).into(),
        v4 => (v4, 0).into(),
    };
    let protocol = if addr.is_ipv6() { Protocol::ICMPV6 } else { Protocol::ICMPV4 };
    let socket = Socket::new(Domain::for_address(to), Type::DGRAM, Some(protocol))?;
    if addr.is_ipv6() {
        socket.bind_device_by_index_v6(index)?
    } else {
        socket.bind_device_by_index_v4(index)?
    }
    socket.connect(&SockAddr::from(to))?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

async fn echo(socket: &UdpSocket, v6: bool) -> Option<Duration> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // 同时会有几条在途，靠这八个字节认出自己的那一条。
    let token = (u64::from(std::process::id()) << 32 | u64::from(NEXT.fetch_add(1, Ordering::Relaxed))).to_be_bytes();
    let (ask, answer) = if v6 { (128, 129) } else { (8, 0) };
    let mut packet = [0u8; 16];
    packet[0] = ask;
    packet[4..8].copy_from_slice(&token[4..]);
    packet[8..].copy_from_slice(&token);
    if !v6 {
        let sum = checksum(&packet);
        packet[2..4].copy_from_slice(&sum.to_be_bytes());
    }
    let start = Instant::now();
    socket.send(&packet).await.ok()?;
    timeout(PING_LIMIT, async {
        let mut raw = [0u8; 256];
        loop {
            let len = socket.recv(&mut raw).await.ok()?;
            if reply(raw.get(..len)?, v6).is_some_and(|m| m[0] == answer && m[8..16] == token) {
                return Some(start.elapsed());
            }
        }
    })
    .await
    .ok()?
}

/// IPv4 的回应前面带着 IP 头。
fn reply(raw: &[u8], v6: bool) -> Option<&[u8]> {
    let skip = if !v6 && raw.first()? >> 4 == 4 { usize::from(raw[0] & 0xf) * 4 } else { 0 };
    raw.get(skip..).filter(|m| m.len() >= 16)
}

fn checksum(packet: &[u8]) -> u16 {
    let mut sum: u32 = packet.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))).sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    const TEXT: &str = "\
,interface,state,bytes_in,bytes_out,rtt_avg,
screensharingd.64750,,,2100,5000000,,
tcp6 *.5900<->*.*,,Listen,,,,
tcp4 192.0.2.10:5900<->192.0.2.24:51000,en0,Established,2000,4900000,45.60 ms,
tcp4 192.0.2.10:5900<->192.0.2.24:51001,en0,Established,90000,10,45.60 ms,
tcp4 192.0.2.10:5900<->192.0.2.31:51002,en0,Established,12,12,1.00 ms,
tcp4 192.0.2.10:5900<->192.0.2.32:51003,en0,TimeWait,90000,90000,1.00 ms,
tcp6 fe80::1%en6.5900<->fe80::2%en6.51004,en6,Established,1000,99000,,
Screen Sharing.901,,,70000,70000,,
tcp4 192.0.2.10:52000<->192.0.2.40:5900,en0,Established,70000,70000,12.00 ms,
";

    fn sample() -> Vec<Flow> {
        parse(TEXT, |name| if name == "en6" { 6 } else { 4 }).unwrap()
    }

    #[test]
    fn only_real_viewers_count() {
        // 测线路和已经断开的不算，同一台的几条连接算一次，自己去控制别人的不算。
        let want = [Viewer { remote: ip("192.0.2.24"), ifindex: 4 }, Viewer { remote: ip("fe80::2"), ifindex: 6 }];
        assert_eq!(sample()[0].inbound, Some(64750));
        assert_eq!(sample()[0].flow.viewer.port(), 51000);
        assert_eq!(viewers(&sample()), want);
    }

    #[test]
    fn round_trips_come_with_the_connection() {
        let of = |addr: &str| sample().into_iter().find(|f| f.remote == ip(addr)).unwrap().micros;
        assert_eq!((of("192.0.2.40"), of("192.0.2.24"), of("fe80::2")), (Some(12_000), Some(45_600), None));
    }

    #[test]
    fn unexpected_output_is_a_failure_not_an_empty_list() {
        for text in ["", "usage: nettop", ",interface,state,\n"] {
            assert_eq!(parse(text, |_| 0), None, "{text}");
        }
    }

    #[test]
    fn addresses_are_read_in_both_families() {
        assert_eq!(endpoint("192.0.2.1:5900"), Some((ip("192.0.2.1"), 5900)));
        assert_eq!(endpoint("fe80::1%en0.5900"), Some((ip("fe80::1"), 5900)));
        assert_eq!(endpoint("::ffff:192.0.2.1.5900"), Some((ip("192.0.2.1"), 5900)));
        assert_eq!(endpoint("[2001:db8::1]:5900"), Some((ip("2001:db8::1"), 5900)));
        assert_eq!((endpoint("*:*"), endpoint("*.*")), (None, None));
    }

    /// 用真实的系统工具读自己的连接，核对列名和格式没有变。
    #[tokio::test]
    async fn reads_a_real_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut server = listener.accept().unwrap().0;
        client.write_all(&[1; 20_000]).unwrap();
        server.read_exact(&mut [0; 20_000]).unwrap();
        let flows = flows(&[std::process::id() as i32]).await.expect("能读到");
        let mine: Vec<_> = flows.iter().filter(|f| f.remote.is_loopback() && f.bytes >= 20_000).collect();
        assert!(!mine.is_empty() && mine.iter().all(|f| f.inbound.is_none() && f.ifindex != 0), "{flows:?}");
    }

    #[tokio::test]
    async fn pings_without_privileges() {
        let lo = index_of("lo0");
        for addr in ["127.0.0.1", "::1"] {
            let micros = ping(ip(addr), lo).await.unwrap_or_else(|| panic!("{addr} 没有回应"));
            assert!(micros < 200_000, "{addr}: {micros}");
        }
    }

    #[test]
    fn sees_processes_of_other_users() {
        // 屏幕共享服务也以 root 运行。
        assert!(running("launchd") && !running("vncue-no-such"));
    }

    #[test]
    fn checks_sums_like_the_system() {
        // RFC 1071 的例子。
        assert_eq!(checksum(&[0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7]), !0xddf2);
    }
}
