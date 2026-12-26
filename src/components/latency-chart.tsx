import { type KeyboardEvent, type PointerEvent, useMemo, useRef, useState } from "react";
import type { Link, Point } from "@/lib/contract";
import { formatMs, linkName } from "@/lib/i18n";
import { runs, type Sample, type Series, SPAN, silences, ticks, toSeries } from "@/lib/series";
import { useLang, useT } from "@/lib/text";

const W = 600;
const H = 150;
const LEFT = 34;
const RIGHT = 118;
const TOP = 10;
const BOTTOM = 10;

/** 颜色随线路固定：有线为绿色，其余为灰色，同色的再用线型区分。 */
const STYLE: Record<Link, { color: string; dash?: string }> = {
  usb: { color: "var(--wired)" },
  thunderbolt: { color: "var(--wired)", dash: "10 4" },
  ethernet: { color: "var(--wired)", dash: "5 4" },
  wifi: { color: "var(--muted-foreground)" },
  other: { color: "var(--muted-foreground)", dash: "10 4" },
  tailscale: { color: "var(--muted-foreground)", dash: "2 5" },
};

const nearest = (s: Series, at: number): Sample | null => {
  const best = s.samples.reduce<Sample | null>((a, b) => (a && Math.abs(a.at - at) <= Math.abs(b.at - at) ? a : b), null);
  return best && Math.abs(best.at - at) <= 1_500 ? best : null;
};

