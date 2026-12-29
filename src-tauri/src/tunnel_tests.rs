//! 端到端：两台各有完整的状态机，中间是真正的 ssh、临时 sshd 和 `vncue`。
//! 全部放在临时目录，不碰用户的 `~/.ssh`。

use super::*;
use crate::courier::{Courier, Stage, Status};
use crate::pairing::{Mine, Pairing, Pairings, Terminal};
use std::path::PathBuf;
use std::process::{Child, Command as Run, Stdio};
use std::sync::OnceLock;
use tokio::net::UnixListener;
use vncue_core::command::{Command, Source, TunnelCommand};
use vncue_core::engine::{Effect, Engine, Event};
use vncue_core::ipc::{Action, PROTOCOL, Reply, Request, Response};
use vncue_core::model::{Iface, Link, Millis, Outcome, Record, RecordKey, Service};
use vncue_core::parcel::{Ready, Trouble};
use vncue_core::prefs::{Device, Prefs};
use vncue_core::tunnel::{TunnelProblem, TunnelState};
use vncue_core::view::{DeviceView, LocalPort, LocalServices, PairError, PairStep};
use vncue_macos::keyscan;
use vncue_macos::pair_ssh::{Login, Places};

/// 真正的命令行程序。不在本 crate 里，先构建一次。
fn cli() -> &'static FsPath {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let out = Run::new(env!("CARGO"))
            .args(["build", "-q", "-p", "vncue-cli", "--offline", "--message-format=json"])
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let found = text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
        found.filter_map(|v| Some(PathBuf::from(v.get("executable")?.as_str()?))).next_back().expect("没有构建出 vncue")
    })
}

