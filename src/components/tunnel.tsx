import { useRef, useState } from "react";
import type { Command, DeviceView, OfferView, Service, TunnelCommand, TunnelView } from "@/lib/contract";
import { linkName, pairErrorText, pairStepText, serviceName, tunnelProblemText, tunnelStateText } from "@/lib/i18n";
import { useLang, useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";
import { Confirm } from "./dialogs";
import type { IconName } from "./icon";
import { Group, IconButton, Row } from "./layout";
import { Button } from "./ui/button";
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
    hostKey: [t.pairAgain, act({ kind: "pair", device })] as [string, Command],
    denied: [t.pairAgain, act({ kind: "pair", device })] as [string, Command],
  }[tunnel.problem];
  return (
    <Button variant="secondary" size="sm" onClick={() => void run(command)}>
      {label}
    </Button>
  );
}

/** 设备页上的一行：没有配对时发起配对，配对中显示进度，配对后显示隧道状态。 */
export function TunnelRow({ d }: { d: DeviceView }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const go = useUi((u) => u.go);
  const summary = useSummary();
  const device = d.config.id;
  const cancel = () => void run(act({ kind: "cancelPair", device }));
  const again = () => void run(act({ kind: "pair", device }));

  if (d.pairing) {
    const { step, error } = d.pairing;
    return (
      <>
        <Row icon="route" title={t.tunnel} warn={!!error} note={error ? pairErrorText(lang, error) : <span role="status">{pairStepText(lang, step)}</span>}>
          {error === "loginOff" && (
            <Button variant="secondary" size="sm" onClick={cancel}>
              {t.gotIt}
            </Button>
          )}
          {error && error !== "loginOff" && (
            <Button variant="secondary" size="sm" onClick={again}>
              {t.tryAgain}
            </Button>
          )}
          {error !== "loginOff" && (
            <Button variant="secondary" size="sm" onClick={cancel}>
              {error ? t.dismiss : t.cancel}
            </Button>
          )}
        </Row>
        <AskInstall open={step === "askInstall" && !error} name={d.config.name} onAgree={() => void run(act({ kind: "installPeer", device }))} onRefuse={cancel} />
      </>
    );
  }
  if (d.tunnel) {
    return (
      <Row icon="route" title={t.tunnel} note={summary(d.tunnel)} warn={!!d.tunnel.problem}>
        <Fix d={d} tunnel={d.tunnel} />
        <Button variant="secondary" size="sm" onClick={() => go("device", device, "more")}>
          {t.manage}
        </Button>
      </Row>
    );
  }
  return (
    <Row icon="route" title={t.tunnel} note={t.pairNote}>
      <Button variant="secondary" size="sm" onClick={again}>
        {t.pair}
      </Button>
    </Row>
  );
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

/** “更多”页里的隧道设置。改动立即生效，不进入上面表单的草稿。 */
export function TunnelSettings({ d }: { d: DeviceView }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const summary = useSummary();
  const [unpairing, setUnpairing] = useState(false);
  const tunnel = d.tunnel;
  if (!tunnel) return null;
  const device = d.config.id;
  return (
    <>
      <Group>
        <Row icon="route" title={t.autoTunnel} note={summary(tunnel)} warn={!!tunnel.problem}>
          <Fix d={d} tunnel={tunnel} />
          <Switch aria-label={t.autoTunnel} checked={tunnel.auto} onCheckedChange={(on) => void run(act({ kind: "auto", device, on }))} />
        </Row>
        {tunnel.offers.map((o) => (
          <Offer key={o.id} device={device} o={o} />
        ))}
        {tunnel.accepts && <Row icon="export" title={t.sendFiles} note={t.sendFilesNote} />}
        <Row title={t.pairing}>
          <Button type="button" variant="secondary" size="sm" onClick={() => setUnpairing(true)}>
            {t.unpair}
          </Button>
        </Row>
      </Group>
      <h2 className="px-3.5 text-xs text-muted-foreground">{t.sharedWithPeer}</h2>
      <Group>
        <Row icon="arrow" title={t.receiveFiles} note={t.receiveFilesNote}>
          <Switch aria-label={t.receiveFiles} checked={tunnel.receive} onCheckedChange={(on) => void run(act({ kind: "receive", device, on }))} />
        </Row>
        {tunnel.shared.map((s) => (
          <Row key={s.service} icon={icons[s.service]} title={serviceName(lang, s.service)} note={s.available ? undefined : t.turnedOffHere}>
            <Switch aria-label={t.shareNamed(serviceName(lang, s.service))} checked={s.on} onCheckedChange={(on) => void run(act({ kind: "share", device, service: s.service, on }))} />
          </Row>
        ))}
      </Group>
      <h2 className="px-3.5 text-xs text-muted-foreground">{t.devServices}</h2>
      <Group>
        {tunnel.ports.length === 0 && <Row title={<span className="text-muted-foreground">{t.noDevServices}</span>} />}
        {tunnel.ports.map((p) => {
          const label = `${p.program} ${p.port}`;
          return (
            <Row key={label} icon="globe" title={label} note={p.running ? undefined : t.notRunning}>
              <Switch aria-label={t.shareNamed(label)} checked={p.allowed} onCheckedChange={(on) => void run(act({ kind: "allow", device, port: p.port, program: p.program, on }))} />
            </Row>
          );
        })}
      </Group>
      <Confirm open={unpairing} onClose={() => setUnpairing(false)} title={t.unpairTitle(d.config.name)} note={t.unpairNote} action={t.unpairConfirm} danger onConfirm={() => void run(act({ kind: "unpair", device }))} />
    </>
  );
}

function Offer({ device, o }: { device: string; o: OfferView }) {
  const t = useT();
  const run = useRun();
  return (
    <Row icon={o.service ? icons[o.service] : "globe"} title={o.name} note={o.address && <span data-selectable>{o.address}</span>}>
      <Button type="button" variant="secondary" size="sm" disabled={!o.address} aria-label={t.openNamed(o.name)} onClick={() => void run(act({ kind: "open", device, offer: o.id }))}>
        {t.open}
      </Button>
      <IconButton icon="copy" label={t.copyNamed(o.name)} disabled={!o.address} onClick={() => void run(act({ kind: "copy", device, offer: o.id }))} />
    </Row>
  );
}

/** 诊断页的一行。 */
export function TunnelStatus({ d }: { d: DeviceView }) {
  const t = useT();
  const summary = useSummary();
  if (!d.tunnel) return null;
  return (
    <Row icon="route" title={t.tunnel} note={summary(d.tunnel)} warn={!!d.tunnel.problem}>
      <Fix d={d} tunnel={d.tunnel} />
    </Row>
  );
}
