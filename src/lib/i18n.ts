import type { CommandError, FailReason, InvalidInput, Lang, Link, PairError, PairStep, Reason, ReconnectState, RoutePolicy, Service, TunnelProblem, TunnelState } from "./contract";
import { shared } from "./shared";

/** 菜单、通知和命令行也会用到的文案只写在 Rust 里，少一项这里就报错。 */
type Shared = Record<
  Lang,
  {
    words: Record<string, string>;
    links: Record<Link, string>;
    useNow: Record<Link, string>;
    useOnce: Record<Link, string>;

    services: Record<Service, string>;
    reasons: Record<Reason, string>;
    failures: Record<Service, Record<FailReason, string>>;
    tunnelStates: Record<TunnelState, string>;
    tunnelProblems: Record<TunnelProblem, string>;
  }
>;
const common = shared satisfies Shared;

const zh = {
  ...common.zh.words,
  // 侧边栏
  allMacs: "全部设备",
  findMac: "查找 Mac",
  diagnose: "诊断",
  settings: "设置",
  about: "关于",
  add: "添加",
  addName: (name: string) => `添加并打开 ${name}`,
  // 连接
  returnTo: "回到",
  expiryStatus: (state: ReconnectState) => ({off: "", manual: "需手动重连", waiting: "正在核对共享", armed: "到期可自动重连", reconnecting: "正在重新连接", handedOff: "请在屏幕共享中继续", media: "已观测到双向 UDP"})[state],
  waitingDirect: "正在等待直连恢复",
  showReason: "查看原因",
  copied: "已复制",
  // 状态
  dropped: "已断开",
  // 设备页
  autoOpen: "插线时自动打开",
  autoOpenNeedsTrust: "还没认出对方的 SSH 指纹，插线时只提醒",
  setDefault: "设为默认",
  isDefault: "默认设备",
  more: "更多",
  back: "返回",
  // 隧道
  pairNote: "互传文件，打开对方的开发服务，插线时自动打开",
  justPaired: "已配对。把文件拖到菜单栏图标，就能传过去",
  turnOnLogin: (name: string) => `在 ${name} 上打开“远程登录”`,
  turnOnLoginNote: "系统设置 › 通用 › 共享。打开后自动继续",
  peerUser: "对方的登录用户名",
  peerUserNote: "没登录上，和这台不同时填",
  goOn: "继续",
  tunnelOff: "和对方的连接已关闭",
  pairAgain: "重新配对",
  dismiss: "关闭",
  openSharing: "打开“共享”设置",
  installPeerTitle: (name: string) => `在“${name}”上安装 VNCue？`,
  installPeerNote: "对方还没有 VNCue。会复制到它的“应用程序”并启动。",
  autoReconnect: "到期后自动重连",
  autoReconnectNote: "仅在前台另开一次，保留旧窗口。系统可能要求登录",
  allowReconnect: "允许对方到期后重连",
  allowReconnectNote: "仅在系统确认共享到期时告知对方，仍需通过系统认证",
  receiveFiles: "拖文件过来",
  receiveFilesNote: "存到“下载”",
  sharedWithPeer: "对方可以使用",
  shareNamed: (name: string) => `对方可以使用${name}`,
  turnedOffHere: "这台 Mac 没有打开",
  webServers: "网页开发服务",
  everyUser: "对方 Mac 上的所有用户都能访问",
  otherPorts: "其他端口",
  noPorts: "无",
  portCount: (n: number) => `${n} 个`,
  noDevServices: "没有程序在监听端口",
  notRunning: "没有运行",
  openNamed: (name: string) => `打开 ${name}`,
  unpair: "解除配对…",
  unpairConfirm: "解除",
  unpairTitle: (name: string) => `解除与“${name}”的配对？`,
  unpairNote: "隧道会断开，两边为它生成的密钥都会删除。你自己的 SSH 登录不受影响。",
  // 更多
  name: "名称",
  followDefault: "跟随默认",
  connection: "连接信息",
  automaticShort: "自动",
  custom: "自定",
  autoValue: (value: string | number) => `自动，${value}`,
  sshUser: "登录用户名",
  sshUserNote: "对方 Mac 的账户，打开 SSH 终端时用",
  sshPort: "SSH 端口",
  share: "共享文件夹",
  chooseOnOpen: "打开时再选",
  tailscale: "Tailscale",
  tailnetUnused: "不使用",
  tailnetMissing: "没有安装 Tailscale",
  tailnetSignedOut: "Tailscale 还没登录",
  tailnetStopped: "Tailscale 已关闭",
  tailnetManual: "填写地址…",
  tailnetAddress: "Tailscale 地址",
  nodeOffline: (name: string) => `${name}（离线）`,
  remove: "移除…",
  removeConfirm: "移除",
  removeTitle: (name: string) => `移除“${name}”？`,
  removeNote: "系统里保存的密码不受影响。",
  cancel: "取消",
  rename: "改名",
  // 指纹
  trustTitle: "和那台 Mac 上的一样吗？",
  trustNote: "在那台 Mac 的终端里运行命令，对比 SHA256 后面的内容。",
  trustChanged: "和之前保存的不一样。确认换过系统或电脑再继续。",
  trustSame: "和保存的一致",
  trustElsewhere: "读到新指纹的那条线路已经断开，这次读的是另一条。仍要在那台 Mac 上对比，一样才恢复连接。",
  scanning: "正在读取",
  scanFailed: "没有读到，对方可能没打开远程登录",
  copyKeyCommand: "复制查看命令",
  same: "一样",
  done: "好",
  changedTitle: "SSH 指纹变了",
  changedNote: "换过电脑或重装过系统时会这样。如果都没有，先不要连接。核对之前 VNCue 不会连接这台 Mac。",
  changedSaved: "之前保存的",
  changedFound: "后来读到的",
  // 身份
  identityTitle: "哪一台是你的？",
  seenBefore: "上次用过",
  firstSeen: "第一次见",
  thisOne: "就是这台",
  noneOfThese: "都不是",
  // 查找
  searching: "正在查找",
  searchNote: "在另一台 Mac 的“系统设置 › 通用 › 共享”里打开屏幕共享",
  addManually: "手动添加",
  anotherOne: "不是这台",
  whichOnes: "打开哪一台？",
  nextTime: "以后点菜单栏图标就能连",
  nextTimeLogin: "以后点菜单栏图标就能连，登录时自动启动",
  deniedTitle: "允许 VNCue 使用本地网络",
  openSystemSettings: "打开系统设置",
  host: "主机名或地址",
  hostExample: "mac-mini.local",
  autoName: "自动读取",
  nearbyMore: (n: number) => `附近还有 ${n} 台`,
  // 诊断
  recheck: "重新检测",
  exportReport: "导出诊断",
  exportTitle: "导出这些内容",
  exportFull: "包含完整地址和设备名",
  store: "存储…",
  details: "详细信息",
  latencyMs: "TCP 延迟 ms",
  lastMinute: "最近 1 分钟",
  noResponse: "无回应",
  collecting: "正在采样",
  chartLabel: (parts: string) => `延迟曲线：${parts}`,
  wiredAbsent: "未插线",
  wifiAbsent: "未发现",
  down: "不通",
  measured: (seconds: number) => (seconds < 3 ? "刚刚测量" : seconds < 60 ? `${seconds} 秒前测量` : `${Math.floor(seconds / 60)} 分钟前测量`),
  switchDevice: "切换设备",
  service: "服务",
  interface: "接口",
  address: "地址",
  port: "端口",
  mediaUnknown: "媒体状态未确认",
  latency: "TCP 延迟",
  useSsh: "改用 SSH",
  available: "可用",
  unavailable: "不可用",
  checking: "正在检查",
  // 设置
  launchAtLogin: "登录时启动",
  loginNeedsApproval: "还需要在系统设置里允许",
  loginUnavailable: "把 VNCue 放到“应用程序”后可用",
  saveFailed: "没有保存成功",
  shortcut: "快捷键",
  shortcutNone: "未设置",
  shortcutRecording: "按下新的组合",
  shortcutTaken: "已被占用，换一个",
  shortcutWeak: "要包含 ⌃、⌥ 或 ⌘",
  clear: "清除",
  appearance: "外观",
  auto: "自动",
  light: "浅色",
  dark: "深色",
  advanced: "高级",
  defaultRoute: "默认线路",
  waitForWired: "等待有线",
  seconds: (n: number) => `${n} 秒`,
  terminalApp: "打开 SSH 用",
  terminal: "终端",
  copyOnly: "只复制命令",
  iconAnimation: "图标动画",
  menuBarLatency: "平时也在菜单栏显示延迟",
  notifyChanges: "线路变化时提醒",
  language: "语言",
  followSystem: "跟随系统",
  cli: "终端命令 vncue",
  install: "安装",
  reset: "恢复默认设置",
  resetAction: "恢复…",
  resetTitle: "恢复默认设置？",
  resetNote: "收藏的设备会保留。",
  resetConfirm: "恢复",
  // 关于
  checkUpdate: "检查更新",
  checkingUpdate: "正在检查",
  upToDate: "已是最新版本",
  later: "以后",
  update: "更新",
  downloading: (v: string) => `正在下载 ${v}`,
  readyToInstall: (v: string) => `${v} 已就绪`,
  installOnQuit: "退出时安装",
  relaunch: "重新打开",
  updateRejected: (v: string) => `安装包没有通过校验，继续使用 ${v}`,
  updateFailed: "没有连上更新服务",
  manualDownload: "手动下载",
  willInstallOnQuit: "退出时会自动安装",
  autoUpdate: "自动更新",
  licenses: "许可",
  // 窗口
  loadFailed: "没有连上 VNCue",
  notice: "提示",
};

