//! 开发用：打印本机接口、发现到的服务和各适配器的读数。不写入任何设置。
//!
//! `cargo run -p vncue-macos --example inspect`

use std::sync::mpsc;
use std::time::{Duration, Instant};
use vncue_core::engine::Event;
use vncue_core::model::{Path, Service};
use vncue_macos::{dnssd, keyscan, login, net, power, probe, sessions, tailscale};

fn main() {
    for i in net::snapshot() {
        println!("{:<8} #{:<3} {:?} active={} {:?}", i.name, i.index, i.link, i.active, i.addrs);
    }
    println!("本机名 {}  锁屏 {}  登录项 {:?}", net::local_host(), power::locked(), login::state());
    println!("屏幕共享 {:?}", sessions::observe());

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("运行时");
    println!("Tailscale {:?}", runtime.block_on(tailscale::state()));

    let (tx, rx) = mpsc::channel();
    let discovery = dnssd::Discovery::new(move |e| {
        let _ = tx.send(e);
    });
    discovery.browse();
    discovery.watch_host(net::local_host());
    let end = Instant::now() + Duration::from_secs(3);
    let mut records = vec![];
    while let Ok(event) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        println!("{event:?}");
        if let Event::Found { record } = event {
            records.push(record);
        }
    }
    let ifaces = net::snapshot();
    for r in &records {
        for addr in &r.addrs {
            let Some(iface) = ifaces.iter().find(|i| i.index == r.key.ifindex) else { continue };
            let path = Path { service: r.key.service, link: iface.link, ifindex: iface.index, addr: *addr, port: r.port };
            println!("探测 {:?} {addr} → {:?}", path.service, runtime.block_on(probe::probe(&path, true)));
        }
        if r.key.service == Service::Ssh
            && let Some(addr) = r.addrs.iter().find(|a| a.is_ipv4())
        {
            println!("指纹 {:?}", runtime.block_on(keyscan::fingerprint(*addr, r.key.ifindex, r.port)));
        }
    }
    discovery.stop();
}
