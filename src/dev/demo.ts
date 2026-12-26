import type { Bridge } from "@/lib/bridge";
import type { Command, CommandError, Device, DeviceView, Diagnosis, Glyph, Link, NearbyView, Page, Point, Push, PushBody, RouteView, Snapshot } from "@/lib/contract";

/** 开发和测试用的示例数据，全部为虚构的名称和文档专用地址。 */

const ADDRESS: Record<Link, [string, string]> = {
  usb: ["en6", "169.254.10.2"],
  thunderbolt: ["bridge0", "169.254.20.2"],
  ethernet: ["en7", "192.0.2.40"],
  wifi: ["en0", "192.0.2.24"],
  other: ["en9", "198.51.100.7"],
  tailscale: ["utun4", "100.64.0.8"],
};

export const route = (link: Link, latencyMs: number | null, over: Partial<RouteView> = {}): RouteView => ({
  link,
  state: latencyMs === null ? "absent" : "up",
  latencyMs,
  iface: latencyMs === null ? null : ADDRESS[link][0],
  address: latencyMs === null ? null : ADDRESS[link][1],
  port: latencyMs === null ? null : 5900,
  error: null,
  measuredAt: latencyMs === null ? null : Date.now() - 3_000,
  chosen: false,
  inUse: false,
  ...over,
});

const config = (id: string, name: string, over: Partial<Device> = {}): Device => ({
  id,
  rev: 1,
  name,
  icon: "mini",
  hosts: [`${id}.local`],
  instance: name,
  route: null,
  autoOpen: false,
  sshUser: null,
  sshPort: null,
  sshFingerprint: null,
  share: null,
  tailnet: null,
  ...over,
});

export function device(id: string, name: string, link: Link | null, ms: number | null, over: Partial<DeviceView> = {}, cfg: Partial<Device> = {}): DeviceView {
  const wired = link === "usb" || link === "thunderbolt" || link === "ethernet";
  const glyph: Glyph = link === null ? "offline" : wired ? "wired" : "wireless";
  const connect: Command = { type: "connect", device: id, service: "screen", via: { kind: "best" } };
  return {
    config: config(id, name, cfg),
    isDefault: false,
    policy: { kind: "auto" },
    glyph,
    link,
    latencyMs: ms,
    primary: link === null ? { kind: "search" } : { kind: "open" },
    action: link === null ? { type: "refresh" } : connect,
    secondary: link === null ? { kind: "showReason" } : null,
    alternative: link === null ? { type: "openWindow", page: "diagnose", device: id } : null,
    session: { kind: "none" },
    failure: null,
    identity: [],
    autoOpenNeedsTrust: false,
    routes: [route("usb", wired ? ms : null, { chosen: wired }), route("wifi", link === null ? null : 46, { chosen: link === "wifi" }), route("tailscale", null)],
    reason: link === null ? "noPath" : wired ? "direct" : "wifiNoWire",
    ...over,
  };
}

const nearby = (host: string, name: string, link: Link, latencyMs: number, icon: NearbyView["icon"] = "mini"): NearbyView => ({ host, name, icon, link, latencyMs, services: ["screen", "ssh"] });

export function base(over: Partial<Snapshot> = {}): Snapshot {
  return {
    version: 1,
    now: Date.now(),
    access: "granted",
    searching: true,
    icon: "wired",
    iconLatencyMs: 1,
    devices: [],
    defaultDevice: null,
    nearby: [],
    settings: {
      launchAtLogin: false,
      shortcut: "Control+Super+KeyV",
      appearance: "auto",
      defaultRoute: { kind: "auto" },
      wiredWaitSecs: 8,
      terminal: "terminal",
      iconAnimation: true,
      menuBarLatency: false,
      notifyChanges: true,
      language: "auto",
    },
    facts: { version: "1.0.0", lang: "zh", update: { kind: "idle" }, login: "off", shortcutTaken: false, cliPath: null, windowFailed: false },
    tailnet: { kind: "stopped" },
    fingerprint: null,
    diagnosis: null,
    ...over,
  };
}

const mini = (link: Link | null = "usb", ms: number | null = 1, over: Partial<DeviceView> = {}) => device("mac-mini", "我的 Mac mini", link, ms, { isDefault: true, ...over });
const one = (d: DeviceView, over: Partial<Snapshot> = {}) => base({ devices: [d], defaultDevice: d.config.id, nearby: [nearby("study-imac.local", "书房 iMac", "wifi", 38, "imac")], ...over });

function many(): Snapshot {
  return base({
    devices: [
      mini("usb", 1, { session: { kind: "observed", link: "usb" }, primary: { kind: "return" } }),
      device("study-imac", "书房 iMac", "wifi", 38, { session: { kind: "handedOff", link: "wifi" } }, { icon: "imac" }),
      device("mac-studio", "Mac Studio", "thunderbolt", 1, {}, { icon: "studio" }),
      device("old-macbook", "旧 MacBook", "wifi", 46, { glyph: "identifying", primary: { kind: "openWhenReady", armed: false } }, { icon: "laptop" }),
      device("living-mini", "客厅 Mac mini", null, null),
    ],
    defaultDevice: "mac-mini",
    nearby: [nearby("meeting-mini.local", "会议室 Mac mini", "wifi", 41)],
  });
}

