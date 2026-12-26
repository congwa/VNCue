// 生成 npm 包。先运行 pnpm package 构建 VNCue.app。
// 用法：node npm/build.mjs [输出目录] [版本号]
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const { version: current, license } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
const out = resolve(process.argv[2] ?? join(root, "target/npm"), "vncue");
const version = process.argv[3] ?? current;

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "bin"), { recursive: true });
execFileSync("/usr/bin/ditto", [join(root, "target/release/bundle/macos/VNCue.app"), join(out, "VNCue.app")]);
copyFileSync(join(root, "npm/vncue.js"), join(out, "bin/vncue.js"));
chmodSync(join(out, "bin/vncue.js"), 0o755);
copyFileSync(join(root, "npm/version.mjs"), join(out, "bin/version.mjs"));
copyFileSync(join(root, "npm/README.md"), join(out, "README.md"));
copyFileSync(join(root, "LICENSE"), join(out, "LICENSE"));
const manifest = {
  name: "@cong_wa/vncue",
  version,
  description: "Control another Mac from the menu bar. Opens its screen, terminal and files by device name.",
  keywords: ["macos", "menu-bar", "screen-sharing", "vnc", "ssh", "remote-desktop", "bonjour", "tailscale"],
  license,
  homepage: "https://congwa.github.io/VNCue/",
  repository: { type: "git", url: "git+https://github.com/congwa/VNCue.git" },
  bugs: "https://github.com/congwa/VNCue/issues",
  type: "module",
  bin: { vncue: "bin/vncue.js" },
  files: ["bin", "VNCue.app"],
  os: ["darwin"],
  cpu: ["arm64"],
  engines: { node: ">=18" },
};
writeFileSync(join(out, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
console.log(out);
