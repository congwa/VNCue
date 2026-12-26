//! 单次可达性检查：绑定接口、限时、核对系统路由，必要时读取协议欢迎信息。

use crate::net;
use socket2::{Domain, Protocol, Socket, Type};
use std::io::ErrorKind;
use std::net::{SocketAddr, SocketAddrV6};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::net::TcpSocket;
use tokio::time::timeout;
use vncue_core::model::{Outcome, Path, ProbeError, Service, is_link_local_v6};

const LIMIT: Duration = Duration::from_millis(1_500);

pub async fn probe(path: &Path, verify: bool) -> Outcome {
    match run(path, verify).await {
        Ok(elapsed) => Outcome::Ok { micros: elapsed.as_micros() as u64 },
        Err(error) => Outcome::Err(error),
    }
}

async fn run(path: &Path, verify: bool) -> Result<Duration, ProbeError> {
    // 带作用域的地址自带接口，其余地址要确认系统应用也会走同一接口。
    let scoped = is_link_local_v6(&path.addr);
    if !scoped && !net::route_matches(path.addr, path.ifindex) {
        return Err(ProbeError::RouteMismatch);
    }
    let addr: SocketAddr = match path.addr {
        std::net::IpAddr::V6(v6) => SocketAddrV6::new(v6, path.port, 0, if scoped { path.ifindex } else { 0 }).into(),
        v4 => (v4, path.port).into(),
    };
    let socket = bound(addr, path.ifindex).map_err(|e| classify(&e))?;
    let start = Instant::now();
    let mut stream = timeout(LIMIT, socket.connect(addr)).await.map_err(|_| ProbeError::Timeout)?.map_err(|e| classify(&e))?;
    let elapsed = start.elapsed();
    let banner: &[u8] = match path.service {
        Service::Screen => b"RFB ",
        Service::Ssh => b"SSH-",
        Service::Files => return Ok(elapsed),
    };
    if verify {
        let mut got = [0u8; 4];
        timeout(LIMIT, stream.read_exact(&mut got)).await.map_err(|_| ProbeError::Timeout)?.map_err(|e| match e.kind() {
            ErrorKind::UnexpectedEof => ProbeError::WrongService,
            _ => classify(&e),
        })?;
        if got != banner {
            return Err(ProbeError::WrongService);
        }
    }
    Ok(elapsed)
}

fn bound(addr: SocketAddr, ifindex: u32) -> std::io::Result<TcpSocket> {
    let socket = Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))?;
    let index = NonZeroU32::new(ifindex);
    match addr {
        SocketAddr::V4(_) => socket.bind_device_by_index_v4(index)?,
        SocketAddr::V6(_) => socket.bind_device_by_index_v6(index)?,
    }
    socket.set_nonblocking(true)?;
    Ok(TcpSocket::from_std_stream(socket.into()))
}

fn classify(e: &std::io::Error) -> ProbeError {
    match e.raw_os_error() {
        Some(libc::ECONNREFUSED) => ProbeError::Refused,
        Some(libc::ETIMEDOUT) => ProbeError::Timeout,
        Some(libc::EADDRNOTAVAIL) => ProbeError::NoAddress,
        Some(libc::EPERM | libc::EACCES) => ProbeError::Denied,
        _ => ProbeError::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;
    use vncue_core::model::Link;

    /// 用本机自己的局域网地址做一次真实的连接。
    async fn against(banner: &'static [u8], service: Service, verify: bool) -> Option<Outcome> {
        let iface = net::snapshot().into_iter().find(|i| i.active && i.addrs.iter().any(|a| a.is_ipv4()))?;
        let addr = *iface.addrs.iter().find(|a| a.is_ipv4())?;
        let listener = TcpListener::bind((addr, 0)).await.ok()?;
        let port = listener.local_addr().ok()?.port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let _ = s.write_all(banner).await;
            }
        });
        let path = Path { service, link: Link::Other, ifindex: iface.index, addr, port };
        Some(probe(&path, verify).await)
    }

    #[tokio::test]
    async fn banners_are_checked_only_when_verifying() {
        // 没有网络的机器上没有可用地址，跳过。
        let Some(ok) = against(b"RFB 003.889\n", Service::Screen, true).await else { return };
        if ok == Outcome::Err(ProbeError::RouteMismatch) {
            // 本机地址的路由走 lo0，绑定真实接口时不可达，属于预期。
            return;
        }
        assert!(matches!(ok, Outcome::Ok { .. }), "{ok:?}");
        let wrong = against(b"HTTP/1.1 400\r\n", Service::Screen, true).await.unwrap();
        assert_eq!(wrong, Outcome::Err(ProbeError::WrongService));
        assert!(matches!(against(b"HTTP", Service::Screen, false).await.unwrap(), Outcome::Ok { .. }));
    }
}
