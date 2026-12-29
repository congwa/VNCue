import { cn } from "cn";
import { type KeyboardEvent, useState } from "react";
import { Confirm } from "@/components/dialogs";
import { Icon, type IconName } from "@/components/icon";
import { Group, Heading, Row, RowButton, Screen } from "@/components/layout";
import { RouteSelect } from "@/components/route-select";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { Appearance, CommandError, SettingChange } from "@/lib/contract";
import { errorText } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { fromEvent, toCaps } from "@/lib/shortcut";
import { useLang, useT } from "@/lib/text";
import { run, useUi } from "@/lib/ui";

/** 立即保存。失败时界面回到已确认的值，并在这一项旁边提供重试。 */
function useChange() {
  const [failed, setFailed] = useState<{ change: SettingChange; error: CommandError } | null>(null);
  const change = async (next: SettingChange) => {
    setFailed(null);
    const error = await run({ type: "change", change: next });
    if (error) setFailed({ change: next, error });
    return !error;
  };
  return { failed, change, retry: () => failed && void change(failed.change), reset: () => setFailed(null) };
}

function Retry({ onClick }: { onClick: () => void }) {
  const t = useT();
  return (
    <Button variant="secondary" size="sm" onClick={onClick}>
      {t.tryAgain}
    </Button>
  );
}

export function LoginRow() {
  const { facts } = useSnapshot();
  const t = useT();
  const { failed, change, retry } = useChange();
  const needs = facts.login === "needsApproval";
  const note = failed ? t.saveFailed : needs ? t.loginNeedsApproval : facts.login === "unavailable" ? t.loginUnavailable : undefined;
  return (
    <Row icon="power" title={t.launchAtLogin} note={note} warn={!!failed || needs}>
      {failed && <Retry onClick={retry} />}
      {needs && !failed && (
        <Button variant="secondary" size="sm" onClick={() => void run({ type: "openLoginSettings" })}>
          {t.openSystemSettings}
        </Button>
      )}
      <Switch aria-label={t.launchAtLogin} checked={facts.login === "on" || needs} disabled={facts.login === "unavailable"} onCheckedChange={(value) => void change({ key: "launchAtLogin", value })} />
    </Row>
  );
}

function ShortcutRow() {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const { failed, change, retry, reset } = useChange();
  const [recording, setRecording] = useState(false);
  const [weak, setWeak] = useState(false);
  const value = s.settings.shortcut;
  const stop = () => {
    setRecording(false);
    setWeak(false);
  };
  const onKey = (e: KeyboardEvent) => {
    if (!recording) return;
    if (e.key === "Tab" && !e.ctrlKey && !e.altKey && !e.metaKey) return stop();
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return stop();
    const got = fromEvent(e.nativeEvent);
    if (got === "weak") return setWeak(true);
    if (!got) return;
    stop();
    void change({ key: "shortcut", value: got.keys });
  };
  const taken = failed?.error.type === "shortcutTaken" || (!failed && s.facts.shortcutTaken);
  const note = weak ? t.shortcutWeak : taken ? t.shortcutTaken : failed ? errorText(lang, failed.error) : undefined;
  const caps = value ? toCaps(value) : [];
  return (
    <Row icon="key" title={t.shortcut} note={note} warn={!!note}>
      {failed && !taken && <Retry onClick={retry} />}
      {recording && value && (
        <Button
          variant="link"
          size="link"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            stop();
            void change({ key: "shortcut", value: null });
          }}
        >
          {t.clear}
        </Button>
      )}
      <button
        type="button"
        aria-label={`${t.shortcut}，${recording ? t.shortcutRecording : caps.join(" ") || t.shortcutNone}`}
        onClick={() => {
          reset();
          setRecording(true);
        }}
        onBlur={stop}
        onKeyDown={onKey}
        className={cn("flex min-h-[34px] items-center gap-1 rounded-[9px] p-[3px] outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50", (recording || taken) && "inset-ring-2 inset-ring-primary")}
      >
        {recording ? (
          <span className="px-2 text-muted-foreground">{t.shortcutRecording}</span>
        ) : caps.length ? (
          caps.map((c) => (
            <kbd key={c} className="grid h-[26px] min-w-[26px] place-items-center rounded-md border border-edge bg-background px-1.5 font-sans shadow-[0_1px_0_var(--edge)]">
              {c}
            </kbd>
          ))
        ) : (
          <span className="px-2 text-muted-foreground">{t.shortcutNone}</span>
        )}
      </button>
    </Row>
  );
}

const LOOKS: Appearance[] = ["auto", "light", "dark"];

function Preview({ dark, half }: { dark: boolean; half?: boolean }) {
  const c = dark ? { ground: "#161b21", bg: "#1f1f21", bar: "#56565c", button: "#1f6fdb" } : { ground: "#dde3e9", bg: "#ffffff", bar: "#c9c9ce", button: "#0a69d8" };
  return (
    <span className="absolute inset-0" style={{ background: c.ground, clipPath: half ? "inset(0 0 0 50%)" : undefined }}>
      <span className="absolute top-[9px] right-0 bottom-0 left-2.5 rounded-tl-md" style={{ background: c.bg }}>
        <span className="absolute top-2 left-[7px] h-1 w-4 rounded-full" style={{ background: c.bar }} />
        <span className="absolute top-2 left-[30px] h-2 w-[26px] rounded-full" style={{ background: c.button }} />
      </span>
    </span>
  );
}

