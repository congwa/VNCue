import { cn } from "cn";
import { type ReactNode, useEffect, useState } from "react";
import { AppIcon } from "@/components/app-icon";
import { ManualDialog } from "@/components/dialogs";
import { Icon } from "@/components/icon";
import { Group, Row, Screen } from "@/components/layout";
import { GlyphIcon, Hero } from "@/components/link-art";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import type { DeviceView, Glyph, Link, NearbyView } from "@/lib/contract";
import { formatMs } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";
import { LoginRow } from "./settings";

/** 找了这么久还没有结果，就提示怎么在对方 Mac 上打开。查找本身不停。 */
const PATIENCE = 6_000;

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

export function FindPage() {
  const s = useSnapshot();
  const t = useT();
  const run = useRun();
  const go = useUi((u) => u.go);
  const [manual, setManual] = useState(false);
  const [waited, setWaited] = useState(false);
  const [another, setAnother] = useState(false);
  const none = s.nearby.length === 0;

  useEffect(() => {
    if (!s.searching || !none) return setWaited(false);
    const timer = setTimeout(() => setWaited(true), PATIENCE);
    return () => clearTimeout(timer);
  }, [s.searching, none]);

  const add = async (hosts: string[], star: string | null) => {
    const first = s.devices.length === 0;
    if (await run({ type: "addDevices", hosts, default: star })) go(first ? "find" : "home", null, first ? "done" : null);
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
  } else if (!s.searching) {
    body = (
      <>
        <Hero glyph="offline" size={100} />
        <Title note={t.findNote}>{t.findTitle}</Title>
        <Actions>
          <Button size="lg" onClick={() => void run({ type: "startSearch" })}>
            {t.find}
          </Button>
        </Actions>
      </>
    );
  } else if (none && !waited) {
    body = (
      <>
        <Radar />
        <Title>{t.searching}</Title>
        <Actions>{manualButton}</Actions>
      </>
    );
  } else if (none || (another && s.nearby.length === 1)) {
    body = (
      <>
        <Icon name="mini" size={100} weight={0.8} />
        <SwitchHint lead={<Icon name="screen" size={24} className="text-muted-foreground" />} label={t.screenSharing} />
        <Title note={t.emptyNote}>{t.emptyTitle}</Title>
        <Actions>{manualButton}</Actions>
      </>
    );
  } else if (s.nearby.length === 1) {
    const only = s.nearby[0]!;
    body = (
      <>
        <Hero glyph={linkGlyph(only.link)} link={only.link} caption={only.latencyMs === null ? "" : formatMs(only.latencyMs)} icon={only.icon} size={100} />
        <Title note={only.host}>{only.name}</Title>
        <Actions>
          <Button size="lg" onClick={() => void add([only.host], only.host)}>
            {t.useThis}
          </Button>
          <Button variant="link" size="link" onClick={() => setAnother(true)}>
            {t.anotherOne}
          </Button>
        </Actions>
      </>
    );
  } else {
    body = <Choices nearby={s.nearby} first={s.devices.length === 0} onAdd={add} manual={manualButton} />;
  }

  return (
    <Screen id="find" className="items-center justify-center gap-5 pt-12">
      {body}
      <ManualDialog
        open={manual}
        onClose={(added) => {
          setManual(false);
          if (added) go(s.devices.length === 0 ? "find" : "home", null, s.devices.length === 0 ? "done" : null);
        }}
      />
    </Screen>
  );
}

const Actions = ({ children }: { children: ReactNode }) => <div className="flex flex-col items-center gap-2">{children}</div>;

