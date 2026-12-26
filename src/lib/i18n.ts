import type { CommandError, FailReason, InvalidInput, Lang, Link, Reason, RoutePolicy, Service } from "./contract";
import { shared } from "./shared";

/** 菜单、通知和命令行也会用到的文案只写在 Rust 里，少一项这里就报错。 */
type Shared = Record<
  Lang,
  {
    words: Record<string, string>;
    links: Record<Link, string>;
    useNow: Record<Link, string>;
    useOnce: Record<Link, string>;
    continueOn: Record<Link, string>;
    services: Record<Service, string>;
    reasons: Record<Reason, string>;
    failures: Record<Service, Record<FailReason, string>>;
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
  addName: (name: string) => `添加 ${name}`,
  // 连接
  returnTo: "回到",
  endOldFirst: "先结束旧的会话，再重新连接",
  showReason: "查看原因",
  copied: "已复制",
  // 状态
  dropped: "已断开",
  // 设备页
  autoOpen: "插线时自动打开",
  autoOpenNeedsTrust: "还没核对 SSH 指纹，插线时只提醒",
  verify: "核对…",
  verified: "已核对",
  setDefault: "设为默认",
  isDefault: "默认设备",
  more: "更多",
  back: "返回",
  // 更多
  name: "名称",
  followDefault: "跟随默认",
  sshUser: "SSH 用户名",
  currentUser: "当前用户",
  sshPort: "SSH 端口",
  sshFingerprint: "SSH 指纹",
  share: "共享文件夹",
  chooseOnOpen: "打开时再选",
  tailscale: "Tailscale",
  notLinked: "未关联",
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
  save: "保存",
  discard: "放弃",
  cancel: "取消",
  unsavedTitle: "保存改动？",
  unsavedNote: (names: string) => `${names} 有改动没保存。`,
  conflictTitle: (field: string) => `${field}在别处改过，留哪个？`,
  conflictMine: "你正在输入的",
  conflictTheirs: "刚刚保存的",
  empty: "空",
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
  findTitle: "找到另一台 Mac",
  findNote: "查找时不上传任何数据",
  find: "查找",
  searching: "正在查找",
  addManually: "手动添加",
  useThis: "使用这台",
  anotherOne: "换一台",
  whichOnes: "哪几台是你的？",
  addCount: (n: number) => (n ? `添加 ${n} 台` : "添加"),
  makeDefault: (name: string) => `把 ${name} 设为默认`,
  emptyTitle: "在另一台 Mac 上打开它",
  emptyNote: "系统设置 › 通用 › 共享。打开后会自动出现",
  screenSharing: "屏幕共享",
  deniedTitle: "允许 VNCue 使用本地网络",
  openSystemSettings: "打开系统设置",
  doneTitle: "点这里就能连",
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
  latencyMs: "延迟 ms",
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
  latency: "延迟",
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
  menuBarLatency: "菜单栏显示延迟",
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
  addName: (name) => `Add ${name}`,
  returnTo: "Return",
  endOldFirst: "End the current session first, then reconnect",
  showReason: "Show Reason",
  copied: "Copied",
  dropped: "Disconnected",
  autoOpen: "Open when plugged in",
  autoOpenNeedsTrust: "SSH fingerprint not verified yet, so you’ll only get a reminder",
  verify: "Verify…",
  verified: "Verified",
  setDefault: "Default Mac",
  isDefault: "Default Mac",
  more: "More",
  back: "Back",
  name: "Name",
  followDefault: "Use Default",
  sshUser: "SSH user name",
  currentUser: "Current user",
  sshPort: "SSH port",
  sshFingerprint: "SSH fingerprint",
  share: "Shared folder",
  chooseOnOpen: "Ask when opening",
  tailscale: "Tailscale",
  notLinked: "Not Linked",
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
  save: "Save",
  discard: "Discard",
  cancel: "Cancel",
  unsavedTitle: "Save changes?",
  unsavedNote: (names) => `${names} has unsaved changes.`,
  conflictTitle: (field) => `${field} was changed elsewhere. Keep which one?`,
  conflictMine: "What you’re typing",
  conflictTheirs: "Just saved",
  empty: "Empty",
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
  findTitle: "Find your other Mac",
  findNote: "Nothing is uploaded while searching",
  find: "Search",
  searching: "Searching",
  addManually: "Add Manually",
  useThis: "Use This Mac",
  anotherOne: "Choose Another",
  whichOnes: "Which ones are yours?",
  addCount: (n) => (n === 0 ? "Add" : n === 1 ? "Add 1 Mac" : `Add ${n} Macs`),
  makeDefault: (name) => `Make ${name} the default`,
  emptyTitle: "Turn this on on the other Mac",
  emptyNote: "System Settings › General › Sharing. It will show up here by itself",
  screenSharing: "Screen Sharing",
  deniedTitle: "Allow VNCue to use your local network",
  openSystemSettings: "Open System Settings",
  doneTitle: "Click here to connect",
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
  latencyMs: "Latency, ms",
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
  latency: "Latency",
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
  menuBarLatency: "Show latency in menu bar",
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
  willInstallOnQuit: "Will be installed when you quit",
  licenses: "Licenses",
  loadFailed: "Couldn’t connect to VNCue",
  notice: "Notice",
};

const all = { zh, en };

export const texts = (lang: Lang): Texts => all[lang];

export const linkName = (lang: Lang, link: Link) => common[lang].links[link];
export const useNowText = (lang: Lang, link: Link) => common[lang].useNow[link];
export const useOnceText = (lang: Lang, link: Link) => common[lang].useOnce[link];
export const continueOnText = (lang: Lang, link: Link) => common[lang].continueOn[link];
export const serviceName = (lang: Lang, service: Service) => common[lang].services[service];
export const reasonText = (lang: Lang, reason: Reason) => common[lang].reasons[reason];
export const failureText = (lang: Lang, service: Service, reason: FailReason) => common[lang].failures[service][reason];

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

export const formatMs = (ms: number) => (ms < 1 ? "<1 ms" : `${Math.round(ms)} ms`);
