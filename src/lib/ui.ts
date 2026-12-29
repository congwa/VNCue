import { create } from "zustand";
import { asCommandError, bridge } from "./bridge";
import type { Command, CommandError, DeviceView, Page, Service, Snapshot } from "./contract";

export type Sub = "more" | "info" | "ports" | "advanced" | "details" | null;

type Notice = { id: number; text: string; bad: boolean };

/** 只放界面状态。 */
type Ui = {
  page: Page;
  sub: Sub;
  device: string | null;
  service: Service;
  notice: Notice | null;
  go(page: Page, device?: string | null, sub?: Sub): void;
  setService(service: Service): void;
  tell(text: string, bad?: boolean): void;
};

export const useUi = create<Ui>((set) => ({
  page: "home",
  sub: null,
  device: null,
  service: "screen",
  notice: null,
  go: (page, device, sub = null) => set((s) => ({ page, sub, device: device ?? s.device })),
  setService: (service) => set({ service }),
  tell: (text, bad = false) => set((s) => ({ notice: { id: (s.notice?.id ?? 0) + 1, text, bad } })),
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

/** 提交操作。失败时返回原因，由调用处在原位显示。 */
export async function run(command: Command): Promise<CommandError | null> {
  try {
    await bridge().run(command);
    return null;
  } catch (error) {
    return asCommandError(error);
  }
}