/** 可以一次勾选几台，星标是默认设备。 */
function Choices({ nearby, first, onAdd, manual }: { nearby: NearbyView[]; first: boolean; onAdd: (hosts: string[], star: string | null) => Promise<void>; manual: ReactNode }) {
  const t = useT();
  // 默认勾选排在最前的一台，之后完全由用户决定。
  const [picked, setPicked] = useState<string[]>(() => nearby.slice(0, 1).map((n) => n.host));
  const [starred, setStarred] = useState<string | null>(null);
  const hosts = picked.filter((h) => nearby.some((n) => n.host === h));
  const star = first ? (starred && hosts.includes(starred) ? starred : (hosts[0] ?? null)) : null;
  const toggle = (host: string) => setPicked((p) => (p.includes(host) ? p.filter((h) => h !== host) : [...p, host]));
  return (
    <>
      <Title>{t.whichOnes}</Title>
      <div className="flex flex-wrap justify-center gap-3">
        {nearby.map((n) => {
          const on = hosts.includes(n.host);
          return (
            <div key={n.host} className="relative">
              <button
                type="button"
                role="checkbox"
                aria-checked={on}
                aria-label={`${n.name}，${n.host}`}
                onClick={() => toggle(n.host)}
                className={cn(
                  "flex w-44 flex-col items-center gap-1.5 rounded-2xl px-2.5 pt-5 pb-4 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
                  on ? "inset-ring-2 inset-ring-primary" : "inset-ring inset-ring-edge hover:bg-card",
                )}
              >
                <Icon name={n.icon} size={64} weight={0.85} />
                <span className="max-w-full truncate text-[15px] leading-[21px] font-semibold">{n.name}</span>
                <span className="max-w-full truncate text-xs text-muted-foreground">{n.host}</span>
                <span className="flex h-6 items-center gap-2 text-xs text-muted-foreground">
                  <GlyphIcon glyph={linkGlyph(n.link)} className="text-foreground" />
                  {n.latencyMs === null ? t.identifying : formatMs(n.latencyMs)}
                </span>
                <span className={cn("absolute top-2.5 right-2.5 grid size-[22px] place-items-center rounded-full", on ? "bg-primary text-white" : "inset-ring-[1.5px] inset-ring-muted-foreground")}>
                  {on && <Icon name="check" size={13} weight={2.4} />}
                </span>
              </button>
              {first && on && hosts.length > 1 && (
                <button
                  type="button"
                  aria-label={t.makeDefault(n.name)}
                  aria-pressed={star === n.host}
                  title={t.makeDefault(n.name)}
                  onClick={() => setStarred(n.host)}
                  className="absolute top-1.5 left-1.5 grid size-8 place-items-center rounded-full text-muted-foreground outline-none hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50"
                >
                  <Icon name="star" size={17} className={star === n.host ? "fill-current text-foreground" : undefined} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      <Actions>
        <Button size="lg" disabled={hosts.length === 0} onClick={() => void onAdd(hosts, star)}>
          {t.addCount(hosts.length)}
        </Button>
        {manual}
      </Actions>
    </>
  );
}

/** 添加完成：指出菜单栏图标的位置，两个开关默认关闭。 */
export function DonePage({ d }: { d: DeviceView }) {
  const t = useT();
  const run = useRun();
  const go = useUi((u) => u.go);
  return (
    <Screen id="done" className="items-center justify-center gap-5 pt-12">
      <div aria-hidden="true" className="relative h-[150px] w-[460px] overflow-hidden rounded-2xl bg-[#dde3e9] dark:bg-[#161b21]">
        <div className="h-10 border-b bg-popover" />
        <div className="absolute top-1 right-[90px] grid h-8 place-items-center rounded-[9px] bg-accent px-3">
          <GlyphIcon glyph={d.glyph === "wireless" ? "wireless" : "wired"} size={22} />
        </div>
        <svg className="absolute top-[58px] right-[100px] animate-blink text-link" width="34" height="60" viewBox="0 0 34 60" fill="none" stroke="currentColor" strokeWidth="4.5" strokeLinecap="round" strokeLinejoin="round">
          <path d="M17 54V6M6 17 17 6l11 11" />
        </svg>
      </div>
      <Title>{t.doneTitle}</Title>
      <Group className="w-[400px]">
        <LoginRow />
        <Row icon="cable" title={t.autoOpen} note={d.autoOpenNeedsTrust ? t.autoOpenNeedsTrust : undefined}>
          <Switch aria-label={t.autoOpen} checked={d.config.autoOpen} onCheckedChange={(on) => void run({ type: "setAutoOpen", device: d.config.id, on })} />
        </Row>
      </Group>
      <Button
        size="lg"
        disabled={!d.action}
        onClick={() => {
          void run(d.action);
          go("home", null);
        }}
      >
        {t.openScreen}
      </Button>
    </Screen>
  );
}
