//! 菜单栏图标下的原生菜单。一台设备时突出一个动作，多台时点哪台开哪台。

use crate::command::{Command, Page, TunnelCommand, Via};
use crate::model::{Link, RoutePolicy, Service};
use crate::prefs::DeviceIcon;
use crate::text::{Lang, T, format_ms};
use crate::view::{Access, DeviceView, Glyph, OfferView, Primary, RouteState, Secondary, SessionView, Snapshot, UpdateState, ViewerView};
use serde::Serialize;

/// 主菜单最多直接列出的设备数。超过时只列四台，另给全部列表。
const MAX_DIRECT: usize = 5;
const DIRECT_WHEN_MANY: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub label: String,
    /// SF Symbols 名称。
    pub symbol: Option<&'static str>,
    /// 名称下面的一行小字：正在用的线路和延迟。
    pub detail: Option<String>,
    /// 右侧的延迟或状态。
    pub badge: Option<String>,
    pub shortcut: Option<String>,
    pub checked: Option<bool>,
    pub command: Option<Command>,
    pub children: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "item")]
pub enum Entry {
    /// 不可点的标题行。
    Title(Item),
    Item(Item),
    Separator,
}

impl Item {
    fn new(label: impl Into<String>, symbol: &'static str) -> Self {
        Self { label: label.into(), symbol: Some(symbol), ..Default::default() }
    }

    fn run(mut self, command: Command) -> Self {
        self.command = Some(command);
        self
    }

    fn badge(mut self, badge: Option<String>) -> Self {
        self.badge = badge;
        self
    }

    fn detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    fn open(mut self, children: Vec<Entry>) -> Self {
        self.children = children;
        self
    }

    /// 没有动作也没有子菜单的条目置灰。
    pub fn enabled(&self) -> bool {
        self.command.is_some() || !self.children.is_empty()
    }
}

pub fn icon_symbol(icon: DeviceIcon) -> &'static str {
    match icon {
        DeviceIcon::Mini => "macmini",
        DeviceIcon::Imac => "desktopcomputer",
        DeviceIcon::Studio => "macstudio",
        DeviceIcon::Laptop => "laptopcomputer",
    }
}

fn link_symbol(link: Link) -> &'static str {
    match link {
        Link::Usb | Link::Thunderbolt | Link::Ethernet => "cable.connector",
        Link::Wifi => "wifi",
        Link::Other => "network",
        Link::Tailscale => "globe",
    }
}

fn show(page: Page, device: Option<&str>) -> Command {
    Command::OpenWindow { page, device: device.map(str::to_owned) }
}

fn primary_item(s: &Snapshot, d: &DeviceView) -> Item {
    let lang = s.facts.lang;
    let (label, symbol): (String, _) = match d.primary {
        _ if d.tunnel.as_ref().is_some_and(|t| t.reconnect == crate::view::ReconnectState::Reconnecting) => {
            (lang.t(T::RetryExpiry).into(), "clock")
        }
        Primary::Open => (lang.t(T::OpenScreen).into(), "display"),
        Primary::Opening => (lang.t(T::Opening).into(), "display"),
        Primary::OpenWhenReady { armed: false } => (lang.t(T::OpenWhenReady).into(), "display"),
        Primary::OpenWhenWired { armed: false } => (lang.t(T::OpenWhenWired).into(), "cable.connector"),
        Primary::OpenWhenReady { armed: true } | Primary::OpenWhenWired { armed: true } => (lang.t(T::Waiting).into(), "clock"),
        Primary::Return => (lang.t(T::ReturnToScreen).into(), "display"),
        Primary::Recover => (lang.t(T::Recover).into(), "display"),
        Primary::Search => (lang.t(T::SearchAgain).into(), "arrow.clockwise"),
        Primary::Retry => (lang.t(T::TryAgain).into(), "arrow.clockwise"),
        Primary::PickIdentity => (lang.t(T::WhichOne).into(), icon_symbol(d.config.icon)),
        Primary::VerifyIdentity => (lang.t(T::VerifyFingerprint).into(), "key"),
    };
    let mut item = Item::new(label, symbol);
    if matches!(d.primary, Primary::Open | Primary::Return) && !s.facts.shortcut_taken {
        item.shortcut = s.settings.shortcut.clone();
    }
    item.command = d.action.clone();
    item.detail(live(lang, d))
}

/// 正在使用时的线路和延迟，其他时候已经写在右侧。
fn live(lang: Lang, d: &DeviceView) -> Option<String> {
    d.in_use().then(|| lang.live(d.link, d.latency_ms)).flatten()
}

