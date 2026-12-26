# VNCue 官网

线上地址：<https://congwa.github.io/VNCue/>

Vite、React、Tailwind CSS 与 three.js。

```bash
pnpm install --ignore-workspace
```

```bash
pnpm dev
```

```bash
SITE_URL=https://example.com/ pnpm build
```

产物在 `dist/`。`site/` 的改动合并到 `main` 后，[部署流程](../.github/workflows/pages.yml)会自动构建并发布到 `gh-pages` 分支，也可以在 GitHub Actions 里手动运行。英文在 `/`，中文在 `/zh/`。不设 `SITE_URL` 也能构建，但不会写入分享图和站点地图。

- `src/content.ts`：中英文文案。改动标题后，`dev` 和 `build` 会重新生成标题字体。
- `src/scene/shapes.ts`：各种 Mac 的方块造型和表情。
- `src/scene/Stage.ts`：随滚动推进的动作时间线。
- `media/`：图标、README 动图和分享预览图的画面，用的是同一套模型。

改了模型、图标或动图后重新生成，需要安装 Google Chrome：

```bash
pnpm media
```

可以只生成其中一种，例如 `pnpm media demo`。
