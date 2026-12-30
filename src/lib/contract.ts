// 由 crates/vncue-core/src/contract.rs 生成，请勿手动修改。

export type Service = "screen" | "ssh" | "files";

export type Link = "usb" | "thunderbolt" | "ethernet" | "wifi" | "other" | "tailscale";

export type RoutePolicy = { "kind": "auto" } | { "kind": "wiredOnly" } | { "kind": "only", "link": Link };

export type ProbeError = "refused" | "timeout" | "unreachable" | "noAddress" | "denied" | "wrongService" | "routeMismatch";

export type InvalidInput = "name" | "host" | "user" | "port" | "share" | "fingerprint" | "shortcut";

export type DeviceIcon = "mini" | "imac" | "studio" | "laptop";

export type Tailnet = { "kind": "node", id: string, name: string, } | { "kind": "address", address: string, };

export type ChangedFingerprint = { fingerprint: string, address: string, };

export type AllowedPort = { port: number, program: string, };

export type Tunnel = { pair: string,
/**
 * 对方设备的标识。
 */
peer: string, user: string, port: number, hostKey: string | null, auto: boolean,
/**
 * 不开放给对方的系统服务。
 */
hidden: Array<Service>,
/**
 * 自动开放识别出来的网页开发服务。
 */
web: boolean, allowed: Array<AllowedPort>,
/**
 * 是否收下对方拖过来的文件。
 */
autoReconnect: boolean, allowReconnect: boolean, receive: boolean,
/**
 * 每项服务上次用的入口端口。
 */
entries: { [key in string]?: number }, };

export type Device = { id: string,
/**
 * 编辑冲突检查用，每次修改加一。
 */
rev: number, name: string, icon: DeviceIcon,
/**
 * 用户确认过的主机名或地址。
 */
hosts: Array<string>,
/**
 * 广播中的电脑名称，仅用于发现同名冲突。
 */
instance: string | null,
/**
 * `None` 表示跟随默认线路。
 */
route: RoutePolicy | null, autoOpen: boolean, sshUser: string | null, sshPort: number | null, sshFingerprint: string | null,
/**
 * 读到过与保存的不同的指纹，核对前不连接。重启后仍然有效。
 */
changedFingerprint: ChangedFingerprint | null, share: string | null,
/**
 * 为空时按名称自动对应，见 [`crate::engine::Engine`]。
 */
tailnet: Tailnet | null,
/**
 * 不用 Tailscale 连接这台设备，也不自动对应。
 */
tailnetOff: boolean, tunnel: Tunnel | null, };

export type DeviceDraft = { name: string, route: RoutePolicy | null,
/**
 * 用户在这份草稿里打开了“设为默认”。只能设为默认，不能取消。
 */
makeDefault: boolean, sshUser: string, sshPort: number | null, share: string, tailnet: Tailnet | null, tailnetOff: boolean, };

export type Appearance = "auto" | "light" | "dark";

export type Language = "auto" | "zh" | "en";

export type Terminal = "terminal" | "copy";

export type Settings = { launchAtLogin: boolean,
/**
 * 登录时启动已经由用户决定过，或自动打开过一次，之后不再自动改。
 */
loginDecided: boolean, shortcut: string | null, appearance: Appearance, defaultRoute: RoutePolicy, wiredWaitSecs: number, terminal: Terminal, iconAnimation: boolean, menuBarLatency: boolean, notifyChanges: boolean, language: Language,
/**
 * 自动检查和下载更新，只在构建时配置了更新源才有作用。
 */
autoUpdate: boolean, };

export type SettingChange = { "key": "launchAtLogin", "value": boolean } | { "key": "shortcut", "value": string | null } | { "key": "appearance", "value": Appearance } | { "key": "defaultRoute", "value": RoutePolicy } | { "key": "wiredWaitSecs", "value": number } | { "key": "terminal", "value": Terminal } | { "key": "iconAnimation", "value": boolean } | { "key": "menuBarLatency", "value": boolean } | { "key": "notifyChanges", "value": boolean } | { "key": "language", "value": Language } | { "key": "autoUpdate", "value": boolean };

