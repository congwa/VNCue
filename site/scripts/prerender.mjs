// 在 vite build 之后运行：把正文写进网页，并为每种语言各生成一个网页。
// 部署前设置 SITE_URL（例如 https://example.com/），会一并写入分享图、规范地址和站点地图。
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "vite";

const dist = new URL("../dist/", import.meta.url);
const site = process.env.SITE_URL && new URL(process.env.SITE_URL.replace(/\/*$/, "/")).href;
const vite = await createServer({ appType: "custom", mode: "production", logLevel: "warn", server: { middlewareMode: true, ws: false } });
try {
  const { pages } = await vite.ssrLoadModule("/src/render.tsx");
  const template = await readFile(new URL("index.html", dist), "utf8");
  const fill = (html, mark, text) => {
    if (html.split(mark).length !== 2) throw new Error(`index.html 中应有且只有一处 ${mark}`);
    return html.replace(mark, () => text);
  };
  const all = pages(site);
  for (const { path, htmlLang, head, body } of all) {
    let html = path ? template.replaceAll('"./', '"../') : template;
    html = fill(html, '<html lang="en">', `<html lang="${htmlLang}">`);
    html = fill(html, "<title>VNCue</title>", head);
    html = fill(html, '<div id="root"></div>', `<div id="root">${body}</div>`);
    await mkdir(new URL(path, dist), { recursive: true });
    await writeFile(new URL(`${path}index.html`, dist), html);
    console.log(`dist/${path}index.html ${htmlLang}`);
  }
  if (site) {
    const urls = all.map(({ path }) => `<url><loc>${site}${path}</loc></url>`).join("");
    await writeFile(new URL("sitemap.xml", dist), `<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${urls}</urlset>\n`);
    await writeFile(new URL("robots.txt", dist), `User-agent: *\nAllow: /\nSitemap: ${site}sitemap.xml\n`);
  } else console.log("没有设置 SITE_URL，未写入分享图、规范地址和站点地图");
} finally {
  await vite.close();
}
