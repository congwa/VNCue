import { cn } from "cn";
import type { DeviceIcon, Diagnosis, RouteView } from "@/lib/contract";
import { formatMs, linkName, reasonText, type Texts } from "@/lib/i18n";
import { useLang, useT } from "@/lib/text";
import { Icon, linkIcon } from "./icon";

const W = 604;
const GAP = 64;

export function routeText(t: Texts, r: RouteView): string {
  switch (r.state) {
    case "absent":
      return r.link === "tailscale" ? t.notConnected : r.link === "wifi" || r.link === "other" ? t.wifiAbsent : t.wiredAbsent;
    case "checking":
      return t.identifying;
    case "down":
      return t.down;
    case "up":
      return r.latencyMs === null ? t.available : formatMs(r.latencyMs);
  }
}

const isWired = (r: RouteView) => r.link === "usb" || r.link === "thunderbolt" || r.link === "ethernet";

/** 各条线路并列，突出当前推荐的一条。 */
export function Lanes({ diagnosis, icon, now }: { diagnosis: Diagnosis; icon: DeviceIcon; now: number }) {
  const t = useT();
  const lang = useLang();
  const { routes, reason, measuredAt, problem } = diagnosis;
  const height = 72 + (routes.length - 1) * GAP + 28;
  const middle = 36 + ((routes.length - 1) * GAP) / 2;
  const at = (i: number) => 36 + i * GAP;
  const path = (y: number) => (y === middle ? `M92 ${middle}H512` : `M92 ${middle}C150 ${middle} 146 ${y} 206 ${y}H398C458 ${y} 454 ${middle} 512 ${middle}`);
  const label = routes.map((r) => `${linkName(lang, r.link)} ${routeText(t, r)}`).join("，");
  return (
    <section className="rounded-[14px] bg-card">
      <div className="relative mx-auto" style={{ width: W, height }}>
        <svg width={W} height={height} viewBox={`0 0 ${W} ${height}`} fill="none" strokeLinecap="round" role="img" aria-label={label} className="absolute inset-0">
          {routes.map((r, i) => {
            const d = path(at(i));
            if (r.state === "up" && isWired(r))
              return (
                <g key={r.link} opacity={r.chosen ? 1 : 0.45}>
                  <path d={d} stroke="var(--wired)" strokeWidth={r.chosen ? 5 : 3} />
                  {r.chosen && <path className="animate-flow" d={d} stroke="#fff" strokeWidth="2.4" strokeDasharray="0.1 23.9" />}
                </g>
              );
            if (r.state === "up") return <path key={r.link} className={r.chosen ? "animate-flow" : undefined} d={d} stroke="var(--muted-foreground)" strokeWidth="4" strokeDasharray="0.1 11.9" opacity={r.chosen ? 1 : 0.6} />;
            if (r.state === "checking") return <path key={r.link} className="animate-blink" d={d} stroke="var(--muted-foreground)" strokeWidth="4" strokeDasharray="0.1 11.9" />;
            return <path key={r.link} d={d} stroke="var(--idle)" strokeWidth="3" strokeDasharray="5 11" />;
          })}
        </svg>
        <span className="absolute left-[22px]" style={{ top: middle - 30 }}>
          <Icon name="laptop" size={60} weight={0.9} />
        </span>
        {routes.map((r, i) => (
          <div
            key={r.link}
            aria-hidden="true"
            className={cn(
              "absolute left-[302px] flex h-8 -translate-x-1/2 -translate-y-1/2 items-center gap-1.5 rounded-full bg-background px-3.5 text-sm whitespace-nowrap tabular-nums inset-ring inset-ring-edge",
              r.chosen ? "font-semibold" : "text-muted-foreground",
            )}
            style={{ top: at(i) }}
          >
            <Icon name={linkIcon[r.link]} size={17} />
            {routeText(t, r)}
            {r.inUse && <span className="rounded-full bg-wired-badge px-2 text-[11px] leading-[18px] font-normal text-wired-badge-foreground">{t.inUse}</span>}
          </div>
        ))}
        {problem && (
          <span className="absolute grid size-[30px] animate-blink-thrice place-items-center rounded-full bg-attention text-background" style={{ left: 566, top: middle - 42 }}>
            <Icon name="x" size={16} weight={2.4} />
          </span>
        )}
        <span className="absolute right-[22px]" style={{ top: middle - 30 }}>
          <Icon name={icon} size={60} weight={0.9} />
        </span>
        <div className="absolute inset-x-4 bottom-2.5 flex justify-between text-xs leading-4 text-muted-foreground">
          <span className="text-foreground">{reasonText(lang, reason)}</span>
          <span>{measuredAt !== null && t.measured(Math.max(0, Math.round((now - measuredAt) / 1000)))}</span>
        </div>
      </div>
    </section>
  );
}