fn secondary_item(s: &Snapshot, d: &DeviceView) -> Option<Item> {
    let lang = s.facts.lang;
    let item = match d.secondary? {
        Secondary::UseNow { link } => Item::new(lang.use_now(link), link_symbol(link)),
        Secondary::UseOnce { link } => Item::new(lang.use_once(link), link_symbol(link)),
        Secondary::ShowReason => Item::new(lang.t(T::ShowReason), "info.circle"),
        Secondary::ConfirmClosed => Item::new(lang.t(T::ConfirmClosed), "display"),
    };
    Some(item.run(d.alternative.clone()?))
}

/// 设备右侧的状态文字。始终有文字，不只靠图标。
pub fn status_text(lang: Lang, d: &DeviceView) -> String {
    match (d.session, d.glyph) {
        (_, Glyph::Attention) => lang.t(T::NeedsAttention).into(),
        (_, Glyph::Identifying) => lang.t(T::Identifying).into(),
        (_, Glyph::Opening) => lang.t(T::Opening).into(),
        (_, Glyph::Offline | Glyph::Dropped) => lang.t(T::Offline).into(),
        (SessionView::Observed { .. }, _) => lang.t(T::InUse).into(),
        (SessionView::HandedOff { .. }, _) => lang.t(T::HandedOff).into(),
        (SessionView::None, _) => {
            let link = d.link.map(|l| lang.link(l)).unwrap_or_default();
            match d.latency_ms {
                Some(ms) => format!("{link} · {}", format_ms(ms)),
                None => link.into(),
            }
        }
    }
}

fn routes_menu(s: &Snapshot, d: &DeviceView) -> Vec<Entry> {
    let lang = s.facts.lang;
    let id = &d.config.id;
    let policy = |label: T, symbol, route: RoutePolicy| {
        let mut item = Item::new(lang.t(label), symbol).run(Command::SetRoute { device: id.clone(), route: Some(route) });
        item.checked = Some(d.policy == route);
        Entry::Item(item)
    };
    let mut out = vec![
        policy(T::Automatic, "arrow.triangle.branch", RoutePolicy::Auto),
        policy(T::WiredOnly, "cable.connector", RoutePolicy::WiredOnly),
        Entry::Separator,
    ];
    for r in &d.routes {
        let up = r.state == RouteState::Up;
        let badge = match (r.state, r.latency_ms) {
            (RouteState::Up, Some(ms)) => format_ms(ms),
            (RouteState::Checking, _) => lang.t(T::Identifying).into(),
            _ => lang.t(T::NotConnected).into(),
        };
        let mut item = Item::new(lang.link(r.link), link_symbol(r.link)).badge(Some(badge));
        // 点某条线路只作用于这一次连接。
        if up {
            item = item.run(Command::Connect { device: id.clone(), service: Service::Screen, via: Via::Once(r.link) });
        }
        if d.policy == RoutePolicy::Only(r.link) {
            item.checked = Some(true);
        }
        out.push(Entry::Item(item));
    }
    out.push(Entry::Separator);
    let mut copy = Item::new(lang.t(T::CopyAddress), "doc.on.doc");
    if d.changed_fingerprint.is_none() && d.identity.is_empty() && d.routes.iter().any(|r| r.chosen && r.state == RouteState::Up) {
        copy = copy.run(Command::CopyAddress { device: id.clone(), service: Service::Screen });
    }
    out.push(Entry::Item(copy));
    out
}

/// 对方开放的开发服务，点了就打开。`owner` 为真时在右侧写明是哪一台。
fn dev_rows(d: &DeviceView, owner: bool) -> Vec<Entry> {
    let offers = d.tunnel.iter().flat_map(|t| &t.offers).filter(|o| o.service.is_none() && o.address.is_some());
    let row = |o: &OfferView| {
        let action = TunnelCommand::Open { device: d.config.id.clone(), offer: o.id.clone() };
        let item = Item::new(o.name.clone(), "network").run(Command::Tunnel { action });
        Entry::Item(item.badge(owner.then(|| d.label())))
    };
    offers.map(row).collect()
}

/// 隧道要用户处理时才出现。
fn problem_item(lang: Lang, d: &DeviceView, owner: bool) -> Option<Entry> {
    let problem = d.tunnel.as_ref()?.problem?;
    let item = Item::new(lang.tunnel_problem(problem), "exclamationmark.triangle").run(show(Page::Device, Some(&d.config.id)));
    Some(Entry::Item(item.badge(owner.then(|| d.label()))))
}

/// 按住 ⌥ 点开发服务时，改为复制地址。
pub fn alternate(command: Command) -> Command {
    match command {
        Command::Tunnel { action: TunnelCommand::Open { device, offer } } => {
            Command::Tunnel { action: TunnelCommand::Copy { device, offer } }
        }
        other => other,
    }
}

