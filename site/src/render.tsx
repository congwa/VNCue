/** 构建时使用：生成各语言网页的 head 和正文。 */
import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import App from "./App";
import { CONTENT, LANG_KEY, type Lang, PATHS } from "./content";

const LOCALE = { zh: { html: "zh-CN", og: "zh_CN" }, en: { html: "en", og: "en_US" } };

/** 中文访客第一次打开首页时转到中文页；手动选过语言后以选择为准。 */
const CHOOSE = `try{var l=localStorage.getItem('${LANG_KEY}')||navigator.language;if(/^zh/i.test(l))location.replace('${PATHS.zh}'+location.hash)}catch(e){}`;

/** @param site 站点地址，以斜杠结尾。没有设置时不写需要完整地址的标签。 */
export const pages = (site: string | undefined) =>
  (Object.keys(PATHS) as Lang[]).map((lang) => ({
    path: PATHS[lang],
    htmlLang: LOCALE[lang].html,
    head: renderToString(<Head lang={lang} site={site} />),
    body: renderToString(
      <StrictMode>
        <App lang={lang} />
      </StrictMode>,
    ),
  }));

function Head({ lang, site }: { lang: Lang; site: string | undefined }) {
  const { title, description } = CONTENT[lang];
  return (
    <>
      <title>{title}</title>
      {lang === "en" && <script dangerouslySetInnerHTML={{ __html: CHOOSE }} />}
      <meta name="description" content={description} />
      <meta property="og:type" content="website" />
      <meta property="og:site_name" content="VNCue" />
      <meta property="og:locale" content={LOCALE[lang].og} />
      <meta property="og:title" content={title} />
      <meta property="og:description" content={description} />
      {site && (
        <>
          <link rel="canonical" href={site + PATHS[lang]} />
          <link rel="alternate" hrefLang="en" href={site + PATHS.en} />
          <link rel="alternate" hrefLang="zh" href={site + PATHS.zh} />
          <link rel="alternate" hrefLang="x-default" href={site} />
          <meta property="og:url" content={site + PATHS[lang]} />
          <meta property="og:image" content={`${site}og.png`} />
          <meta property="og:image:width" content="1280" />
          <meta property="og:image:height" content="640" />
          <meta property="og:image:alt" content="VNCue: control another Mac from the menu bar" />
          <meta name="twitter:card" content="summary_large_image" />
        </>
      )}
      {/* 不运行脚本时没有随滚动变化的背景，统一用深底白字。 */}
      <noscript>
        <style>{"main section[data-act]{height:auto;color:#fff}"}</style>
      </noscript>
    </>
  );
}
