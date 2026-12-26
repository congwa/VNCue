import { useLive } from "./live";
import type { Lang } from "./contract";
import { texts } from "./i18n";

export function useLang(): Lang {
  const { snapshot } = useLive();
  return snapshot?.facts.lang ?? (navigator.language.startsWith("zh") ? "zh" : "en");
}

export const useT = () => texts(useLang());
