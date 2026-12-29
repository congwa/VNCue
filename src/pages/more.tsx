import { useEffect, useId, useRef, useState } from "react";
import { RemoveDialog } from "@/components/dialogs";
import { Group, Heading, Row, RowButton, Screen } from "@/components/layout";
import { RouteSelect } from "@/components/route-select";
import { PortList, TunnelSettings } from "@/components/tunnel";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { CommandError, DeviceDraft, DeviceView, TunnelView } from "@/lib/contract";
import { errorText } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { saveDevice } from "@/lib/save";
import { useLang, useT } from "@/lib/text";
import { run, useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";

/** 停下来这么久就保存。离开输入框、按回车或换页时马上保存。 */
const PAUSE = 300;

/** 选好就保存，失败时在底部说明。 */
function useSave(d: DeviceView) {
  const lang = useLang();
  const tell = useUi((u) => u.tell);
  return async (change: Partial<DeviceDraft>) => {
    const error = await saveDevice(d.config, change);
    if (error) tell(errorText(lang, error), true);
  };
}

export function MorePage({ d, onRoutesOpen }: { d: DeviceView; onRoutesOpen: (open: boolean) => void }) {
  const s = useSnapshot();
  const t = useT();
  const submit = useRun();
  const save = useSave(d);
  const go = useUi((u) => u.go);
  const [removing, setRemoving] = useState(false);
  const { id, name, route, sshUser, sshPort, share, tailnet, tailnetOff } = d.config;
  const custom = !!sshUser || sshPort !== null || !!share || tailnet !== null || tailnetOff;
  useEffect(() => () => onRoutesOpen(false), [onRoutesOpen]);

  return (
    <Screen id={`more:${id}`} className="gap-3.5">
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
      <Group>
        <TextRow icon="mini" title={t.name} value={name} onSave={(name) => saveDevice(d.config, { name })} />
        <Row icon="route" title={t.route}>
          <RouteSelect label={t.route} value={route} device={d} follow={s.settings.defaultRoute} onOpenChange={onRoutesOpen} onChange={(route) => void save({ route })} />
        </Row>
        <Row icon="star" title={t.setDefault}>
          <Switch aria-label={t.setDefault} checked={d.isDefault} disabled={d.isDefault} onCheckedChange={() => void submit({ type: "setDefault", device: id })} />
        </Row>
      </Group>
      <Group>
        <RowButton icon="terminal" value={custom ? t.custom : t.automaticShort} onClick={() => go("device", id, "info")}>
          {t.connection}
        </RowButton>
      </Group>
      <TunnelSettings d={d} />
      <RemoveDialog d={removing ? d : null} onClose={() => setRemoving(false)} />
    </Screen>
  );
}

/** 平时不用填，配对或系统会给出。 */
export function InfoPage({ d }: { d: DeviceView }) {
  const t = useT();
  const go = useUi((u) => u.go);
  const { id, sshUser, sshPort, share } = d.config;
  return (
    <Screen id={`info:${id}`} className="gap-3.5">
      <Heading onBack={() => go("device", id, "more")}>{t.connection}</Heading>
      <Group>
        <TextRow icon="terminal" title={t.sshUser} note={t.sshUserNote} value={sshUser ?? ""} placeholder={d.auto.user ? t.autoValue(d.auto.user) : t.automaticShort} onSave={(sshUser) => saveDevice(d.config, { sshUser })} />
        <TextRow
          icon="key"
          title={t.sshPort}
          value={sshPort?.toString() ?? ""}
          placeholder={t.autoValue(d.auto.port)}
          clean={(text) => text.replace(/\D/g, "").slice(0, 5)}
          onSave={async (text) => {
            const port = text ? Number(text) : null;
            if (port !== null && (port < 1 || port > 65535)) return { type: "invalid", field: "port" };
            return saveDevice(d.config, { sshPort: port });
          }}
        />
        <TextRow icon="folder" title={t.share} value={share ?? ""} placeholder={t.chooseOnOpen} onSave={(share) => saveDevice(d.config, { share })} />
        <TailnetRow d={d} />
      </Group>
    </Screen>
  );
}

export function PortsPage({ d, tunnel }: { d: DeviceView; tunnel: TunnelView }) {
  const t = useT();
  const go = useUi((u) => u.go);
  const { id } = d.config;
  return (
    <Screen id={`ports:${id}`} className="gap-3.5">
      <Heading onBack={() => go("device", id, "more")}>{t.otherPorts}</Heading>
      <h2 className="px-3.5 text-xs text-muted-foreground">{t.everyUser}</h2>
      <PortList device={id} tunnel={tunnel} />
    </Screen>
  );
}

type TextRowProps = {
  icon?: Parameters<typeof Row>[0]["icon"];
  title: string;
  note?: string;
  value: string;
  placeholder?: string;
  autoFocus?: boolean;
  /** 只留下能输入的字符，用于数字。 */
  clean?: (text: string) => string;
  onSave: (text: string) => Promise<CommandError | null>;
};

/** 自动保存的一行文字。没有通过时原处说明，输入保留。 */
function TextRow(p: TextRowProps) {
  const id = useId();
  const lang = useLang();
  // 为空时显示已保存的值。
  const [text, setText] = useState<string | null>(null);
  const [problem, setProblem] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const latest = useRef({ text, ...p });
  latest.current = { ...p, text };

  const save = async (leaving: boolean) => {
    clearTimeout(timer.current);
    const { text, value, onSave } = latest.current;
    if (text === null) return;
    const error = text === value ? null : await onSave(text);
    // 等待期间又改过，由下一次保存来处理。
    if (latest.current.text !== text) return;
    setProblem(error ? errorText(lang, error) : "");
    // 主进程会去掉多余的空格，离开以后再换成它保存的样子。
    if (!error && leaving) setText(null);
  };
  const flush = useRef(save);
  flush.current = save;
  useEffect(() => () => void flush.current(false), []);

  return (
    <Row icon={p.icon} title={p.title} note={problem || p.note} warn={!!problem} htmlFor={id}>
      <Input
        id={id}
        className="w-[220px]"
        value={text ?? p.value}
        placeholder={p.placeholder}
        autoFocus={p.autoFocus}
        aria-invalid={!!problem}
        inputMode={p.clean ? "numeric" : undefined}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        onChange={(e) => {
          setText(p.clean ? p.clean(e.target.value) : e.target.value);
          setProblem("");
          clearTimeout(timer.current);
          timer.current = setTimeout(() => void flush.current(false), PAUSE);
        }}
        onBlur={() => void save(true)}
        onKeyDown={(e) => {
          // 按住 ⌘ 时接下来可能是关窗或退出，先存好。
          if ((e.key === "Enter" || e.key === "Meta") && !e.nativeEvent.isComposing) void save(false);
        }}
      />
    </Row>
  );
}

const AUTO = "auto";
const OFF = "off";
const MANUAL = "manual";

function TailnetRow({ d }: { d: DeviceView }) {
  const { tailnet } = useSnapshot();
  const t = useT();
  const save = useSave(d);
  useEffect(() => {
    void run({ type: "refreshTailnet" });
  }, []);
  const { tailnet: value, tailnetOff } = d.config;
  // 选了填写地址，但还没有填好。
  const [typing, setTyping] = useState(false);
  const nodes = tailnet.kind === "running" ? tailnet.nodes : [];
  const linked = value?.kind === "node" ? value : null;
  const state = { notInstalled: t.tailnetMissing, signedOut: t.tailnetSignedOut, stopped: t.tailnetStopped, running: undefined }[tailnet.kind];
  const manual = typing || value?.kind === "address";
  const pick = (key: string) => {
    setTyping(key === MANUAL);
    if (key === MANUAL) return;
    const node = nodes.find((n) => n.id === key);
    void save({ tailnet: node ? { kind: "node", id: node.id, name: node.name } : null, tailnetOff: key === OFF });
  };
  return (
    <>
      <Row icon="globe" title={t.tailscale} note={state}>
        <Select value={manual ? MANUAL : (linked?.id ?? (tailnetOff ? OFF : AUTO))} onValueChange={pick}>
          <SelectTrigger aria-label={t.tailscale} className="max-w-[260px]">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={AUTO}>{d.auto.tailnet ? t.autoValue(d.auto.tailnet) : t.automaticShort}</SelectItem>
            <SelectItem value={OFF}>{t.tailnetUnused}</SelectItem>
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
      {manual && (
        <TextRow
          title={t.tailnetAddress}
          value={value?.kind === "address" ? value.address : ""}
          placeholder="100.64.0.8"
          autoFocus={typing}
          onSave={async (address) => {
            const error = await saveDevice(d.config, { tailnet: address.trim() ? { kind: "address", address } : null, tailnetOff: false });
            if (!error) setTyping(false);
            return error;
          }}
        />
      )}
    </>
  );
}
