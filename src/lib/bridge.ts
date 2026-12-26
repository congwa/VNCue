import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { Command, CommandError, Page, Push } from "./contract";

/** 管理窗口与主进程之间的全部通道。只能提交列出的操作。 */
export interface Bridge {
  attach(onPush: (push: Push) => void): Promise<number>;
  resync(): Promise<void>;
  run(command: Command): Promise<void>;
  report(full: boolean): Promise<string>;
  saveReport(full: boolean): Promise<void>;
  setDirty(dirty: boolean): Promise<void>;
  remember(page: Page, device: string | null): Promise<void>;
  close(quit: boolean): Promise<void>;
}

const native: Bridge = {
  attach: (onPush) => invoke("attach", { channel: new Channel<Push>(onPush) }),
  resync: () => invoke("resync"),
  run: (command) => invoke("run", { command }),
  report: (full) => invoke("report", { full }),
  saveReport: (full) => invoke("save_report", { full }),
  setDirty: (dirty) => invoke("set_dirty", { dirty }),
  remember: (page, device) => invoke("remember", { page, device }),
  close: (quit) => invoke("close", { quit }),
};

let current = native;

export const bridge = (): Bridge => current;

export function setBridge(next: Bridge) {
  current = next;
}

/** 开发时在普通浏览器里打开，用固定数据代替主进程。不会进入安装包。 */
export async function prepareBridge() {
  if (import.meta.env.DEV && !isTauri()) {
    const { demoBridge } = await import("@/dev/demo");
    setBridge(demoBridge(new URLSearchParams(location.search).get("scene") ?? "wired"));
  }
}

export function asCommandError(error: unknown): CommandError {
  if (typeof error === "object" && error !== null && "type" in error) return error as CommandError;
  return { type: "failed", message: String(error) };
}
