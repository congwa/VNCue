//! 执行配对：登录对方、需要时装上 VNCue，再互相交换公钥。是否生效由状态机在隧道连通后决定。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use vncue_core::engine::{TunnelEvent, compatible};
use vncue_core::model::DeviceId;
use vncue_core::tunnel_wire::{Card, TUNNEL_PROTOCOL};
use vncue_core::view::{PairError, PairStep};
use vncue_keys::authorized_keys::AuthorizedKeys;
use vncue_keys::tunnel_keys::TunnelKeys;
use vncue_macos::pair_ssh::{Found, Login, Places, Session};

/// 在终端里打开登录脚本。
pub type Terminal = Arc<dyn Fn(PathBuf) + std::marker::Send + Sync>;
type Send = Arc<dyn Fn(TunnelEvent) + std::marker::Send + Sync>;

/// 告诉对方的本机信息。
#[derive(Clone, Debug)]
pub struct Mine {
    pub machine: String,
    pub name: String,
    pub host: String,
    pub user: String,
}

#[derive(Clone)]
pub struct Pairing {
    pub mine: Mine,
    pub keys: TunnelKeys,
    pub grants: AuthorizedKeys,
    pub send: Send,
    /// 自己所在的应用，用来装到对方。开发时没有。
    pub app: Option<PathBuf>,
    pub places: Places,
    /// 额外的 ssh 选项，平时为空。
    pub options: Vec<String>,
}

struct Running {
    task: AbortHandle,
    install: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
pub struct Pairings(HashMap<DeviceId, Running>);

impl Pairings {
    pub fn start(&mut self, work: Pairing, device: DeviceId, login: Login, note: String, terminal: Terminal) {
        let (install, agreed) = oneshot::channel();
        let id = device.clone();
        let task = tokio::spawn(async move {
            let send = work.send.clone();
            if let Err(error) = work.run(&device, login, &note, terminal, agreed).await {
                send(TunnelEvent::PairFailed { device, error });
            }
        });
        if let Some(old) = self.0.insert(id, Running { task: task.abort_handle(), install: Some(install) }) {
            old.task.abort();
        }
    }

    pub fn install(&mut self, device: &str) {
        if let Some(agree) = self.0.get_mut(device).and_then(|r| r.install.take()) {
            let _ = agree.send(());
        }
    }

    /// 中断任务会关闭登录连接，并清理还没生效的密钥。
    pub fn cancel(&mut self, device: &str) {
        if let Some(r) = self.0.remove(device) {
            r.task.abort();
        }
    }

    pub fn stop(&mut self) {
        self.0.drain().for_each(|(_, r)| r.task.abort());
    }
}

/// 还没交给状态机的密钥和授权，放下时撤销。
struct Unfinished<'a> {
    work: &'a Pairing,
    pair: String,
    kept: bool,
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if !self.kept {
            let _ = self.work.grants.remove(&self.pair);
            let _ = self.work.keys.remove(&self.pair);
        }
    }
}

impl Pairing {
    async fn run(
        &self,
        device: &str,
        login: Login,
        note: &str,
        terminal: Terminal,
        agreed: oneshot::Receiver<()>,
    ) -> Result<(), PairError> {
        let step = |step| (self.send)(TunnelEvent::PairStep { device: device.to_owned(), step });
        let port = login.port;
        let session = Session::open(login, self.places.clone(), self.options.clone(), note, |script| {
            step(PairStep::Terminal);
            terminal(script);
        })
        .await?;
        step(PairStep::Checking);
        let mut place = session.check().await?;
        if place == Found::Missing {
            let app = self.app.as_ref().ok_or(PairError::NotPackaged)?;
            step(PairStep::AskInstall);
            tokio::time::timeout(std::time::Duration::from_secs(600), agreed)
                .await
                .map_err(|_| PairError::TimedOut)?
                .map_err(|_| PairError::Failed)?;
            step(PairStep::Installing);
            place = session.install(app).await?;
        }
        step(PairStep::Exchanging);
        let mut mine = Unfinished { work: self, pair: random_id(), kept: false };
        let card = self.card(&mine.pair)?;
        let text = session.exchange(place, &serde_json::to_string(&card).map_err(|_| PairError::Failed)?).await?;
        // 对方的登录脚本可能先输出别的内容，答复在最后一行。
        let theirs: Card = text.lines().last().and_then(|l| serde_json::from_str(l).ok()).ok_or(PairError::Failed)?;
        if !compatible(theirs.protocol) {
            return Err(PairError::Incompatible);
        }
        let theirs = Card { port, ..theirs }.check().ok_or(PairError::Failed)?;
        if theirs.pair != mine.pair || theirs.machine == self.mine.machine {
            return Err(PairError::Failed);
        }
        self.grants.add(&mine.pair, &theirs.key).map_err(|_| PairError::Failed)?;
        mine.kept = true;
        (self.send)(TunnelEvent::Trial { device: Some(device.to_owned()), card: theirs });
        Ok(())
    }

    /// 对方登录过来要求配对，返回自己的信息。能登录就说明有权使用这台 Mac。
    pub fn answer(&self, card: Card) -> Option<Card> {
        if !compatible(card.protocol) {
            // 只告诉对方自己的版本，不留下任何东西。
            return Some(Card { pair: card.pair, ..self.blank() });
        }
        let card = card.check().filter(|c| c.machine != self.mine.machine)?;
        if self.keys.dir(&card.pair).ok()?.exists() {
            return None;
        }
        let mut mine = Unfinished { work: self, pair: card.pair.clone(), kept: false };
        let answer = self.card(&card.pair).ok()?;
        self.grants.add(&card.pair, &card.key).ok()?;
        mine.kept = true;
        (self.send)(TunnelEvent::Trial { device: None, card });
        Some(answer)
    }

    fn card(&self, pair: &str) -> Result<Card, PairError> {
        let key = self.keys.create(pair).map_err(|_| PairError::Failed)?;
        Ok(Card { pair: pair.to_owned(), key, host_key: self.keys.host_key(), ..self.blank() })
    }

    fn blank(&self) -> Card {
        let Mine { machine, name, host, user } = self.mine.clone();
        Card { protocol: TUNNEL_PROTOCOL, pair: String::new(), machine, name, host, user, port: 22, key: String::new(), host_key: None }
    }
}

/// 32 位随机十六进制，用作设备和配对的标识。
pub fn random_id() -> String {
    let mut raw = [0u8; 16];
    unsafe { libc::arc4random_buf(raw.as_mut_ptr().cast(), raw.len()) };
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

/// 当前用户的登录名。
pub fn user() -> String {
    let entry = unsafe { libc::getpwuid(libc::getuid()).as_ref() };
    entry.map(|e| unsafe { std::ffi::CStr::from_ptr(e.pw_name) }.to_string_lossy().into_owned()).unwrap_or_default()
}
