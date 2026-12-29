import { useCallback } from "react";
import type { Command } from "./contract";
import { errorText } from "./i18n";
import { useLang, useT } from "./text";
import { run, useUi } from "./ui";

/** 提交操作并在底部提示结果。成功返回真。 */
export function useRun() {
  const lang = useLang();
  const t = useT();
  const tell = useUi((u) => u.tell);
  return useCallback(
    async (command: Command | null) => {
      if (!command) return false;
      const error = await run(command);
      if (error) tell(errorText(lang, error), true);
      else if (command.type.startsWith("copy") || (command.type === "tunnel" && command.action.kind === "copy")) tell(t.copied);
      return !error;
    },
    [lang, t, tell],
  );
}