export type Via = { "kind": "best" } | { "kind": "wired" } | { "kind": "once", "link": Link } | { "kind": "whenWired" };

export type Page = "home" | "find" | "all" | "device" | "diagnose" | "settings" | "about";

export type TunnelCommand = { "kind": "pair", device: string, user: string | null, } | { "kind": "cancelPair", device: string, } | { "kind": "installPeer", device: string, } | { "kind": "unpair", device: string, } | { "kind": "auto", device: string, on: boolean, } | { "kind": "retry", device: string, } | { "kind": "share", device: string, service: Service, on: boolean, } | { "kind": "web", device: string, on: boolean, } | { "kind": "allow", device: string, port: number, program: string, on: boolean, } | { "kind": "open", device: string, offer: string, } | { "kind": "copy", device: string, offer: string, } | { "kind": "autoReconnect", device: string, on: boolean, } | { "kind": "allowReconnect", device: string, on: boolean, } | { "kind": "receive", device: string, on: boolean, } | { "kind": "showSend" } | { "kind": "retrySend" } | { "kind": "cancelSend" } | { "kind": "showReceived" };

export type Command = { "type": "connect", device: string, service: Service, via: Via, } | { "type": "connectDefault" } | { "type": "confirmClosed", device: string, } | { "type": "cancel", device: string, service: Service, } | { "type": "startSearch" } | { "type": "refresh" } | { "type": "copyAddress", device: string, service: Service, } | { "type": "copySshCommand", device: string, } | { "type": "addDevice", host: string, } | { "type": "addManual", host: string, name: string, } | { "type": "saveDevice", device: string, baseRev: number, draft: DeviceDraft, } | { "type": "setDefault", device: string, } | { "type": "setAutoOpen", device: string, on: boolean, } | { "type": "setRoute", device: string, route: RoutePolicy | null, } | { "type": "rename", device: string, name: string, } | { "type": "remove", device: string, } | { "type": "confirmIdentity", device: string, host: string, } | { "type": "rejectIdentity", device: string, } | { "type": "copyKeyCommand" } | { "type": "scanFingerprint", device: string, } | { "type": "trustFingerprint", device: string, fingerprint: string, } | { "type": "change", change: SettingChange, } | { "type": "resetSettings" } | { "type": "watch", viewing: string | null, device: string | null, service: Service, nearby: boolean, } | { "type": "openWindow", page: Page, device: string | null, } | { "type": "openPrivacySettings" } | { "type": "openLoginSettings" } | { "type": "openSharingSettings" } | { "type": "installCli" } | { "type": "tunnel", action: TunnelCommand, } | { "type": "refreshTailnet" } | { "type": "checkUpdate" } | { "type": "downloadUpdate" } | { "type": "installUpdate", now: boolean, } | { "type": "cancelUpdate" } | { "type": "manualDownload" } | { "type": "quit" };

export type CommandError = { "type": "unknownDevice" } | { "type": "invalid", field: InvalidInput, } | { "type": "conflict", current: Device, } | { "type": "alreadyAdded" } | { "type": "noAddress" } | { "type": "saveFailed" } | { "type": "shortcutTaken" } | { "type": "notAllowed" } | { "type": "failed", message: string, };

export type Reason = "direct" | "wired" | "wifiNoWire" | "wifiWireDown" | "tailscale" | "otherNetwork" | "chosen" | "identifying" | "needsWire" | "chosenDown" | "serviceSilent" | "noPath";

export type Lang = "zh" | "en";

export type Glyph = "wired" | "wireless" | "identifying" | "opening" | "dropped" | "offline" | "attention" | "usingWired" | "usingWireless" | "watchedWired" | "watchedWireless";

export type Access = "unknown" | "granted" | "denied";

export type FailReason = "appFailed" | "serviceOff" | "silent" | "wireTimeout" | "checkWindow" | "routeMismatch" | "noRoute" | "needsWire" | "chosenDown" | "manualOnly" | "identityUnknown" | "identityChanged" | "canceled";

