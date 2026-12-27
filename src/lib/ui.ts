import { create } from "zustand";
import { asCommandError, bridge } from "./bridge";
import type { Command, CommandError, Device, DeviceDraft, DeviceView, InvalidInput, Page, Service, Snapshot } from "./contract";

export type Sub = "more" | "advanced" | "details" | "done" | null;

export type Draft = {
  base: DeviceDraft;
  rev: number;
  value: DeviceDraft;
  /** 端口按文本保留，允许输入到一半。 */
  port: string;
  /** 上次保存时没通过的字段，改动后清除。 */
  bad?: InvalidInput;
};

type Notice = { id: number; text: string; bad: boolean };

/** 只放界面状态和未保存的编辑。 */
type Ui = {
  page: Page;
  sub: Sub;
  device: string | null;
  service: Service;
  drafts: Record<string, Draft>;
  notice: Notice | null;
  asking: { quit: boolean } | null;
  go(page: Page, device?: string | null, sub?: Sub): void;
  setService(service: Service): void;
  setDraft(id: string, draft: Draft | null): void;
  tell(text: string, bad?: boolean): void;
  ask(asking: { quit: boolean } | null): void;
};

export const useUi = create<Ui>((set) => ({
  page: "home",
  sub: null,
  device: null,
  service: "screen",
  drafts: {},
  notice: null,
  asking: null,
  go: (page, device, sub = null) => set((s) => ({ page, sub, device: device ?? s.device })),
  setService: (service) => set({ service }),
  setDraft: (id, draft) =>
    set((s) => {
      const { [id]: _, ...rest } = s.drafts;
      return { drafts: draft ? { ...rest, [id]: draft } : rest };
    }),
  tell: (text, bad = false) => set((s) => ({ notice: { id: (s.notice?.id ?? 0) + 1, text, bad } })),
  ask: (asking) => set({ asking }),
}));

/** 把“首页”和已移除的设备换成实际要显示的页面。 */
export function resolve(page: Page, device: string | null, s: Snapshot): { page: Page; device: DeviceView | null } {
  const found = s.devices.find((d) => d.config.id === device) ?? null;
  const fallback = s.devices.find((d) => d.isDefault) ?? s.devices[0] ?? null;
  if (page === "home" || (page === "device" && device !== null && !found) || (page === "all" && s.devices.length < 2)) {
    if (s.devices.length === 0) return { page: "find", device: null };
    if (s.devices.length > 1) return { page: "all", device: fallback };
    return { page: "device", device: fallback };
  }
  if (page === "device" && !fallback) return { page: "find", device: null };
  return { page, device: found ?? fallback };
}

export const toDraft = (d: Device): DeviceDraft => ({
  name: d.name,
  route: d.route,
  // 是不是默认设备会在别处改变，草稿里只记用户有没有要求设为默认。
  makeDefault: false,
  sshUser: d.sshUser ?? "",
  sshPort: d.sshPort,
  share: d.share ?? "",
  tailnet: d.tailnet,
});

export function openDraft(d: DeviceView): Draft {
  const base = toDraft(d.config);
  return { base, rev: d.config.rev, value: base, port: base.sshPort?.toString() ?? "" };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
export const FIELDS = ["name", "route", "sshUser", "sshPort", "share", "tailnet"] as const;
export type Field = (typeof FIELDS)[number];

export const isDirty = (d: Draft) => !same(d.value, d.base) || d.port !== (d.base.sshPort?.toString() ?? "");

/** 三方合并：只有双方都改过、而且结果不同的字段才算冲突。 */
export function merge(draft: Draft, current: DeviceDraft): { value: DeviceDraft; conflicts: Field[] } {
  const value = { ...draft.value };
  const conflicts: Field[] = [];
  for (const f of FIELDS) {
    const mine = !same(draft.value[f], draft.base[f]);
    const theirs = !same(current[f], draft.base[f]);
    if (theirs && !mine) Object.assign(value, { [f]: current[f] });
    else if (theirs && mine && !same(draft.value[f], current[f])) conflicts.push(f);
  }
  return { value, conflicts };
}

/** 提交操作。失败时返回原因，由调用处在原位显示。 */
export async function run(command: Command): Promise<CommandError | null> {
  try {
    await bridge().run(command);
    return null;
  } catch (error) {
    return asCommandError(error);
  }
}
