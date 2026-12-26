// 用网站的 3D 模型生成图标、README 动图和分享预览图。
// 用法：pnpm media [icon] [og] [demo]，不写参数时全部生成。需要安装 Google Chrome。
import { execFileSync } from "node:child_process";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import gifenc from "gifenc";
import { PNG } from "pngjs";
import puppeteer from "puppeteer-core";
import { createServer } from "vite";

const { GIFEncoder, applyPalette, quantize } = gifenc;
const root = fileURLToPath(new URL("../..", import.meta.url));
const wanted = process.argv.slice(2);
const wants = (name) => !wanted.length || wanted.includes(name);
const chrome = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

const vite = await createServer({ root: join(root, "site"), logLevel: "warn", server: { port: 0, strictPort: false } });
await vite.listen();
const base = vite.resolvedUrls.local[0];
const browser = await puppeteer.launch({ executablePath: chrome, args: ["--use-angle=metal", "--hide-scrollbars"] });

async function open(query, width, height) {
  const page = await browser.newPage();
  page.on("pageerror", (e) => console.error(e));
  await page.setViewport({ width, height });
  await page.goto(`${base}media/index.html?${query}`);
  await page.waitForSelector("body[data-ready]");
  return page;
}
const save = async (path, bytes) => {
  await writeFile(join(root, path), bytes);
  console.log(`${path} ${(bytes.length / 1024).toFixed(0)} KB`);
};

async function icon() {
  const page = await open("mode=icon", 1024, 1024);
  const png = Buffer.from(await page.screenshot({ omitBackground: true }));
  await save("src-tauri/icons/icon.png", png);
  const dir = await mkdtemp(join(tmpdir(), "vncue-icon-"));
  const set = join(dir, "icon.iconset");
  await mkdir(set);
  const source = join(root, "src-tauri/icons/icon.png");
  const size = (px, out) => execFileSync("sips", ["-z", px, px, source, "--out", out].map(String), { stdio: "ignore" });
  for (const px of [16, 32, 128, 256, 512]) {
    size(px, join(set, `icon_${px}x${px}.png`));
    size(px * 2, join(set, `icon_${px}x${px}@2x.png`));
  }
  execFileSync("iconutil", ["-c", "icns", set, "-o", join(root, "src-tauri/icons/icon.icns")]);
  // 网页、文档和应用界面里用不留白的版本。
  const crop = { x: 100, y: 100, width: 824, height: 824 };
  await writeFile(join(dir, "tight.png"), await page.screenshot({ omitBackground: true, clip: crop }));
  for (const [px, out] of [[64, "site/public/icon-64.png"], [180, "site/public/icon-180.png"], [256, "docs/media/icon.png"], [256, "src/assets/icon.png"]])
    execFileSync("sips", ["-z", px, px, join(dir, "tight.png"), "--out", join(root, out)].map(String), { stdio: "ignore" });
  await rm(dir, { recursive: true });
  await page.close();
}

async function og() {
  const page = await open("mode=og", 1280, 640);
  await save("site/public/og.png", Buffer.from(await page.screenshot()));
  await page.close();
}

async function demo(lang) {
  const [width, height] = [1200, 675];
  const page = await open(`mode=demo&lang=${lang}`, width, height);
  const duration = await page.evaluate(() => window.DURATION);
  const shot = async (t) => {
    await page.evaluate((t) => window.draw(t), t);
    return new Uint8Array(PNG.sync.read(Buffer.from(await page.screenshot())).data);
  };
  // 全程共用一套颜色，画面不会闪；最后一格表示“与上一帧相同”，用来减小体积。
  const samples = [];
  for (const t of [0, 3, 6.4, 9]) samples.push(await shot(t));
  const palette = quantize(new Uint8Array(Buffer.concat(samples)), 127, { format: "rgb565" });
  const SAME = palette.length;
  const colors = [...palette, [0, 0, 0]];

  const gif = GIFEncoder();
  const STEP = 0.08;
  const times = [];
  for (let t = 0; t < duration; t += STEP) times.push(t);
  let last;
  for (const [i, t] of times.entries()) {
    const now = applyPalette(await shot(t), palette, "rgb565");
    const shown = last ? now.map((v, k) => (v === last[k] ? SAME : v)) : now;
    const delay = i === 0 ? 700 : i === times.length - 1 ? 2200 : STEP * 1000;
    gif.writeFrame(shown, width, height, { palette: last ? undefined : colors, delay, repeat: 0, dispose: 1, transparent: Boolean(last), transparentIndex: SAME });
    last = now;
  }
  gif.finish();
  await save(`docs/media/demo.${lang}.gif`, gif.bytes());
  await page.close();
}

try {
  for (const dir of ["docs/media", "src/assets", "site/public"]) await mkdir(join(root, dir), { recursive: true });
  if (wants("icon")) await icon();
  if (wants("og")) await og();
  if (wants("demo")) await Promise.all([demo("zh"), demo("en")]);
} finally {
  await browser.close();
  await vite.close();
}
