import { cn } from "cn";
import { type ReactNode, useEffect, useId, useState } from "react";
import type { DeviceView } from "@/lib/contract";
import { labelOf } from "@/lib/actions";
import { errorText } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { addDevice } from "@/lib/save";
import { useLang, useT } from "@/lib/text";
import { run, useUi } from "@/lib/ui";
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
        if (d && (await submit({ type: "remove", device: d.config.id }))) go("home", null);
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

export function ManualDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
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
    const error = await addDevice({ type: "addManual", host: host.trim(), name: name.trim() });
    if (error) setProblem(errorText(lang, error));
    else onClose();
  };
  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={t.addManually}
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            {t.cancel}
          </Button>
          <Button type="submit" form="manual" disabled={!host.trim()}>
            {t.openScreen}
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