type Scene = { snapshot: Snapshot; page?: Page };

export const scenes: Record<string, () => Scene> = {
  wired: () => ({ snapshot: one(mini()) }),
  wifi: () => ({ snapshot: one(mini("wifi", 46)) }),
  linking: () => ({
    snapshot: one(mini("wifi", null, { glyph: "identifying", reason: "identifying", primary: { kind: "openWhenReady", armed: false }, secondary: { kind: "useNow", link: "wifi" }, alternative: { type: "refresh" }, routes: [route("usb", 1, { state: "checking", latencyMs: null }), route("wifi", 46), route("tailscale", null)] })),
  }),
  upgrade: () => ({ snapshot: one(mini("wifi", 46, { primary: { kind: "switchToWired", link: "usb" }, session: { kind: "observed", link: "wifi" }, routes: [route("usb", 1, { chosen: true }), route("wifi", 46, { inUse: true }), route("tailscale", null)] })) }),
  offline: () => ({ snapshot: one(mini(null, null)) }),
  failed: () => ({
    snapshot: one(mini("wifi", 46, { glyph: "attention", failure: "serviceOff", primary: { kind: "retry" }, secondary: { kind: "copyAddress" }, alternative: { type: "copyAddress", device: "mac-mini", service: "screen" }, reason: "serviceSilent", routes: [route("usb", 1, { state: "down", latencyMs: null, error: "refused" }), route("wifi", 46, { state: "down", latencyMs: null, error: "refused" }), route("tailscale", null)] })),
  }),
  identity: () => ({
    snapshot: one(mini("wifi", 46, { glyph: "attention", primary: { kind: "pickIdentity" }, identity: [{ host: "mac-mini.local", name: "Mac mini", link: "usb", known: true }, { host: "mac-mini-2.local", name: "Mac mini", link: "wifi", known: false }] })),
  }),
  many: () => ({ snapshot: many() }),
  first: () => ({ snapshot: base({ access: "unknown", searching: false }) }),
  searching: () => ({ snapshot: base() }),
  found: () => ({ snapshot: base({ nearby: [nearby("mac-mini.local", "Mac mini", "usb", 1)] }) }),
  list: () => ({ snapshot: base({ nearby: [nearby("mac-mini.local", "Mac mini", "usb", 1), nearby("study-imac.local", "书房 iMac", "wifi", 38, "imac"), nearby("mac-mini-2.local", "Mac mini", "wifi", 46)] }) }),
  denied: () => ({ snapshot: base({ access: "denied", searching: false }) }),
  update: () => ({ snapshot: one(mini(), { facts: { ...base().facts, update: { kind: "available", version: "1.1.0" } } }), page: "about" }),
  downloading: () => ({ snapshot: one(mini(), { facts: { ...base().facts, update: { kind: "downloading", version: "1.1.0", percent: 62 } } }), page: "about" }),
  ready: () => ({ snapshot: one(mini(), { facts: { ...base().facts, update: { kind: "ready", version: "1.1.0" } } }), page: "about" }),
  rejected: () => ({ snapshot: one(mini(), { facts: { ...base().facts, update: { kind: "rejected" } } }), page: "about" }),
};

/** 前半分钟走 Wi‑Fi，中间断一次，之后插线。 */
function history(bad: boolean, now: number): Point[] {
  const wifi = [44, 52, 41, 47, 59, 45, 39, 50, 54, 43, 46, 49, 42];
  const out: Point[] = [];
  for (let s = 58; s >= 1; s--) {
    const at = now - s * 1000;
    out.push({ at, link: "wifi", segment: 1, ms: (bad && s < 28) || (s < 44 && s > 38) ? null : wifi[s % wifi.length]! });
    if (!bad && s < 28) out.push({ at, link: "usb", segment: 2, ms: s % 9 === 0 ? 1.9 : 1 });
  }
  return out;
}

export type Fake = Bridge & { sent: Command[]; push(body: PushBody): void; update(change: (s: Snapshot) => Snapshot): void; fail: CommandError | null; calls: string[]; snapshot(): Snapshot };

