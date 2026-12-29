//! 配对时用用户自己的 SSH 登录对方一次。密码、密钥和指纹确认都由 `ssh` 处理，VNCue 接触不到。
//!
//! 登录后留下一个主连接，检查、安装和交换信息都在它上面进行。对方运行的命令全部是固定文本。

use crate::keyscan::{self, scoped};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};
use vncue_core::handoff::check_host;
use vncue_core::ipc::MAX_LINE;
use vncue_core::view::PairError;

const SSH: &str = "/usr/bin/ssh";
const LOGIN_LIMIT: Duration = Duration::from_secs(12);
/// 等用户在终端里输完密码。
const TERMINAL_LIMIT: Duration = Duration::from_secs(180);
const RUN_LIMIT: Duration = Duration::from_secs(20);
const INSTALL_LIMIT: Duration = Duration::from_secs(300);

/// 要登录哪里。
#[derive(Clone, Debug)]
pub struct Login {
    /// 用户的 SSH 配置和已知主机按这个名称查找，实际连接 `addr`。
    pub host: String,
    pub addr: IpAddr,
    pub ifindex: u32,
    pub port: u16,
    pub user: Option<String>,
    /// VNCue 以前保存的指纹。
    pub fingerprint: Option<String>,
}

/// 对方的应用放在哪两个位置。用户目录由对方的 shell 展开。
#[derive(Clone, Debug)]
pub struct Places {
    pub shared: String,
    pub personal: String,
}

