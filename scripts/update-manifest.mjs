// 为应用内更新生成清单 latest.json。目录里没有签好名的更新包时什么也不做。
// 用法：node scripts/update-manifest.mjs v1.2.3 <放着更新包的目录>
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const REPO = "https://github.com/congwa/VNCue";
const PACKAGE = "VNCue.app.tar.gz";

const [tag, dir] = process.argv.slice(2);
if (!/^v\d+\.\d+\.\d+/.test(tag ?? "") || !dir) throw new Error("用法：node scripts/update-manifest.mjs v1.2.3 <目录>");

const [bundle, sig] = [PACKAGE, `${PACKAGE}.sig`].map((n) => join(dir, n));
if (!existsSync(bundle) || !existsSync(sig)) {
  console.log("没有签好名的更新包，这个版本不提供应用内更新");
} else {
  const target = { url: `${REPO}/releases/download/${tag}/${PACKAGE}`, signature: readFileSync(sig, "utf8").trim() };
  const manifest = { version: tag.slice(1), pub_date: new Date().toISOString(), platforms: { "darwin-aarch64": target } };
  writeFileSync(join(dir, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`已生成 ${join(dir, "latest.json")}`);
}
