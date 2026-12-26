// 核对安装包：签名完整、只含该有的文件、没有构建者的个人信息和测试代码。
// 用法：node scripts/check-bundle.mjs [VNCue.app 路径]
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { homedir, hostname, userInfo } from "node:os";
import { join, relative } from "node:path";

const app = process.argv[2] ?? "target/release/bundle/macos/VNCue.app";
const problems = [];
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) problems.push(what);
};
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));

const files = walk(app).map((f) => relative(app, f)).sort();
const expected = ["Contents/Info.plist", "Contents/MacOS/vncue", "Contents/MacOS/vncue-app", "Contents/Resources/icon.icns", "Contents/_CodeSignature/CodeResources"];
check(JSON.stringify(files) === JSON.stringify(expected.sort()), `文件：${files.join("、")}`);

const plist = JSON.parse(run("plutil", "-convert", "json", "-o", "-", join(app, "Contents/Info.plist")));
const { version } = JSON.parse(readFileSync("package.json", "utf8"));
check(plist.CFBundleShortVersionString === version, `版本 ${plist.CFBundleShortVersionString}`);
check(plist.LSUIElement === true, "常驻菜单栏，不占用程序坞");
check(plist.NSBonjourServices?.length === 3 && !!plist.NSLocalNetworkUsageDescription, "本地网络用途与服务类型");
check(plist.LSMinimumSystemVersion === "14.0", `最低系统 ${plist.LSMinimumSystemVersion}`);

let signed = true;
try {
  run("codesign", "--verify", "--deep", "--strict", app);
} catch {
  signed = false;
}
check(signed, "签名完整");

const personal = [homedir(), hostname().replace(/\.local$/, ""), userInfo().username.length > 4 ? userInfo().username : ""].filter(Boolean);
for (const name of ["vncue", "vncue-app"]) {
  const path = join(app, "Contents/MacOS", name);
  check(run("lipo", "-archs", path) === "arm64", `${name} 架构`);
  const bytes = readFileSync(path);
  const has = (text) => bytes.includes(Buffer.from(text));
  check(!personal.some(has), `${name} 不含个人路径和主机名`);
  check(!["VNCUE_SELFTEST", "VNCUE_HOME", "VNCUE_ALLOW_SELF"].some(has), `${name} 不含测试入口`);
}
check(run(join(app, "Contents/MacOS/vncue"), "--version") === `vncue ${version}`, "命令行版本");

if (problems.length) process.exit(1);