impl Default for Places {
    fn default() -> Self {
        Self { shared: "/Applications".into(), personal: "$HOME/Applications".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Shared,
    Personal,
    Missing,
}

/// 一次已经登录的连接。放下时关闭主连接并删除临时目录。
pub struct Session {
    dir: PathBuf,
    login: Login,
    places: Places,
    options: Vec<String>,
    master: Option<Child>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.socket().exists() {
            let _ = std::process::Command::new(SSH)
                .args(["-F", "/dev/null", "-O", "exit", "-o"])
                .arg(format!("ControlPath={}", self.socket().display()))
                .args(["--", "x"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Session {
    /// 先在后台免密登录，不行再交给 `terminal` 打开脚本，让用户自己登录。
    /// `options` 是额外的 ssh 选项，平时为空。
    pub async fn open(
        login: Login,
        places: Places,
        options: Vec<String>,
        note: &str,
        terminal: impl FnOnce(PathBuf),
    ) -> Result<Self, PairError> {
        check_host(&login.host).map_err(|_| PairError::Failed)?;
        let mut session = Self { dir: private_dir().ok_or(PairError::Failed)?, login, places, options, master: None };
        if let Some(saved) = &session.login.fingerprint {
            let l = &session.login;
            // 输入密码之前就要确认，读不到也不继续。
            match keyscan::fingerprint(l.addr, l.ifindex, l.port).await {
                Some(found) if found == *saved => {}
                Some(_) => return Err(PairError::HostKey),
                None => return Err(PairError::Unreachable),
            }
        }
        if session.quietly().await? {
            return Ok(session);
        }
        terminal(session.script(note).map_err(|_| PairError::Failed)?);
        session.wait_for_terminal().await?;
        Ok(session)
    }

    fn socket(&self) -> PathBuf {
        self.dir.join("c")
    }

    /// 登录用的参数。沿用用户的配置，但不带出任何转发，也不运行配置里的命令。
    fn args(&self) -> Vec<String> {
        let l = &self.login;
        let mut a = self.options.clone();
        let mut set = |o: String| a.extend(["-o".to_owned(), o]);
        for fixed in [
            "ClearAllForwardings=yes",
            "ForwardAgent=no",
            "ForwardX11=no",
            "PermitLocalCommand=no",
            "RemoteCommand=none",
            "RequestTTY=no",
            "ProxyCommand=none",
            "ProxyJump=none",
            "ConnectTimeout=5",
            "ServerAliveInterval=5",
            "ServerAliveCountMax=3",
        ] {
            set(fixed.into());
        }
        // 地址里的 % 会被当作占位符，要写成两个。
        set(format!("HostName={}", scoped(l.addr, l.ifindex).replace('%', "%%")));
        set(format!("HostKeyAlias={}", l.host));
        set(format!("ControlPath={}", self.socket().display()));
        a.extend(["-p".into(), l.port.to_string()]);
        if let Some(user) = &l.user {
            a.extend(["-l".into(), user.clone()]);
        }
        a
    }

    async fn quietly(&mut self) -> Result<bool, PairError> {
        let mut child = Command::new(SSH)
            .args(self.args())
            .args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ControlMaster=yes", "-o", "ControlPersist=no"])
            .args(["-N", "--", &self.login.host])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| PairError::Failed)?;
        let end = Instant::now() + LOGIN_LIMIT;
        while Instant::now() < end {
            if self.socket().exists() {
                self.master = Some(child);
                return Ok(true);
            }
            if child.try_wait().map_err(|_| PairError::Failed)?.is_some() {
                let out = child.wait_with_output().await.map_err(|_| PairError::Failed)?;
                return refused(&String::from_utf8_lossy(&out.stderr)).map_or(Ok(false), Err);
            }
            sleep(Duration::from_millis(50)).await;
        }
        Err(PairError::Unreachable)
    }

    /// 在终端里运行的登录脚本。登录成功后主连接转到后台，最多空闲十分钟。
    fn script(&self, note: &str) -> std::io::Result<PathBuf> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let more = ["-o", "ControlMaster=yes", "-o", "ControlPersist=600", "-o", "StrictHostKeyChecking=ask", "-f", "-N", "--"];
        let args = self.args().into_iter().chain(more.map(str::to_owned)).chain([self.login.host.clone()]);
        let args: Vec<String> = args.map(|a| quote(&a)).collect();
        let done = quote(&self.dir.join("done").to_string_lossy());
        let text = format!("#!/bin/sh\nclear\necho {}\necho\n{SSH} {}\necho $? > {done}\n", quote(note), args.join(" "));
        let path = self.dir.join("login.command");
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o700).open(&path)?.write_all(text.as_bytes())?;
        Ok(path)
    }

    async fn wait_for_terminal(&self) -> Result<(), PairError> {
        let end = Instant::now() + TERMINAL_LIMIT;
        while Instant::now() < end {
            if self.socket().exists() {
                return Ok(());
            }
            if std::fs::read_to_string(self.dir.join("done")).is_ok_and(|s| s.ends_with('\n')) {
                // 结束和建立套接字几乎同时。
                sleep(Duration::from_millis(300)).await;
                return if self.socket().exists() { Ok(()) } else { Err(PairError::SignIn) };
            }
            sleep(Duration::from_millis(100)).await;
        }
        Err(PairError::TimedOut)
    }

    /// 在主连接上运行一条固定命令。只复用，不会另外登录。
    fn remote(&self, command: &str) -> Command {
        let mut c = Command::new(SSH);
        c.args(["-F", "/dev/null", "-T", "-o", "BatchMode=yes", "-o", "ControlMaster=no", "-o", "ProxyCommand=/usr/bin/false", "-o"])
            .arg(format!("ControlPath={}", self.socket().display()))
            .args(["--", &self.login.host, command])
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        c
    }

    async fn run(&self, command: &str, input: &[u8]) -> Result<(Option<i32>, String), PairError> {
        let work = async {
            let mut child = self.remote(command).stdin(Stdio::piped()).spawn().ok()?;
            let mut stdin = child.stdin.take()?;
            // 对方不读就退出时会写不进去，以退出码为准。
            let _ = stdin.write_all(input).await;
            drop(stdin);
            let out = child.wait_with_output().await.ok()?;
            let text = String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(MAX_LINE)]).into_owned();
            Some((out.status.code(), text))
        };
        match timeout(RUN_LIMIT, work).await {
            Ok(Some(out)) => Ok(out),
            Ok(None) => Err(PairError::Failed),
            Err(_) => Err(PairError::TimedOut),
        }
    }

    /// 对方能不能用，装没装 VNCue。
    pub async fn check(&self) -> Result<Found, PairError> {
        let command = format!(
            "/bin/sh -c 'echo vncue-check; uname -m; sw_vers -productVersion; id -un; stat -f %Su /dev/console; \
             if [ -x \"{}/VNCue.app/Contents/MacOS/vncue\" ]; then echo shared; \
             elif [ -x \"{}/VNCue.app/Contents/MacOS/vncue\" ]; then echo personal; else echo missing; fi'",
            self.places.shared, self.places.personal
        );
        let (_, text) = self.run(&command, b"").await?;
        found(&text)
    }

    /// 把 `app` 复制到对方并启动。对方已有同名应用时不覆盖。
    pub async fn install(&self, app: &Path) -> Result<Found, PairError> {
        let (parent, name) = (app.parent().ok_or(PairError::NotPackaged)?, app.file_name().ok_or(PairError::NotPackaged)?);
        if name != "VNCue.app" {
            return Err(PairError::NotPackaged);
        }
        let command = format!(
            "/bin/sh -c 'd=\"{}\"; w=shared; if [ ! -w \"$d\" ]; then d=\"{}\"; w=personal; mkdir -p \"$d\" || exit 1; fi; \
             [ ! -e \"$d/VNCue.app\" ] || exit 1; t=$(mktemp -d \"$d/.vncue.XXXXXX\") || exit 1; \
             if /usr/bin/tar -xf - -C \"$t\" && /usr/bin/codesign --verify --deep --strict \"$t/VNCue.app\" && \
             mv \"$t/VNCue.app\" \"$d/\"; then rmdir \"$t\"; echo $w; else rm -rf \"$t\"; exit 1; fi'",
            self.places.shared, self.places.personal
        );
        let work = async {
            let mut tar = Command::new("/usr/bin/tar")
                .args(["-cf", "-", "--no-mac-metadata", "-C"])
                .args([parent.as_os_str(), name])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .ok()?;
            let pipe: Stdio = tar.stdout.take()?.try_into().ok()?;
            let out = self.remote(&command).stdin(pipe).output().await.ok()?;
            (tar.wait().await.ok()?.success() && out.status.success()).then_some(out.stdout)
        };
        let out = timeout(INSTALL_LIMIT, work).await.map_err(|_| PairError::TimedOut)?.ok_or(PairError::Install)?;
        match String::from_utf8_lossy(&out).trim() {
            "shared" => Ok(Found::Shared),
            "personal" => Ok(Found::Personal),
            _ => Err(PairError::Install),
        }
    }

    /// 运行对方的 `vncue pair`，返回它的回答。没有启动时由它自己启动应用。
    pub async fn exchange(&self, place: Found, card: &str) -> Result<String, PairError> {
        let dir = match place {
            Found::Shared => &self.places.shared,
            Found::Personal => &self.places.personal,
            Found::Missing => return Err(PairError::Failed),
        };
        let command = format!("/bin/sh -c 'exec \"{dir}/VNCue.app/Contents/MacOS/vncue\" pair'");
        match self.run(&command, format!("{card}\n").as_bytes()).await? {
            (Some(0), text) => Ok(text),
            // 旧版不认识这个命令。
            (Some(2), _) => Err(PairError::Incompatible),
            _ => Err(PairError::Failed),
        }
    }
}

/// 有些失败换到终端里也一样，直接说明原因。
fn refused(stderr: &str) -> Option<PairError> {
    let has = |s: &str| stderr.contains(s);
    if has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        Some(PairError::HostKey)
    } else if has("Connection refused") {
        Some(PairError::LoginOff)
    } else if ["Operation timed out", "Connection timed out", "No route to host", "Network is unreachable", "Host is down"]
        .into_iter()
        .any(has)
    {
        Some(PairError::Unreachable)
    } else {
        None
    }
}

