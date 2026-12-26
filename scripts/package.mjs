// 构建安装包：先编译命令行程序，再由 Tauri 一并放进 VNCue.app。
// 用法：pnpm package [--debug] [其他 tauri build 参数]
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";

const TARGET = "aarch64-apple-darwin";
const extra = process.argv.slice(2);
const debug = extra.includes("--debug");
// 不把构建者的主目录写进程序。
const rustflags = [process.env.RUSTFLAGS, `--remap-path-prefix=${process.cwd()}=vncue`, `--remap-path-prefix=${homedir()}=~`].filter(Boolean).join(" ");
const run = (cmd, args) => execFileSync(cmd, args, { stdio: "inherit", env: { ...process.env, RUSTFLAGS: rustflags } });
// 配置了更新签名密钥时，一并生成更新包和签名。
const updates = process.env.TAURI_SIGNING_PRIVATE_KEY ? ["--config", '{"bundle":{"createUpdaterArtifacts":true}}'] : [];

run("cargo", ["build", "--locked", "-p", "vncue-cli", ...(debug ? [] : ["--release"])]);
mkdirSync("src-tauri/binaries", { recursive: true });
copyFileSync(`target/${debug ? "debug" : "release"}/vncue`, `src-tauri/binaries/vncue-${TARGET}`);
run("pnpm", ["tauri", "build", "--config", "src-tauri/tauri.package.conf.json", ...updates, ...extra]);
