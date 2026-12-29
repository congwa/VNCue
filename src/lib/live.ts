import { useSyncExternalStore } from "react";
import { bridge } from "./bridge";
import type { Push, PushBody, Snapshot } from "./contract";

/** 主进程推送的只读快照。界面不修改它，也不复制到可写的状态库。 */
type Live = { status: "connecting" | "live" | "failed"; snapshot: Snapshot | null };

let state: Live = { status: "connecting", snapshot: null };
const listeners = new Set<() => void>();

function set(next: Live) {
  state = next;
  for (const l of listeners) l();
}

export function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const getSnapshot = () => state.snapshot;
export const useLive = () => useSyncExternalStore(subscribe, () => state);

export function useSnapshot(): Snapshot {
  const { snapshot } = useLive();
  if (!snapshot) throw new Error("快照尚未就绪");
  return snapshot;
}

/** 按窗口编号和序号接收消息。旧窗口的消息丢弃，序号不连续时重新取完整快照。 */
export function receiver(onEvent: (body: Exclude<PushBody, { type: "snapshot" }>) => void, resync: () => void) {
  let window: number | null = null;
  let seq = 0;
  let version = 0;
  return (push: Push) => {
    if (window !== null && push.window < window) return;
    if (push.window !== window) {
      window = push.window;
      seq = push.seq - 1;
      version = 0;
    }
    if (push.seq <= seq) return;
    const gap = push.seq !== seq + 1;
    seq = push.seq;
    if (push.body.type !== "snapshot") {
      onEvent(push.body);
    } else if (push.body.snapshot.version >= version) {
      version = push.body.snapshot.version;
      set({ status: "live", snapshot: push.body.snapshot });
    }
    if (gap) resync();
  };
}

export async function connect(onEvent: (body: Exclude<PushBody, { type: "snapshot" }>) => void) {
  set({ status: "connecting", snapshot: state.snapshot });
  try {
    await bridge().attach(receiver(onEvent, () => void bridge().resync().catch(() => {})));
  } catch {
    set({ status: "failed", snapshot: null });
  }
}

export function resetLive() {
  set({ status: "connecting", snapshot: null });
}
