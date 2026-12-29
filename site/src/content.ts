/** 页面文案。标题写成短句数组，每个短句不会在中间换行。 */

export const REPO = "https://github.com/congwa/VNCue";
export const NPM = "https://www.npmjs.com/package/@cong_wa/vncue";
export const INSTALL = ["npm install -g @cong_wa/vncue", "vncue"];

export type Lang = "zh" | "en";
/** 各语言网页相对站点根目录的位置。 */
export const PATHS: Record<Lang, string> = { en: "", zh: "zh/" };
export const LANG_KEY = "vncue-lang";

/** 反引号中的内容以等宽字体显示。 */
const zh = {
  title: "VNCue：从菜单栏远程控制另一台 Mac",
  description: "macOS 菜单栏应用，用来打开另一台 Mac 的屏幕、终端和文件。按设备名连接，插了数据线走直连，没插走 Wi‑Fi。",
  nav: { label: "主导航", how: "功能", numbers: "延迟", opens: "所需设置" },
  hero: {
    title: ["远程控制", "另一台 Mac"],
    lead: "macOS 菜单栏应用，打开另一台 Mac 的屏幕、终端和文件。",
    body: "按设备名连接，不用查 IP。插了数据线走直连，没插走 Wi‑Fi。",
    install: "安装",
    how: "查看功能",
  },
  acts: [
    {
      title: ["按设备名连接，", "不用查 IP"],
      body: "换线、换接口、换网络后，另一台 Mac 的 IP 可能会变。VNCue 会自动更新已收藏设备的地址。",
    },
    {
      title: ["插数据线，", "自动走直连"],
      body: "用数据线连接两台 Mac，VNCue 会自动识别，新的连接优先走这条线。",
    },
    {
      title: ["没插线时，", "走 Wi‑Fi"],
      body: "不在同一个网络时，可以走 Tailscale，两台登录同一个账户就行。也可以设成“仅限有线”，不插线就不连接。",
    },
    {
      title: ["可以收藏", "多台 Mac"],
      body: "收藏两台以上时，菜单会列出所有设备，点击就打开屏幕共享。按 `⌃⌘V` 直接打开常用的那台。",
    },
    {
      title: ["菜单栏图标", "显示连接状态"],
      body: "实线：有线。点线：无线。三个点依次亮起：正在识别。断线闪动：连接断开。",
    },
  ],
  numbers: {
    title: ["数据线 0.5 毫秒，", "Wi‑Fi 46 毫秒"],
    chart: "两台 Mac 之间的平均网络延迟",
    rows: ["Wi‑Fi", "数据线直连"],
    note: "同两台 Mac，每条线路各测 8 次 ping 的平均值。样本很少，结果取决于你的网络。这是网络延迟，不是画面延迟。",
  },
  opens: {
    title: ["另一台 Mac", "只要打开共享"],
    head: ["功能", "使用的应用", "另一台 Mac 要开启"],
    rows: [
      ["查看和控制屏幕", "屏幕共享", "屏幕共享"],
      ["运行命令", "终端（SSH）", "远程登录"],
      ["访问文件", "访达", "文件共享"],
    ],
    privacy: "开关在“系统设置 › 通用 › 共享”，不用安装 VNCue。VNCue 不需要账号，不上传数据，密码由系统应用处理。",
  },
  install: {
    title: ["下载安装"],
    copy: "复制",
    copied: "已复制",
    releases: "在 npm 上查看",
    notes: [
      "需要 Apple 芯片的 Mac、macOS 14 和 Node.js 18，或更新版本。",
      "第二条命令会把 VNCue 放进“应用程序”并打开。以后升级，把两条命令再运行一次。",
      "也可以在终端里打开屏幕共享：`vncue screen`。",
    ],
  },
  license: "源码公开，仅限非商业用途。PolyForm Noncommercial 1.0.0",
  switchTo: "Switch to English",
};

export type Content = typeof zh;

const en: Content = {
  title: "VNCue: control another Mac from the menu bar",
  description: "A macOS menu bar app that opens the screen, terminal and files of another Mac. Connects by device name, over a direct cable when there is one and Wi‑Fi when there isn’t.",
  nav: { label: "Main", how: "Features", numbers: "Latency", opens: "Setup" },
  hero: {
    title: ["Control", "another Mac"],
    lead: "A macOS menu bar app that opens another Mac’s screen, terminal and files.",
    body: "Connect by device name instead of IP address. Uses a direct cable when one is plugged in, and Wi‑Fi when it isn’t.",
    install: "Install",
    how: "See features",
  },
  acts: [
    {
      title: ["Connect by name,", "not by IP"],
      body: "A new cable, port or network can change the other Mac’s IP address. VNCue updates the address of each saved Mac automatically.",
    },
    {
      title: ["Uses the cable", "when plugged in"],
      body: "Connect two Macs with a data cable. VNCue detects it, and new connections use the cable first.",
    },
    {
      title: ["Uses Wi‑Fi", "without a cable"],
      body: "On a different network, it can use Tailscale when both Macs are signed in to the same account. You can also limit a Mac to wired connections only.",
    },
    {
      title: ["Save", "several Macs"],
      body: "With two or more saved, the menu lists them all. Click one to open Screen Sharing, or press `⌃⌘V` to open your usual one.",
    },
    {
      title: ["The icon shows", "the connection"],
      body: "Solid line: wired. Dots: wireless. Dots lighting up in turn: identifying the link. Blinking broken line: disconnected.",
    },
  ],
  numbers: {
    title: ["Cable 0.5 ms,", "Wi‑Fi 46 ms"],
    chart: "Average network latency between two Macs",
    rows: ["Wi‑Fi", "Direct cable"],
    note: "Average of 8 pings per route between the same two Macs. This is a small sample. Results depend on your network. This is network latency, not display delay.",
  },
  opens: {
    title: ["Turn on sharing", "on the other Mac"],
    head: ["Feature", "App used", "Setting on the other Mac"],
    rows: [
      ["View and control the screen", "Screen Sharing", "Screen Sharing"],
      ["Run commands", "Terminal (SSH)", "Remote Login"],
      ["Access files", "Finder", "File Sharing"],
    ],
    privacy: "The switches are in System Settings › General › Sharing. The other Mac doesn’t need VNCue. No account is required, no data is uploaded, and system apps handle passwords.",
  },
  install: {
    title: ["Install"],
    copy: "Copy",
    copied: "Copied",
    releases: "View on npm",
    notes: [
      "Requires a Mac with Apple silicon, macOS 14 or later and Node.js 18 or later.",
      "The second command puts VNCue in Applications and opens it. To upgrade later, run both commands again.",
      "You can also open Screen Sharing from Terminal: `vncue screen`.",
    ],
  },
  license: "Source available for noncommercial use. PolyForm Noncommercial 1.0.0",
  switchTo: "切换到中文",
};

export const CONTENT: Record<Lang, Content> = { zh, en };