export function LatencyChart({ points, now }: { points: Point[]; now: number }) {
  const t = useT();
  const lang = useLang();
  const box = useRef<SVGSVGElement>(null);
  const [cursor, setCursor] = useState<number | null>(null);
  const series = useMemo(() => toSeries(points), [points]);
  const end = Math.max(now, ...points.map((p) => p.at));
  const start = end - SPAN;
  const axis = ticks(Math.max(4, ...points.map((p) => p.ms ?? 0)) * 1.1);
  const top = axis.at(-1)!;
  const x = (at: number) => LEFT + Math.max(0, (at - start) / SPAN) * (W - LEFT - RIGHT);
  const y = (ms: number) => TOP + (1 - ms / top) * (H - TOP - BOTTOM);

  // 每条线路只在最近一段的末端标一次名称，靠得太近时上下错开。
  const latest = new Map<Link, { series: Series; last: Sample }>();
  for (const s of series) {
    const last = s.samples.findLast((p) => p.ms !== null);
    const old = latest.get(s.link);
    if (last && (!old || last.at > old.last.at)) latest.set(s.link, { series: s, last });
  }
  const labels = [...latest.values()].map(({ series: s, last }) => ({ link: s.link, ms: last.ms!, x: x(last.at), y: y(last.ms!) })).sort((a, b) => a.y - b.y);
  const placed: number[] = [];
  for (const l of labels) placed.push(Math.max(l.y, (placed.at(-1) ?? -Infinity) + 17));
  const overflow = Math.max(0, (placed.at(-1) ?? 0) - (H - 8));

  const quiet = series.flatMap((s) => silences(s.samples)).filter((q) => q.to > start);
  const at = cursor === null ? null : start + cursor * SPAN;
  const readout = at === null ? [] : series.flatMap((s) => { const p = nearest(s, at); return p ? [{ link: s.link, key: s.key, p }] : []; });
  const snapped = readout[0]?.p.at ?? null;

  const move = (e: PointerEvent) => {
    const r = box.current!.getBoundingClientRect();
    const px = ((e.clientX - r.left) / r.width) * W;
    setCursor(Math.min(1, Math.max(0, (px - LEFT) / (W - LEFT - RIGHT))));
  };
  const key = (e: KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    setCursor((c) => Math.min(1, Math.max(0, (c ?? 1) + step / 60)));
  };
  const summary = labels.map((l) => `${linkName(lang, l.link)} ${formatMs(l.ms)}`).join("，") || t.collecting;

  return (
    <section className="rounded-[14px] bg-card px-4 py-3">
      <div className="flex justify-between text-xs leading-[17px] text-muted-foreground">
        <span>{t.latencyMs}</span>
        <span>{t.lastMinute}</span>
      </div>
      <div className="relative mt-1">
        <svg
          ref={box}
          viewBox={`0 0 ${W} ${H}`}
          role="img"
          tabIndex={0}
          aria-label={t.chartLabel(summary)}
          onPointerMove={move}
          onPointerLeave={() => setCursor(null)}
          onKeyDown={key}
          onBlur={() => setCursor(null)}
          fill="none"
          strokeLinecap="round"
          strokeLinejoin="round"
          className="block w-full rounded-md text-xs outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        >
          {axis.map((v) => (
            <g key={v}>
              <path d={`M${LEFT} ${y(v)}H${W - RIGHT}`} stroke="var(--border)" />
              <text x={LEFT - 8} y={y(v) + 4} textAnchor="end" fill="var(--muted-foreground)" className="tabular-nums">
                {v}
              </text>
            </g>
          ))}
          {quiet.map((q) => {
            const [a, b] = [x(q.from), x(Math.min(q.to, end))];
            return (
              <g key={`${q.from}-${q.to}`}>
                <rect x={a} y={TOP} width={Math.max(3, b - a)} height={H - TOP - BOTTOM} rx="4" fill="var(--secondary)" />
                {b - a > 64 && (
                  <text x={(a + b) / 2} y={H / 2 + 4} textAnchor="middle" fill="var(--foreground)">
                    {t.noResponse}
                  </text>
                )}
              </g>
            );
          })}
          {series.flatMap((s) =>
            runs(s.samples).map((r) => (
              <path
                key={`${s.key}:${r[0]!.at}`}
                d={r.length === 1 ? `M${x(r[0]!.at)} ${y(r[0]!.ms!)}h.01` : r.map((p, i) => `${i ? "L" : "M"}${x(p.at).toFixed(1)} ${y(p.ms!).toFixed(1)}`).join("")}
                stroke={STYLE[s.link].color}
                strokeWidth={r.length === 1 ? 5 : 2}
                strokeDasharray={STYLE[s.link].dash}
              />
            )),
          )}
          {snapped !== null && <path d={`M${x(snapped)} ${TOP}V${H - BOTTOM}`} stroke="var(--edge)" />}
          {labels.map((l, i) => (
            <g key={l.link}>
              <circle cx={l.x} cy={l.y} r="4" fill={STYLE[l.link].color} stroke="var(--card)" strokeWidth="2" />
              <text x={W - RIGHT + 12} y={placed[i]! - overflow + 4} fill="var(--foreground)" className="tabular-nums">
                {linkName(lang, l.link)} {formatMs(l.ms)}
              </text>
            </g>
          ))}
          {series.length === 0 && (
            <text x={(LEFT + W - RIGHT) / 2} y={H / 2 + 4} textAnchor="middle" fill="var(--muted-foreground)">
              {t.collecting}
            </text>
          )}
        </svg>
        {readout.length > 0 && snapped !== null && (
          <div
            role="status"
            className="pointer-events-none absolute top-0 z-10 rounded-lg border border-edge bg-popover px-2.5 py-1.5 text-xs shadow-lg"
            style={{ left: `${(x(snapped) / W) * 100}%`, transform: `translateX(${x(snapped) > W / 2 ? "calc(-100% - 10px)" : "10px"})` }}
          >
            {readout.map((r) => (
              <div key={r.key} className="flex items-center gap-2 whitespace-nowrap">
                <svg width="14" height="4" aria-hidden="true">
                  <path d="M1 2H13" stroke={STYLE[r.link].color} strokeWidth="2" strokeLinecap="round" />
                </svg>
                <span className="font-semibold tabular-nums">{r.p.ms === null ? t.noResponse : formatMs(r.p.ms)}</span>
                <span className="text-muted-foreground">{linkName(lang, r.link)}</span>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}
