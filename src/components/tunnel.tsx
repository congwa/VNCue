import { type FormEvent, useRef, useState } from "react";
import type { Command, DeviceView, Service, TunnelCommand, TunnelView } from "@/lib/contract";
import { errorText, linkName, pairErrorText, pairStepText, serviceName, tunnelProblemText, tunnelStateText } from "@/lib/i18n";
import { useLang, useT } from "@/lib/text";
import { run as submit, useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";
import { Confirm } from "./dialogs";
import type { IconName } from "./icon";
import { Group, Row, RowButton } from "./layout";
import { GlyphIcon } from "./link-art";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Switch } from "./ui/switch";

const icons: Record<Service, IconName> = { screen: "screen", ssh: "terminal", files: "folder" };
const act = (action: TunnelCommand): Command => ({ type: "tunnel", action });

/** 隧道现在怎么样：需要处理时说明原因，否则是状态和所走的线路。 */
function useSummary() {
  const lang = useLang();
  return (tunnel: TunnelView) => (tunnel.problem ? tunnelProblemText(lang, tunnel.problem) : [tunnelStateText(lang, tunnel.state), tunnel.link && linkName(lang, tunnel.link)].filter(Boolean).join(" · "));
}

/** 需要人处理时，给出能解决它的那个按钮。 */
function Fix({ d, tunnel }: { d: DeviceView; tunnel: TunnelView }) {
  const t = useT();
  const run = useRun();
  const device = d.config.id;
  if (!tunnel.problem) return null;
  const [label, command]: [string, Command] = {
    loginOff: [t.openSharing, { type: "openSharingSettings" } as Command] as [string, Command],
    version: [t.tryAgain, act({ kind: "retry", device })] as [string, Command],
    hostKey: [t.pairAgain, act({ kind: "pair", device, user: null })] as [string, Command],
    denied: [t.pairAgain, act({ kind: "pair", device, user: null })] as [string, Command],
  }[tunnel.problem];
  return (
    <Button variant="secondary" size="sm" onClick={() => void run(command)}>
      {label}
    </Button>
  );
}

/** 设备页上的一行：发起配对和它的进展。配对好以后，只在要用户处理时出现。 */
export function PairRow({ d }: { d: DeviceView }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const summary = useSummary();
  const device = d.config.id;
  const cancel = () => void run(act({ kind: "cancelPair", device }));
  const pair = () => void run(act({ kind: "pair", device, user: null }));

  if (d.pairing) {
    const { step, error } = d.pairing;
    if (error === "signIn") return <UserRow device={device} />;
    if (error) {
      return (
        <Row icon="route" title={t.pair} warn note={pairErrorText(lang, error)}>
          <Button variant="secondary" size="sm" onClick={pair}>
            {t.tryAgain}
          </Button>
          <Button variant="secondary" size="sm" onClick={cancel}>
            {t.dismiss}
          </Button>
        </Row>
      );
    }
    const waiting = step === "waitingLogin";
    return (
      <>
        <Row icon="route" title={waiting ? t.turnOnLogin(d.config.name) : t.pair} note={<span role="status">{waiting ? t.turnOnLoginNote : pairStepText(lang, step)}</span>}>
          <GlyphIcon glyph="identifying" size={14} />
          <Button variant="secondary" size="sm" onClick={cancel}>
            {t.cancel}
          </Button>
        </Row>
        <AskInstall open={step === "askInstall"} name={d.config.name} onAgree={() => void run(act({ kind: "installPeer", device }))} onRefuse={cancel} />
      </>
    );
  }
  if (d.tunnel?.problem) {
    return (
      <Row icon="route" title={t.pair} note={summary(d.tunnel)} warn>
        <Fix d={d} tunnel={d.tunnel} />
      </Row>
    );
  }
  if (d.tunnel) {
    // 以前关掉过自动连接的，在这里打开。
    return d.tunnel.auto ? null : (
      <Row icon="route" title={t.pair} note={t.tunnelOff}>
        <Button variant="secondary" size="sm" onClick={() => void run(act({ kind: "auto", device, on: true }))}>
          {t.open}
        </Button>
      </Row>
    );
  }
  return (
    <Row icon="route" title={t.pair} note={t.pairNote}>
      <Button variant="secondary" size="sm" onClick={pair}>
        {t.pair}
      </Button>
    </Row>
  );
}

/** 没登录上，多半是两台的用户名不同。留空就用原来的再试。 */
function UserRow({ device }: { device: string }) {
  const t = useT();
  const lang = useLang();
  const [user, setUser] = useState("");
  const [problem, setProblem] = useState("");
  const go = async (e: FormEvent) => {
    e.preventDefault();
    const error = await submit(act({ kind: "pair", device, user: user.trim() || null }));
    setProblem(error ? errorText(lang, error) : "");
  };
  return (
    <form onSubmit={(e) => void go(e)}>
      <Row icon="route" title={t.peerUser} note={problem || t.peerUserNote} warn={!!problem}>
        <Input
          autoFocus
          className="w-[110px]"
          aria-label={t.peerUser}
          aria-invalid={!!problem}
          value={user}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          onChange={(e) => {
            setUser(e.target.value);
            setProblem("");
          }}
        />
        <Button type="submit" variant="secondary" size="sm">
          {t.goOn}
        </Button>
      </Row>
    </form>
  );
}

