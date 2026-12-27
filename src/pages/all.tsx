import { useState } from "react";
import { RemoveDialog } from "@/components/dialogs";
import { Icon } from "@/components/icon";
import { Heading, IconButton, Screen } from "@/components/layout";
import { GlyphIcon, statusText } from "@/components/link-art";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger } from "@/components/ui/context-menu";
import { labelOf, shortText } from "@/lib/actions";
import type { DeviceView, Service } from "@/lib/contract";
import { failureText } from "@/lib/i18n";
import { useSnapshot } from "@/lib/live";
import { useLang, useT } from "@/lib/text";
import { useUi } from "@/lib/ui";
import { useRun } from "@/lib/use-run";

export function AllPage() {
  const s = useSnapshot();
  const t = useT();
  const go = useUi((u) => u.go);
  const [removing, setRemoving] = useState<DeviceView | null>(null);
  return (
    <Screen id="all">
      <Heading right={<IconButton icon="plus" label={t.add} onClick={() => go("find")} />}>{t.allMacs}</Heading>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-3.5">
        {s.devices.map((d) => (
          <Card key={d.config.id} d={d} onRemove={() => setRemoving(d)} />
        ))}
        {s.nearby.length > 0 && (
          <button
            type="button"
            onClick={() => go("find")}
            className="flex min-h-[210px] flex-col items-center justify-center gap-2.5 rounded-2xl border-[1.5px] border-dashed border-idle outline-none hover:bg-card focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <Icon name="plus" size={34} weight={1.2} className="text-muted-foreground" />
            {t.nearbyMore(s.nearby.length)}
          </button>
        )}
      </div>
      <RemoveDialog d={removing} onClose={() => setRemoving(null)} />
    </Screen>
  );
}

function Card({ d, onRemove }: { d: DeviceView; onRemove: () => void }) {
  const t = useT();
  const lang = useLang();
  const run = useRun();
  const go = useUi((u) => u.go);
  const id = d.config.id;
  const off = d.glyph === "offline";
  const connect = (service: Service) => void run({ type: "connect", device: id, service, via: { kind: "best" } });
  const badge = d.session.kind === "observed" ? t.inUse : d.session.kind === "handedOff" ? t.handedOff : null;
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <article aria-label={labelOf(d)} className="relative flex flex-col items-center gap-1.5 rounded-2xl bg-card px-3.5 pt-[26px] pb-3.5">
          {d.isDefault && (
            <span role="img" aria-label={t.isDefault} className="absolute top-3 left-3.5 text-muted-foreground">
              <Icon name="star" size={16} />
            </span>
          )}
          {badge && (
            <span className={d.session.kind === "observed" ? "absolute top-3 right-3 rounded-full bg-wired-badge px-2 text-[11px] leading-5 text-wired-badge-foreground" : "absolute top-3 right-3 rounded-full bg-secondary px-2 text-[11px] leading-5"}>
              {badge}
            </span>
          )}
          <button
            type="button"
            onClick={() => go("device", id)}
            className="mb-1.5 flex max-w-full flex-col items-center gap-1.5 rounded-xl px-2 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <Icon name={d.config.icon} size={68} weight={0.85} className={off ? "opacity-45" : undefined} />
            <span className="max-w-full truncate text-sm leading-5 font-semibold">{d.config.name}</span>
            {d.alias && <span className="max-w-full truncate text-xs text-muted-foreground">{d.alias}</span>}
            <span className="flex h-[22px] items-center gap-2 text-muted-foreground tabular-nums">
              <GlyphIcon glyph={d.glyph} size={17} className="text-foreground" />
              {d.serviceFailure ? (
                <span role="status" className="text-xs text-attention-text">
                  {failureText(lang, d.serviceFailure.service, d.serviceFailure.reason)}
                </span>
              ) : (
                statusText(t, d)
              )}
            </span>
          </button>
          <Button variant={d.isDefault && !off ? "default" : "secondary"} className="mt-auto w-full px-2" disabled={!d.action} onClick={() => void run(d.action)}>
            <span className="truncate">{shortText(lang, d)}</span>
          </Button>
        </article>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-52">
        <ContextMenuItem disabled={!d.services.includes("screen")} onSelect={() => connect("screen")}>
          <Icon name="screen" size={16} />
          {t.openScreen}
        </ContextMenuItem>
        <ContextMenuItem disabled={!d.services.includes("ssh")} onSelect={() => connect("ssh")}>
          <Icon name="terminal" size={16} />
          {t.sshTerminal}
        </ContextMenuItem>
        <ContextMenuItem disabled={!d.services.includes("files")} onSelect={() => connect("files")}>
          <Icon name="folder" size={16} />
          {t.sharedFolders}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem disabled={d.isDefault} onSelect={() => void run({ type: "setDefault", device: id })}>
          <Icon name="star" size={16} />
          {t.setDefault}
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => go("device", id, "more")}>
          <Icon name="mini" size={16} />
          {t.rename}
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => go("diagnose", id)}>
          <Icon name="pulse" size={16} />
          {t.diagnose}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem variant="destructive" onSelect={onRemove}>
          <Icon name="x" size={16} />
          {t.remove}
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
