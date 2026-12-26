// 生成“开源许可”清单：Rust 依赖取自 cargo metadata，前端依赖取自 pnpm。
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";

const read = (cmd, args) => JSON.parse(execFileSync(cmd, args, { encoding: "utf8", maxBuffer: 1 << 28 }));

const meta = read("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "aarch64-apple-darwin"]);
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const used = new Set();
const queue = [...meta.workspace_members];
while (queue.length) {
  const id = queue.pop();
  if (used.has(id)) continue;
  used.add(id);
  // 只算运行时会用到的依赖，构建和测试工具不随应用分发。
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
}
const rust = meta.packages.filter((p) => used.has(p.id) && p.source).map((p) => ({ name: p.name, version: p.version, license: p.license ?? "see package" }));

const js = Object.values(read("pnpm", ["licenses", "list", "--prod", "--json"]))
  .flat()
  .map((p) => ({ name: p.name, version: p.versions[0], license: p.license }));

const list = [...rust, ...js].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
mkdirSync("src/generated", { recursive: true });
writeFileSync("src/generated/licenses.json", `[\n${list.map((l) => `  ${JSON.stringify(l)}`).join(",\n")}\n]\n`);
console.log(`${list.length} packages`);
