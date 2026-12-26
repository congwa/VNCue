import "@fontsource-variable/bricolage-grotesque";
import "@fontsource-variable/jetbrains-mono";
import "./index.css";
import { StrictMode } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";
import App from "./App";

const root = document.getElementById("root")!;
const lang = /\/zh(\/|$)/.test(location.pathname) || new URLSearchParams(location.search).get("lang") === "zh" ? "zh" : "en";
if (import.meta.env.DEV) document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
const app = (
  <StrictMode>
    <App lang={lang} />
  </StrictMode>
);

// 构建后的网页已包含正文，直接接管；开发时从空白页面开始渲染。
if (root.firstElementChild) hydrateRoot(root, app);
else createRoot(root).render(app);
