const MODIFIERS = [
  ["Control", "⌃", "ctrlKey"],
  ["Alt", "⌥", "altKey"],
  ["Shift", "⇧", "shiftKey"],
  ["Super", "⌘", "metaKey"],
] as const;

const NAMES: Record<string, string> = {
  Space: "␣", Enter: "↩", Tab: "⇥", Backspace: "⌫", Delete: "⌦", ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→",
  Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/", Backquote: "`",
};

const USABLE = /^(Key[A-Z]|Digit\d|F([1-9]|1\d|20))$/;

type Keys = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

/** 只按下修饰键时返回空，缺少有效修饰键时返回 weak。 */
export function fromEvent(e: Keys): { keys: string } | "weak" | null {
  if (!USABLE.test(e.code) && !(e.code in NAMES)) return null;
  if (!e.ctrlKey && !e.altKey && !e.metaKey) return "weak";
  return { keys: [...MODIFIERS.filter(([, , flag]) => e[flag]).map(([name]) => name), e.code].join("+") };
}

export function toCaps(shortcut: string): string[] {
  return shortcut.split("+").map((part) => MODIFIERS.find(([name]) => name === part)?.[1] ?? NAMES[part] ?? part.replace(/^(Key|Digit)/, ""));
}
