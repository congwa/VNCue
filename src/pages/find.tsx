import { cn } from "cn";
import { type ReactNode, useState } from "react";
import { AppIcon } from "@/components/app-icon";
import { ManualDialog } from "@/components/dialogs";
import { Icon } from "@/components/icon";
import { Group, Screen } from "@/components/layout";
import { GlyphIcon, Hero } from "@/components/link-art";
import { Button } from "@/components/ui/button";
import type { Glyph, Link, NearbyView } from "@/lib/contract";
import { errorText, formatMs } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { addDevice } from "@/lib/save";
import { useLang, useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";

const linkGlyph = (link: Link | null): Glyph =>
  link === null ? "identifying" : link === "usb" || link === "thunderbolt" || link === "ethernet" ? "wired" : "wireless";

function Title({ children, note }: { children: ReactNode; note?: string }) {
  return (
    <div className="text-center">
      <h1 className="text-[26px] leading-[34px] font-semibold">{children}</h1>
      {note && <p className="mt-1.5 text-sm leading-[21px] text-muted-foreground">{note}</p>}
    </div>
  );
}

/** 会自己拨动的开关示意，告诉用户要在哪里打开什么。 */
export function SwitchHint({ lead, label, className }: { lead: ReactNode; label: string; className?: string }) {
  return (
    <div aria-hidden="true" className={cn("flex w-80 items-center gap-3 rounded-[14px] bg-card px-4 py-3 text-[15px] inset-ring inset-ring-border", className)}>
      {lead}
      <span className="flex-1 text-left">{label}</span>
      <span className="relative h-6 w-10 overflow-hidden rounded-full bg-idle">
        <span className="absolute inset-0 animate-light bg-primary" />
        <span className="absolute top-0.5 left-0.5 size-5 animate-knob rounded-full bg-white" style={{ transform: "translateX(16px)" }} />
      </span>
    </div>
  );
}

function Radar() {
  return (
    <div className="relative grid size-[220px] place-items-center">
      <svg width="220" height="220" viewBox="0 0 220 220" fill="none" aria-hidden="true" className="absolute inset-0">
        {[0, 1, 2].map((i) => (
          <circle key={i} className="origin-center animate-radar" style={{ animationDelay: `${i * 0.8}s` }} cx="110" cy="110" r="104" stroke="var(--muted-foreground)" strokeWidth="1.5" opacity={0.45 - i * 0.1} />
        ))}
      </svg>
      <Icon name="laptop" size={76} weight={0.85} />
    </div>
  );
}

/** 打开就在找。找到后点一次，添加和打开一起完成。 */
export function FindPage() {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const tell = useUi((u) => u.tell);
  const [manual, setManual] = useState(false);
  /** 用户说过不是它的那一台。 */
  const [refused, setRefused] = useState<string | null>(null);
  const nearby = s.nearby.length === 1 && s.nearby[0]!.host === refused ? [] : s.nearby;

  const add = async (host: string) => {
    const error = await addDevice({ type: "addDevice", host });
    if (error) tell(errorText(lang, error), true);
  };
  const manualButton = (
    <Button variant="link" size="link" onClick={() => setManual(true)}>
      {t.addManually}
    </Button>
  );

  let body: ReactNode;
  if (s.access === "denied") {
    body = (
      <>
        <Icon name="laptop" size={100} weight={0.8} />
        <SwitchHint lead={<AppIcon size={28} />} label={t.localNetwork} />
        <Title>{t.deniedTitle}</Title>
        <Actions>
          <Button size="lg" onClick={() => void run({ type: "openPrivacySettings" })}>
            {t.openSystemSettings}
          </Button>
          {manualButton}
        </Actions>
      </>
    );
  } else if (nearby.length === 0) {
    body = (
      <>
        <Radar />
        <Title note={t.searchNote}>{t.searching}</Title>
        <Actions>{manualButton}</Actions>
      </>
    );
  } else if (nearby.length === 1) {
    const only = nearby[0]!;
    body = (
      <>
        <Hero glyph={linkGlyph(only.link)} link={only.link} caption={only.latencyMs === null ? "" : formatMs(only.latencyMs)} icon={only.icon} size={100} />
        <Title>{only.name}</Title>
        <Actions>
          <Button size="lg" onClick={() => void add(only.host)}>
            {t.openScreen}
          </Button>
          <Button variant="link" size="link" onClick={() => setRefused(only.host)}>
            {t.anotherOne}
          </Button>
        </Actions>
      </>
    );
  } else {
    body = (
      <>
        <Title>{t.whichOnes}</Title>
        <Group className="w-[400px] max-w-full">
          {nearby.map((n) => (
            <Choice key={n.host} n={n} same={nearby.some((x) => x !== n && x.name.toLowerCase() === n.name.toLowerCase())} onPick={() => void add(n.host)} />
          ))}
        </Group>
        <Actions>{manualButton}</Actions>
      </>
    );
  }

  return (
    <Screen id="find" className="items-center justify-center gap-5 pt-12">
      {body}
      {s.devices.length === 0 && s.access !== "denied" && nearby.length > 0 && (
        <p className="absolute inset-x-0 bottom-7 text-center text-xs leading-[17px] text-muted-foreground">{s.settings.loginDecided ? t.nextTime : t.nextTimeLogin}</p>
      )}
      <ManualDialog open={manual} onClose={() => setManual(false)} />
    </Screen>
  );
}

const Actions = ({ children }: { children: ReactNode }) => <div className="flex flex-col items-center gap-2">{children}</div>;

/** 点一行就添加并打开。同名时写出主机名。 */
function Choice({ n, same, onPick }: { n: NearbyView; same: boolean; onPick: () => void }) {
  const t = useT();
  return (
    <button
      type="button"
      onClick={onPick}
      className="flex min-h-[60px] w-full items-center gap-3 px-3.5 py-2 text-left outline-none first:rounded-t-xl last:rounded-b-xl hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset"
    >
      <Icon name={n.icon} className="text-muted-foreground" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[15px] font-medium">{n.name}</span>
        {same && <span className="block truncate text-xs text-muted-foreground">{n.host}</span>}
      </span>
      <span className="text-muted-foreground tabular-nums">{n.latencyMs === null ? t.identifying : formatMs(n.latencyMs)}</span>
      <GlyphIcon glyph={linkGlyph(n.link)} size={15} />
    </button>
  );
}
