import type { DeviceView, Lang, Primary, Secondary } from "./contract";
import { continueOnText, texts, useNowText, useOnceText } from "./i18n";

/** 只写成一句话时用的称呼。有同名设备时带上主机名，与菜单一致。 */
export const labelOf = (d: DeviceView) => (d.alias ? `${d.config.name} (${d.alias})` : d.config.name);

export function primaryText(lang: Lang, p: Primary): string {
  const t = texts(lang);
  switch (p.kind) {
    case "open":
      return t.openScreen;
    case "opening":
      return t.opening;
    case "openWhenReady":
      return p.armed ? t.waiting : t.openWhenReady;
    case "openWhenWired":
      return p.armed ? t.waiting : t.openWhenWired;
    case "return":
      return t.returnToScreen;
    case "switchToWired":
      return t.switchToWired;
    case "continueOn":
      return continueOnText(lang, p.link);
    case "search":
      return t.searchAgain;
    case "retry":
      return t.tryAgain;
    case "pickIdentity":
      return t.whichOne;
    case "verifyIdentity":
      return t.verifyFingerprint;
  }
}

/** 卡片上的短按钮。 */
export function shortText(lang: Lang, d: DeviceView): string {
  const t = texts(lang);
  if (d.primary.kind === "open") return t.open;
  if (d.primary.kind === "return") return t.returnTo;
  return primaryText(lang, d.primary);
}

export function secondaryText(lang: Lang, s: Secondary): string {
  const t = texts(lang);
  switch (s.kind) {
    case "useNow":
      return useNowText(lang, s.link);
    case "useOnce":
      return useOnceText(lang, s.link);
    case "showReason":
      return t.showReason;
    case "copyAddress":
      return t.copyAddress;
  }
}