export type Primary = { "kind": "open" } | { "kind": "opening" } | { "kind": "openWhenReady", armed: boolean, } | { "kind": "return" } | { "kind": "recover" } | { "kind": "openWhenWired", armed: boolean, } | { "kind": "search" } | { "kind": "retry" } | { "kind": "pickIdentity" } | { "kind": "verifyIdentity" };

export type Secondary = { "kind": "useNow", link: Link, } | { "kind": "useOnce", link: Link, } | { "kind": "showReason" } | { "kind": "confirmClosed" };

export type SessionView = { "kind": "none" } | { "kind": "handedOff", link: Link, } | { "kind": "observed", link: Link, };

export type RouteState = "up" | "checking" | "down" | "absent";

export type RouteView = { link: Link, state: RouteState, latencyMs: number | null, iface: string | null, address: string | null, port: number | null, error: ProbeError | null, measuredAt: number | null, chosen: boolean, inUse: boolean, };

export type IdentityCandidate = { host: string, name: string, link: Link | null, known: boolean, };

export type ServiceFailure = { service: Service, reason: FailReason, };

export type TunnelProblem = "hostKey" | "denied" | "version" | "loginOff";

export type TunnelState = "off" | "waiting" | "connecting" | "up" | "switching" | "backoff" | "blocked";

export type OfferView = { id: string, service: Service | null, name: string, address: string | null, };

export type ShareView = { service: Service, on: boolean,
/**
 * 系统里已经打开。
 */
available: boolean, };

export type PortView = { port: number, program: string, allowed: boolean, running: boolean,
/**
 * 认出是网页开发服务，由总开关决定开不开放。
 */
web: boolean, };

export type ReconnectState = "off" | "manual" | "waiting" | "armed" | "reconnecting" | "handedOff" | "media";

export type TunnelView = { auto: boolean, state: TunnelState, problem: TunnelProblem | null,
/**
 * 走哪条线路。由对方连过来时不知道。
 */
link: Link | null,
/**
 * 对方开放的服务。
 */
offers: Array<OfferView>,
/**
 * 向对方开放的系统服务。
 */
shared: Array<ShareView>,
/**
 * 是否自动开放网页开发服务。
 */
web: boolean, ports: Array<PortView>, reconnect: ReconnectState, autoReconnect: boolean, allowReconnect: boolean,
/**
 * 是否收下对方拖过来的文件。
 */
receive: boolean,
/**
 * 现在可以拖文件给对方。
 */
accepts: boolean, };

export type SendingView = { name: string, percent: number, state: SendState,
/**
 * 后面还排着几批。
 */
queued: number, };

export type PairStep = "signingIn" | "terminal" | "checking" | "waitingLogin" | "askInstall" | "installing" | "exchanging" | "verifying";

export type PairError = "unreachable" | "loginOff" | "hostKey" | "signIn" | "timedOut" | "noDesktop" | "unsupported" | "notPackaged" | "install" | "incompatible" | "notVerified" | "failed";

export type PairingView = { step: PairStep, error: PairError | null, };

export type AutoConnection = {
/**
 * 配对时得知的登录用户名。没有配对时为空，由系统决定。
 */
user: string | null, port: number,
/**
 * 名称唯一对应的 Tailscale 节点。
 */
tailnet: string | null, };

export type MediaActivity = { local: string, remote: string, iface: string, ports: Array<number>, received: number, sent: number, };

export type SendState = "sending" | "paused" | "failed";