export type Texts = typeof zh;

const en: Texts = {
  ...common.en.words,
  allMacs: "All Macs",
  findMac: "Find a Mac",
  diagnose: "Diagnostics",
  settings: "Settings",
  about: "About",
  add: "Add",
  addName: (name) => `Add and open ${name}`,
  returnTo: "Return",
  expiryStatus: (state: ReconnectState) => ({off: "", manual: "Manual reconnect", waiting: "Checking session", armed: "Ready to reconnect on expiry", reconnecting: "Reconnecting", handedOff: "Continue in Screen Sharing", media: "Bidirectional UDP observed"})[state],
  waitingDirect: "Waiting for the direct connection",
  showReason: "Show Reason",
  copied: "Copied",
  dropped: "Disconnected",
  autoOpen: "Open when plugged in",
  autoOpenNeedsTrust: "The other Mac isn’t verified yet, so you’ll only get a reminder",
  setDefault: "Default Mac",
  isDefault: "Default Mac",
  more: "More",
  back: "Back",
  name: "Name",
  followDefault: "Use Default",
  connection: "Connection",
  automaticShort: "Automatic",
  custom: "Custom",
  autoValue: (value) => `Automatic, ${value}`,
  sshUser: "User name",
  sshUserNote: "The account on the other Mac, used for SSH Terminal",
  sshPort: "SSH port",
  share: "Shared folder",
  chooseOnOpen: "Ask when opening",
  tailscale: "Tailscale",
  tailnetUnused: "Don’t Use",
  tailnetMissing: "Tailscale isn’t installed",
  tailnetSignedOut: "Tailscale is signed out",
  tailnetStopped: "Tailscale is off",
  tailnetManual: "Enter Address…",
  tailnetAddress: "Tailscale address",
  nodeOffline: (name) => `${name} (offline)`,
  remove: "Remove…",
  removeConfirm: "Remove",
  removeTitle: (name) => `Remove “${name}”?`,
  removeNote: "Passwords saved by macOS aren’t affected.",
  cancel: "Cancel",
  rename: "Rename",
  trustTitle: "Does it match the one on that Mac?",
  trustNote: "Run the command in Terminal on that Mac and compare the part after SHA256.",
  trustChanged: "This doesn’t match the saved one. Continue only if that Mac was replaced or reinstalled.",
  trustSame: "Matches the saved one",
  trustElsewhere: "The route that showed the new fingerprint is gone, so this was read over another one. Compare it on that Mac before you connect again.",
  scanning: "Reading",
  scanFailed: "Couldn’t read it. Remote Login may be off on that Mac",
  copyKeyCommand: "Copy Command",
  same: "It Matches",
  done: "Done",
  changedTitle: "The SSH fingerprint changed",
  changedNote: "This happens when that Mac was replaced or reinstalled. If neither happened, don’t connect yet. VNCue won’t connect to this Mac until you verify it.",
  changedSaved: "Saved before",
  changedFound: "Seen later",
  identityTitle: "Which one is yours?",
  seenBefore: "Used before",
  firstSeen: "New",
  thisOne: "This One",
  noneOfThese: "None of These",
  searching: "Searching",
  searchNote: "On the other Mac, turn on Screen Sharing in System Settings › General › Sharing",
  addManually: "Add Manually",
  anotherOne: "Not This One",
  whichOnes: "Which one do you want to open?",
  nextTime: "Next time, connect from the menu bar icon",
  nextTimeLogin: "Next time, connect from the menu bar icon. VNCue opens at login",
  deniedTitle: "Allow VNCue to use your local network",
  openSystemSettings: "Open System Settings",
  host: "Host name or address",
  hostExample: "mac-mini.local",
  autoName: "Automatic",
  nearbyMore: (n) => `${n} more nearby`,
  recheck: "Check Again",
  exportReport: "Export Diagnostics",
  exportTitle: "Export the following",
  exportFull: "Include full addresses and names",
  store: "Save…",
  details: "Details",
  latencyMs: "TCP latency, ms",
  lastMinute: "Last minute",
  noResponse: "No response",
  collecting: "Collecting samples",
  chartLabel: (parts) => `Latency: ${parts}`,
  wiredAbsent: "No cable",
  wifiAbsent: "Not found",
  down: "Unreachable",
  measured: (s) => (s < 3 ? "Measured just now" : s < 60 ? `Measured ${s} s ago` : `Measured ${Math.floor(s / 60)} min ago`),
  switchDevice: "Switch Mac",
  service: "Service",
  interface: "Interface",
  address: "Address",
  port: "Port",
  mediaUnknown: "Media unconfirmed",
  latency: "TCP latency",
  useSsh: "Use SSH Instead",
  available: "Available",
  unavailable: "Unavailable",
  checking: "Checking",
  launchAtLogin: "Open at login",
  loginNeedsApproval: "Needs your approval in System Settings",
  loginUnavailable: "Available after moving VNCue to Applications",
  saveFailed: "Couldn’t save",
  shortcut: "Shortcut",
  shortcutNone: "None",
  shortcutRecording: "Press new keys",
  shortcutTaken: "Already in use. Try another",
  shortcutWeak: "Include ⌃, ⌥ or ⌘",
  clear: "Clear",
  appearance: "Appearance",
  auto: "Auto",
  light: "Light",
  dark: "Dark",
  advanced: "Advanced",
  defaultRoute: "Default route",
  waitForWired: "Wait for wired",
  seconds: (n) => `${n} s`,
  terminalApp: "Open SSH with",
  terminal: "Terminal",
  copyOnly: "Copy command only",
  iconAnimation: "Animate icon",
  menuBarLatency: "Always show latency in menu bar",
  notifyChanges: "Notify when routes change",
  language: "Language",
  followSystem: "System",
  cli: "Command line tool vncue",
  install: "Install",
  reset: "Restore defaults",
  resetAction: "Restore…",
  resetTitle: "Restore default settings?",
  resetNote: "Your saved Macs are kept.",
  resetConfirm: "Restore",
  checkUpdate: "Check for Updates",
  checkingUpdate: "Checking",
  upToDate: "You’re up to date",
  later: "Later",
  update: "Update",
  downloading: (v) => `Downloading ${v}`,
  readyToInstall: (v) => `${v} is ready`,
  installOnQuit: "Install on Quit",
  relaunch: "Relaunch",
  updateRejected: (v) => `The update failed verification. Still using ${v}`,
  updateFailed: "Couldn’t reach the update service",
  manualDownload: "Download Manually",
  pairNote: "Send files, open its dev servers, and connect when plugged in",
  justPaired: "Paired. Drag files onto the menu bar icon to send them",
  turnOnLogin: (name) => `Turn on Remote Login on ${name}`,
  turnOnLoginNote: "System Settings › General › Sharing. Continues by itself",
  peerUser: "User name on that Mac",
  peerUserNote: "Couldn’t sign in. Fill in if it’s different",
  goOn: "Continue",
  tunnelOff: "The connection to the other Mac is off",
  pairAgain: "Pair Again",
  dismiss: "Dismiss",
  openSharing: "Open Sharing Settings",
  installPeerTitle: (name) => `Install VNCue on “${name}”?`,
  installPeerNote: "The other Mac doesn’t have VNCue yet. It will be copied to its Applications folder and opened.",
  autoReconnect: "Reconnect on expiry",
  autoReconnectNote: "Open once in a new window while active. macOS may ask you to sign in.",
  allowReconnect: "Allow this Mac to reconnect",
  allowReconnectNote: "Report confirmed expiry only. macOS still handles authentication.",
  receiveFiles: "Send files here",
  receiveFilesNote: "Saved to Downloads",
  sharedWithPeer: "The other Mac can use",
  shareNamed: (name) => `Let the other Mac use ${name}`,
  turnedOffHere: "Off on this Mac",
  webServers: "Web dev servers",
  everyUser: "Every user on the other Mac can reach them",
  otherPorts: "Other ports",
  noPorts: "None",
  portCount: (n) => `${n} ports`,
  noDevServices: "No programs are listening on a port",
  notRunning: "Not running",
  openNamed: (name) => `Open ${name}`,
  unpair: "Unpair…",
  unpairConfirm: "Unpair",
  unpairTitle: (name) => `Unpair from “${name}”?`,
  unpairNote: "The tunnel closes and the keys made for it are deleted on both Macs. Your own SSH access isn’t affected.",
  willInstallOnQuit: "Will be installed when you quit",
  autoUpdate: "Update automatically",
  licenses: "Licenses",
  loadFailed: "Couldn’t connect to VNCue",
  notice: "Notice",
};

