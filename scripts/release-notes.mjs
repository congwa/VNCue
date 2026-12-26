// 核对版本号，并从变更日志取出这一版的发布说明。
// 用法：node scripts/release-notes.mjs v0.1.1
import { readFileSync } from "node:fs";

const version = (process.argv[2] ?? "").replace(/^v/, "");
const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const fail = (message) => {
  console.error(message);
  process.exit(1);
};

const versions = {
  "package.json": JSON.parse(read("package.json")).version,
  "Cargo.toml": /^\[workspace\.package\][^[]*?^version = "([^"]+)"/ms.exec(read("Cargo.toml"))?.[1],
};
for (const [file, found] of Object.entries(versions)) if (found !== version) fail(`标签的版本 ${version} 与 ${file} 中的 ${found} 不一致`);

const sections = read("CHANGELOG.md").split(/^(?=## \[)/m);
const notes = sections.find((s) => s.startsWith(`## [${version}]`))?.split("\n").slice(1).join("\n").trim();
if (!notes) fail(`变更日志里没有 ${version} 的内容`);

const doc = `https://github.com/congwa/VNCue/blob/v${version}/docs`;
const target = version.includes("-") ? "@next" : "@latest";
console.log(`## 安装或升级 / Install or upgrade

\`\`\`bash
npm install -g @cong_wa/vncue${target}
vncue
\`\`\`

需要 Apple 芯片的 Mac、macOS 14 和 Node.js 18，或更新版本。没有 Node.js 时可以下载下面的安装镜像。它没有经过苹果公证，首次打开会被系统拦下，见[故障排查](${doc}/troubleshooting.md)。

Requires a Mac with Apple silicon, macOS 14 or later and Node.js 18 or later. Without Node.js, use the disk image below. It is not notarized, so macOS blocks it the first time you open it. See [Troubleshooting](${doc}/en/troubleshooting.md).

${notes.replace(/^###/gm, "##")}`);
