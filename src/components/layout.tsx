import { cn } from "cn";
import { type MouseEvent, type ReactNode, useLayoutEffect, useRef } from "react";
import { useT } from "@/lib/text";
import { Icon, type IconName } from "./icon";
import { Button } from "./ui/button";

const scrolls = new Map<string, number>();

/** 页面容器。切走再回来时恢复滚动位置。 */
export function Screen({ id, children, className }: { id: string; children: ReactNode; className?: string }) {
  const ref = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.scrollTop = scrolls.get(id) ?? 0;
    return () => void scrolls.set(id, el.scrollTop);
  }, [id]);
  return (
    <main ref={ref} className="absolute inset-0 overflow-y-auto">
      <div className={cn("mx-auto flex min-h-full max-w-[720px] flex-col gap-4 px-8 pt-8 pb-7", className)}>{children}</div>
    </main>
  );
}

export function Heading({ children, right, onBack }: { children: ReactNode; right?: ReactNode; onBack?: () => void }) {
  const t = useT();
  return (
    <header className="flex min-h-8 items-center gap-2.5">
      {onBack && (
        <Button variant="secondary" size="icon" aria-label={t.back} onClick={onBack}>
          <Icon name="left" size={16} />
        </Button>
      )}
      <h1 className="flex-1 text-xl leading-7 font-semibold">{children}</h1>
      {right}
    </header>
  );
}

export function Group({ children, className }: { children: ReactNode; className?: string }) {
  return <section className={cn("divide-y divide-border rounded-xl bg-card", className)}>{children}</section>;
}

export function Row({ icon, title, note, warn, children, htmlFor }: { icon?: IconName; title: ReactNode; note?: ReactNode; warn?: boolean; children?: ReactNode; htmlFor?: string }) {
  const label = htmlFor ? <label htmlFor={htmlFor}>{title}</label> : title;
  return (
    <div className="flex min-h-[46px] items-center gap-3 px-3.5 py-2">
      {icon && <Icon name={icon} className="text-muted-foreground" />}
      <div className="min-w-0 flex-1">
        <div>{label}</div>
        {note && (
          <div role={warn ? "alert" : undefined} className={cn("text-xs leading-[17px]", warn ? "text-attention-text" : "text-muted-foreground")}>
            {note}
          </div>
        )}
      </div>
      {children}
    </div>
  );
}

/** 整行可点。`value` 是右侧的当前值，`action` 是点了会做什么，写了就不再画箭头。 */
export function RowButton({ icon, children, value, action, label, onClick }: { icon: IconName; children: ReactNode; value?: string; action?: string; label?: string; onClick: (e: MouseEvent) => void }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      className="flex min-h-[46px] w-full items-center gap-3 px-3.5 py-2 text-left outline-none first:rounded-t-xl last:rounded-b-xl hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset"
    >
      <Icon name={icon} className="text-muted-foreground" />
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {(value ?? action) && <span className="max-w-[50%] truncate text-muted-foreground">{value ?? action}</span>}
      {!action && <Icon name="right" size={14} className="text-muted-foreground" />}
    </button>
  );
}

export function IconButton({ icon, label, onClick, disabled }: { icon: IconName; label: string; onClick: () => void; disabled?: boolean }) {
  return (
    <Button variant="secondary" size="icon" aria-label={label} title={label} onClick={onClick} disabled={disabled}>
      <Icon name={icon} size={16} />
    </Button>
  );
}