const all = { zh, en };

export const texts = (lang: Lang): Texts => all[lang];

export const linkName = (lang: Lang, link: Link) => common[lang].links[link];
export const useNowText = (lang: Lang, link: Link) => common[lang].useNow[link];
export const useOnceText = (lang: Lang, link: Link) => common[lang].useOnce[link];

export const serviceName = (lang: Lang, service: Service) => common[lang].services[service];
export const reasonText = (lang: Lang, reason: Reason) => common[lang].reasons[reason];
export const failureText = (lang: Lang, service: Service, reason: FailReason) => common[lang].failures[service][reason];

export const tunnelStateText = (lang: Lang, state: TunnelState) => common[lang].tunnelStates[state];
export const tunnelProblemText = (lang: Lang, problem: TunnelProblem) => common[lang].tunnelProblems[problem];

const pairSteps: Record<PairStep, [string, string]> = {
  signingIn: ["正在登录对方", "Signing in"],
  terminal: ["在终端里登录对方，密码只输入一次", "Sign in to the other Mac in Terminal. You only need to do this once"],
  checking: ["正在检查对方", "Checking the other Mac"],
  waitingLogin: ["等对方打开远程登录", "Waiting for Remote Login on the other Mac"],
  askInstall: ["对方还没有 VNCue", "The other Mac doesn’t have VNCue yet"],
  installing: ["正在安装到对方", "Installing on the other Mac"],
  exchanging: ["正在交换公钥", "Exchanging public keys"],
  verifying: ["正在确认隧道能连通", "Checking that the tunnel works"],
};