/// 更新已经下载好，点一次就换上新版本。
fn update_item(s: &Snapshot) -> Option<Entry> {
    let UpdateState::Ready { version } = &s.facts.update else { return None };
    let item = Item::new(s.facts.lang.update_to(version), "arrow.down.circle").run(Command::InstallUpdate { now: true });
    Some(Entry::Item(item))
}

fn settings_item(lang: Lang) -> Entry {
    let mut item = Item::new(lang.t(T::Settings), "gearshape").run(show(Page::Settings, None));
    item.shortcut = Some("Super+Comma".into());
    Entry::Item(item)
}

fn quit_item(lang: Lang) -> Entry {
    let mut item = Item::new(lang.t(T::Quit), "power").run(Command::Quit);
    item.shortcut = Some("Super+KeyQ".into());
    Entry::Item(item)
}

fn more_item(lang: Lang) -> Entry {
    let row = |label: T, symbol, page| Entry::Item(Item::new(lang.t(label), symbol).run(show(page, None)));
    Entry::Item(Item::new(lang.t(T::More), "ellipsis.circle").open(vec![
        row(T::AddDevice, "plus", Page::Find),
        row(T::ManageDevices, "macbook.and.iphone", Page::Home),
        row(T::Diagnose, "waveform.path.ecg", Page::Diagnose),
        settings_item(lang),
        Entry::Separator,
        quit_item(lang),
    ]))
}

fn window_retry(s: &Snapshot) -> Option<Entry> {
    let lang = s.facts.lang;
    s.facts.window_failed.then(|| Entry::Item(Item::new(lang.t(T::ReopenWindow), "exclamationmark.triangle").run(show(Page::Home, None))))
}

/// 谁在控制这台 Mac，放在最上面。认识的点了看设备，不认识的去共享设置。
fn watched_rows(s: &Snapshot) -> Vec<Entry> {
    let lang = s.facts.lang;
    if s.viewers.is_empty() {
        return vec![];
    }
    let row = |v: &ViewerView| {
        let command = match &v.device {
            Some(id) => show(Page::Device, Some(id)),
            None => Command::OpenSharingSettings,
        };
        let item = Item::new(v.name.clone(), icon_symbol(v.icon)).run(command);
        Entry::Item(item.detail(lang.live(v.link, v.latency_ms)).badge(Some(lang.t(T::Watching).into())))
    };
    let title = Entry::Title(Item { label: lang.t(T::WatchedTitle).into(), ..Default::default() });
    [title].into_iter().chain(s.viewers.iter().map(row)).chain([Entry::Separator]).collect()
}

pub fn build(s: &Snapshot) -> Vec<Entry> {
    let mut out = watched_rows(s);
    out.extend(main_rows(s));
    out
}

fn main_rows(s: &Snapshot) -> Vec<Entry> {
    let lang = s.facts.lang;
    let denied = s.access == Access::Denied;
    if denied || s.devices.is_empty() {
        let (title, first) = if denied {
            (lang.t(T::NeedsAccess), Item::new(lang.t(T::OpenSystemSettings), "gear").run(Command::OpenPrivacySettings))
        } else {
            ("VNCue", Item::new(lang.t(T::FindMac), "magnifyingglass").run(show(Page::Find, None)))
        };
        let title = Entry::Title(Item { label: title.into(), ..Default::default() });
        let mut out = vec![title, Entry::Item(first)];
        out.extend(window_retry(s));
        out.push(Entry::Separator);
        out.extend(update_item(s));
        out.extend([settings_item(lang), quit_item(lang)]);
        return out;
    }
    let mut out = match s.devices.as_slice() {
        [only] => single(s, only),
        many => list(s, many),
    };
    out.extend(update_item(s));
    out.push(more_item(lang));
    if let Some(sending) = sending_item(s) {
        out.splice(0..0, [Entry::Item(sending), Entry::Separator]);
    }
    out
}

/// 正在传的文件。卡片收起后从这里看进度、重试和取消。
fn sending_item(s: &Snapshot) -> Option<Item> {
    let (lang, sending) = (s.facts.lang, s.sending.as_ref()?);
    let row = |label, symbol, action| Entry::Item(Item::new(lang.t(label), symbol).run(Command::Tunnel { action }));
    let mut rows = vec![row(T::ShowProgress, "rectangle.on.rectangle", TunnelCommand::ShowSend)];
    let failed = sending.state == crate::view::SendState::Failed;
    if failed {
        rows.push(row(T::TryAgain, "arrow.clockwise", TunnelCommand::RetrySend));
    }
    rows.push(row(T::CancelSending, "xmark", TunnelCommand::CancelSend));
    let badge = Some(lang.progress(sending.percent, sending.queued));
    let title = if sending.state == crate::view::SendState::Paused {
        lang.t(T::WaitingTunnel).to_string()
    } else {
        lang.sending_to(&sending.name, failed)
    };
    Some(Item::new(title, "arrow.up.circle").badge(badge).open(rows))
}