export type DeviceView = { config: Device,
/**
 * 有同名设备时，用来区分的主机名。
 */
alias: string | null, isDefault: boolean,
/**
 * 实际生效的线路设置（设备自己的，或默认线路）。
 */
policy: RoutePolicy, glyph: Glyph, link: Link | null, latencyMs: number | null, primary: Primary,
/**
 * 主按钮要执行的操作，菜单和窗口共用。正在打开时为空。
 */
action: Command | null, secondary: Secondary | null, alternative: Command | null, session: SessionView, failure: FailReason | null,
/**
 * 最近一次打开终端或文件夹失败的原因。
 */
serviceFailure: ServiceFailure | null,
/**
 * 正在打开的终端或文件夹。
 */
opening: Array<Service>, identity: Array<IdentityCandidate>,
/**
 * 现在可以打开的服务。界面据此启用按钮，不自行判断。
 */
services: Array<Service>,
/**
 * 与保存的不同时，新读到的 SSH 指纹。
 */
changedFingerprint: string | null,
/**
 * 开了自动打开，但还没核对指纹：只会提醒，不会自动打开。
 */
autoOpenNeedsTrust: boolean,
/**
 * 没有填写时自动采用的连接信息。
 */
auto: AutoConnection,
/**
 * 没有配对时为空。
 */
tunnel: TunnelView | null, pairing: PairingView | null,
/**
 * 屏幕共享的三条线路，供菜单和设备页使用。
 */
routes: Array<RouteView>, reason: Reason, };

export type ViewerView = {
/**
 * 认不出是哪台时为它的地址。
 */
name: string,
/**
 * 收藏过的设备。
 */
device: string | null, icon: DeviceIcon, link: Link | null, latencyMs: number | null, };

export type NearbyView = { host: string, name: string, icon: DeviceIcon, link: Link | null, latencyMs: number | null, services: Array<Service>, };

export type Point = { at: number, link: Link,
/**
 * 接口或网络变化后换段，曲线不跨段相连。
 */
segment: number, ms: number | null, };

export type ServiceCheck = { service: Service,
/**
 * `None` 表示还在检测。
 */
ok: boolean | null, error: ProbeError | null, };

export type Diagnosis = {
/**
 * 只有同一目标在同一采样窗口内有双向增量才有值。
 */
media: MediaActivity | null, device: string, service: Service, routes: Array<RouteView>, reason: Reason, measuredAt: number | null, points: Array<Point>, checks: Array<ServiceCheck>, problem: FailReason | null, };

export type UpdateState = { "kind": "manualOnly" } | { "kind": "idle" } | { "kind": "checking" } | { "kind": "upToDate" } | { "kind": "available", version: string, } | { "kind": "downloading", version: string, percent: number | null, } | { "kind": "ready", version: string, } | { "kind": "rejected" } | { "kind": "failed" };

export type LoginState = "off" | "on" | "needsApproval" | "unavailable";

export type Facts = { version: string, lang: Lang, update: UpdateState, login: LoginState, shortcutTaken: boolean, cliPath: string | null, windowFailed: boolean, };

export type TailnetNode = { id: string, name: string, address: string, online: boolean,
/**
 * 与这台 Mac 属于同一个 Tailscale 用户。
 */
mine: boolean, };

export type TailnetState = { "kind": "notInstalled" } | { "kind": "signedOut" } | { "kind": "stopped" } | { "kind": "running", "nodes": Array<TailnetNode> };

export type FingerprintView = { "kind": "scanning", device: string, } | { "kind": "found", device: string, fingerprint: string, matchesSaved: boolean | null,
/**
 * 之前读到不同指纹的那条线路已经不在，这次是在别的线路上读到的。
 */
elsewhere: boolean, } | { "kind": "failed", device: string, };

export type Snapshot = { version: number, now: number, access: Access, searching: boolean, icon: Glyph, iconLatencyMs: number | null,
/**
 * 正在控制这台 Mac 的设备。
 */
viewers: Array<ViewerView>, devices: Array<DeviceView>, defaultDevice: string | null, nearby: Array<NearbyView>, settings: Settings, facts: Facts, tailnet: TailnetState, fingerprint: FingerprintView | null, diagnosis: Diagnosis | null, sending: SendingView | null, };

export type Push = { window: number, seq: number, body: PushBody, };

export type PushBody = { "type": "snapshot", snapshot: Snapshot, } | { "type": "navigate", page: Page, device: string | null, };