const pairErrors: Record<PairError, [string, string]> = {
  unreachable: ["现在连不上对方", "Can’t reach the other Mac right now"],
  loginOff: ["对方没有打开远程登录。请在对方打开，或到对方那台上发起配对", "Remote Login is off on the other Mac. Turn it on there, or start pairing from that Mac"],
  hostKey: ["对方的主机公钥和以前的不同，已停止。先确认是不是同一台 Mac", "The other Mac’s host key has changed, so pairing stopped. Make sure it’s the same Mac"],
  signIn: ["没有登录成功", "Couldn’t sign in"],
  timedOut: ["等待超时", "Timed out"],
  noDesktop: ["对方没有用这个账户登录到桌面", "That account isn’t logged in to the desktop on the other Mac"],
  unsupported: ["对方需要 Apple 芯片和 macOS 14 或更新版本", "The other Mac needs Apple silicon and macOS 14 or later"],
  notPackaged: ["对方没有 VNCue，请在对方安装后再试", "The other Mac doesn’t have VNCue. Install it there, then try again"],
  install: ["没有装到对方", "Couldn’t install on the other Mac"],
  incompatible: ["对方的 VNCue 版本不兼容，请都更新到最新版", "The VNCue versions aren’t compatible. Update both Macs"],
  notVerified: ["登录成功，但隧道没有连通，已撤销", "Signed in, but the tunnel didn’t connect. Changes were undone"],
  failed: ["配对没有成功", "Pairing failed"],
};

