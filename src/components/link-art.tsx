import { cn } from "cn";
import type { DeviceIcon, DeviceView, Glyph } from "@/lib/contract";
import { formatMs, type Texts } from "@/lib/i18n";
import { Icon, linkIcon } from "./icon";

const delay = (seconds: number) => ({ animationDelay: `${seconds}s` });

/** 菜单栏图标的同款小图：左边是这台 Mac，右边是目标，中间是线路。 */
export function GlyphIcon({ glyph, size = 16, className }: { glyph: Glyph; size?: number; className?: string }) {
  const dots = (animated: boolean) =>
    [9, 12.2, 15.4].map((x, i) => (
      <circle key={x} className={animated ? "animate-run" : undefined} style={delay(i * 0.2)} cx={x} cy="8" r="1.15" fill="currentColor" stroke="none" />
    ));
  return (
    <svg width={(size * 30) / 16} height={size} viewBox="0 0 30 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden="true" className={cn("shrink-0", className)}>
      <g opacity={glyph === "offline" ? 0.38 : 1}>
        <circle cx="3.8" cy="8" r="2.7" fill="currentColor" stroke="none" />
        <rect x="18.6" y="3" width="10" height="8" rx="2.2" />
        <path d="M21.4 13.6h4.4" />
      </g>
      {(glyph === "wired" || glyph === "opening") && <path d="M8 8h9.8" />}
      {glyph === "opening" && <rect className="animate-blink" x="20.4" y="4.8" width="6.4" height="4.4" rx="1" fill="currentColor" stroke="none" />}
      {glyph === "wireless" && dots(false)}
      {glyph === "identifying" && dots(true)}
      {glyph === "dropped" && <path className="animate-blink-twice" d="M8 8h2.2M15.4 8h2.2" />}
      {glyph === "attention" && <path className="animate-blink-thrice" d="M23.6 5.1v2.1M23.6 9v.05" />}
    </svg>
  );
}

/** 设备状态的文字，任何图形旁边都要有它。 */
export function statusText(t: Texts, d: DeviceView): string {
  switch (d.glyph) {
    case "offline":
      return t.offline;
    case "dropped":
      return t.dropped;
    case "attention":
      return t.needsAttention;
    case "identifying":
      return t.identifying;
    case "opening":
      return t.opening;
    default:
      return d.latencyMs === null ? "" : formatMs(d.latencyMs);
  }
}

function Line({ glyph, wired }: { glyph: Glyph; wired: boolean }) {
  const dots = (cls: string, step: number, opacity: number) =>
    Array.from({ length: 10 }, (_, i) => (
      <circle key={i} className={cls} style={delay(i * step)} cx={12 + i * 24} cy="12" r="3" fill="var(--muted-foreground)" opacity={opacity} />
    ));
  const solid = (
    <>
      <path className="animate-draw" d="M6 12H234" stroke="var(--wired)" strokeWidth="5" strokeDasharray="240" />
      <circle className="animate-go opacity-0" cx="6" cy="12" r="2.4" fill="#fff" />
    </>
  );
  return (
    <svg viewBox="0 0 240 24" fill="none" strokeLinecap="round" aria-hidden="true" className="block h-6 w-full max-w-60">
      {glyph === "wired" && solid}
      {glyph === "wireless" && dots("animate-wave", 0.12, 1)}
      {glyph === "identifying" && dots("animate-run", 0.09, 0.35)}
      {glyph === "opening" && (wired ? solid : dots("animate-run", 0.09, 1))}
      {glyph === "offline" && <path d="M6 12H86M154 12H234" stroke="var(--idle)" strokeWidth="5" />}
      {glyph === "dropped" && <path className="animate-blink-twice" d="M6 12H92M148 12H234" stroke="var(--idle)" strokeWidth="5" />}
      {glyph === "attention" && (
        <>
          <path d="M6 12H92M148 12H234" stroke="var(--idle)" strokeWidth="5" />
          <path className="animate-blink-thrice" d="M120 3v9M120 20v.1" stroke="var(--attention)" strokeWidth="5" />
        </>
      )}
    </svg>
  );
}

const WIRED = new Set(["usb", "thunderbolt", "ethernet"]);

/** 设备页的主图：两台电脑和它们之间的线路。 */
export function Hero({ glyph, link, caption, icon = "mini", size = 84 }: { glyph: Glyph; link?: DeviceView["link"]; caption?: string; icon?: DeviceIcon; size?: number }) {
  return (
    <div className="flex w-full items-center justify-center gap-5">
      <Icon name="laptop" size={size} weight={0.8} />
      <div className="w-60 min-w-0">
        <div className="flex h-8 items-center justify-center gap-1.5 text-xl font-semibold tabular-nums">
          {link && caption && <Icon name={linkIcon[link]} size={20} className="text-muted-foreground" />}
          {caption}
        </div>
        <Line glyph={glyph} wired={!!link && WIRED.has(link)} />
        <div className="h-8" />
      </div>
      <Icon name={icon} size={size} weight={0.8} className={glyph === "offline" ? "opacity-45" : undefined} />
    </div>
  );
}
