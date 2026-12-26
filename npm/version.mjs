/** 按语义化版本比较，a 比 b 新时为真。正式版比同号的预发布版新，`+` 后面的构建信息不参与比较。 */
export function newer(a, b) {
  const [x, y] = [a, b].map((v) => {
    const [, core, pre] = /^([^-+]*)(?:-([^+]*))?/.exec(v);
    return { core: core.split(".").map(Number), pre: pre ? pre.split(".") : [] };
  });
  for (let i = 0; i < 3; i++) if (x.core[i] !== y.core[i]) return x.core[i] > y.core[i];
  if (!x.pre.length || !y.pre.length) return !x.pre.length && y.pre.length > 0;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const [p, q] = [x.pre[i], y.pre[i]];
    if (p === q) continue;
    // 前面都相同时，段数多的更新。
    if (p === undefined || q === undefined) return q === undefined;
    const [m, n] = [p, q].map((s) => /^\d+$/.test(s));
    if (m && n) return Number(p) > Number(q);
    // 数字比文字旧，文字按字符顺序比较。
    return m === n ? p > q : n;
  }
  return false;
}
