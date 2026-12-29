import { cn } from "cn";
import { useEffect, useState } from "react";
import { FingerprintDialog } from "@/components/dialogs";
import { Icon, type IconName } from "@/components/icon";
import { Group, Row, RowButton, Screen } from "@/components/layout";
import { GlyphIcon, Hero, statusText } from "@/components/link-art";
import { DevServices, PairRow } from "@/components/tunnel";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { primaryText, secondaryText } from "@/lib/actions";
import type { DeviceView, Service } from "@/lib/contract";
import { failureText, formatMs } from "@/lib/i18n";
import { useLang, useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";

function Round({ icon, label, disabled, busy, onClick }: { icon: IconName; label: string; disabled: boolean; busy: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      disabled={disabled}
      aria-busy={busy}
      onClick={onClick}
      className="group flex w-24 flex-col items-center gap-1.5 rounded-xl text-xs leading-[17px] outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:opacity-45"
    >
      <span className="grid size-12 place-items-center rounded-full bg-secondary transition-colors group-enabled:group-hover:bg-secondary-hover">
        {busy ? <GlyphIcon glyph="opening" /> : <Icon name={icon} size={22} weight={1.3} />}
      </span>
      {label}
    </button>
  );
}

export function DevicePage({ d }: { d: DeviceView }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const go = useUi((u) => u.go);
  const id = d.config.id;
  const paired = usePairedNow(d);
  if (d.primary.kind === "pickIdentity") return <Identity d={d} />;
  if (d.primary.kind === "verifyIdentity") return <Changed d={d} />;

  const connect = (service: Service) => run({ type: "connect", device: id, service, via: { kind: "best" } });
  const caption = d.latencyMs !== null && d.glyph !== "offline" ? formatMs(d.latencyMs) : statusText(t, d);
  // 终端和文件夹的失败是用户刚点出来的，只显示一阵，所以先说它。
  const note = d.serviceFailure
    ? failureText(lang, d.serviceFailure.service, d.serviceFailure.reason)
    : d.failure
      ? failureText(lang, "screen", d.failure)
      : d.primary.kind === "switchToWired"
        ? d.replaces
          ? t.closesCurrent
          : t.endOldFirst
        : d.session.kind === "observed"
          ? t.inUse
          : d.session.kind === "handedOff"
            ? t.handedOff
            : paired
              ? t.justPaired
              : null;
  const primary = d.primary.kind === "switchToWired" ? `${t.switchToWired}${wiredLatency(d)}` : primaryText(lang, d.primary);
  const armed = (d.primary.kind === "openWhenReady" || d.primary.kind === "openWhenWired") && d.primary.armed;

  return (
    <Screen id={`device:${id}`} className="items-center gap-3.5 pt-12">
      <Hero glyph={d.glyph} link={d.link} caption={caption} icon={d.config.icon} />
      <h1 className="text-center text-2xl leading-8 font-semibold" data-selectable>
        {d.config.name}
        {d.alias && <span className="block text-xs leading-5 font-normal text-muted-foreground">{d.alias}</span>}
      </h1>
      <div className="flex flex-col items-center gap-1.5 pt-1.5">
        <Button size="lg" variant={armed ? "secondary" : "default"} disabled={!d.action} onClick={() => void run(d.action)}>
          {d.primary.kind === "opening" && <GlyphIcon glyph="opening" />}
          {primary}
        </Button>
        <div role="status" className={cn("min-h-5 text-center text-xs leading-5", d.failure || d.serviceFailure ? "text-attention-text" : "text-muted-foreground")}>
          {note}
        </div>
        {d.secondary && (
          <Button variant="link" size="link" onClick={() => void run(d.alternative)}>
            {secondaryText(lang, d.secondary)}
          </Button>
        )}
      </div>
      <div className="flex gap-2 pb-3">
        <Round icon="terminal" label={t.sshTerminal} disabled={!d.services.includes("ssh")} busy={d.opening.includes("ssh")} onClick={() => void connect("ssh")} />
        <Round icon="folder" label={t.sharedFolders} disabled={!d.services.includes("files")} busy={d.opening.includes("files")} onClick={() => void connect("files")} />
      </div>
      <Group className="w-full max-w-[420px]">
        {(d.tunnel || d.config.autoOpen) && (
          <Row icon="cable" title={t.autoOpen} note={d.autoOpenNeedsTrust ? t.autoOpenNeedsTrust : undefined}>
            <Switch aria-label={t.autoOpen} checked={d.config.autoOpen} onCheckedChange={(on) => void run({ type: "setAutoOpen", device: id, on })} />
          </Row>
        )}
        <PairRow d={d} />
        <DevServices d={d} />
        <RowButton icon="gear" onClick={() => go("device", id, "more")}>
          {t.more}
        </RowButton>
      </Group>
    </Screen>
  );
}

/** 配对刚在眼前完成，告诉用户能做什么。 */
function usePairedNow(d: DeviceView): boolean {
  const [pairing, setPairing] = useState(false);
  const [done, setDone] = useState(false);
  const busy = d.pairing !== null;
  const works = !!d.tunnel && !busy;
  useEffect(() => {
    if (busy) setPairing(true);
    else if (pairing) {
      setPairing(false);
      setDone(works);
    }
  }, [busy, pairing, works]);
  return done && works;
}

function wiredLatency(d: DeviceView): string {
  const link = d.primary.kind === "switchToWired" ? d.primary.link : null;
  const ms = d.routes.find((r) => r.link === link)?.latencyMs;
  return ms == null ? "" : `，${formatMs(ms)}`;
}

/** SSH 指纹和保存的不同：说明原因并对比，只有核对新指纹才能恢复连接。 */
function Changed({ d }: { d: DeviceView }) {
  const t = useT();
  const go = useUi((u) => u.go);
  const [open, setOpen] = useState(false);
  return (
    <Screen id="changed" className="items-center justify-center gap-6">
      <Icon name={d.config.icon} size={84} weight={0.8} />
      <div className="flex max-w-[440px] flex-col items-center gap-2 text-center">
        <h1 className="text-2xl leading-8 font-semibold">{t.changedTitle}</h1>
        <p className="text-muted-foreground">{t.changedNote}</p>
      </div>
      <dl className="flex w-full max-w-[440px] flex-col gap-3 rounded-xl bg-card px-4 py-3.5" data-selectable>
        {[
          [t.changedSaved, d.config.sshFingerprint],
          [t.changedFound, d.changedFingerprint],
        ].map(([label, value]) => (
          <div key={label}>
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="font-mono text-xs leading-5 break-all">{value}</dd>
          </div>
        ))}
      </dl>
      <div className="flex flex-col items-center gap-2">
        <Button size="lg" onClick={() => setOpen(true)}>
          {t.verifyFingerprint}
        </Button>
        <Button variant="link" size="link" onClick={() => go("device", d.config.id, "more")}>
          {t.more}
        </Button>
      </div>
      <FingerprintDialog d={d} open={open} onClose={() => setOpen(false)} />
    </Screen>
  );
}

/** 有同名设备：由用户确认是哪一台，确认前不自动连接。 */
function Identity({ d }: { d: DeviceView }) {
  const t = useT();
  const run = useRun();
  const [host, setHost] = useState(() => (d.identity.find((c) => c.known) ?? d.identity[0])?.host ?? "");
  const chosen = d.identity.some((c) => c.host === host) ? host : (d.identity[0]?.host ?? "");
  return (
    <Screen id="identity" className="items-center justify-center gap-6">
      <h1 className="text-2xl leading-8 font-semibold">{t.identityTitle}</h1>
      <div role="radiogroup" aria-label={t.identityTitle} className="flex flex-wrap justify-center gap-4">
        {d.identity.map((c) => (
          <button
            key={c.host}
            type="button"
            role="radio"
            aria-checked={c.host === chosen}
            onClick={() => setHost(c.host)}
            className={cn(
              "flex w-[230px] flex-col items-center gap-1.5 rounded-2xl p-5 pb-4 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
              c.host === chosen ? "inset-ring-2 inset-ring-primary" : "inset-ring inset-ring-edge",
            )}
          >
            <Icon name={d.config.icon} size={64} weight={0.85} />
            <span className="max-w-full truncate text-[15px] font-semibold">{c.name}</span>
            <span className="max-w-full truncate text-xs text-muted-foreground">{c.host}</span>
            <span className="flex h-6 items-center gap-2 text-xs text-muted-foreground">
              <GlyphIcon glyph={c.link === null ? "offline" : c.link === "wifi" || c.link === "tailscale" || c.link === "other" ? "wireless" : "wired"} className="text-foreground" />
              {c.known ? t.seenBefore : t.firstSeen}
            </span>
          </button>
        ))}
      </div>
      <div className="flex flex-col items-center gap-2">
        <Button size="lg" onClick={() => void run({ type: "confirmIdentity", device: d.config.id, host: chosen })}>
          {t.thisOne}
        </Button>
        <Button variant="link" size="link" onClick={() => void run({ type: "rejectIdentity", device: d.config.id })}>
          {t.noneOfThese}
        </Button>
      </div>
    </Screen>
  );
}
