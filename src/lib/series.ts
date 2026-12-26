import type { Link, Point } from "./contract";

export const SPAN = 60_000;

export type Sample = { at: number; ms: number | null };
/** 同一接口在同一网络下的连续样本。跨段不相连。 */
export type Series = { key: string; link: Link; samples: Sample[] };

/** 同一秒内同一线路可能测了多个地址，取最快的一个；全部无回应才算无回应。 */
export function toSeries(points: Point[]): Series[] {
  const all = new Map<string, Map<number, Sample>>();
  for (const p of points) {
    const key = `${p.link}:${p.segment}`;
    const buckets = all.get(key) ?? new Map<number, Sample>();
    all.set(key, buckets);
    const second = Math.round(p.at / 1000);
    const old = buckets.get(second);
    if (!old) buckets.set(second, { at: p.at, ms: p.ms });
    else if (p.ms !== null && (old.ms === null || p.ms < old.ms)) old.ms = p.ms;
  }
  return [...all].map(([key, buckets]) => ({
    key,
    link: key.split(":")[0] as Link,
    samples: [...buckets.values()].sort((a, b) => a.at - b.at),
  }));
}

/** 缺样本超过这么久就断开，不用直线假装连续。 */
const BREAK = 5_000;

export function runs(samples: Sample[]): Sample[][] {
  const out: Sample[][] = [];
  let last: Sample | null = null;
  for (const s of samples) {
    if (s.ms !== null) {
      if (last && last.ms !== null && s.at - last.at <= BREAK) out.at(-1)!.push(s);
      else out.push([s]);
    }
    last = s;
  }
  return out;
}

/** 连续无回应的时段。 */
export function silences(samples: Sample[]): { from: number; to: number }[] {
  const out: { from: number; to: number }[] = [];
  let open = false;
  for (const s of samples) {
    if (s.ms !== null) {
      if (open) out.at(-1)!.to = s.at;
      open = false;
    } else if (open) out.at(-1)!.to = s.at;
    else {
      out.push({ from: s.at, to: s.at + 1_000 });
      open = true;
    }
  }
  return out;
}

/** 刻度取整数，最多四格。 */
export function ticks(max: number): number[] {
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000].find((s) => s * 4 >= max) ?? 5000;
  const top = Math.max(1, Math.ceil(max / step));
  return Array.from({ length: top + 1 }, (_, i) => i * step);
}
