import { type ReactNode, useEffect, useId, useState } from "react";
import { FingerprintDialog, RemoveDialog } from "@/components/dialogs";
import { Group, Heading, Row, Screen } from "@/components/layout";
import { RouteSelect } from "@/components/route-select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { DeviceDraft, DeviceView, InvalidInput, Tailnet } from "@/lib/contract";
import { errorText } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { saveDraft } from "@/lib/save";
import { useLang, useT } from "@/lib/text";
import { isDirty, openDraft, run, useUi } from "@/lib/ui";

export function MorePage({ d, onRoutesOpen }: { d: DeviceView; onRoutesOpen: (open: boolean) => void }) {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const id = d.config.id;
  const go = useUi((u) => u.go);
  const setDraft = useUi((u) => u.setDraft);
  const saved = useUi((u) => u.drafts[id]);
  const draft = saved ?? openDraft(d);
  const dirty = isDirty(draft);
  const [bad, setBad] = useState<InvalidInput | null>(null);
  const [failed, setFailed] = useState("");
  const [trust, setTrust] = useState(false);
  const [removing, setRemoving] = useState(false);

  useEffect(() => () => onRoutesOpen(false), [onRoutesOpen]);

  const edit = (change: Partial<DeviceDraft>, port = draft.port) => {
    setBad(null);
    setFailed("");
    const next = { ...draft, value: { ...draft.value, ...change }, port };
    setDraft(id, isDirty(next) ? next : null);
  };
  const save = async () => {
    const error = await saveDraft(id);
    if (error?.type === "invalid") setBad(error.field);
    else if (error && error.type !== "conflict") setFailed(errorText(lang, error));
  };
  const field = (name: InvalidInput) => (bad === name ? errorText(lang, { type: "invalid", field: name }) : undefined);
  const v = draft.value;

  return (
    <Screen id={`more:${id}`}>
      <Heading
        onBack={() => go("device", id)}
        right={
          <Button variant="destructive" onClick={() => setRemoving(true)}>
            {t.remove}
          </Button>
        }
      >
        {t.more}
      </Heading>
      <form
        className="flex flex-1 flex-col gap-3.5"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <Group>
          <TextRow icon="mini" title={t.name} value={v.name} error={field("name")} onChange={(name) => edit({ name })} />
          <Row icon="route" title={t.route}>
            <RouteSelect label={t.route} value={v.route} device={d} follow={s.settings.defaultRoute} onOpenChange={onRoutesOpen} onChange={(route) => edit({ route })} />
          </Row>
          <Row icon="star" title={t.setDefault}>
            <Switch aria-label={t.setDefault} checked={d.isDefault || v.makeDefault} disabled={d.isDefault} onCheckedChange={(makeDefault) => edit({ makeDefault })} />
          </Row>
        </Group>
        <Group>
          <TextRow icon="terminal" title={t.sshUser} value={v.sshUser} placeholder={t.currentUser} error={field("user")} onChange={(sshUser) => edit({ sshUser })} />
          <TextRow
            icon="key"
            title={t.sshPort}
            value={draft.port}
            placeholder="22"
            width="w-20"
            numeric
            error={field("port")}
            onChange={(text) => {
              const port = text.replace(/\D/g, "").slice(0, 5);
              edit({ sshPort: port ? Number(port) : null }, port);
            }}
          />
          <Row icon="check" title={t.sshFingerprint} note={d.config.sshFingerprint ? t.verified : undefined}>
            <Button variant="secondary" size="sm" onClick={() => setTrust(true)}>
              {t.verify}
            </Button>
          </Row>
        </Group>
        <Group>
          <TextRow icon="folder" title={t.share} value={v.share} placeholder={t.chooseOnOpen} error={field("share")} onChange={(share) => edit({ share })} />
          <TailnetRow value={v.tailnet} error={field("host")} onChange={(tailnet) => edit({ tailnet })} />
        </Group>
        <div className="flex-1" />
        <div className="flex min-h-[30px] items-center justify-end gap-2">
          {failed && (
            <span role="alert" className="flex-1 text-attention-text">
              {failed}
            </span>
          )}
          {dirty && (
            <>
              <Button variant="secondary" onClick={() => { setBad(null); setDraft(id, null); }}>
                {t.discard}
              </Button>
              <Button type="submit">{t.save}</Button>
            </>
          )}
        </div>
      </form>
      <FingerprintDialog d={d} open={trust} onClose={() => setTrust(false)} />
      <RemoveDialog d={removing ? d : null} onClose={() => setRemoving(false)} />
    </Screen>
  );
}

function TextRow(p: { icon: Parameters<typeof Row>[0]["icon"]; title: string; value: string; placeholder?: string; error?: string; width?: string; numeric?: boolean; onChange: (v: string) => void }): ReactNode {
  const id = useId();
  return (
    <Row icon={p.icon} title={p.title} note={p.error} warn htmlFor={id}>
      <Input
        id={id}
        className={p.width ?? "w-[220px]"}
        value={p.value}
        placeholder={p.placeholder}
        aria-invalid={!!p.error}
        inputMode={p.numeric ? "numeric" : undefined}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        onChange={(e) => p.onChange(e.target.value)}
      />
    </Row>
  );
}

const NONE = "none";
const MANUAL = "manual";

function TailnetRow({ value, error, onChange }: { value: Tailnet | null; error?: string; onChange: (v: Tailnet | null) => void }) {
  const { tailnet } = useSnapshot();
  const t = useT();
  const id = useId();
  useEffect(() => {
    void run({ type: "refreshTailnet" });
  }, []);
  const nodes = tailnet.kind === "running" ? tailnet.nodes : [];
  const linked = value?.kind === "node" ? value : null;
  const state = { notInstalled: t.tailnetMissing, signedOut: t.tailnetSignedOut, stopped: t.tailnetStopped, running: undefined }[tailnet.kind];
  const pick = (key: string) => {
    if (key === NONE) return onChange(null);
    if (key === MANUAL) return onChange({ kind: "address", address: "" });
    const node = nodes.find((n) => n.id === key);
    if (node) onChange({ kind: "node", id: node.id, name: node.name });
  };
  return (
    <>
      <Row icon="globe" title={t.tailscale} note={state}>
        <Select value={value === null ? NONE : value.kind === "address" ? MANUAL : value.id} onValueChange={pick}>
          <SelectTrigger aria-label={t.tailscale} className="max-w-[260px]">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={NONE}>{t.notLinked}</SelectItem>
            {linked && !nodes.some((n) => n.id === linked.id) && <SelectItem value={linked.id}>{linked.name}</SelectItem>}
            {nodes.map((n) => (
              <SelectItem key={n.id} value={n.id}>
                {n.online ? n.name : t.nodeOffline(n.name)}
              </SelectItem>
            ))}
            <SelectItem value={MANUAL}>{t.tailnetManual}</SelectItem>
          </SelectContent>
        </Select>
      </Row>
      {value?.kind === "address" && (
        <Row title={t.tailnetAddress} note={error} warn htmlFor={id}>
          <Input id={id} className="w-[220px]" value={value.address} placeholder="100.64.0.8" aria-invalid={!!error} spellCheck={false} autoComplete="off" onChange={(e) => onChange({ kind: "address", address: e.target.value })} />
        </Row>
      )}
    </>
  );
}
