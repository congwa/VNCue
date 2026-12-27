import { cn } from "cn";
import { type ReactNode, useEffect, useId, useState } from "react";
import type { DeviceDraft, DeviceView } from "@/lib/contract";
import { labelOf } from "@/lib/actions";
import { bridge } from "@/lib/bridge";
import { errorText, policyName, type Texts } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { cancelConflict, saveDraft, settleConflict, useConflict } from "@/lib/save";
import { useLang, useT } from "@/lib/text";
import { type Field, isDirty, run, useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";
import { Icon } from "./icon";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "./ui/alert-dialog";
import { Button } from "./ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "./ui/dialog";
import { Input } from "./ui/input";

export function Sheet({ open, onClose, title, note, children, footer, width = "sm:max-w-[400px]" }: { open: boolean; onClose: () => void; title: string; note?: string; children?: ReactNode; footer: ReactNode; width?: string }) {
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        showCloseButton={false}
        className={width}
        onOpenAutoFocus={(e) => {
          // 默认聚焦在推荐的按钮上，避免回车误触“放弃”。
          const target = (e.currentTarget as HTMLElement).querySelector<HTMLElement>("[data-autofocus]");
          if (target) {
            e.preventDefault();
            target.focus();
          }
        }}
        {...(note ? {} : { "aria-describedby": undefined })}>
        <DialogHeader className="gap-1 text-left">
          <DialogTitle>{title}</DialogTitle>
          {note && <DialogDescription>{note}</DialogDescription>}
        </DialogHeader>
        {children}
        <DialogFooter className="flex-row items-center justify-end">{footer}</DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function Confirm({ open, onClose, title, note, action, danger, onConfirm, children }: { open: boolean; onClose: () => void; title: string; note: string; action: string; danger?: boolean; onConfirm: () => void; children?: ReactNode }) {
  const t = useT();
  return (
    <AlertDialog open={open} onOpenChange={(o) => !o && onClose()}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-[340px]">
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          <AlertDialogDescription>{note}</AlertDialogDescription>
        </AlertDialogHeader>
        {children}
        <AlertDialogFooter className="flex-row justify-end">
          <AlertDialogCancel variant="secondary">{t.cancel}</AlertDialogCancel>
          <AlertDialogAction variant={danger ? "destructive" : "default"} onClick={onConfirm}>
            {action}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function RemoveDialog({ d, onClose }: { d: DeviceView | null; onClose: () => void }) {
  const t = useT();
  const submit = useRun();
  const setDraft = useUi((u) => u.setDraft);
  const go = useUi((u) => u.go);
  return (
    <Confirm
      open={d !== null}
      onClose={onClose}
      title={t.removeTitle(d ? labelOf(d) : "")}
      note={t.removeNote}
      action={t.removeConfirm}
      danger
      onConfirm={async () => {
        if (d && (await submit({ type: "remove", device: d.config.id }))) {
          setDraft(d.config.id, null);
          go("home", null);
        }
      }}
    >
      <div className="grid place-items-center">{d && <Icon name={d.config.icon} size={72} weight={0.85} />}</div>
    </Confirm>
  );
}

export function FingerprintDialog({ d, open, onClose }: { d: DeviceView; open: boolean; onClose: () => void }) {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const submit = useRun();
  const id = d.config.id;
  const [problem, setProblem] = useState("");
  const scan = async () => {
    setProblem("");
    const error = await run({ type: "scanFingerprint", device: id });
    if (error) setProblem(errorText(lang, error));
  };
  useEffect(() => {
    if (open) void scan();
    // 打开时读取一次，之后由用户点“再试一次”。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, id]);
  const view = s.fingerprint?.device === id ? s.fingerprint : null;
  const found = view?.kind === "found" ? view : null;
  const failed = problem || (view?.kind === "failed" ? t.scanFailed : "");
  const trust = async () => {
    if (found && (await submit({ type: "trustFingerprint", device: id, fingerprint: found.fingerprint }))) onClose();
  };
  return (
    <Sheet
      open={open}
      onClose={onClose}
      width="sm:max-w-[440px]"
      title={failed ? failed : t.trustTitle}
      note={failed ? undefined : found?.matchesSaved === false ? t.trustChanged : found?.matchesSaved && found.elsewhere ? t.trustElsewhere : t.trustNote}
      footer={
        <>
          {!failed && (
            <Button variant="link" size="link" className="mr-auto" onClick={() => void submit({ type: "copyKeyCommand" })}>
              <Icon name="copy" size={16} />
              {t.copyKeyCommand}
            </Button>
          )}
          <Button variant="secondary" onClick={onClose}>
            {t.cancel}
          </Button>
          {failed ? (
            <Button onClick={() => void scan()}>{t.tryAgain}</Button>
          ) : (
            <Button disabled={!found} onClick={() => void trust()}>
              {t.same}
            </Button>
          )}
        </>
      }
    >
      {!failed && (
        <div role="group" aria-label={found?.fingerprint ?? t.scanning} aria-busy={!found} className="grid grid-cols-4 gap-2" data-selectable>
          {(found ? (found.fingerprint.replace(/^SHA256:/, "").match(/.{1,4}/g) ?? []) : Array.from({ length: 11 }, () => "")).map((part, i) => (
            <span key={i} className={cn("grid h-10 place-items-center rounded-[10px] bg-card font-mono text-[15px]", !found && "animate-wave")}>
              {part}
            </span>
          ))}
        </div>
      )}
      {found?.matchesSaved && (
        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Icon name="check" size={14} className="text-wired" />
          {t.trustSame}
        </div>
      )}
    </Sheet>
  );
}

export function ManualDialog({ open, onClose }: { open: boolean; onClose: (added: boolean) => void }) {
  const t = useT();
  const lang = useLang();
  const [host, setHost] = useState("");
  const [name, setName] = useState("");
  const [problem, setProblem] = useState("");
  const ids = [useId(), useId()] as const;
  useEffect(() => {
    if (open) {
      setHost("");
      setName("");
      setProblem("");
    }
  }, [open]);
  const submit = async () => {
    const error = await run({ type: "addManual", host: host.trim(), name: name.trim() });
    if (error) setProblem(errorText(lang, error));
    else onClose(true);
  };
  return (
    <Sheet
      open={open}
      onClose={() => onClose(false)}
      title={t.addManually}
      footer={
        <>
          <Button variant="secondary" onClick={() => onClose(false)}>
            {t.cancel}
          </Button>
          <Button type="submit" form="manual" disabled={!host.trim()}>
            {t.add}
          </Button>
        </>
      }
    >
      <form
        id="manual"
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="flex items-center justify-between gap-3">
          <label htmlFor={ids[0]}>{t.host}</label>
          <Input id={ids[0]} className="w-[230px]" value={host} placeholder={t.hostExample} aria-invalid={!!problem} autoComplete="off" autoCapitalize="off" spellCheck={false} onChange={(e) => { setHost(e.target.value); setProblem(""); }} />
        </div>
        <div className="flex items-center justify-between gap-3">
          <label htmlFor={ids[1]}>{t.name}</label>
          <Input id={ids[1]} className="w-[230px]" value={name} placeholder={t.autoName} autoComplete="off" onChange={(e) => setName(e.target.value)} />
        </div>
        <div role="alert" className="min-h-[17px] text-right text-xs text-attention-text">
          {problem}
        </div>
      </form>
    </Sheet>
  );
}

/** 关闭窗口或退出前，有编辑没保存。 */
export function UnsavedDialog() {
  const t = useT();
  const s = useSnapshot();
  const { asking, ask, drafts } = useUi();
  const go = useUi((u) => u.go);
  const lang = useLang();
  const tell = useUi((u) => u.tell);
  const dirty = Object.keys(drafts).filter((id) => isDirty(drafts[id]!));
  const names = s.devices.filter((d) => dirty.includes(d.config.id)).map(labelOf);
  const leave = () => {
    const quit = asking?.quit ?? false;
    ask(null);
    void bridge().close(quit);
  };
  const save = async () => {
    for (const id of dirty) {
      const error = await saveDraft(id);
      if (error) {
        ask(null);
        go("device", id, "more");
        const message = errorText(lang, error);
        if (message) tell(message, true);
        return;
      }
    }
    leave();
  };
  return (
    <Sheet
      open={asking !== null}
      onClose={() => ask(null)}
      width="sm:max-w-[360px]"
      title={t.unsavedTitle}
      note={t.unsavedNote(names.join("、"))}
      footer={
        <>
          <Button variant="destructive" className="mr-auto" onClick={leave}>
            {t.discard}
          </Button>
          <Button variant="secondary" onClick={() => ask(null)}>
            {t.cancel}
          </Button>
          <Button data-autofocus onClick={() => void save()}>
            {t.save}
          </Button>
        </>
      }
    />
  );
}

function fieldName(t: Texts, f: Field): string {
  return { name: t.name, route: t.route, isDefault: t.setDefault, sshUser: t.sshUser, sshPort: t.sshPort, share: t.share, tailnet: t.tailscale }[f];
}

export function ConflictDialog() {
  const t = useT();
  const lang = useLang();
  const conflict = useConflict((c) => c.conflict);
  const draft = useUi((u) => (conflict ? u.drafts[conflict.device] : undefined));
  const [mine, setMine] = useState<Record<string, boolean>>({});
  useEffect(() => {
    setMine(Object.fromEntries((conflict?.fields ?? []).map((f) => [f, true])));
  }, [conflict]);
  if (!conflict || !draft) return null;
  const show = (v: DeviceDraft, f: Field): string => {
    if (f === "route") return v.route ? policyName(lang, v.route) : t.followDefault;
    if (f === "isDefault") return v.isDefault ? "✓" : "–";
    if (f === "tailnet") return v.tailnet ? (v.tailnet.kind === "node" ? v.tailnet.name : v.tailnet.address) : t.notLinked;
    return String(v[f] ?? "") || t.empty;
  };
  return (
    <Sheet
      open
      onClose={cancelConflict}
      width="sm:max-w-[380px]"
      title={t.conflictTitle(conflict.fields.map((f) => fieldName(t, f)).join("、"))}
      footer={
        <>
          <Button variant="secondary" onClick={cancelConflict}>
            {t.cancel}
          </Button>
          <Button onClick={() => settleConflict(mine)}>{t.save}</Button>
        </>
      }
    >
      {conflict.fields.map((f) => (
        <div key={f} role="radiogroup" aria-label={fieldName(t, f)} className="flex flex-col gap-2">
          {[true, false].map((own) => (
            <button
              key={String(own)}
              type="button"
              role="radio"
              aria-checked={(mine[f] ?? true) === own}
              onClick={() => setMine((m) => ({ ...m, [f]: own }))}
              className={cn(
                "flex min-h-14 flex-col justify-center rounded-xl px-4 py-2 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
                (mine[f] ?? true) === own ? "inset-ring-2 inset-ring-primary" : "inset-ring inset-ring-edge",
              )}
            >
              <span className="text-[15px] font-semibold">{show(own ? draft.value : conflict.current, f)}</span>
              <span className="text-xs text-muted-foreground">{own ? t.conflictMine : t.conflictTheirs}</span>
            </button>
          ))}
        </div>
      ))}
    </Sheet>
  );
}