fn quiet(program: &str) -> Run {
    let mut c = Run::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

fn new_key(file: &FsPath) -> String {
    assert!(quiet("/usr/bin/ssh-keygen").args(["-t", "ed25519", "-N", "", "-C", "", "-f"]).arg(file).status().unwrap().success());
    std::fs::read_to_string(file.with_extension("pub")).unwrap().trim().to_owned()
}

/// 签过名的最小应用，里面是真正的 `vncue`。
fn make_app(at: &FsPath) {
    let mac_os = at.join("VNCue.app/Contents/MacOS");
    std::fs::create_dir_all(&mac_os).unwrap();
    std::fs::copy(cli(), mac_os.join("vncue")).unwrap();
    let plist = "<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>vncue</string>\
                 <key>CFBundleIdentifier</key><string>test.vncue</string></dict></plist>";
    std::fs::write(at.join("VNCue.app/Contents/Info.plist"), plist).unwrap();
    assert!(quiet("/usr/bin/codesign").args(["-f", "-s", "-"]).arg(at.join("VNCue.app")).status().unwrap().success());
}

enum Ask {
    Event(Event),
    Command(Command),
    Look(oneshot::Sender<(DeviceView, Vec<String>)>),
    Skip(Millis),
}

struct Mac {
    dir: PathBuf,
    ask: mpsc::UnboundedSender<Ask>,
    tunnels: Tunnels,
    courier: Courier,
    /// 最近一次保存的偏好。
    saved: Arc<Mutex<Prefs>>,
    task: AbortHandle,
    servers: Vec<AbortHandle>,
    sshd: Option<Child>,
    port: u16,
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.task.abort();
        self.servers.iter().for_each(AbortHandle::abort);
        if let Some(mut c) = self.sshd.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

impl Mac {
    /// `peer` 是对方 sshd 的端口，为空表示对方没有打开远程登录。
    async fn new(name: &str, id: char, peer: Option<(u16, PathBuf)>, mine: Option<(u16, &str)>) -> Self {
        let dir = std::env::temp_dir().join(format!("vt-{name}-{}", &crate::pairing::random_id()[..8]));
        std::fs::create_dir_all(dir.join("apps")).unwrap();
        let machine = id.to_string().repeat(32);
        let mut prefs = Prefs { machine: machine.clone(), ..Default::default() };
        if peer.is_some() {
            prefs.next_id = 2;
            prefs.devices.push(Device { id: "d1".into(), name: "Other".into(), hosts: vec!["other.local".into()], ..Default::default() });
        }
        let (ask, mut inbox) = mpsc::unbounded_channel();
        let send: Arc<dyn Fn(TunnelEvent) + Send + Sync> = {
            let ask = ask.clone();
            Arc::new(move |event| drop(ask.send(Ask::Event(Event::Tunnel { event }))))
        };
        let program = dir.join("apps/VNCue.app/Contents/MacOS/vncue");
        let keys = TunnelKeys::with_host_key(&dir, dir.join("host.pub"));
        let grants = AuthorizedKeys::new(dir.join(".ssh/authorized_keys"), program);
        let me = Me { machine: machine.clone(), version: "test".into() };
        let tunnels = {
            let send = send.clone();
            Tunnels::new(me, keys.clone(), grants.clone(), Inbox::new(dir.join("Downloads")), move |e| send(e))
        };
        let options = ["-F", "/dev/null", "-o", "IdentityAgent=none", "-o", "IdentitiesOnly=yes", "-o"].map(str::to_owned);
        let files = [
            format!("IdentityFile={}", dir.join("user").display()),
            "-o".into(),
            format!("UserKnownHostsFile={}", dir.join("known").display()),
            "-o".into(),
            "GlobalKnownHostsFile=/dev/null".into(),
        ];
        let pairing = Pairing {
            mine: Mine { machine, name: format!("Mac {name}"), host: format!("{name}.local"), user: crate::pairing::user() },
            keys,
            grants,
            send,
            app: Some(dir.join("apps/VNCue.app")),
            places: peer.as_ref().map_or_else(Places::default, |(_, dir)| Places {
                shared: dir.join("locked").display().to_string(),
                personal: dir.join("apps").display().to_string(),
            }),
            options: options.into_iter().chain(files).collect(),
        };
        let mut servers = vec![];
        let sshd = mine.map(|(port, extra)| {
            new_key(&dir.join("host"));
            let child = quiet("/usr/sbin/sshd")
                .args(["-D", "-f", "/dev/null", "-o", "ListenAddress=127.0.0.1", "-o", "PidFile=none", "-o", "StrictModes=no"])
                .args(["-o", "UsePAM=no", "-o", &format!("SetEnv=VNCUE_HOME={}", dir.display()), "-p", &port.to_string()])
                .args([
                    "-o",
                    &format!("AuthorizedKeysFile={}{extra} {}", dir.join(".ssh/authorized_keys").display(), dir.join("login").display()),
                ])
                .arg("-h")
                .arg(dir.join("host"))
                .spawn()
                .unwrap();
            for _ in 0..200 {
                if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            (child, port)
        });
        let agents = UnixListener::bind(dir.join("vncue-tunnel.sock")).unwrap();
        let t = tunnels.clone();
        servers.push(
            tokio::spawn(async move {
                while let Ok((stream, _)) = agents.accept().await {
                    let t = t.clone();
                    tokio::spawn(async move { t.incoming(stream).await });
                }
            })
            .abort_handle(),
        );
        let commands = UnixListener::bind(dir.join("vncue.sock")).unwrap();
        let p = pairing.clone();
        servers.push(
            tokio::spawn(async move {
                while let Ok((stream, _)) = commands.accept().await {
                    let mut stream = BufReader::new(stream);
                    let Ok(line) = read_line(&mut stream).await else { continue };
                    let request: Request = serde_json::from_str(&line).unwrap();
                    let Action::Pair { card } = request.action else { continue };
                    let reply = match p.answer(*card) {
                        Some(card) => Reply::Paired { card: Box::new(card) },
                        None => Reply::Error { code: vncue_core::ipc::ErrorCode::Failed, message: String::new() },
                    };
                    let _ = write_line(&mut stream, &Response { protocol: PROTOCOL, id: request.id, reply }).await;
                }
            })
            .abort_handle(),
        );
        let courier = {
            let ask = ask.clone();
            Courier::new(tunnels.clone(), move |now| drop(ask.send(Ask::Event(Event::Tunnel { event: TunnelEvent::Sending { now } }))))
        };
        let post = courier.clone();
        let saved: Arc<Mutex<Prefs>> = Arc::default();
        let keep = saved.clone();
        let mut engine = Engine::new(
            prefs,
            &format!("{name}.local"),
            Box::new(move |p| {
                *keep.lock().unwrap() = p.clone();
                true
            }),
        );
        engine.start(1_000);
        let began = Instant::now();
        let (t, work, d) = (tunnels.clone(), pairing.clone(), dir.clone());
        let back = ask.clone();
        let task = tokio::spawn(async move {
            let mut pairings = Pairings::default();
            let mut skipped = 1_000;
            loop {
                let now = skipped + began.elapsed().as_millis() as Millis;
                for effect in engine.take_effects() {
                    match effect {
                        Effect::Probe { path, generation, verify } => {
                            let outcome = Outcome::Ok { micros: 500 };
                            let _ = back.send(Ask::Event(Event::Probed { path, generation, verify, outcome }));
                        }
                        // 状态机眼里是普通的局域网地址，实际连到本机的临时 sshd。
                        Effect::Tunnel(TunnelEffect::Dial { conn, path, tunnel }) => {
                            let path = Path { addr: Ipv4Addr::LOCALHOST.into(), ifindex: 0, ..path };
                            t.execute(TunnelEffect::Dial { conn, path, tunnel });
                        }
                        Effect::Tunnel(TunnelEffect::Pair { device, path, host, user, fingerprint }) => {
                            let login = Login { host, addr: Ipv4Addr::LOCALHOST.into(), ifindex: 0, port: path.port, user, fingerprint };
                            let ready = d.join("later");
                            // 用户在终端里登录：换成对方认可的密钥再运行脚本。
                            let terminal: Terminal = Arc::new(move |script| {
                                if ready.exists() {
                                    std::fs::rename(&ready, ready.with_file_name("user")).unwrap();
                                }
                                let mut shell = quiet("/bin/sh").arg(script).env("TERM", "dumb").spawn().unwrap();
                                std::thread::spawn(move || shell.wait());
                            });
                            pairings.start(work.clone(), device, login, "it's a note".into(), terminal);
                        }
                        Effect::Tunnel(TunnelEffect::PairInstall { device }) => pairings.install(&device),
                        Effect::Tunnel(TunnelEffect::PairCancel { device }) => pairings.cancel(&device),
                        Effect::Tunnel(TunnelEffect::Find { device, host, spot, port, proof }) => {
                            let back = back.clone();
                            tokio::spawn(async move {
                                let (same, fingerprint) = keyscan::holds(Ipv4Addr::LOCALHOST.into(), 0, port, &proof).await;
                                let event = TunnelEvent::Checked { device, host, spot, same, fingerprint };
                                let _ = back.send(Ask::Event(Event::Tunnel { event }));
                            });
                        }
                        Effect::Tunnel(other) => t.execute(other),
                        _ => {}
                    }
                }
                post.aim(vncue_core::text::Lang::Zh, engine.targets(&engine.snapshot(now)));
                let wait = engine.next_wake().map_or(3_600_000, |at| at.saturating_sub(now).max(1));
                let got = timeout(Duration::from_millis(wait), inbox.recv()).await;
                let now = skipped + began.elapsed().as_millis() as Millis;
                match got {
                    Ok(None) => return,
                    Ok(Some(Ask::Event(e))) => engine.handle(e, now),
                    Ok(Some(Ask::Command(c))) => drop(engine.command(Source::Window, c, now).unwrap()),
                    Ok(Some(Ask::Look(tx))) => {
                        if let Some(d) = engine.snapshot(now).devices.into_iter().next() {
                            let _ = tx.send((d, engine.pairs()));
                        }
                    }
                    Ok(Some(Ask::Skip(ms))) => {
                        skipped += ms;
                        engine.handle(Event::Tick, now + ms);
                    }
                    Err(_) => engine.handle(Event::Tick, now),
                }
            }
        })
        .abort_handle();
        let mac =
            Self { dir, ask, tunnels, courier, saved, task, servers, port: sshd.as_ref().map_or(0, |s| s.1), sshd: sshd.map(|s| s.0) };
        if let Some((port, _)) = peer {
            mac.event(Event::Ifaces { ifaces: vec![lan()] });
            mac.event(Event::Found { record: record(port) });
        }
        let local = LocalServices { login: mac.sshd.is_some(), ..Default::default() };
        mac.event(Event::Tunnel { event: TunnelEvent::Local { local } });
        mac
    }

    fn event(&self, event: Event) {
        self.ask.send(Ask::Event(event)).ok().unwrap();
    }

    fn run(&self, action: TunnelCommand) {
        self.ask.send(Ask::Command(Command::Tunnel { action })).ok().unwrap();
    }

    async fn look(&self) -> Option<(DeviceView, Vec<String>)> {
        let (tx, rx) = oneshot::channel();
        self.ask.send(Ask::Look(tx)).ok()?;
        rx.await.ok()
    }

    async fn until(&self, what: &str, check: impl Fn(&DeviceView) -> bool) -> DeviceView {
        let end = Instant::now() + Duration::from_secs(20);
        let mut last = None;
        while Instant::now() < end {
            if let Some((d, _)) = self.look().await {
                if check(&d) {
                    return d;
                }
                last = Some(d);
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("没有等到：{what}\n{:?}\n{:?}", last.as_ref().map(|d| &d.pairing), last.as_ref().map(|d| &d.tunnel));
    }

    async fn up(&self) -> DeviceView {
        self.until("隧道连通", |d| d.tunnel.as_ref().is_some_and(|t| t.state == TunnelState::Up)).await
    }

    async fn failed(&self, error: PairError) {
        self.until(&format!("{error:?}"), |d| d.pairing.is_some_and(|p| p.error == Some(error))).await;
    }

    /// 开放一个端口给对方。
    fn share(&self, ports: &[(u16, &str)]) {
        let list = ports.iter().map(|(port, program)| LocalPort { port: *port, program: (*program).into(), web: None }).collect();
        let local = LocalServices { login: self.sshd.is_some(), ports: list, ..Default::default() };
        self.event(Event::Tunnel { event: TunnelEvent::Local { local } });
        for (port, program) in ports {
            self.run(TunnelCommand::Allow { device: "d1".into(), port: *port, program: (*program).into(), on: true });
        }
    }

    async fn address(&self, port: u16) -> String {
        let id = format!("port-{port}");
        let find = |d: &DeviceView| d.tunnel.as_ref()?.offers.iter().find(|o| o.id == id)?.address.clone();
        find(&self.until(&id, |d| find(d).is_some()).await).unwrap()
    }

    /// 没有留下密钥、授权行和待生效的配对。
    async fn clean(&self) -> bool {
        let keys = std::fs::read_dir(self.dir.join("tunnels")).map_or(0, Iterator::count);
        let lines = std::fs::read_to_string(self.dir.join(".ssh/authorized_keys")).unwrap_or_default();
        let pairs = self.look().await.map_or(0, |(_, p)| p.len());
        keys == 0 && !lines.contains("vncue:") && pairs == 0
    }

    async fn until_clean(&self) {
        for _ in 0..500 {
            if self.clean().await {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("{} 有残留", self.dir.display());
    }
}

fn lan() -> Iface {
    Iface { index: 1, name: "en0".into(), link: Link::Wifi, active: true, addrs: ["192.168.1.10".parse().unwrap()].into() }
}

fn record(port: u16) -> Record {
    Record {
        key: RecordKey { service: Service::Ssh, instance: "Other".into(), domain: "local".into(), ifindex: 1 },
        host: "other.local".into(),
        port,
        addrs: ["192.168.1.20".parse().unwrap()].into(),
        generation: 0,
    }
}

/// A 要登录 B。只有 B 打开了远程登录。`extra` 附在授权文件名后面，用来让隧道密钥不被接受。
async fn two(extra: &str, installed: bool) -> (Mac, Mac) {
    let port = free_port();
    let b = Mac::new("b", 'b', None, Some((port, extra))).await;
    let a = Mac::new("a", 'a', Some((port, b.dir.clone())), None).await;
    std::fs::write(b.dir.join("login"), new_key(&a.dir.join("user"))).unwrap();
    let host = std::fs::read_to_string(b.dir.join("host.pub")).unwrap();
    std::fs::write(a.dir.join("known"), format!("other.local {host}")).unwrap();
    make_app(&a.dir.join("apps"));
    if installed {
        make_app(&b.dir.join("apps"));
    }
    (a, b)
}

fn pair() -> TunnelCommand {
    TunnelCommand::Pair { device: "d1".into(), user: None }
}

/// 原样送回收到的内容。
async fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

/// 传一段由位置决定的内容，核对送回来的完全一样。
async fn round_trip(address: &str, size: usize) {
    let block: Vec<u8> = (0..1_000_003u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let (mut r, mut w) = TcpStream::connect(address).await.unwrap().into_split();
    let sent = block.clone();
    let writer = tokio::spawn(async move {
        let mut left = size;
        while left > 0 {
            let n = left.min(sent.len());
            w.write_all(&sent[..n]).await.unwrap();
            left -= n;
        }
        w.shutdown().await.unwrap();
    });
    let (mut buffer, mut at) = (vec![0; 256 * 1024], 0usize);
    loop {
        let n = r.read(&mut buffer).await.unwrap();
        if n == 0 {
            break;
        }
        let mut seen = 0;
        while seen < n {
            let from = (at + seen) % block.len();
            let len = (n - seen).min(block.len() - from);
            assert!(buffer[seen..seen + len] == block[from..from + len], "内容在 {at} 附近不一致");
            seen += len;
        }
        at += n;
    }
    assert_eq!(at, size);
    writer.await.unwrap();
}

async fn refused(address: &str) {
    for _ in 0..200 {
        if TcpStream::connect(address).await.is_err() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("{address} 还在监听");
}

/// 免密登录、两个方向访问、单独停用一项、解除后不留痕迹。
#[tokio::test(flavor = "multi_thread")]
async fn pairs_carries_both_ways_and_unpairs() {
    let (a, b) = two("", true).await;
    std::fs::create_dir_all(b.dir.join(".ssh")).unwrap();
    std::fs::write(b.dir.join(".ssh/authorized_keys"), "# mine").unwrap();
    a.run(pair());
    let d = a.up().await;
    assert_eq!(d.pairing, None);
    let there = b.up().await;
    // 对方新建了设备，用的是配对时给的名称。
    assert_eq!(there.config.name, "Mac a");

    let (on_a, on_b) = (echo().await, echo().await);
    a.share(&[(on_a, "echo")]);
    b.share(&[(on_b, "echo")]);
    let (to_b, to_a) = (a.address(on_b).await, b.address(on_a).await);
    let size = 24 << 20;
    tokio::join!(round_trip(&to_b, size), round_trip(&to_a, size), round_trip(&to_b, 1), round_trip(&to_b, 0));

    // 收回后，新的和已经连上的访问都断开。
    let mut open = TcpStream::connect(&to_b).await.unwrap();
    open.write_all(b"x").await.unwrap();
    open.read_exact(&mut [0]).await.unwrap();
    b.run(TunnelCommand::Allow { device: "d1".into(), port: on_b, program: "echo".into(), on: false });
    let end = timeout(Duration::from_secs(5), open.read(&mut [0])).await.expect("连接应该断开");
    assert!(matches!(end, Ok(0) | Err(_)));
    refused(&to_b).await;

    a.run(TunnelCommand::Unpair { device: "d1".into() });
    a.until_clean().await;
    b.until_clean().await;
    refused(&to_a).await;
    assert_eq!(std::fs::read_to_string(b.dir.join(".ssh/authorized_keys")).unwrap(), "# mine\n");
}

/// 对方改名后，连着时直接更新，断开时按主机密钥认回，之后自动重连。
#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_mac_is_still_the_same_one() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    let called = |host: &str| Called { host: host.into(), name: "Studio".into() };
    b.tunnels.rename(called("studio.local"));
    a.until("新主机名", |d| d.config.hosts == ["studio.local"]).await;

    let auto = |on| TunnelCommand::Auto { device: "d1".into(), on };
    a.run(auto(false));
    a.until("断开", |d| d.tunnel.as_ref().is_some_and(|t| t.state == TunnelState::Off)).await;
    let old = record(b.port);
    a.event(Event::Lost { key: old.key.clone() });
    a.event(Event::Found { record: Record { host: "again.local".into(), ..old } });
    a.ask.send(Ask::Skip(5_000)).ok().unwrap();
    a.until("按密钥认回", |d| d.config.hosts == ["again.local"]).await;
    a.run(auto(true));
    a.up().await;
}

/// 对方没装 VNCue、第一次登录要在终端里完成。
#[tokio::test(flavor = "multi_thread")]
async fn signs_in_with_a_terminal_and_installs() {
    let (a, b) = two("", false).await;
    std::fs::rename(a.dir.join("user"), a.dir.join("later")).unwrap();
    a.run(pair());
    a.until("询问安装", |d| d.pairing.is_some_and(|p| p.step == PairStep::AskInstall)).await;
    assert!(!b.dir.join("apps/VNCue.app").exists());
    a.run(TunnelCommand::InstallPeer { device: "d1".into() });
    a.up().await;
    assert!(
        quiet("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(b.dir.join("apps/VNCue.app")).status().unwrap().success()
    );
    // 安装用的临时目录已经删掉。
    assert_eq!(std::fs::read_dir(b.dir.join("apps")).unwrap().count(), 1);

    // 对方重启远程登录后自己恢复。
    let conn = |m: &Mac| m.tunnels.lock().conns.keys().copied().collect::<Vec<_>>();
    let before = conn(&a);
    b.tunnels.stop().await;
    a.until("断开后重新连上", |_| conn(&a) != before && !conn(&a).is_empty()).await;
    a.up().await;
}

/// 隧道密钥只能运行固定程序。
#[tokio::test(flavor = "multi_thread")]
async fn the_tunnel_key_opens_nothing_else() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    let pair = a.look().await.unwrap().1.remove(0);
    // 让 VNCue 不在运行，固定程序马上退出。
    std::fs::remove_file(b.dir.join("vncue-tunnel.sock")).unwrap();
    let secret = std::os::unix::net::UnixListener::bind(b.dir.join("s")).unwrap();
    secret.set_nonblocking(true).unwrap();
    let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    service.set_nonblocking(true).unwrap();
    let hidden = service.local_addr().unwrap().port();
    let user = crate::pairing::user();
    let ssh = |more: &[&str]| {
        let target = Target { addr: Ipv4Addr::LOCALHOST.into(), ifindex: 0, port: b.port, user: &user, pair: &pair };
        let base = tunnel_ssh::command(&a.tunnels.0.keys.dir(&pair).unwrap(), &target);
        let args: Vec<_> = base.as_std().get_args().map(|s| s.to_owned()).collect();
        let at = args.iter().position(|x| x == "--").unwrap();
        let mut c = Run::new("/usr/bin/ssh");
        c.current_dir(base.as_std().get_current_dir().unwrap()).stdin(Stdio::null());
        // 放开自己这边的限制，只靠对方拦。
        let skip = args.iter().position(|x| x == "ClearAllForwardings=yes").unwrap();
        c.args(args[..at].iter().enumerate().filter(|(i, _)| *i != skip && *i != skip - 1).map(|(_, x)| x));
        let (options, command) = more.split_at(more.iter().position(|x| *x == "--").unwrap_or(more.len()));
        c.args(options).args(&args[at..]).args(command.iter().skip(1)).output().unwrap()
    };
    let out = ssh(&["--", "echo", "leaked"]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("leaked") && !out.status.success());
    assert!(ssh(&["-tt"]).stdout.is_empty());
    assert!(!ssh(&["-W", &format!("127.0.0.1:{hidden}")]).status.success());
    let back = free_port();
    assert!(!ssh(&["-N", "-o", "ExitOnForwardFailure=yes", "-R", &format!("{back}:127.0.0.1:{hidden}")]).status.success());
    // 转发到 Unix 域套接字：本地能监听，但到不了对方。
    let local = free_port();
    let forward = format!("127.0.0.1:{local}:{}", b.dir.join("s").display());
    let mut child = {
        let target = Target { addr: Ipv4Addr::LOCALHOST.into(), ifindex: 0, port: b.port, user: &user, pair: &pair };
        let base = tunnel_ssh::command(&a.tunnels.0.keys.dir(&pair).unwrap(), &target);
        let args: Vec<_> = base.as_std().get_args().filter(|x| *x != "ClearAllForwardings=yes").map(|s| s.to_owned()).collect();
        let at = args.iter().position(|x| x == "--").unwrap();
        let mut c = quiet("/usr/bin/ssh");
        c.current_dir(base.as_std().get_current_dir().unwrap());
        // 去掉值以后，前面多出的 -o 接上一个无害的选项。
        let hole = base.as_std().get_args().position(|x| x == "ClearAllForwardings=yes").unwrap();
        c.args(&args[..hole]).arg("BatchMode=yes").args(&args[hole..at]).args(["-N", "-L", &forward]).args(&args[at..]);
        c.spawn().unwrap()
    };
    let mut tried = false;
    for _ in 0..100 {
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", local)).await {
            assert!(matches!(timeout(Duration::from_secs(5), s.read(&mut [0])).await, Ok(Ok(0) | Err(_))));
            tried = true;
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(tried && secret.accept().is_err() && service.accept().is_err());
}

/// 没有成功的配对，两边都不留东西。
#[tokio::test(flavor = "multi_thread")]
async fn unfinished_pairing_leaves_nothing() {
    // 主机公钥与以前的不同：登录之前就停。
    let (a, b) = two("", true).await;
    std::fs::write(a.dir.join("known"), format!("other.local {}\n", new_key(&a.dir.join("wrong")))).unwrap();
    a.run(pair());
    a.failed(PairError::HostKey).await;
    a.until_clean().await;

    // 终端里没有登录成功。
    std::fs::write(a.dir.join("known"), format!("other.local {}", std::fs::read_to_string(b.dir.join("host.pub")).unwrap())).unwrap();
    std::fs::rename(b.dir.join("login"), b.dir.join("off")).unwrap();
    a.run(TunnelCommand::CancelPair { device: "d1".into() });
    a.run(pair());
    a.failed(PairError::SignIn).await;
    a.until_clean().await;

    // 询问安装时取消。
    std::fs::rename(b.dir.join("off"), b.dir.join("login")).unwrap();
    std::fs::rename(b.dir.join("apps/VNCue.app"), b.dir.join("App")).unwrap();
    a.run(TunnelCommand::CancelPair { device: "d1".into() });
    a.run(pair());
    a.until("询问安装", |d| d.pairing.is_some_and(|p| p.step == PairStep::AskInstall)).await;
    a.run(TunnelCommand::CancelPair { device: "d1".into() });
    a.until("已取消", |d| d.pairing.is_none()).await;
    a.until_clean().await;
    b.until_clean().await;
    assert!(!b.dir.join("apps/VNCue.app").exists());
}

/// 交换过信息，但对方的 sshd 不认隧道密钥。
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_never_works_is_withdrawn() {
    let (a, b) = two(".elsewhere", true).await;
    a.run(pair());
    a.failed(PairError::NotVerified).await;
    a.until_clean().await;
    // 对方等到时限后自己撤销。
    assert_eq!(std::fs::read_dir(b.dir.join("tunnels")).unwrap().count(), 1);
    b.ask.send(Ask::Skip(121_000)).ok().unwrap();
    b.until_clean().await;
}

/// 已经配对的，对方单方面删除后停下来说明原因；主机公钥变了也停。
#[tokio::test(flavor = "multi_thread")]
async fn lost_trust_stops_and_explains() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    std::fs::write(b.dir.join(".ssh/authorized_keys"), "").unwrap();
    b.tunnels.stop().await;
    a.until("密钥被拒绝", |d| d.tunnel.as_ref().is_some_and(|t| t.problem == Some(TunnelProblem::Denied))).await;
}

/// 直接用一对套接字连起两边，不经过 ssh。
async fn wired(peer: &str) -> (Tunnels, Tunnels, mpsc::UnboundedReceiver<TunnelEvent>, mpsc::UnboundedReceiver<TunnelEvent>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("vt-wire-{}", crate::pairing::random_id()));
    let pair = "9".repeat(32);
    let (left, right) = UnixStream::pair().unwrap();
    let make = |id: char| {
        let (tx, rx) = mpsc::unbounded_channel();
        let grants = AuthorizedKeys::new(dir.join("keys"), "vncue".into());
        let me = Me { machine: id.to_string().repeat(32), version: "test".into() };
        (Tunnels::new(me, TunnelKeys::new(&dir), grants, Inbox::new(dir.join(format!("Downloads-{id}"))), move |e| drop(tx.send(e))), rx)
    };
    let ((a, mut a_rx), (b, mut b_rx)) = (make('a'), make('b'));
    for (t, io, peer, dialed) in [(&a, left, peer.to_owned(), true), (&b, right, "a".repeat(32), false)] {
        let (orders, inbox) = mpsc::unbounded_channel();
        t.lock().conns.insert(1, Conn { pair: pair.clone(), orders, task: None, accept: None, opener: None });
        t.execute(TunnelEffect::Use { pair: pair.clone(), conn: Some(1) });
        let (t, pair) = (t.clone(), pair.clone());
        tokio::spawn(async move {
            let reason = t.session(io, Session { conn: 1, pair, peer, dialed }, inbox).await.0;
            t.ended(1, reason);
        });
    }
    if peer == "b".repeat(32) {
        for rx in [&mut a_rx, &mut b_rx] {
            assert!(matches!(rx.recv().await, Some(TunnelEvent::Up { .. })));
        }
    }
    (a, b, a_rx, b_rx, dir)
}

async fn offer(a: &Tunnels, b: &Tunnels, rx: &mut mpsc::UnboundedReceiver<TunnelEvent>, ports: &[u16]) -> Vec<String> {
    use vncue_core::tunnel_wire::{Offer, port_id};
    let pair = "9".repeat(32);
    let served = ports.iter().map(|p| Served { offer: Offer { id: port_id(*p), service: None, name: "x".into() }, port: *p }).collect();
    b.execute(TunnelEffect::Serve { pair: pair.clone(), served: Some(served) });
    a.execute(TunnelEffect::Listen { pair, ports: ports.iter().map(|p| (port_id(*p), None)).chain([("port-1".into(), None)]).collect() });
    loop {
        if let Some(TunnelEvent::Entries { ports: got, .. }) = rx.recv().await {
            return ports.iter().map(|p| port_id(*p)).chain(["port-1".into()]).map(|id| format!("127.0.0.1:{}", got[&id])).collect();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_else_on_the_line_is_refused() {
    let (_a, _b, mut rx, _, _) = wired(&"c".repeat(32)).await;
    assert_eq!(rx.recv().await, Some(TunnelEvent::Down { conn: 1, reason: DownReason::Denied }));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_bad_or_slow_visit_does_not_affect_others() {
    let (a, b, mut rx, _brx, _) = wired(&"b".repeat(32)).await;
    let entries = offer(&a, &b, &mut rx, &[echo().await]).await;
    // 对方没有开放的服务。
    let mut s = TcpStream::connect(&entries[1]).await.unwrap();
    assert!(matches!(timeout(Duration::from_secs(5), s.read(&mut [0])).await.unwrap(), Ok(0) | Err(_)));
    // 首行超长，或不是协议里的内容。
    let opener = a.lock().conns[&1].opener.clone().unwrap();
    for junk in [vec![b'x'; MAX_LINE + 10], b"{}\n".to_vec(), b"\xff\xfe\n".to_vec()] {
        let mut s = open(&opener).await.unwrap();
        let _ = s.write_all(&junk).await;
        assert!(matches!(timeout(Duration::from_secs(5), s.read(&mut [0])).await.unwrap(), Ok(0) | Err(_)));
    }
    // 只写不读：积压到上限后停住，其他访问照常。
    let mut stuck = TcpStream::connect(&entries[0]).await.unwrap();
    let mut written = 0usize;
    while let Ok(n) = timeout(Duration::from_millis(500), stuck.write(&[0; 65536])).await {
        written += n.unwrap();
        assert!(written < 256 << 20, "没有限制积压");
    }
    round_trip(&entries[0], 8 << 20).await;
    // 满了以后多出的直接断开，空出来又能用。
    let mut held = vec![];
    for _ in 0..MAX_STREAMS + 10 {
        held.push(TcpStream::connect(&entries[0]).await.unwrap());
    }
    let last = held.last_mut().unwrap();
    assert!(matches!(timeout(Duration::from_secs(5), last.read(&mut [0])).await.unwrap(), Ok(0) | Err(_)));
    drop((held, stuck));
    for _ in 0..100 {
        if a.lock().pairs[&"9".repeat(32)].slots.available_permits() == MAX_STREAMS {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    round_trip(&entries[0], 1 << 20).await;
    assert!(a.lock().conns.contains_key(&1), "整条连接不受影响");
}

/// 换线路时，正在进行的访问留在旧连接上做完，然后旧连接自己关闭。
#[tokio::test(flavor = "multi_thread")]
async fn a_retired_connection_finishes_its_visits() {
    let (a, b, mut rx, mut brx, _) = wired(&"b".repeat(32)).await;
    let entries = offer(&a, &b, &mut rx, &[echo().await]).await;
    let mut s = TcpStream::connect(&entries[0]).await.unwrap();
    s.write_all(b"1").await.unwrap();
    s.read_exact(&mut [0]).await.unwrap();
    for t in [&a, &b] {
        t.execute(TunnelEffect::Use { pair: "9".repeat(32), conn: None });
        t.execute(TunnelEffect::Close { conn: 1, drain: true });
    }
    sleep(Duration::from_millis(800)).await;
    s.write_all(b"2").await.unwrap();
    s.read_exact(&mut [0]).await.unwrap();
    drop(s);
    for rx in [&mut rx, &mut brx] {
        let down = async { while !matches!(rx.recv().await, Some(TunnelEvent::Down { .. })) {} };
        timeout(Duration::from_secs(8), down).await.expect("旧连接应该关闭");
    }
}

/// 断线不等于不再接收：收到一半的留着，真的关掉接收才删除。
#[tokio::test(flavor = "multi_thread")]
async fn half_a_file_outlives_the_line_but_not_a_refusal() {
    use vncue_core::parcel::{Parcel, Piece};
    use vncue_core::tunnel_wire::Offer;
    let (a, b, _arx, _brx, dir) = wired(&"b".repeat(32)).await;
    let pair = "9".repeat(32);
    let serve = |served| b.execute(TunnelEffect::Serve { pair: pair.clone(), served });
    serve(Some(vec![Served { offer: Offer { id: DROP.into(), service: None, name: DROP.into() }, port: 0 }]));
    let (mut stream, _lease) = a.parcel(&pair).await.unwrap();
    write_line(&mut stream, &Parcel { id: "5".repeat(32), items: 1, bytes: 9 }).await.unwrap();
    read_line(&mut stream).await.unwrap();
    write_line(&mut stream, &Piece::File { path: vec!["x".into()], size: 9, mode: 0o600, modified: 0, from: 0 }).await.unwrap();
    let kept = || std::fs::read_dir(dir.join("Downloads-b")).is_ok_and(|mut d| d.next().is_some());
    assert!(kept());
    serve(None);
    sleep(Duration::from_millis(300)).await;
    assert!(kept(), "断线时丢掉了收到一半的内容");
    serve(Some(vec![]));
    for _ in 0..100 {
        if !kept() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("关掉接收后没有清理");
}

/// 上次的端口被占用时换一个，没被占用时沿用。
#[tokio::test]
async fn entries_reuse_their_port_unless_taken() {
    let port = free_port();
    assert_eq!(bind(Some(port)).unwrap().1, port);
    let other = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let taken = other.local_addr().unwrap().port();
    assert_ne!(bind(Some(taken)).unwrap().1, taken);
}

impl Mac {
    fn file(&self, name: &str, size: usize) -> PathBuf {
        let at = self.dir.join("mine").join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let block: Vec<u8> = (0..1_000_003u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let bytes: Vec<u8> = block.iter().copied().cycle().take(size).collect();
        std::fs::write(&at, bytes).unwrap();
        at
    }

    /// 像拖到卡片上一样开始传。
    async fn drop_files(&self, roots: Vec<PathBuf>) {
        for _ in 0..500 {
            if let Some(to) = self.courier.targets().1.into_iter().find(|t| t.ready == Ready::Yes) {
                return self.courier.start(&to, roots, "x".into());
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("对方一直不能接收");
    }

    async fn sent(&self, what: &str, check: impl Fn(&Status) -> bool) -> Status {
        for _ in 0..15_000 {
            if let Some(s) = self.courier.status().filter(&check) {
                return s;
            }
            sleep(Duration::from_millis(2)).await;
        }
        panic!("没有等到：{what}，{:?}", self.courier.status());
    }

    fn landed(&self) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(self.dir.join("Downloads"))
            .map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
            .unwrap_or_default();
        all.sort();
        all
    }
}

/// 弄断自己启动的、连到 `port` 的 ssh，就像拔了网线。
fn cut(port: u16) {
    let out = Run::new("/bin/ps").args(["-axo", "pid=,ppid=,command="]).output().unwrap();
    let (me, port) = (std::process::id().to_string(), port.to_string());
    let mut found = 0;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.get(1) == Some(&me.as_str()) && words.get(2) == Some(&"/usr/bin/ssh") && words.iter().any(|w| w.contains(&port)) {
            assert!(quiet("/bin/kill").args(["-9", words[0]]).status().unwrap().success());
            found += 1;
        }
    }
    assert!(found > 0, "没有找到连接");
}

/// 拖文件：两个方向同时传，内容一致，不管是哪一边连的。
#[tokio::test(flavor = "multi_thread")]
async fn dropped_files_go_both_ways() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    let size = 24 << 20;
    a.file("项目/资料/大.bin", size);
    a.file("项目/说明.txt", 11);
    let back = b.file("回信.pdf", size + 7);
    tokio::join!(a.drop_files(vec![a.dir.join("mine/项目")]), b.drop_files(vec![back.clone()]));
    let done = |s: &Status| s.stage == Stage::Done && s.percent() == 100;
    tokio::join!(a.sent("传给 b", done), b.sent("传给 a", done));
    assert!(
        std::fs::read(b.dir.join("Downloads/项目/资料/大.bin")).unwrap() == std::fs::read(a.dir.join("mine/项目/资料/大.bin")).unwrap()
    );
    assert!(std::fs::read(a.dir.join("Downloads/回信.pdf")).unwrap() == std::fs::read(back).unwrap());
    assert_eq!((a.landed(), b.landed()), (vec!["回信.pdf".into()], vec!["项目".into()]));
    // 通知里的“在访达中显示”要能找到它。
    b.until("收到", |_| b.tunnels.received() == [b.dir.join("Downloads/项目")]).await;
    // 传完以后可以马上再传，重名的不覆盖。
    a.drop_files(vec![a.dir.join("mine/项目/说明.txt"), a.dir.join("mine/项目")]).await;
    a.sent("再传一次", done).await;
    assert_eq!(b.landed(), ["说明.txt", "项目", "项目 2"]);
}

/// 传到一半断线，隧道自己恢复后从断点接着传。
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_file_survives_a_broken_connection() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    let file = a.file("电影.mov", 192 << 20);
    a.drop_files(vec![file.clone()]).await;
    a.sent("传了一些", |s| s.sent > 24 << 20).await;
    cut(b.port);
    let (mut low, mut parts) = (u64::MAX, 0);
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        let s = a.courier.status().unwrap();
        match s.stage {
            Stage::Done => break,
            Stage::Failed(_) | Stage::Canceled => panic!("{s:?}"),
            _ => (low, parts) = (low.min(s.sent), parts + 1),
        }
        assert!(Instant::now() < end, "{s:?}");
        sleep(Duration::from_millis(1)).await;
    }
    assert!(low > 16 << 20 && parts > 1, "从头传了：{low}");
    assert_eq!(b.landed(), ["电影.mov"]);
    assert!(std::fs::read(b.dir.join("Downloads/电影.mov")).unwrap() == std::fs::read(file).unwrap());
}

/// 正在传时放下的排在后面，依次传完；取消只影响正在传的那一批。没配对时放下的，配对后自己开始传。
#[tokio::test(flavor = "multi_thread")]
async fn batches_wait_for_their_turn() {
    let (a, b) = two("", true).await;
    let early = a.file("先放下的.txt", 9);
    a.courier.hold(vec![early], "先放下的.txt".into());
    assert!(a.courier.holding() && a.courier.status().is_none());
    a.run(pair());
    a.up().await;
    a.sent("配对后开始传", |s| s.stage == Stage::Done).await;
    assert!(!a.courier.holding());
    assert_eq!(b.landed(), ["先放下的.txt"]);

    let big = a.file("大.bin", 192 << 20);
    a.drop_files(vec![big]).await;
    a.sent("传了一些", |s| s.sent > 8 << 20).await;
    a.drop_files(vec![a.file("二.txt", 2)]).await;
    a.drop_files(vec![a.file("三.txt", 3)]).await;
    a.sent("排着两批", |s| s.queued == 2 && s.stage == Stage::Sending).await;
    a.until("菜单里也能看到", |_| a.courier.status().is_some_and(|s| s.queued == 2)).await;
    a.courier.cancel();
    // 正在收的那一批有临时文件夹，只数个数会提早结束。
    let all = ["三.txt", "二.txt", "先放下的.txt"];
    for _ in 0..500 {
        if b.landed() == all {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(b.landed(), all);
    a.sent("全部传完", |s| s.stage == Stage::Done && s.queued == 0).await;
}

/// 对方中途关掉接收，或这边取消，都不留下半个文件。
#[tokio::test(flavor = "multi_thread")]
async fn stopping_midway_leaves_nothing() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    let file = a.file("大.bin", 192 << 20);
    a.drop_files(vec![file.clone()]).await;
    a.sent("传了一些", |s| s.sent > 8 << 20).await;
    // 菜单里能看到。
    a.until("进度", |_| a.courier.status().unwrap().busy()).await;
    a.courier.cancel();
    a.sent("已取消", |s| s.stage == Stage::Canceled).await;
    let empty = || async {
        for _ in 0..200 {
            if b.landed().is_empty() {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("留下了 {:?}", b.landed());
    };
    empty().await;

    a.drop_files(vec![file]).await;
    a.sent("传了一些", |s| s.sent > 8 << 20).await;
    let receive = |on| TunnelCommand::Receive { device: "d1".into(), on };
    b.run(receive(false));
    a.sent("对方不再接收", |s| s.stage == Stage::Failed(Trouble::Off)).await;
    empty().await;
    // 重新打开后可以重试。
    b.run(receive(true));
    a.until("又能接收", |d| d.tunnel.as_ref().is_some_and(|t| t.accepts)).await;
    a.courier.retry();
    a.sent("重试成功", |s| s.stage == Stage::Done).await;
    assert_eq!(b.landed(), ["大.bin"]);
}

/// 没有第二台 Mac 时，扮演另一台，供真正的应用配合着手工试。做法见 CONTRIBUTING.md。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "手工操作用，一直运行到被停止"]
async fn stand_in_for_the_other_mac() {
    let (a, mut b) = two("", true).await;
    a.run(pair());
    a.up().await;
    b.up().await;
    // 真正的应用接替 b：沿用它的偏好、密钥和 sshd。
    let mut prefs = b.saved.lock().unwrap().clone();
    prefs.devices[0].name = "替身 Mac".into();
    b.task.abort();
    b.tunnels.stop().await;
    b.servers.drain(..).for_each(|s| s.abort());
    std::fs::write(b.dir.join("preferences.json"), prefs.to_text()).unwrap();
    println!("VNCUE_HOME={}", b.dir.display());
    println!("对方的“下载”：{}", a.dir.join("Downloads").display());
    sleep(Duration::from_secs(1)).await;
    while !a.courier.targets().1.iter().any(|t| t.ready == Ready::Yes) {
        sleep(Duration::from_millis(100)).await;
    }
    a.drop_files(vec![a.file("来自替身.txt", 1 << 20)]).await;
    a.sent("应用收下了", |s| s.stage == Stage::Done).await;
    println!("应用已连上，并收下了一个文件：{:?}", b.landed());
    let mut seen = vec![];
    loop {
        let now = a.landed();
        if now != seen {
            println!("对方的“下载”里有：{now:?}");
            seen = now;
        }
        // 按 Control-C 结束，sshd 和临时目录一并清理。
        if timeout(Duration::from_millis(200), tokio::signal::ctrl_c()).await.is_ok() {
            return;
        }
    }
}

/// 数据量大，平时不跑：`cargo test -p vncue-app --release -- --ignored gigabyte`。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "传输 2 GiB"]
async fn a_gigabyte_each_way_arrives_intact() {
    let (a, b) = two("", true).await;
    a.run(pair());
    a.up().await;
    b.up().await;
    let (on_a, on_b) = (echo().await, echo().await);
    a.share(&[(on_a, "echo")]);
    b.share(&[(on_b, "echo")]);
    let (to_b, to_a) = (a.address(on_b).await, b.address(on_a).await);
    tokio::join!(round_trip(&to_b, 1 << 30), round_trip(&to_a, 1 << 30));
}
