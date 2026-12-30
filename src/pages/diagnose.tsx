import { cn } from "cn";
import { type ReactNode, useEffect, useId, useState } from "react";
import { Sheet } from "@/components/dialogs";
import { Icon, linkIcon } from "@/components/icon";
import { Group, Heading, IconButton, RowButton, Screen } from "@/components/layout";
import { Lanes, routeText } from "@/components/lanes";
import { LatencyChart } from "@/components/latency-chart";
import { GlyphIcon, statusText } from "@/components/link-art";
import { TunnelStatus } from "@/components/tunnel";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { labelOf } from "@/lib/actions";
import { asCommandError, bridge } from "@/lib/bridge";
import type { Command, DeviceView, Diagnosis, Service } from "@/lib/contract";
import { errorText, failureText, linkName, serviceName } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { useLang, useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";
import { SwitchHint } from "./find";

const SERVICES: Service[] = ["screen", "ssh", "files"];

export function DiagnosePage({ d }: { d: DeviceView }) {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const { go, service, setService } = useUi();
  const [exporting, setExporting] = useState(false);
  // 切换设备或服务后，第一份对应的结果到达前不显示上一台的内容。
  const diagnosis = s.diagnosis?.device === d.config.id && s.diagnosis.service === service ? s.diagnosis : null;

  const title =
    s.devices.length > 1 ? (
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="secondary" aria-label={`${t.switchDevice}，${labelOf(d)}`} className="-ml-2.5 h-[34px] max-w-[260px] px-2.5 text-lg font-semibold">
            <span className="truncate">{labelOf(d)}</span>
            <Icon name="updown" size={16} className="text-muted-foreground" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="w-[290px]">
          <DropdownMenuRadioGroup value={d.config.id} onValueChange={(id) => go("diagnose", id)}>
            {s.devices.map((o) => (
              <DropdownMenuRadioItem key={o.config.id} value={o.config.id}>
                <Icon name={o.config.icon} size={16} />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate">{o.config.name}</span>
                  {o.alias && <span className="truncate text-[11px] leading-3.5 opacity-80">{o.alias}</span>}
                </span>
                <GlyphIcon glyph={o.glyph} size={13} />
                <span className="min-w-9 text-right text-xs tabular-nums opacity-80">{statusText(t, o)}</span>
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    ) : (
      t.diagnose
    );

  return (
    <Screen id="diagnose" className="gap-3.5">
      <Heading
        right={
          <div className="flex gap-2">
            <ToggleGroup type="single" aria-label={t.service} value={service} onValueChange={(v) => v && setService(v as Service)}>
              {SERVICES.map((v) => (
                <ToggleGroupItem key={v} value={v}>
                  {serviceName(lang, v)}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <IconButton icon="refresh" label={t.recheck} onClick={() => void run({ type: "refresh" })} />
            <IconButton icon="export" label={t.exportReport} onClick={() => setExporting(true)} />
          </div>
        }
      >
        {title}
      </Heading>
      {diagnosis ? (
        <>
          <Lanes diagnosis={diagnosis} icon={d.config.icon} now={s.now} />
          <Problem diagnosis={diagnosis} />
          <LatencyChart points={diagnosis.points} now={s.now} />
          <Group>
            <TunnelStatus d={d} />
            <RowButton icon="info" onClick={() => go("diagnose", d.config.id, "details")}>
              {t.details}{service === "screen" && ` · ${diagnosis.media ? "UDP ↓↑" : t.mediaUnknown}`}
              {service === "screen" && d.tunnel?.autoReconnect && ` · ${t.expiryStatus(d.tunnel.reconnect)}`}
            </RowButton>
          </Group>
        </>
      ) : (
        <div role="status" className="grid flex-1 place-items-center text-muted-foreground">
          {t.identifying}
        </div>
      )}
      <ExportSheet open={exporting} onClose={() => setExporting(false)} />
    </Screen>
  );
}

/** 一句话说明问题，给出下一步。 */
function Problem({ diagnosis: { device, service, problem, checks } }: { diagnosis: Diagnosis }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const go = useUi((u) => u.go);
  if (!problem) return null;
  const again: Command = { type: "connect", device, service, via: { kind: "best" } };
  const steps: ReactNode[] = [];
  const step = (label: string, onClick: () => void) =>
    steps.push(
      <Button key={label} variant={steps.length ? "secondary" : "default"} onClick={onClick}>
        {label}
      </Button>,
    );
  if (problem === "identityUnknown") step(t.whichOne, () => go("device", device));
  else if (problem === "identityChanged") step(t.verifyFingerprint, () => go("device", device));
  else if (problem === "checkWindow" || problem === "routeMismatch") step(t.returnToScreen, () => go("device", device));
  else if (problem === "manualOnly") step(t.copyAddress, () => void run({ type: "copyAddress", device, service }));
  else if (problem === "needsWire" || problem === "chosenDown") {
    step(t.route, () => go("device", device, "more"));
    step(t.searchAgain, () => void run({ type: "refresh" }));
  } else if (problem === "noRoute") step(t.searchAgain, () => void run({ type: "refresh" }));
  else step(t.tryAgain, () => void run(again));
  const silent = problem === "serviceOff" || problem === "silent";
  if (silent && service === "files" && checks.some((c) => c.service === "ssh" && c.ok)) step(t.useSsh, () => void run({ type: "connect", device, service: "ssh", via: { kind: "best" } }));
  return (
    <section role="alert" className="flex items-center gap-6 py-1.5">
      <div className="flex-1">
        <p className="pb-2.5 text-[17px] leading-6 font-semibold">{failureText(lang, service, problem)}</p>
        <div className="flex gap-2">{steps}</div>
      </div>
      {problem === "serviceOff" && <SwitchHint className="w-[260px]" lead={<Icon name={service === "screen" ? "screen" : service === "ssh" ? "terminal" : "folder"} size={22} className="text-muted-foreground" />} label={serviceName(lang, service)} />}
    </section>
  );
}

export function DetailsPage({ d }: { d: DeviceView }) {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const { go, service } = useUi();
  const diagnosis = s.diagnosis?.device === d.config.id && s.diagnosis.service === service ? s.diagnosis : null;
  const max = Math.max(1, ...(diagnosis?.routes.map((r) => r.latencyMs ?? 0) ?? []));
  const cell = "px-3 py-2.5 text-left font-normal";
  const checks: { icon: "wifi" | "screen" | "terminal" | "folder"; label: string; ok: boolean | null }[] = [
    { icon: "wifi", label: t.localNetwork, ok: s.access === "unknown" ? null : s.access === "granted" },
    ...(diagnosis?.checks ?? []).map((c) => ({
      icon: ({ screen: "screen", ssh: "terminal", files: "folder" } as const)[c.service],
      label: serviceName(lang, c.service),
      ok: c.ok,
    })),
  ];
  return (
    <Screen id="details">
      <Heading onBack={() => go("diagnose", d.config.id)} right={<IconButton icon="copy" label={t.copyAddress} disabled={service === "screen" && !diagnosis?.routes.some((r) => r.chosen && r.state === "up")} onClick={() => void run({ type: "copyAddress", device: d.config.id, service })} />}>
        {t.details}{service === "screen" && ` · ${diagnosis?.media ? `UDP ${diagnosis.media.ports.join("/")} ↓${diagnosis.media.received} B ↑${diagnosis.media.sent} B` : t.mediaUnknown}`}
      </Heading>
      <ul className="flex gap-2.5">
        {checks.map((c) => (
          <li key={c.label} className="flex flex-1 flex-col items-center gap-2 rounded-xl bg-card pt-4 pb-3.5">
            <Icon name={c.icon} size={30} weight={1.1} />
            {c.label}
            <span role="img" aria-label={c.ok === null ? t.checking : c.ok ? t.available : t.unavailable} className={cn("grid h-[18px] place-items-center", c.ok ? "text-wired" : "text-muted-foreground")}>
              {c.ok === null ? <GlyphIcon glyph="identifying" size={12} /> : <Icon name={c.ok ? "check" : "x"} weight={2} />}
            </span>
          </li>
        ))}
      </ul>
      <div className="overflow-hidden rounded-xl bg-card">
        <table className="w-full border-collapse" data-selectable>
          <thead>
            <tr className="border-b text-xs text-muted-foreground">
              {[t.route, t.interface, t.address, t.port, t.latency].map((h) => (
                <th key={h} scope="col" className="px-3 py-2 text-left font-medium">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {diagnosis?.routes.map((r) => (
              <tr key={r.link} className="border-b tabular-nums last:border-0">
                <th scope="row" className={cn(cell, "font-semibold")}>
                  <span className="flex items-center gap-2">
                    <Icon name={linkIcon[r.link]} size={16} className="text-muted-foreground" />
                    {linkName(lang, r.link)}
                  </span>
                </th>
                <td className={cell}>{r.iface ?? "–"}</td>
                <td className={cn(cell, "break-all")}>{r.inUse && diagnosis.media ? `${diagnosis.media.local} ↔ ${diagnosis.media.remote}` : r.address ?? "–"}</td>
                <td className={cell}>{r.port ?? "–"}</td>
                <td className={cell}>
                  <span className="flex items-center gap-2">
                    <span aria-hidden="true" className="h-[5px] w-11 overflow-hidden rounded-full bg-secondary">
                      {r.latencyMs !== null && (
                        <span className={cn("block h-full rounded-full", r.link === "wifi" || r.link === "tailscale" || r.link === "other" ? "bg-muted-foreground" : "bg-wired")} style={{ width: Math.max(2, (r.latencyMs / max) * 44) }} />
                      )}
                    </span>
                    {routeText(t, r)}
                  </span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Screen>
  );
}

function ExportSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const lang = useLang();
  const tell = useUi((u) => u.tell);
  const id = useId();
  const [full, setFull] = useState(false);
  const [text, setText] = useState("");
  useEffect(() => {
    if (!open) return setFull(false);
    let stale = false;
    void bridge()
      .report(full)
      .then((r) => !stale && setText(r))
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [open, full]);
  return (
    <Sheet
      open={open}
      onClose={onClose}
      width="sm:max-w-[480px]"
      title={t.exportTitle}
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            {t.cancel}
          </Button>
          <Button
            onClick={() => {
              onClose();
              void bridge()
                .saveReport(full)
                .catch((e) => tell(errorText(lang, asCommandError(e)), true));
            }}
          >
            {t.store}
          </Button>
        </>
      }
    >
      <pre tabIndex={0} data-selectable className="max-h-60 overflow-auto rounded-xl bg-card px-4 py-3 font-mono text-[11px] leading-[17px] whitespace-pre-wrap outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
        {text}
      </pre>
      <div className="flex items-center gap-2">
        <Checkbox id={id} checked={full} onCheckedChange={(v) => setFull(v === true)} />
        <label htmlFor={id}>{t.exportFull}</label>
      </div>
    </Sheet>
  );
}
