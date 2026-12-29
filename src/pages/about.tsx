import { type ReactNode, useEffect, useState } from "react";
import { AppIcon } from "@/components/app-icon";
import { Sheet } from "@/components/dialogs";
import { Icon, type IconName } from "@/components/icon";
import { Group, Screen } from "@/components/layout";
import { Button } from "@/components/ui/button";
import type { UpdateState } from "@/lib/contract";
import { useSnapshot } from "@/lib/live";
import { useT } from "@/lib/text";
import { useRun } from "@/lib/use-run";
import { Flag } from "./settings";

function Badge({ icon, className }: { icon: IconName; className: string }) {
  return (
    <span className={`absolute -top-3 -right-3 grid size-[34px] place-items-center rounded-full text-white ring-[3px] ring-background ${className}`}>
      <Icon name={icon} weight={2} />
    </span>
  );
}

function Ring({ percent }: { percent: number | null }) {
  const shown = percent ?? 25;
  return (
    <svg
      width="176"
      height="176"
      viewBox="0 0 176 176"
      fill="none"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent ?? undefined}
      className={`absolute -top-9 -left-9 ${percent === null ? "animate-spin" : ""}`}
    >
      <circle cx="88" cy="88" r="82" stroke="var(--secondary)" strokeWidth="6" />
      <circle cx="88" cy="88" r="82" stroke="var(--primary)" strokeWidth="6" strokeLinecap="round" strokeDasharray={`${shown * 5.152} 516`} transform="rotate(-90 88 88)" className="transition-[stroke-dasharray]" />
    </svg>
  );
}

export function AboutPage() {
  const { facts } = useSnapshot();
  const t = useT();
  const run = useRun();
  const [licenses, setLicenses] = useState(false);
  const [onQuit, setOnQuit] = useState(false);
  const u: UpdateState = facts.update;
  useEffect(() => {
    if (u.kind !== "ready") setOnQuit(false);
  }, [u.kind]);

  const act = (label: string, command: Parameters<typeof run>[0], variant: "default" | "secondary" | "link" = "secondary") => (
    <Button key={label} variant={variant} onClick={() => void run(command)}>
      {label}
    </Button>
  );
  let badge: ReactNode = null;
  let line = facts.version;
  let actions: ReactNode;
  switch (u.kind) {
    case "manualOnly":
      actions = act(t.checkUpdate, { type: "manualDownload" });
      break;
    case "idle":
      actions = act(t.checkUpdate, { type: "checkUpdate" });
      break;
    case "checking":
      line = t.checkingUpdate;
      actions = (
        <Button variant="secondary" disabled>
          {t.checkUpdate}
        </Button>
      );
      break;
    case "upToDate":
      line = `${facts.version}，${t.upToDate}`;
      actions = act(t.checkUpdate, { type: "checkUpdate" });
      break;
    case "available":
      badge = <Badge icon="arrow" className="bg-primary" />;
      line = `${facts.version} → ${u.version}`;
      actions = [act(t.later, { type: "cancelUpdate" }), act(t.update, { type: "downloadUpdate" }, "default")];
      break;
    case "downloading":
      badge = <Ring percent={u.percent} />;
      line = t.downloading(u.version);
      actions = act(t.cancel, { type: "cancelUpdate" }, "link");
      break;
    case "ready":
      badge = <Badge icon="check" className="bg-[#17803c]" />;
      line = onQuit ? t.willInstallOnQuit : t.readyToInstall(u.version);
      actions = [
        !onQuit && (
          <Button
            key="quit"
            variant="secondary"
            onClick={async () => {
              if (await run({ type: "installUpdate", now: false })) setOnQuit(true);
            }}
          >
            {t.installOnQuit}
          </Button>
        ),
        act(t.relaunch, { type: "installUpdate", now: true }, "default"),
      ];
      break;
    case "rejected":
      badge = <Badge icon="warn" className="bg-[#b34e00]" />;
      line = t.updateRejected(facts.version);
      actions = [act(t.manualDownload, { type: "manualDownload" }), act(t.tryAgain, { type: "downloadUpdate" }, "default")];
      break;
    case "failed":
      badge = <Badge icon="warn" className="bg-[#b34e00]" />;
      line = t.updateFailed;
      actions = [act(t.manualDownload, { type: "manualDownload" }), act(t.tryAgain, { type: "checkUpdate" }, "default")];
      break;
  }
  return (
    <Screen id="about" className="items-center justify-center text-center">
      <div className="flex flex-1 flex-col items-center justify-center">
        <div className="relative size-[104px]">
          <AppIcon size={104} />
          {badge}
        </div>
        <h1 className="mt-12 mb-1 text-[26px] leading-[34px] font-semibold">VNCue</h1>
        <p role="status" className="text-sm leading-5 text-muted-foreground" data-selectable>
          {line}
        </p>
        <div className="flex h-[60px] gap-2 pt-[18px]">{actions}</div>
        {u.kind !== "manualOnly" && (
          <Group className="mt-4 w-[300px] text-left">
            <Flag icon="refresh" title={t.autoUpdate} name="autoUpdate" />
          </Group>
        )}
      </div>
      <Button variant="link" size="link" onClick={() => setLicenses(true)}>
        {t.licenses}
      </Button>
      <Licenses open={licenses} onClose={() => setLicenses(false)} />
    </Screen>
  );
}

type License = { name: string; version: string; license: string };

function Licenses({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const [list, setList] = useState<License[]>([]);
  useEffect(() => {
    // 清单较长，只在查看时加载。
    if (open) void import("@/generated/licenses.json").then((m) => setList(m.default));
  }, [open]);
  return (
    <Sheet open={open} onClose={onClose} width="sm:max-w-[520px]" title={t.licenses} footer={<Button onClick={onClose}>{t.done}</Button>}>
      <ul tabIndex={0} data-selectable className="max-h-[340px] divide-y divide-border overflow-y-auto rounded-xl bg-card px-3.5 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
        <li className="flex justify-between gap-3 py-1.5 font-semibold">
          <span>VNCue</span>
          <span>PolyForm Noncommercial 1.0.0</span>
        </li>
        {list.map((l) => (
          <li key={`${l.name}@${l.version}`} className="flex justify-between gap-3 py-1.5">
            <span className="min-w-0 truncate">
              {l.name} <span className="text-muted-foreground">{l.version}</span>
            </span>
            <span className="max-w-[50%] text-right text-muted-foreground">{l.license}</span>
          </li>
        ))}
      </ul>
    </Sheet>
  );
}
