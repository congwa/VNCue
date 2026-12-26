import type { Content } from "../content";
import { Clauses } from "./Text";

/** 实测值来自 docs/development-plan.md 的实机观察。 */
const LATENCY = [46.2, 0.5];

export function Numbers({ t }: { t: Content }) {
  return (
    <section id="numbers" className="bg-paper">
      <div className="wrap-shell flex flex-col gap-14 py-24 md:py-30">
        <h2 className="display text-[clamp(2.75rem,5.6vw,5rem)] leading-[1.08]">
          <Clauses parts={t.numbers.title} />
        </h2>
        <div className="flex flex-col gap-6">
          <h3 className="text-xl font-bold">{t.numbers.chart}</h3>
          <ul className="flex flex-col gap-6">
            {t.numbers.rows.map((row, i) => (
              <li key={row} className="flex flex-col gap-2">
                <div className="flex items-baseline justify-between gap-4">
                  <span>{row}</span>
                  <span className="shrink-0 font-mono font-bold">{LATENCY[i]} ms</span>
                </div>
                <div aria-hidden="true" className={`h-5 rounded-r ${i ? "bg-link" : "bg-stone"}`} style={{ width: `${(LATENCY[i]! / LATENCY[0]!) * 100}%` }} />
              </li>
            ))}
          </ul>
        </div>
        <p className="max-w-[44em] leading-7 text-slate">{t.numbers.note}</p>
      </div>
    </section>
  );
}

export function Opens({ t }: { t: Content }) {
  const { title, head, rows, privacy } = t.opens;
  return (
    <section id="opens" className="scroll-mt-20 bg-paper">
      <div className="wrap-shell flex flex-col gap-10 pb-24 md:pb-30">
        <h2 className="display text-[clamp(2.25rem,4vw,3.5rem)] leading-[1.12]">
          <Clauses parts={title} />
        </h2>
        {/* 窄屏把每一行改排成一组，不需要横向滚动。 */}
        <table className="w-full text-left text-[17px] leading-7 max-md:block">
          <thead className="border-b-2 border-ink text-base max-md:sr-only">
            <tr>
              {head.map((h) => (
                <th key={h} scope="col" className="py-4 pr-5 font-bold first:w-[34%]">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="max-md:block">
            {rows.map(([want, app, turnOn]) => (
              <tr key={want} className="border-b border-line max-md:block max-md:py-5">
                <th scope="row" className="py-5 pr-5 align-top font-bold max-md:block max-md:p-0 max-md:text-xl">
                  {want}
                </th>
                {[app, turnOn].map((value, i) => (
                  <td key={i} className="py-5 pr-5 align-top max-md:block max-md:px-0 max-md:pt-2 max-md:pb-0">
                    <span className="block text-sm text-slate md:hidden">{head[i + 1]}</span>
                    {value}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
        <p className="max-w-[44em] leading-7 text-slate">{privacy}</p>
      </div>
    </section>
  );
}
