import type { Bridge } from "@/lib/bridge";
import type { Command, CommandError, Device, DeviceView, Diagnosis, Link, Page, Point, Push, PushBody, Snapshot, TunnelCommand, TunnelView } from "@/lib/contract";
import engine from "./scenes.json";

/**
 * 开发和测试用的示例数据。快照由 Rust 状态机算出，见 crates/vncue-core/src/engine_scenes.rs，
 * 这里只把时间换成现在，并模拟主进程对操作的反应。
 */
type Recorded = { snapshot: Snapshot; diagnoses: Record<string, Diagnosis[]> };
export type SceneName = keyof typeof engine;
const recorded = engine as unknown as Record<SceneName, Recorded>;

/** 主进程的时间从开机算起，换成现在，避免每次打开都显示很久以前测量。 */
function load(name: SceneName): Recorded {
  const { snapshot, diagnoses } = structuredClone(recorded[name]);
  const shift = Date.now() - snapshot.now;
  const later = <T extends { measuredAt: number | null }>(x: T): T => ({ ...x, measuredAt: x.measuredAt === null ? null : x.measuredAt + shift });
  const diagnosis = (d: Diagnosis): Diagnosis => ({ ...later(d), routes: d.routes.map(later) });
  return {
    snapshot: { ...snapshot, now: Date.now(), devices: snapshot.devices.map((d) => ({ ...d, routes: d.routes.map(later) })) },
    diagnoses: Object.fromEntries(Object.entries(diagnoses).map(([id, list]) => [id, list.map(diagnosis)])),
  };
}

export const base = (over: Partial<Snapshot> = {}): Snapshot => ({ ...load("searching").snapshot, access: "granted", ...over });

/** 以状态机算出的一台设备为底，换成别的名称。 */
export function device(id: string, name: string, link: Link | null, ms: number | null, over: Partial<DeviceView> = {}, cfg: Partial<Device> = {}): DeviceView {
  const like = load(link === null ? "offline" : link === "wifi" ? "wifi" : "wired").snapshot.devices[0]!;
  const rename = (c: Command | null): Command | null => (c && "device" in c ? ({ ...c, device: id } as Command) : c);
  return {
    ...like,
    config: { ...like.config, id, name, hosts: [`${id}.local`], instance: name, ...cfg },
    isDefault: false,
    latencyMs: ms,
    action: rename(like.action),
    alternative: rename(like.alternative),
    ...over,
  };
}

const pages: Partial<Record<SceneName, Page>> = { update: "about", downloading: "about", ready: "about", rejected: "about" };
export const scenes = Object.keys(engine) as SceneName[];
const isScene = (name: string): name is SceneName => name in engine;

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