/** 对方正在运行的开发服务，点一下就在浏览器里打开。按住 ⌥ 点复制地址，和菜单一样。 */
export function DevServices({ d }: { d: DeviceView }) {
  const t = useT();
  const run = useRun();
  const device = d.config.id;
  const offers = d.tunnel?.offers.filter((o) => o.service === null && o.address !== null) ?? [];
  return offers.map((o) => (
    <RowButton key={o.id} icon="globe" action={t.open} label={t.openNamed(o.name)} onClick={(e) => void run(act({ kind: e.altKey ? "copy" : "open", device, offer: o.id }))}>
      {o.name}
    </RowButton>
  ));
}

/** 点“安装”后对话框同样会关闭，只有没同意的关闭才算取消。 */
function AskInstall({ open, name, onAgree, onRefuse }: { open: boolean; name: string; onAgree: () => void; onRefuse: () => void }) {
  const t = useT();
  const agreed = useRef(false);
  if (!open) agreed.current = false;
  return (
    <Confirm
      open={open}
      onClose={() => !agreed.current && onRefuse()}
      title={t.installPeerTitle(name)}
      note={t.installPeerNote}
      action={t.install}
      onConfirm={() => {
        agreed.current = true;
        onAgree();
      }}
    />
  );
}

/** 单独开放的端口。总开关管着的网页服务不在这里。 */
export const otherPorts = (tunnel: TunnelView) => tunnel.ports.filter((p) => !(p.web && tunnel.web));

/** “更多”页里和配对有关的设置。 */
export function TunnelSettings({ d }: { d: DeviceView }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const go = useUi((u) => u.go);
  const [unpairing, setUnpairing] = useState(false);
  const tunnel = d.tunnel;
  if (!tunnel) return null;
  const device = d.config.id;
  const allowed = otherPorts(tunnel).filter((p) => p.allowed);
  const [only] = allowed;
  const names: Record<Service, string> = { screen: serviceName(lang, "screen"), ssh: t.sshTerminal, files: t.sharedFolders };
  return (
    <>
      <h2 className="px-3.5 text-xs text-muted-foreground">{names.screen}</h2>
      <Group>
        <Row icon={icons.screen} title={t.autoReconnect} note={t.autoReconnectNote}>
          <Switch aria-label={t.autoReconnect} checked={tunnel.autoReconnect} onCheckedChange={(on) => void run(act({ kind: "autoReconnect", device, on }))} />
        </Row>
        <Row icon={icons.screen} title={t.allowReconnect} note={t.allowReconnectNote}>
          <Switch aria-label={t.allowReconnect} checked={tunnel.allowReconnect} onCheckedChange={(on) => void run(act({ kind: "allowReconnect", device, on }))} />
        </Row>
      </Group>
      <h2 className="px-3.5 text-xs text-muted-foreground">{t.sharedWithPeer}</h2>
      <Group>
        <Row icon="arrow" title={t.receiveFiles} note={t.receiveFilesNote}>
          <Switch aria-label={t.receiveFiles} checked={tunnel.receive} onCheckedChange={(on) => void run(act({ kind: "receive", device, on }))} />
        </Row>
        {tunnel.shared.map((s) => (
          <Row key={s.service} icon={icons[s.service]} title={names[s.service]} note={s.available ? undefined : t.turnedOffHere}>
            <Switch aria-label={t.shareNamed(names[s.service])} checked={s.on} onCheckedChange={(on) => void run(act({ kind: "share", device, service: s.service, on }))} />
          </Row>
        ))}
        <Row icon="globe" title={t.webServers} note={t.everyUser}>
          <Switch aria-label={t.shareNamed(t.webServers)} checked={tunnel.web} onCheckedChange={(on) => void run(act({ kind: "web", device, on }))} />
        </Row>
        <RowButton icon="ethernet" value={only ? (allowed.length > 1 ? t.portCount(allowed.length) : `${only.program} ${only.port}`) : t.noPorts} onClick={() => go("device", device, "ports")}>
          {t.otherPorts}
        </RowButton>
      </Group>
      <Group>
        <Row icon="route" title={t.pair}>
          <Button variant="secondary" size="sm" onClick={() => setUnpairing(true)}>
            {t.unpair}
          </Button>
        </Row>
      </Group>
      <Confirm open={unpairing} onClose={() => setUnpairing(false)} title={t.unpairTitle(d.config.name)} note={t.unpairNote} action={t.unpairConfirm} danger onConfirm={() => void run(act({ kind: "unpair", device }))} />
    </>
  );
}

/** 逐个决定开不开放的端口。 */
export function PortList({ device, tunnel }: { device: string; tunnel: TunnelView }) {
  const t = useT();
  const run = useRun();
  const ports = otherPorts(tunnel);
  return (
    <Group>
      {ports.length === 0 && <Row title={<span className="text-muted-foreground">{t.noDevServices}</span>} />}
      {ports.map((p) => {
        const label = `${p.program} ${p.port}`;
        return (
          <Row key={label} icon="ethernet" title={label} note={p.running ? undefined : t.notRunning}>
            <Switch aria-label={t.shareNamed(label)} checked={p.allowed} onCheckedChange={(on) => void run(act({ kind: "allow", device, port: p.port, program: p.program, on }))} />
          </Row>
        );
      })}
    </Group>
  );
}

/** 诊断页的一行。 */
export function TunnelStatus({ d }: { d: DeviceView }) {
  const t = useT();
  const summary = useSummary();
  if (!d.tunnel) return null;
  return (
    <Row icon="route" title={t.pair} note={summary(d.tunnel)} warn={!!d.tunnel.problem}>
      <Fix d={d} tunnel={d.tunnel} />
    </Row>
  );
}
