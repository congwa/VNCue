//! 仅在查看诊断时取两次系统 UDP 计数，不读取载荷，也不据此改变连接。
use crate::{net, sessions};
use std::{collections::BTreeMap, net::IpAddr, time::Duration};
use tokio::{process::Command, time::timeout};
use vncue_core::{engine::Spot, view::MediaActivity};

type Counts = BTreeMap<(IpAddr, u16, u32), (u64, u64)>;

fn endpoint(s: &str) -> Option<(IpAddr, u16)> {
    let (ip, port) = s.rsplit_once(':')?;
    Some((ip.trim_matches(['[', ']']).split('%').next()?.parse().ok()?, port.parse().ok()?))
}

/// nettop 每轮先给进程总计，下面才是各端点。只读匹配行，不累加总计。
fn parse(text: &str, remote: IpAddr) -> Option<[Counts; 2]> {
    let mut samples = Vec::new();
    let mut pid = None;
    for line in text.lines() {
        let mut fields = line.split(',');
        let label = fields.next()?;
        if label.is_empty() {
            if fields.next() != Some("bytes_in") || fields.next() != Some("bytes_out") {
                return None;
            }
            samples.push(Counts::new());
            pid = None;
            continue;
        }
        let Some(address) = label.strip_prefix("udp4 ").or_else(|| label.strip_prefix("udp6 ")) else {
            pid = label.strip_prefix("avconferenced.").and_then(|s| s.parse::<u32>().ok());
            continue;
        };
        let Some(process) = pid else {
            continue;
        };
        let Some((a, b)) = address.split_once("<->") else {
            continue;
        };
        let (Some((local, our_port)), Some((peer, port))) = (endpoint(a), endpoint(b)) else {
            continue;
        };
        if peer != remote || port != our_port || !(5900..=5902).contains(&port) {
            continue;
        }
        let amounts = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        if samples.last_mut()?.insert((local, port, process), amounts).is_some() {
            return None;
        }
    }
    samples.try_into().ok()
}

fn delta(before: &Counts, after: &Counts, local: IpAddr) -> Option<(Vec<u16>, u32, u32)> {
    let mut ports = vec![];
    let (mut rx, mut tx) = (0u64, 0u64);
    for (key, (r, t)) in after {
        if key.0 != local {
            continue;
        }
        let Some((prev_r, prev_t)) = before.get(key) else {
            continue;
        };
        let (Some(dr), Some(dt)) = (r.checked_sub(*prev_r), t.checked_sub(*prev_t)) else {
            continue;
        };
        if dr != 0 || dt != 0 {
            ports.push(key.1);
            rx = rx.saturating_add(dr);
            tx = tx.saturating_add(dt);
        }
    }
    (rx > 0 && tx > 0).then_some((ports, rx.try_into().ok()?, tx.try_into().ok()?))
}

pub async fn sample(spot: &Spot) -> Option<MediaActivity> {
    let output = timeout(
        Duration::from_millis(2500),
        Command::new("/usr/bin/nettop")
            .args(["-m", "udp", "-p", "avconferenced", "-L", "2", "-s", "1", "-J", "bytes_in,bytes_out", "-n"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let [before, after] = parse(&String::from_utf8_lossy(&output.stdout), spot.addr)?;
    let (seen, _) = sessions::observe()?;
    if !seen.iter().any(|s| s.remote == spot.addr && s.ifindex == spot.ifindex) {
        return None;
    }
    let iface = net::snapshot().into_iter().find(|i| i.index == spot.ifindex && i.usable())?;
    for local in iface.addrs {
        if let Some((ports, received, sent)) = delta(&before, &after, local) {
            return Some(MediaActivity {
                local: local.to_string(),
                remote: spot.addr.to_string(),
                iface: iface.name,
                ports,
                received,
                sent,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_matching_peer_socket_and_two_directions() {
        let peer = "10.0.0.2".parse().unwrap();
        let here = "10.0.0.1".parse().unwrap();
        let row =
            |rx, tx, pid| format!(",bytes_in,bytes_out,\navconferenced.{pid},200,25,\nudp4 10.0.0.1:5901<->10.0.0.2:5901,{rx},{tx},\n");
        let before = row(1, 2, 10);
        let collect = |second: String, remote| {
            let [a, b] = parse(&(before.clone() + &second), remote)?;
            delta(&a, &b, here)
        };
        assert_eq!(collect(row(100, 4, 10), peer), Some((vec![5901], 99, 2)));
        assert_eq!(collect(row(100, 4, 10), here), None);
        for text in [
            row(1, 4, 10),
            row(99, 2, 10),
            row(0, 9, 10),
            row(4, 9, 11),
            row(4, 9, 10).replace("avconferenced", "other"),
            row(9, 9, 10).replace("5901", "5903"),
            String::new(),
        ] {
            assert_eq!(collect(text, peer), None);
        }
    }
}