export function demoBridge(name: string, scene: Scene = (scenes[name] ?? scenes.wired!)()): Fake {
  let snap = scene.snapshot;
  let send: ((p: Push) => void) | null = null;
  let seq = 0;
  const push = (body: PushBody) => send?.({ window: 1, seq: ++seq, body });
  const update = (change: (s: Snapshot) => Snapshot) => {
    snap = { ...change(snap), version: snap.version + 1, now: Date.now() };
    push({ type: "snapshot", snapshot: snap });
  };
  const edit = (id: string, change: (c: Device) => Device) => update((s) => ({ ...s, devices: s.devices.map((d) => (d.config.id === id ? { ...d, config: { ...change(d.config), rev: d.config.rev + 1 } } : d)) }));

  const fake: Fake = {
    sent: [],
    calls: [],
    fail: null,
    push,
    update,
    snapshot: () => snap,
    async attach(onPush) {
      send = onPush;
      push({ type: "navigate", page: scene.page ?? "home", device: null });
      push({ type: "snapshot", snapshot: snap });
      return 1;
    },
    async resync() {
      fake.calls.push("resync");
      push({ type: "snapshot", snapshot: snap });
    },
    async run(c) {
      if (c.type !== "watch") fake.sent.push(c);
      if (fake.fail && c.type !== "watch") {
        const error = fake.fail;
        fake.fail = null;
        throw error;
      }
      apply(c);
    },
    async report(full) {
      const d = snap.devices[0];
      return `VNCue 1.0.0  macOS 27.0 aarch64\n\nMac 1${full ? ` ${d?.config.name}` : ""}\n  USB Direct: up 1 ms\n  ${full ? ADDRESS.usb[1] : "169.254.x.x"}\n`;
    },
    async saveReport(full) {
      fake.calls.push(`save:${full}`);
    },
    async setDirty(dirty) {
      fake.calls.push(`dirty:${dirty}`);
    },
    async remember() {},
    async close(quit) {
      fake.calls.push(`close:${quit}`);
    },
  };

  function apply(c: Command) {
    switch (c.type) {
      case "watch": {
        const d = snap.devices.find((x) => x.config.id === c.device);
        const bad = d?.failure === "serviceOff";
        const diagnosis: Diagnosis | null = d
          ? {
              device: d.config.id,
              service: c.service,
              routes: d.routes,
              reason: d.reason,
              measuredAt: Date.now() - 3_000,
              points: history(bad, Date.now()),
              checks: [{ service: "screen", ok: !bad, error: bad ? "refused" : null }, { service: "ssh", ok: true, error: null }, { service: "files", ok: false, error: "refused" }],
              problem: c.service === "screen" ? d.failure : null,
            }
          : null;
        if (diagnosis || snap.diagnosis) update((s) => ({ ...s, diagnosis }));
        break;
      }
      case "startSearch":
        update((s) => ({ ...s, searching: true, access: "granted" }));
        break;
      case "setAutoOpen":
        edit(c.device, (d) => ({ ...d, autoOpen: c.on }));
        break;
      case "saveDevice": {
        const d = snap.devices.find((x) => x.config.id === c.device)!;
        if (d.config.rev !== c.baseRev) throw { type: "conflict", current: d.config } satisfies CommandError;
        if (!c.draft.name.trim()) throw { type: "invalid", field: "name" } satisfies CommandError;
        edit(c.device, (x) => ({ ...x, name: c.draft.name, route: c.draft.route, sshUser: c.draft.sshUser || null, sshPort: c.draft.sshPort, share: c.draft.share || null, tailnet: c.draft.tailnet }));
        if (c.draft.isDefault) apply({ type: "setDefault", device: c.device });
        break;
      }
      case "setDefault":
        update((s) => ({ ...s, defaultDevice: c.device, devices: s.devices.map((d) => ({ ...d, isDefault: d.config.id === c.device })) }));
        break;
      case "remove":
        update((s) => ({ ...s, devices: s.devices.filter((d) => d.config.id !== c.device) }));
        break;
      case "addDevices":
        update((s) => {
          const added = s.nearby.filter((n) => c.hosts.includes(n.host)).map((n) => device(n.host.replace(".local", ""), n.name, n.link, n.latencyMs, { isDefault: n.host === c.default }, { icon: n.icon }));
          return { ...s, devices: [...s.devices, ...added], nearby: s.nearby.filter((n) => !c.hosts.includes(n.host)), defaultDevice: s.defaultDevice ?? added[0]?.config.id ?? null };
        });
        break;
      case "addManual":
        update((s) => ({ ...s, devices: [...s.devices, device(c.host, c.name || c.host, null, null, { isDefault: s.devices.length === 0 })] }));
        break;
      case "confirmIdentity":
        update((s) => ({ ...s, devices: s.devices.map((d) => (d.config.id === c.device ? mini() : d)) }));
        break;
      case "scanFingerprint":
        update((s) => ({ ...s, fingerprint: { kind: "scanning", device: c.device } }));
        setTimeout(() => update((s) => ({ ...s, fingerprint: { kind: "found", device: c.device, fingerprint: "SHA256:Zk3v9QmT1sLw7RxB4nHc0YpE8uJd5GaFExampleOnly0", matchesSaved: null } })), 400);
        break;
      case "change":
        update((s) => ({
          ...s,
          settings: { ...s.settings, [c.change.key]: c.change.value },
          facts: c.change.key === "launchAtLogin" ? { ...s.facts, login: c.change.value ? "on" : "off" } : c.change.key === "language" ? { ...s.facts, lang: c.change.value === "en" ? "en" : "zh" } : s.facts,
        }));
        break;
      case "openWindow":
        push({ type: "navigate", page: c.page, device: c.device });
        break;
    }
  }
  return fake;
}