export function demoBridge(name: string): Fake {
  const scene: SceneName = isScene(name) ? name : "wired";
  const { snapshot, diagnoses } = load(scene);
  let snap = snapshot;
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
      push({ type: "navigate", page: pages[scene] ?? "home", device: null });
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
      return `VNCue 1.0.0  macOS 27.0 aarch64\n\nMac 1${full ? ` ${d?.config.name}` : ""}\n  USB Direct: up 1 ms\n  ${full ? d?.routes[0]?.address : "169.254.x.x"}\n`;
    },
    async saveReport(full) {
      fake.calls.push(`save:${full}`);
      if (fake.fail) {
        const error = fake.fail;
        fake.fail = null;
        throw error;
      }
    },
    async remember() {},
  };

  function apply(c: Command) {
    switch (c.type) {
      case "watch": {
        if (c.nearby && !snap.searching) update((s) => ({ ...s, searching: true }));
        const d = snap.devices.find((x) => x.config.id === c.device);
        const found = d && diagnoses[d.config.id]?.find((x) => x.service === c.service);
        const diagnosis = found ? { ...found, points: history(found.problem !== null, Date.now()) } : null;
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
        edit(c.device, (x) => ({ ...x, name: c.draft.name, route: c.draft.route, sshUser: c.draft.sshUser || null, sshPort: c.draft.sshPort, share: c.draft.share || null, tailnet: c.draft.tailnet, tailnetOff: c.draft.tailnetOff }));
        if (c.draft.makeDefault) apply({ type: "setDefault", device: c.device });
        break;
      }
      case "setDefault":
        update((s) => ({ ...s, defaultDevice: c.device, devices: s.devices.map((d) => ({ ...d, isDefault: d.config.id === c.device })) }));
        break;
      case "remove":
        update((s) => ({ ...s, devices: s.devices.filter((d) => d.config.id !== c.device) }));
        break;
      case "addDevice":
        update((s) => {
          const n = s.nearby.find((x) => x.host === c.host)!;
          const added = device(n.host.replace(".local", ""), n.name, n.link, n.latencyMs, { isDefault: s.devices.length === 0 }, { icon: n.icon });
          return { ...s, devices: [...s.devices, added], nearby: s.nearby.filter((x) => x !== n), defaultDevice: s.defaultDevice ?? added.config.id };
        });
        break;
      case "addManual":
        update((s) => ({ ...s, devices: [...s.devices, device(c.host, c.name || c.host, null, null, { isDefault: s.devices.length === 0 })] }));
        break;
      case "confirmIdentity":
        update((s) => ({ ...s, devices: s.devices.map((d) => (d.config.id === c.device ? load("wired").snapshot.devices[0]! : d)) }));
        break;
      case "scanFingerprint":
        update((s) => ({ ...s, fingerprint: { kind: "scanning", device: c.device } }));
        setTimeout(() => {
          const changed = snap.devices.find((d) => d.config.id === c.device)?.changedFingerprint;
          update((s) => ({ ...s, fingerprint: { kind: "found", device: c.device, fingerprint: changed ?? "SHA256:Zk3v9QmT1sLw7RxB4nHc0YpE8uJd5GaFExampleOnly0", matchesSaved: changed ? false : null, elsewhere: false } }));
        }, 400);
        break;
      case "trustFingerprint":
        update((s) => {
          const wired = load("wired").snapshot.devices[0]!;
          const next = (d: DeviceView) => ({ ...(d.changedFingerprint ? wired : d), config: { ...d.config, sshFingerprint: c.fingerprint } });
          return { ...s, fingerprint: null, devices: s.devices.map((d) => (d.config.id === c.device ? next(d) : d)) };
        });
        break;
      case "change":
        update((s) => ({
          ...s,
          settings: { ...s.settings, [c.change.key]: c.change.value },
          facts: c.change.key === "launchAtLogin" ? { ...s.facts, login: c.change.value ? "on" : "off" } : c.change.key === "language" ? { ...s.facts, lang: c.change.value === "en" ? "en" : "zh" } : s.facts,
        }));
        break;
      case "tunnel":
        tunnel(c.action);
        break;
      case "openWindow":
        push({ type: "navigate", page: c.page, device: c.device });
        break;
    }
  }

  function tunnel(a: TunnelCommand) {
    const change = (f: (d: DeviceView) => DeviceView) => update((s) => ({ ...s, devices: s.devices.map((d) => ("device" in a && d.config.id === a.device ? f(d) : d)) }));
    const inside = (f: (v: TunnelView) => TunnelView) => change((d) => (d.tunnel ? { ...d, tunnel: f(d.tunnel) } : d));
    switch (a.kind) {
      case "pair":
        return change((d) => ({ ...d, pairing: { step: "signingIn", error: null } }));
      case "installPeer":
        return change((d) => ({ ...d, pairing: { step: "installing", error: null } }));
      case "cancelPair":
        return change((d) => ({ ...d, pairing: null }));
      case "unpair":
        return change((d) => ({ ...d, tunnel: null }));
      case "auto":
        return inside((v) => ({ ...v, auto: a.on, state: a.on ? "up" : "off" }));
      case "receive":
        return inside((v) => ({ ...v, receive: a.on }));
      case "share":
        return inside((v) => ({ ...v, shared: v.shared.map((s) => (s.service === a.service ? { ...s, on: a.on } : s)) }));
      case "web":
        return inside((v) => ({ ...v, web: a.on }));
      case "allow":
        return inside((v) => ({ ...v, ports: v.ports.map((p) => (p.port === a.port ? { ...p, allowed: a.on } : p)) }));
    }
  }
  return fake;
}