fn single(s: &Snapshot, d: &DeviceView) -> Vec<Entry> {
    let lang = s.facts.lang;
    let id = &d.config.id;
    let title = Item::new(d.label(), icon_symbol(d.config.icon)).badge(Some(status_text(lang, d)));
    let mut out = vec![Entry::Title(title), Entry::Item(primary_item(s, d))];
    out.extend(secondary_item(s, d).map(Entry::Item));
    out.extend(window_retry(s));
    let service = |label: T, symbol, service| {
        let item = Item::new(lang.t(label), symbol);
        let usable = d.services.contains(&service);
        Entry::Item(if usable { item.run(Command::Connect { device: id.clone(), service, via: Via::Best }) } else { item })
    };
    out.extend([Entry::Separator, service(T::SshTerminal, "terminal", Service::Ssh), service(T::SharedFolders, "folder", Service::Files)]);
    out.extend(dev_rows(d, false));
    out.extend(problem_item(lang, d, false));
    out.push(Entry::Separator);
    let mut route = Item::new(lang.t(T::Route), "arrow.triangle.branch").open(routes_menu(s, d));
    if d.policy == RoutePolicy::WiredOnly {
        route.badge = Some(lang.t(T::WiredOnly).into());
    }
    out.push(Entry::Item(route));
    out
}

fn list(s: &Snapshot, devices: &[DeviceView]) -> Vec<Entry> {
    let lang = s.facts.lang;
    let reachable = |d: &DeviceView| d.glyph != Glyph::Offline || matches!(d.primary, Primary::OpenWhenWired { .. });
    let row = |d: &DeviceView| {
        let mut item = Item::new(d.label(), icon_symbol(d.config.icon)).badge(Some(status_text(lang, d))).detail(live(lang, d));
        if reachable(d) {
            item.command = d.action.clone();
        }
        Entry::Item(item)
    };
    let title = Entry::Title(Item { label: lang.t(T::OpenScreen).into(), ..Default::default() });
    let mut out = vec![title];
    if devices.len() > MAX_DIRECT {
        out.extend(devices.iter().take(DIRECT_WHEN_MANY).map(row));
        out.push(Entry::Item(Item::new(lang.all_macs(devices.len()), "square.grid.2x2").open(devices.iter().map(row).collect())));
    } else {
        out.extend(devices.iter().map(row));
    }
    out.extend(window_retry(s));
    let service = |label: T, symbol, service| {
        let rows = devices.iter().map(|d| {
            let mut item = Item::new(d.label(), icon_symbol(d.config.icon)).badge(Some(status_text(lang, d)));
            if d.services.contains(&service) {
                item = item.run(Command::Connect { device: d.config.id.clone(), service, via: Via::Best });
            }
            Entry::Item(item)
        });
        Entry::Item(Item::new(lang.t(label), symbol).open(rows.collect()))
    };
    out.extend([Entry::Separator, service(T::SshTerminal, "terminal", Service::Ssh), service(T::SharedFolders, "folder", Service::Files)]);
    let dev: Vec<Entry> = devices.iter().flat_map(|d| dev_rows(d, true)).collect();
    if !dev.is_empty() {
        out.push(Entry::Item(Item::new(lang.t(T::DevServices), "network").open(dev)));
    }
    out.extend(devices.iter().filter_map(|d| problem_item(lang, d, true)));
    out.push(Entry::Separator);
    out
}

/// 图标的可读名称。
pub fn tooltip(s: &Snapshot) -> String {
    let lang = s.facts.lang;
    if let Some(v) = s.viewers.first() {
        return format!("VNCue，{}", lang.watched(&v.name, v.link));
    }
    if s.access == Access::Denied {
        return format!("VNCue，{}", lang.t(T::NeedsAccess));
    }
    let using = s.devices.iter().find(|d| s.icon.is_live() && d.in_use());
    if let Some((d, link)) = using.and_then(|d| Some((d, d.link?))) {
        return format!("VNCue，{}，{}，{}", d.label(), status_text(lang, d), lang.link(link));
    }
    match s.devices.iter().find(|d| d.is_default) {
        Some(d) => format!("VNCue，{}，{}", d.label(), status_text(lang, d)),
        None => "VNCue".into(),
    }
}
