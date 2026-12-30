//! 观察屏幕共享应用已建立的连接。只读当前用户自己进程的端点，不读内容。

use crate::{net, open};
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use vncue_core::engine::Seen;
use vncue_core::model::Service;
use vncue_core::tunnel_wire::ScreenFlow;

const PROC_PIDFDSOCKETINFO: i32 = 3;
const PROX_FDTYPE_SOCKET: u32 = 2;
const SOCKINFO_TCP: i32 = 2;
const TCP_LISTEN: i32 = 1;
const TCP_ESTABLISHED: i32 = 4;
const INI_IPV4: u8 = 0x1;

/// `<sys/proc_info.h>` 中 `struct socket_fdinfo` 的大小与所需字段的偏移。
/// 系统返回的长度不等于 `SIZE` 时一律放弃读取。
mod layout {
    pub const SIZE: usize = 792;
    pub const KIND: usize = 256;
    pub const REMOTE_PORT: usize = 264;
    pub const LOCAL_PORT: usize = 268;
    pub const VERSION: usize = 288;
    pub const REMOTE_ADDR: usize = 296;
    pub const LOCAL_ADDR: usize = 312;
    pub const TCP_STATE: usize = 344;
}

/// 当前屏幕共享应用是否在运行，以及它正在连接的地址。
pub fn observe() -> Option<(Vec<Seen>, bool)> {
    sample().map(|s| (s.seen, s.app_running))
}

pub struct Sample {
    pub seen: Vec<Seen>,
    pub app_running: bool,
    pub flow: Option<ScreenFlow>,
    pub owner: Option<i32>,
    pub foreground: Option<i32>,
}

pub fn sample() -> Option<Sample> {
    let pids = open::running_pids(Service::Screen);
    let mut seen = vec![];
    let mut owner = None;
    let mut flow = None;
    for pid in &pids {
        for socket in try_sockets(*pid)? {
            if let Some(target) = endpoint(&socket) {
                owner = Some(*pid);
                flow = Some(ScreenFlow {
                    viewer: (socket.ip(layout::LOCAL_ADDR), socket.port(layout::LOCAL_PORT)).into(),
                    host: (target.remote, target.port).into(),
                });
                seen.push(target);
            }
        }
    }
    if seen.len() != 1 {
        owner = None;
        flow = None;
    }
    Some(Sample { seen, app_running: !pids.is_empty(), flow, owner, foreground: open::foreground_screen() })
}

pub(crate) fn sockets(pid: i32) -> Vec<Raw> {
    try_sockets(pid).unwrap_or_default()
}

/// 读取失败不能证明用户关闭了窗口。
fn try_sockets(pid: i32) -> Option<Vec<Raw>> {
    let unit = size_of::<libc::proc_fdinfo>() as i32;
    let bytes = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if bytes <= 0 {
        return None;
    }
    // 两次调用之间可能新增描述符，留些余量。
    let mut fds: Vec<libc::proc_fdinfo> = Vec::with_capacity((bytes / unit) as usize + 32);
    let bytes = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), fds.capacity() as i32 * unit) };
    if bytes <= 0 {
        return None;
    }
    unsafe { fds.set_len((bytes / unit) as usize) };
    let mut sockets = vec![];
    for fd in fds.iter().filter(|fd| fd.proc_fdtype == PROX_FDTYPE_SOCKET) {
        let raw = read(pid, fd.proc_fd)?;
        if raw.int(layout::KIND) == SOCKINFO_TCP {
            sockets.push(raw);
        }
    }
    Some(sockets)
}

pub(crate) struct Raw([u8; layout::SIZE]);

impl Raw {
    fn int(&self, at: usize) -> i32 {
        i32::from_ne_bytes(self.0[at..at + 4].try_into().expect("四个字节"))
    }

    fn port(&self, at: usize) -> u16 {
        u16::from_be(self.int(at) as u16)
    }

    fn ip(&self, at: usize) -> IpAddr {
        to_ip(self.0[at..at + 16].try_into().expect("十六个字节"), self.0[layout::VERSION] & INI_IPV4 != 0)
    }

    /// 正在监听的地址和端口。
    pub(crate) fn listening(&self) -> Option<(IpAddr, u16)> {
        (self.int(layout::TCP_STATE) == TCP_LISTEN).then(|| (self.ip(layout::LOCAL_ADDR), self.port(layout::LOCAL_PORT)))
    }
}

fn read(pid: i32, fd: i32) -> Option<Raw> {
    let mut raw = [0u8; layout::SIZE];
    let got = unsafe { libc::proc_pidfdinfo(pid, fd, PROC_PIDFDSOCKETINFO, raw.as_mut_ptr().cast(), raw.len() as i32) };
    (got == raw.len() as i32).then_some(Raw(raw))
}

fn endpoint(raw: &Raw) -> Option<Seen> {
    if raw.int(layout::TCP_STATE) != TCP_ESTABLISHED {
        return None;
    }
    let ifindex = net::index_of(raw.ip(layout::LOCAL_ADDR)).unwrap_or(0);
    Some(Seen { service: Service::Screen, remote: raw.ip(layout::REMOTE_ADDR), port: raw.port(layout::REMOTE_PORT), ifindex })
}

fn to_ip(raw: [u8; 16], v4: bool) -> IpAddr {
    if v4 {
        return Ipv4Addr::new(raw[12], raw[13], raw[14], raw[15]).into();
    }
    let mut raw = raw;
    if raw[0] == 0xfe && raw[1] & 0xc0 == 0x80 {
        raw[2] = 0;
        raw[3] = 0;
    }
    Ipv6Addr::from(raw).to_canonical()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn reads_real_endpoints() {
        for bind in ["127.0.0.1:0", "[::1]:0"] {
            let listener = TcpListener::bind(bind).unwrap();
            let server = listener.local_addr().unwrap();
            let _client = TcpStream::connect(server).unwrap();
            let seen: Vec<_> = try_sockets(std::process::id() as i32).unwrap().iter().filter_map(endpoint).collect();
            assert!(seen.iter().any(|s| s.remote == server.ip() && s.port == server.port()), "{bind}: {seen:?}");
        }
    }
}
