// 发布一个版本：更新版本号和变更日志、提交、打标签并推送，之后由 GitHub Actions 测试、打包并发布。
// 用法：node scripts/release.mjs 0.1.1
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("..", import.meta.url)));
const fail = (message) => {
  console.error(message);
  process.exit(1);
};
const git = (...args) => execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }).trim();
const edit = (path, change) => {
  const before = readFileSync(path, "utf8");
  const after = change(before);
  if (after === before) fail(`没能更新 ${path}`);
  writeFileSync(path, after);
};

const version = process.argv[2] ?? "";
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version)) fail("用法：node scripts/release.mjs <版本号>，例如 0.1.1");
const tag = `v${version}`;
if (git("branch", "--show-current") !== "main") fail("请先切换到 main");
if (git("status", "--porcelain")) fail("工作区有未提交的改动");
git("fetch", "--quiet", "--tags", "origin", "main");
if (git("rev-parse", "HEAD") !== git("rev-parse", "origin/main")) fail("本地 main 与远端不一致，请先同步");
if (git("tag", "--list", tag)) fail(`标签 ${tag} 已存在，同一版本不能重复发布`);

const current = JSON.parse(readFileSync("package.json", "utf8")).version;
if (current !== version) {
  const pending = /^## \[未发布\]\n([^]*?)(?=^## \[|(?![^]))/m.exec(readFileSync("CHANGELOG.md", "utf8"))?.[1].trim();
  if (!pending) fail("变更日志的“未发布”下面没有内容，请先写上这一版的改动");
  const today = new Date().toLocaleDateString("sv-SE");
  edit("CHANGELOG.md", (s) => s.replace("## [未发布]\n", `## [未发布]\n\n## [${version}] - ${today}\n`));
  edit("package.json", (s) => s.replace(`"version": "${current}"`, `"version": "${version}"`));
  edit("Cargo.toml", (s) => s.replace(/^(\[workspace\.package\][^[]*?^version = )"[^"]+"/ms, `$1"${version}"`));
  execFileSync("cargo", ["update", "--workspace", "--quiet"], { stdio: "inherit" });
  git("commit", "--quiet", "-m", `chore(release): 发布 ${version}`, "CHANGELOG.md", "package.json", "Cargo.toml", "Cargo.lock");
}
execFileSync("node", ["scripts/release-notes.mjs", tag], { stdio: ["ignore", "ignore", "inherit"] });
git("tag", "-a", tag, "-m", `VNCue ${version}`);
git("push", "--quiet", "--atomic", "origin", "main", tag);
console.log(`已推送 ${tag}，进度见 https://github.com/congwa/VNCue/actions`);
