import { create } from "zustand";
import type { CommandError, DeviceDraft } from "./contract";
import { getSnapshot } from "./live";
import { type Field, merge, run, toDraft, useUi } from "./ui";

type Conflict = { device: string; fields: Field[]; current: DeviceDraft; rev: number; done: (error: CommandError | null) => void };

export const useConflict = create<{ conflict: Conflict | null }>(() => ({ conflict: null }));

/**
 * 保存草稿。别处改过同一台设备时先合并互不相干的字段，
 * 同一字段两边都改过才请用户选择，选完再继续保存。
 */
export async function saveDraft(id: string): Promise<CommandError | null> {
  for (;;) {
    const draft = useUi.getState().drafts[id];
    if (!draft) return null;
    if (draft.port && (Number(draft.port) < 1 || Number(draft.port) > 65535)) return { type: "invalid", field: "port" };
    const error = await run({ type: "saveDevice", device: id, baseRev: draft.rev, draft: draft.value });
    if (!error) {
      useUi.getState().setDraft(id, null);
      return null;
    }
    if (error.type !== "conflict") return error;
    const isDefault = getSnapshot()?.defaultDevice === id;
    const current = toDraft(error.current, isDefault);
    const { value, conflicts } = merge(draft, current);
    const rebased = { base: current, rev: error.current.rev, value, port: value.sshPort?.toString() ?? "" };
    if (conflicts.length === 0) {
      useUi.getState().setDraft(id, rebased);
      continue;
    }
    const stop = await new Promise<CommandError | null>((done) => {
      // 保留用户输入，选择后以最新版本为基准再保存。
      useConflict.setState({ conflict: { device: id, fields: conflicts, current, rev: error.current.rev, done } });
    });
    useConflict.setState({ conflict: null });
    if (stop) return stop;
  }
}

export function settleConflict(keepMine: Record<string, boolean>) {
  const c = useConflict.getState().conflict;
  if (!c) return;
  const draft = useUi.getState().drafts[c.device];
  if (!draft) return c.done(null);
  const { value } = merge(draft, c.current);
  for (const f of c.fields) if (!keepMine[f]) Object.assign(value, { [f]: c.current[f] });
  useUi.getState().setDraft(c.device, { base: c.current, rev: c.rev, value, port: value.sshPort?.toString() ?? "" });
  c.done(null);
}

export function cancelConflict() {
  useConflict.getState().conflict?.done({ type: "failed", message: "" });
}