function LooksRow() {
  const s = useSnapshot();
  const t = useT();
  const { failed, change, retry } = useChange();
  const names = { auto: t.auto, light: t.light, dark: t.dark };
  return (
    <div className="flex items-start gap-3 p-3.5">
      <Icon name="eye" className="text-muted-foreground" />
      <div className="flex-1">
        {t.appearance}
        {failed && (
          <div role="alert" className="flex items-center gap-2 text-xs text-attention-text">
            {t.saveFailed}
            <Retry onClick={retry} />
          </div>
        )}
      </div>
      <div role="radiogroup" aria-label={t.appearance} className="flex gap-[18px]">
        {LOOKS.map((look) => {
          const on = s.settings.appearance === look;
          return (
            <button
              key={look}
              type="button"
              role="radio"
              aria-checked={on}
              onClick={() => void change({ key: "appearance", value: look })}
              className="group flex flex-col items-center gap-1.5 rounded-xl text-xs leading-[17px] outline-none"
            >
              <span
                className={cn(
                  "relative h-[54px] w-[84px] overflow-hidden rounded-[10px] ring-2 ring-offset-2 ring-offset-card group-focus-visible:ring-ring/60",
                  on ? "ring-primary" : "ring-transparent",
                )}
              >
                <Preview dark={look === "dark"} />
                {look === "auto" && <Preview dark half />}
              </span>
              {names[look]}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function SettingsPage() {
  const t = useT();
  const go = useUi((u) => u.go);
  return (
    <Screen id="settings">
      <Heading>{t.settings}</Heading>
      <Group>
        <LoginRow />
        <ShortcutRow />
        <LooksRow />
        <RowButton icon="gear" onClick={() => go("settings", null, "advanced")}>
          {t.advanced}
        </RowButton>
      </Group>
    </Screen>
  );
}

function Choice<V extends string | number>({ icon, title, value, options, onPick }: { icon: IconName; title: string; value: V; options: [V, string][]; onPick: (v: V) => SettingChange }) {
  const t = useT();
  const { failed, change, retry } = useChange();
  return (
    <Row icon={icon} title={title} note={failed ? t.saveFailed : undefined} warn>
      {failed && <Retry onClick={retry} />}
      <Select value={String(value)} onValueChange={(k) => void change(onPick(options.find(([v]) => String(v) === k)![0]))}>
        <SelectTrigger aria-label={title}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map(([v, label]) => (
            <SelectItem key={v} value={String(v)}>
              {label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Row>
  );
}

export function Flag({ icon, title, name }: { icon: IconName; title: string; name: "iconAnimation" | "menuBarLatency" | "notifyChanges" | "autoUpdate" }) {
  const s = useSnapshot();
  const t = useT();
  const { failed, change, retry } = useChange();
  return (
    <Row icon={icon} title={title} note={failed ? t.saveFailed : undefined} warn>
      {failed && <Retry onClick={retry} />}
      <Switch aria-label={title} checked={s.settings[name]} onCheckedChange={(value) => void change({ key: name, value })} />
    </Row>
  );
}

export function AdvancedPage() {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const go = useUi((u) => u.go);
  const tell = useUi((u) => u.tell);
  const route = useChange();
  const [resetting, setResetting] = useState(false);
  const [cliError, setCliError] = useState("");
  const wait = s.settings.wiredWaitSecs;
  const waits = [...new Set([5, 8, 15, 30, wait])].sort((a, b) => a - b);
  return (
    <Screen id="advanced" className="gap-3.5">
      <Heading onBack={() => go("settings")}>{t.advanced}</Heading>
      <Group>
        <Row icon="route" title={t.defaultRoute} note={route.failed ? t.saveFailed : undefined} warn>
          {route.failed && <Retry onClick={route.retry} />}
          <RouteSelect label={t.defaultRoute} value={s.settings.defaultRoute} onChange={(value) => value && void route.change({ key: "defaultRoute", value })} />
        </Row>
        <Choice icon="clock" title={t.waitForWired} value={wait} options={waits.map((n) => [n, t.seconds(n)])} onPick={(value) => ({ key: "wiredWaitSecs", value })} />
        <Choice icon="terminal" title={t.terminalApp} value={s.settings.terminal} options={[["terminal", t.terminal], ["copy", t.copyOnly]]} onPick={(value) => ({ key: "terminal", value })} />
      </Group>
      <Group>
        <Flag icon="pulse" title={t.iconAnimation} name="iconAnimation" />
        <Flag icon="eye" title={t.menuBarLatency} name="menuBarLatency" />
        <Flag icon="bell" title={t.notifyChanges} name="notifyChanges" />
      </Group>
      <Group>
        <Choice icon="globe" title={t.language} value={s.settings.language} options={[["auto", t.followSystem], ["zh", "简体中文"], ["en", "English"]]} onPick={(value) => ({ key: "language", value })} />
        <Row icon="terminal" title={t.cli} note={cliError || s.facts.cliPath || undefined} warn={!!cliError}>
          {s.facts.cliPath ? (
            <Icon name="check" className="text-wired" />
          ) : (
            <Button
              variant="secondary"
              size="sm"
              onClick={async () => {
                const error = await run({ type: "installCli" });
                setCliError(error ? errorText(lang, error) : "");
              }}
            >
              {t.install}
            </Button>
          )}
        </Row>
        <Row icon="refresh" title={t.reset}>
          <Button variant="secondary" size="sm" onClick={() => setResetting(true)}>
            {t.resetAction}
          </Button>
        </Row>
      </Group>
      <Confirm
        open={resetting}
        onClose={() => setResetting(false)}
        title={t.resetTitle}
        note={t.resetNote}
        action={t.resetConfirm}
        onConfirm={async () => {
          const error = await run({ type: "resetSettings" });
          if (error) tell(errorText(lang, error), true);
        }}
      />
    </Screen>
  );
}
