// 在临时目录里走一遍安装、打开、更新、移除，不访问 npm，也不改动“应用程序”。
// 用法：node npm/test.mjs [--launch]，加 --launch 时真的打开一次应用，使用临时的用户目录。
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const launch = process.argv.includes("--launch");
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
// 路径要短：应用的套接字路径有长度上限。
const root = realpathSync(mkdtempSync("/tmp/vncue-"));
const [home, apps, prefix, fake] = ["home", "Applications", "node", "bin"].map((d) => join(root, d));
for (const d of [home, prefix, fake]) mkdirSync(d);
const log = join(root, "open.log");
writeFileSync(join(fake, "open"), `#!/bin/sh\necho "$@" >> "${log}"\n${launch ? `exec /usr/bin/open --env HOME="${home}" "$@"\n` : ""}`);
chmodSync(join(fake, "open"), 0o755);

const env = { ...process.env, HOME: home, VNCUE_APP_DIR: apps, PATH: `${fake}:${process.env.PATH}`, LC_ALL: "zh_CN.UTF-8" };
const npm = (...args) => execFileSync("npm", [...args, "--no-audit", "--no-fund", "--no-update-notifier", "--cache", join(root, "cache")], { cwd: root, env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
const vncue = (args, status = 0) => {
  const r = spawnSync(join(prefix, "bin/vncue"), args, { env, encoding: "utf8" });
  assert.equal(r.status, status, `vncue ${args.join(" ")}\n${r.stdout}${r.stderr}`);
  return r.stdout + r.stderr;
};
const setup = (v) => {
  execFileSync("node", [fileURLToPath(new URL("build.mjs", import.meta.url)), join(root, `build-${v}`), v]);
  if (v !== version) {
    // 假的新版本：改版本号后重新签名。
    const app = join(root, `build-${v}/vncue/VNCue.app`);
    execFileSync("plutil", ["-replace", "CFBundleShortVersionString", "-string", v, join(app, "Contents/Info.plist")]);
    execFileSync("codesign", ["--force", "--sign", "-", app], { stdio: "ignore" });
  }
  npm("pack", join(root, `build-${v}/vncue`));
  npm("install", "-g", join(root, `cong_wa-vncue-${v}.tgz`), "--prefix", prefix);
};
const app = join(apps, "VNCue.app");
const installed = () => execFileSync("plutil", ["-extract", "CFBundleShortVersionString", "raw", "-o", "-", join(app, "Contents/Info.plist")], { encoding: "utf8" }).trim();
const running = () => spawnSync("pgrep", ["-f", join(app, "Contents/MacOS/vncue-app")], { encoding: "utf8" }).stdout.trim();
const wait = async (ok, what) => {
  for (let i = 0; i < 100; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(what);
};
const step = (text) => console.log(`- ${text}`);

try {
  step("安装 npm 包，不改动系统");
  setup(version);
  assert.ok(!existsSync(apps));
  assert.equal(vncue(["--version"]).trim(), `vncue ${version}`);
  assert.match(vncue(["--help"]), /vncue uninstall/);
  vncue(["no-such-command", "--help"]);
  assert.ok(!existsSync(apps), "看帮助和版本不应安装应用");

  step("第一次运行时安装并打开");
  assert.match(vncue([]), /已安装/);
  execFileSync("codesign", ["--verify", "--deep", "--strict", app]);
  assert.ok(!/quarantine/.test(execFileSync("xattr", ["-r", app], { encoding: "utf8" })), "不应带有隔离标记");
  assert.equal(readFileSync(log, "utf8").trim(), app);
  if (launch) {
    await wait(running, "应用没有启动");
    await wait(() => existsSync(join(home, "Library/Application Support/io.github.congwa.vncue/vncue.sock")), "应用没有就绪");
    console.log(`  命令行：${vncue(["status"]).trim()}`);
  }

  step("再次运行时只打开");
  assert.doesNotMatch(vncue([]), /已安装|已更新/);
  vncue(["no-such-command"], 2);

  step("更新");
  const next = version.replace(/\d+$/, (d) => String(Number(d) + 1));
  setup(next);
  assert.match(vncue(["no-such-command"], 2), /有新版本/);
  assert.equal(installed(), version);
  const before = running();
  assert.match(vncue([]), /已更新/);
  assert.equal(installed(), next);
  if (launch) await wait(() => running() && running() !== before, "更新后没有重新打开");
  assert.deepEqual(readdirSync(apps), ["VNCue.app"], "不应留下临时文件");

  step("装回旧的 npm 包时不降级");
  setup(version);
  vncue([]);
  assert.equal(installed(), next);

  step("移除");
  // 配对留下的授权和密钥一起清理，用户自己的内容不动。
  const data = join(home, "Library/Application Support/io.github.congwa.vncue");
  const pair = "a".repeat(32);
  mkdirSync(join(data, "tunnels", pair), { recursive: true });
  mkdirSync(join(home, ".ssh"), { recursive: true });
  const keys = join(home, ".ssh/authorized_keys");
  writeFileSync(keys, `ssh-rsa AAAA me\nrestrict,command="x" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI${"a".repeat(43)} vncue:${pair}\n`);
  assert.match(vncue(["uninstall"]), /已移除/);
  assert.equal(readFileSync(keys, "utf8"), "ssh-rsa AAAA me\n");
  assert.ok(!existsSync(join(data, "tunnels", pair)));
  assert.ok(!existsSync(app));
  assert.equal(running(), "");
  vncue(["uninstall"]);

  step("不碰同名的其他应用");
  mkdirSync(join(app, "Contents"), { recursive: true });
  writeFileSync(join(app, "Contents/keep"), "");
  assert.match(vncue(["uninstall"], 1), /不是 VNCue/);
  assert.ok(existsSync(join(app, "Contents/keep")));
  console.log("通过");
} finally {
  for (const pid of running().split("\n").filter(Boolean)) process.kill(Number(pid), "SIGTERM");
  rmSync(root, { recursive: true, force: true });
}
