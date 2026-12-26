import { useRef } from "react";
import { Backdrop } from "./components/Backdrop";
import { Numbers, Opens } from "./components/Facts";
import { Clauses, Command, Rich } from "./components/Text";
import { CONTENT, INSTALL, LANG_KEY, type Lang, PATHS, REPO } from "./content";

const bodyText = "max-w-[25em] text-lg leading-[1.75] md:text-xl md:leading-[1.75] short:max-w-[24em] short:text-base";
const navLink = "leading-11 underline-offset-6 hover:underline";

function remember(lang: Lang) {
  try {
    localStorage.setItem(LANG_KEY, lang);
  } catch {
    // 浏览器禁止存储时，首页也不会自动跳转，见 render.tsx。
  }
}

export default function App({ lang }: { lang: Lang }) {
  const main = useRef<HTMLElement>(null);
  const t = CONTENT[lang];
  const other = lang === "zh" ? "en" : "zh";

  return (
    <>
      <Backdrop root={main} lang={lang} />
      <header className="absolute inset-x-0 top-0 z-10 text-white">
        <div className="wrap-shell flex flex-wrap items-center justify-between gap-x-8 py-4 md:py-5">
          <a href="#top" className="display flex items-center gap-3 text-[28px] leading-11">
            <img src={lang === "zh" ? "../icon-180.png" : "./icon-180.png"} alt="" width={36} height={36} />
            VNCue
          </a>
          <nav aria-label={t.nav.label} className="flex items-center gap-5 font-medium md:gap-7">
            <a href="#how" className={`${navLink} max-sm:hidden`}>
              {t.nav.how}
            </a>
            <a href="#numbers" className={`${navLink} max-sm:hidden`}>
              {t.nav.numbers}
            </a>
            <a href="#opens" className={`${navLink} max-sm:hidden`}>
              {t.nav.opens}
            </a>
            <a href={REPO} className={navLink}>
              GitHub
            </a>
            <a
              href={lang === "zh" ? "../" : PATHS.zh}
              hrefLang={other}
              onClick={() => remember(other)}
              aria-label={t.switchTo}
              className="grid size-11 place-items-center rounded-lg border-2 border-white text-[15px] font-bold hover:bg-white hover:text-ink"
            >
              {lang === "zh" ? "EN" : "中"}
            </a>
          </nav>
        </div>
      </header>

      <main ref={main} id="top">
        <section data-act={0} className="h-[170svh] text-white">
          <div className="sticky top-0 h-svh">
            <div data-copy className="wrap-shell flex h-full flex-col gap-6 pt-24 wide:justify-center wide:gap-8 wide:pt-16 short:gap-3">
              <h1 className="display text-[clamp(2.5rem,12.4vw,3.5rem)] leading-[1.06] lang-en:text-[clamp(2.25rem,10.6vw,3.25rem)] md:text-[clamp(3.25rem,5.9vw,5.75rem)] lang-en:md:text-[clamp(3rem,5.2vw,5.25rem)] short:text-4xl [&>span]:block">
                <Clauses parts={t.hero.title} />
              </h1>
              <p className="max-w-[20em] text-2xl leading-snug font-bold md:text-[clamp(1.375rem,2vw,1.75rem)] short:text-lg">{t.hero.lead}</p>
              <p className={bodyText}>{t.hero.body}</p>
              <div className="flex flex-wrap items-center gap-x-7 gap-y-3">
                <a href="#install" className="inline-flex min-h-13 items-center rounded-[10px] bg-white px-7 text-lg font-bold text-ink hover:bg-mist">
                  {t.hero.install}
                </a>
                <a href="#how" className="text-lg leading-11 font-bold underline decoration-2 underline-offset-6 hover:decoration-4">
                  {t.hero.how}
                </a>
              </div>
            </div>
          </div>
        </section>

        {t.acts.map((act, i) => (
          <section key={i} id={i === 0 ? "how" : undefined} data-act={i + 1} className={`h-[200svh] ${i === 3 ? "text-white" : ""}`}>
            <div className="sticky top-0 h-svh">
              <div data-copy className="wrap-shell flex h-full flex-col gap-5 pt-20 wide:justify-center wide:gap-6 wide:pt-0 short:gap-3">
                <h2 className="display max-w-[8.2em] text-[clamp(2.75rem,5.6vw,5rem)] leading-[1.08] lang-en:max-w-[10em] lang-en:text-[clamp(2.5rem,4.5vw,4.25rem)] short:text-4xl">
                  <Clauses parts={act.title} />
                </h2>
                <p className={bodyText}>
                  <Rich text={act.body} />
                </p>
              </div>
            </div>
          </section>
        ))}

        <div className="relative">
          <Numbers t={t} />
          <Opens t={t} />
        </div>

        <section id="install" data-act={6} className="min-h-svh text-white">
          <div data-copy className="wrap-shell flex min-h-svh flex-col gap-7 py-20 tall:pb-[52svh] wide:justify-center">
            <h2 className="display text-[clamp(3rem,6.6vw,6rem)] leading-[1.04] lang-en:text-[clamp(2.5rem,4.9vw,4.75rem)] [&>span]:block">
              <Clauses parts={t.install.title} />
            </h2>
            <a href={`${REPO}/releases`} className="inline-flex min-h-13 items-center self-start rounded-[10px] bg-white px-7 text-lg font-bold text-ink hover:bg-mist">
              {t.install.releases}
            </a>
            <div className="flex max-w-[560px] flex-col gap-2.5 wide:max-w-[min(560px,47vw)]">
              {INSTALL.map((c) => (
                <Command key={c} text={c} copy={t.install.copy} copied={t.install.copied} />
              ))}
            </div>
            <ul className="flex max-w-[34em] flex-col gap-2.5 text-[17px] leading-7 wide:max-w-[min(34em,47vw)]">
              {t.install.notes.map((n) => (
                <li key={n}>
                  <Rich text={n} />
                </li>
              ))}
            </ul>
          </div>
        </section>
      </main>

      <footer className="relative border-t border-white/20 bg-ink text-white">
        <div className="wrap-shell flex flex-wrap items-center justify-between gap-x-10 gap-y-2 py-10">
          <span>{t.license}</span>
          <a href={REPO} className="leading-11 underline underline-offset-4 hover:decoration-2">
            github.com/congwa/VNCue
          </a>
        </div>
      </footer>
    </>
  );
}