fn found(text: &str) -> Result<Found, PairError> {
    // 登录脚本可能先输出别的内容。
    let mut lines = text.lines().skip_while(|l| *l != "vncue-check").skip(1);
    let mut next = || lines.next().ok_or(PairError::Failed);
    let (arch, version, user, console, place) = (next()?, next()?, next()?, next()?, next()?);
    let major: u32 = version.split('.').next().and_then(|v| v.parse().ok()).ok_or(PairError::Unsupported)?;
    if arch != "arm64" || major < 14 {
        return Err(PairError::Unsupported);
    }
    if user != console {
        return Err(PairError::NoDesktop);
    }
    match place {
        "shared" => Ok(Found::Shared),
        "personal" => Ok(Found::Personal),
        "missing" => Ok(Found::Missing),
        _ => Err(PairError::Failed),
    }
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// 控制套接字的路径不能超过约 100 字节，目录名要短。
fn private_dir() -> Option<PathBuf> {
    let template = std::env::temp_dir().join("vncue.XXXXXX");
    let raw = std::ffi::CString::new(template.to_str()?).ok()?.into_raw();
    // mkdtemp 建立的目录只有自己能进。
    let made = unsafe { !libc::mkdtemp(raw).is_null() };
    let path = unsafe { std::ffi::CString::from_raw(raw) };
    made.then(|| path.into_string().ok()).flatten().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer_after_any_greeting() {
        let text = |arch, version, console, place| format!("Welcome!\nvncue-check\n{arch}\n{version}\nme\n{console}\n{place}\n");
        assert_eq!(found(&text("arm64", "15.1", "me", "personal")), Ok(Found::Personal));
        assert_eq!(found(&text("arm64", "27.0", "me", "missing")), Ok(Found::Missing));
        assert_eq!(found(&text("x86_64", "15.1", "me", "shared")), Err(PairError::Unsupported));
        assert_eq!(found(&text("arm64", "13.6", "me", "shared")), Err(PairError::Unsupported));
        assert_eq!(found(&text("arm64", "15.1", "root", "shared")), Err(PairError::NoDesktop));
        assert_eq!(found("garbage"), Err(PairError::Failed));
    }

    #[test]
    fn quoting_survives_the_shell() {
        for s in ["a b", "it's", "$(touch /tmp/x) `id` \"q\" \\ ; & |", "两台\nMac"] {
            let out = std::process::Command::new("/bin/sh").arg("-c").arg(format!("printf %s {}", quote(s))).output().unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), s);
        }
    }

    #[test]
    fn link_local_addresses_reach_ssh_intact() {
        let dir = private_dir().unwrap();
        let login =
            Login { host: "mac.local".into(), addr: "fe80::1".parse().unwrap(), ifindex: 4, port: 2222, user: None, fingerprint: None };
        let s = Session { dir, login, places: Places::default(), options: vec!["-F".into(), "/dev/null".into()], master: None };
        let out = std::process::Command::new(SSH).args(s.args()).args(["-G", "--", &s.login.host]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(text.contains("hostname fe80::1%") && text.contains("hostkeyalias mac.local\n"), "{text}");
        assert!(s.socket().as_os_str().len() < 85);
    }
}
