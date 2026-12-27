import { create } from "zustand";
import type { CommandError, DeviceDraft } from "./contract";
import { getSnapshot } from "./live";
import { type Draft, type Field, isDirty, merge, run, toDraft, useUi } from "./ui";

type Conflict = { device: string; fields: Field[]; current: DeviceDraft; rev: number; done: (error: CommandError | null) => void };

export const useConflict = create<{ conflict: Conflict | null }>(() => ({ conflict: null }));

const portText = (value: DeviceDraft) => value.sshPort?.toString() ?? "";

/** `sent` 已保存，期间又改成了 `now`：只留下还没保存的部分。 */
function remaining(sent: Draft, now: Draft, id: string): Draft | null {
  // 设为默认只需要做一次。
  const next = { ...now, base: { ...sent.value, makeDefault: false }, value: { ...now.value, makeDefault: now.value.makeDefault && !sent.value.makeDefault } };
  const saved = getSnapshot()?.devices.find((d) => d.config.id === id)?.config;
  // 主进程会整理内容，例如去掉空格，以它保存的为准。快照还没到时，下次保存会自动合并。
  if (saved?.rev === sent.rev + 1) {
    const base = toDraft(saved);
    const { value } = merge(next, base);
    return keep({ ...next, base, rev: saved.rev, value });
  }
  return keep(next);
}

const keep = (draft: Draft) => (isDirty(draft) ? draft : null);

/**
 * 保存草稿。别处改过同一台设备时先合并互不相干的字段，
 * 同一字段两边都改过才请用户选择，选完再继续保存。
 */
export async function saveDraft(id: string): Promise<CommandError | null> {
  for (;;) {
    const draft = useUi.getState().drafts[id];
    if (!draft) return null;
    const badPort = draft.port && (Number(draft.port) < 1 || Number(draft.port) > 65535);
    const error: CommandError | null = badPort ? { type: "invalid", field: "port" } : await run({ type: "saveDevice", device: id, baseRev: draft.rev, draft: draft.value });
    // 等待期间用户可能又改过，或已放弃。
    const now = useUi.getState().drafts[id];
    if (!now) return null;
    if (!error) {
      useUi.getState().setDraft(id, now === draft ? null : remaining(draft, now, id));
      return null;
    }
    if (error.type === "invalid" && now === draft) useUi.getState().setDraft(id, { ...draft, bad: error.field });
    if (error.type !== "conflict") return error;
    const current = toDraft(error.current);
    const { value, conflicts } = merge(now, current);
    const rebased = { base: current, rev: error.current.rev, value, port: portText(value) };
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
  useUi.getState().setDraft(c.device, { base: c.current, rev: c.rev, value, port: portText(value) });
  c.done(null);
}

export function cancelConflict() {
  useConflict.getState().conflict?.done({ type: "failed", message: "" });
}
