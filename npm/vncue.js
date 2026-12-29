#!/usr/bin/env node
// npm 包的入口：把随包附带的 VNCue.app 放进“应用程序”并打开，其余命令交给应用里的命令行程序。
import { execFileSync, spawn } from "node:child_process";
import { accessSync, constants, existsSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { newer } from "./version.mjs";

const ID = "io.github.congwa.vncue";
const APP = "VNCue.app";
const source = fileURLToPath(new URL(`../${APP}`, import.meta.url));
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
// VNCUE_APP_DIR 可以指定安装位置。
const places = process.env.VNCUE_APP_DIR ? [process.env.VNCUE_APP_DIR] : ["/Applications", join(homedir(), "Applications")];
const zh = /^zh/i.test(process.env.LC_ALL || process.env.LC_MESSAGES || process.env.LANG || "") || /^zh/i.test(Intl.DateTimeFormat().resolvedOptions().locale);
const say = (cn, en) => console.error(zh ? cn : en);

const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
const info = (app, key) => run("/usr/bin/plutil", "-extract", key, "raw", "-o", "-", join(app, "Contents/Info.plist"));
const find = () => places.map((d) => join(d, APP)).find(existsSync);
const cli = (app) => join(app, "Contents/MacOS/vncue");

/** 只处理自己的应用，同名的其他应用不动。 */
function own(app) {
  let id;
  try {
    id = info(app, "CFBundleIdentifier");
  } catch {}
  if (id !== ID) throw new Error(zh ? `${app} 不是 VNCue，没有改动它` : `${app} is not VNCue and was left unchanged`);
}

const pids = (app) => {
  const exe = join(realpathSync(app), "Contents/MacOS/vncue-app");
  return run("/bin/ps", "-xo", "pid=,comm=")
    .split("\n")
    .map((l) => /^\s*(\d+)\s+(.*)$/.exec(l))
    .filter((m) => m?.[2] === exe)
    .map((m) => Number(m[1]));
};

async function quit(app) {
  for (const pid of pids(app)) process.kill(pid, "SIGTERM");
  for (let i = 0; i < 50 && pids(app).length; i++) await new Promise((r) => setTimeout(r, 100));
  if (pids(app).length) throw new Error(zh ? "VNCue 没有退出。它可能正在询问未保存的编辑，处理后再试" : "VNCue did not quit. It may be asking about unsaved edits. Answer it, then try again");
}

function writable(dir) {
  try {
    if (dir !== "/Applications") mkdirSync(dir, { recursive: true });
    accessSync(dir, constants.W_OK);
    return true;
  } catch {
    return false;
  }
}

/** 删除为配对生成的密钥和授权。没清理干净就不删应用，否则对方还能登录进来。 */
function cleanup(app) {
  try {
    run(cli(app), "tunnel-cleanup");
  } catch (e) {
    // 没有配对功能的旧版不认识这个命令，也就没有要清理的。
    if (e.status === 2) return;
    throw new Error(zh ? `没有清理配对的密钥，已停止移除：${e.stderr?.trim() || e.message}` : `Could not remove the pairing keys, so VNCue was kept: ${e.stderr?.trim() || e.message}`);
  }
}

/** 先在同一个文件夹里准备好再替换，中途失败时保留原来的版本。 */
async function install(old) {
  const dir = old ? dirname(old) : places.find(writable);
  if (!dir) throw new Error(zh ? `没有权限写入 ${places.join("、")}` : `Cannot write to ${places.join(" or ")}`);
  const app = join(dir, APP);
  const staged = join(dir, `.VNCue-${process.pid}.app`);
  const backup = join(dir, `.VNCue-${process.pid}-old.app`);
  try {
    run("/usr/bin/ditto", source, staged);
    run("/usr/bin/codesign", "--verify", "--deep", "--strict", staged);
    if (old) {
      own(old);
      await quit(old);
      renameSync(old, backup);
    }
    try {
      renameSync(staged, app);
    } catch (e) {
      if (old) renameSync(backup, old);
      throw e;
    }
    rmSync(backup, { recursive: true, force: true });
  } finally {
    rmSync(staged, { recursive: true, force: true });
  }
  say(`${old ? "已更新" : "已安装"} VNCue ${version}：${app}`, `${old ? "Updated" : "Installed"} VNCue ${version}: ${app}`);
  return app;
}

/** 参数、输入输出、信号和退出码都原样传递。 */
function pass(app, args) {
  return new Promise((done, fail) => {
    const child = spawn(cli(app), args, { stdio: "inherit" });
    const signals = ["SIGINT", "SIGTERM", "SIGHUP"];
    for (const s of signals) process.on(s, () => child.kill(s));
    child.on("error", fail);
    child.on("exit", (code, signal) => {
      if (signal === null) return done(code);
      for (const s of signals) process.removeAllListeners(s);
      process.kill(process.pid, signal);
    });
  });
}

const HELP = `
npm:
  vncue              Install or update VNCue.app and open it / 安装或更新 VNCue.app 并打开
  vncue uninstall    Quit and remove VNCue.app / 退出并移除 VNCue.app`;

async function main(args) {
  const [first] = args;
  const installed = find();
  if (first === undefined) {
    const app = !installed || newer(version, info(installed, "CFBundleShortVersionString")) ? await install(installed) : installed;
    run("open", app);
    say("VNCue 已在菜单栏运行。", "VNCue is running in the menu bar.");
    return 0;
  }
  if (first === "uninstall") {
    if (!installed) {
      say("没有找到 VNCue.app。", "VNCue.app was not found.");
      return 0;
    }
    own(installed);
    await quit(installed);
    cleanup(installed);
    rmSync(installed, { recursive: true });
    say(`已移除 ${installed}。设置和收藏还保留着。再运行 npm uninstall -g @cong_wa/vncue 移除这个命令。`, `Removed ${installed}. Settings and saved Macs were kept. Run npm uninstall -g @cong_wa/vncue to remove this command.`);
    return 0;
  }
  // 看帮助和版本不改动系统。
  if (args.some((a) => ["-h", "--help", "-V", "--version"].includes(a))) {
    const code = await pass(source, args);
    if (args.includes("-h") || args.includes("--help")) console.log(HELP);
    return code;
  }
  if (installed && newer(version, info(installed, "CFBundleShortVersionString"))) say(`有新版本 ${version}，运行 vncue 完成更新。`, `Version ${version} is ready. Run vncue to update.`);
  return pass(installed ?? (await install()), args);
}

main(process.argv.slice(2)).then(
  (code) => process.exit(code),
  (e) => {
    console.error(`vncue: ${e.stderr?.trim() || e.message}`);
    if (e.code === "EPERM" || /Operation not permitted/.test(e.stderr ?? ""))
      say("macOS 不允许终端修改应用。请在“系统设置 › 隐私与安全性 › App 管理”里允许终端，再试一次。", "macOS did not let your terminal change apps. Allow it in System Settings › Privacy & Security › App Management, then try again.");
    process.exit(1);
  },
);