export const pairStepText = (lang: Lang, step: PairStep) => pairSteps[step][lang === "zh" ? 0 : 1];
export const pairErrorText = (lang: Lang, error: PairError) => pairErrors[error][lang === "zh" ? 0 : 1];

const invalid: Record<InvalidInput, [string, string]> = {
  name: ["换一个名称", "Try another name"],
  host: ["主机名或地址不对", "Not a valid host name or address"],
  user: ["用户名不对", "Not a valid user name"],
  port: ["端口在 1 到 65535 之间", "Use a port from 1 to 65535"],
  share: ["文件夹名称不对", "Not a valid folder name"],
  fingerprint: ["指纹不对", "Not a valid fingerprint"],
  shortcut: ["换一个组合", "Try other keys"],
};

export function errorText(lang: Lang, error: CommandError): string {
  const pick = (a: string, b: string) => (lang === "zh" ? a : b);
  switch (error.type) {
    case "invalid":
      return invalid[error.field][lang === "zh" ? 0 : 1];
    case "alreadyAdded":
      return pick("已经添加过了", "Already added");
    case "noAddress":
      return pick("还没有地址", "No address yet");
    case "saveFailed":
      return pick("没有保存成功", "Couldn’t save");
    case "shortcutTaken":
      return pick("已被占用，换一个", "Already in use. Try another");
    case "unknownDevice":
      return pick("这台 Mac 已经不在列表里", "That Mac is no longer in the list");
    case "conflict":
      return pick("在别处改过", "Changed elsewhere");
    case "notAllowed":
      return pick("现在不能这样做", "Not available right now");
    case "failed":
      return error.message;
  }
}

export function policyName(lang: Lang, policy: RoutePolicy): string {
  if (policy.kind === "auto") return texts(lang).automatic;
  if (policy.kind === "wiredOnly") return texts(lang).wiredOnly;
  return linkName(lang, policy.link);
}

/** 与 text.rs 的 `format_ms` 一致。 */
export const formatMs = (ms: number) => (ms < 0.1 ? "<0.1 ms" : ms < 9.95 ? `${ms.toFixed(1)} ms` : `${Math.round(ms)} ms`);
