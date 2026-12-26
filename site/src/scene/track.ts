/** 滚动进度上的关键帧：[进度, 数值]。 */
export type Keys = [number, number][];

export const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
export const smooth = (v: number) => {
  const t = clamp01(v);
  return t * t * (3 - 2 * t);
};
export const mix = (a: number, b: number, k: number) => a + (b - a) * k;

/** 在关键帧之间平滑插值，两端保持不变。 */
export function track(p: number, keys: Keys): number {
  const next = keys.findIndex(([at]) => p <= at);
  if (next < 0) return keys[keys.length - 1]![1];
  if (next === 0) return keys[0]![1];
  const [a, va] = keys[next - 1]!;
  const [b, vb] = keys[next]!;
  return mix(va, vb, smooth((p - a) / (b - a)));
}
