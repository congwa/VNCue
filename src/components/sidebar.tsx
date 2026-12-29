import { cn } from "cn";
import type { ReactNode } from "react";
import type { NearbyView, Page } from "@/lib/contract";
import { useSnapshot } from "@/lib/live";
import { useT } from "@/lib/text";
import { addDevice } from "@/lib/save";
import { useUi } from "@/lib/ui";
import { labelOf } from "@/lib/actions";
import { errorText } from "@/lib/i18n";
import { useLang } from "@/lib/text";
import { Icon, type IconName } from "./icon";
import { GlyphIcon, statusText } from "./link-art";

function Item({ icon, label, alias, active, trail, hint, onClick }: { icon: IconName; label: string; alias?: string | null; active?: boolean; trail?: ReactNode; hint?: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      aria-label={hint}
      className={cn(
        "flex min-h-[34px] w-full shrink-0 items-center gap-2 rounded-lg px-2 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
        active ? "bg-accent" : "hover:bg-accent/60",
      )}
    >
      <Icon name={icon} className="text-muted-foreground" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate">{label}</span>
        {alias && <span className="truncate pb-1 text-[11px] leading-3.5 text-muted-foreground">{alias}</span>}
      </span>
      {trail}
    </button>
  );
}

export function Sidebar({ page, device }: { page: Page; device: string | null }) {
  const s = useSnapshot();
  const t = useT();
  const lang = useLang();
  const go = useUi((u) => u.go);
  const tell = useUi((u) => u.tell);
  const add = async (host: string) => {
    const error = await addDevice({ type: "addDevice", host });
    if (error) tell(errorText(lang, error), true);
  };
  // 附近的设备和收藏的，或彼此同名时，也写出主机名。
  const same = ({ name, host }: NearbyView) => [...s.devices.map((d) => d.config.name), ...s.nearby.filter((n) => n.host !== host).map((n) => n.name)].some((n) => n.toLowerCase() === name.toLowerCase());
  return (
    <nav className="m-2 mr-0 flex w-[204px] shrink-0 flex-col rounded-xl bg-sidebar px-2.5 pb-2.5">
      <div data-tauri-drag-region className="h-[46px] shrink-0" />
      <div className="-mx-1 flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-1 py-0.5">
        {s.devices.length > 1 && <Item icon="grid" label={t.allMacs} active={page === "all"} onClick={() => go("all")} />}
        {s.devices.length === 0 && <Item icon="search" label={t.findMac} active={page === "find"} onClick={() => go("find")} />}
        {s.devices.map((d) => (
          <Item
            key={d.config.id}
            icon={d.config.icon}
            label={d.config.name}
            alias={d.alias}
            hint={[labelOf(d), d.isDefault && s.devices.length > 1 ? t.isDefault : "", statusText(t, d)].filter(Boolean).join("，")}
            active={page === "device" && device === d.config.id}
            trail={<GlyphIcon glyph={d.glyph} size={11} className="text-muted-foreground" />}
            onClick={() => go("device", d.config.id)}
          />
        ))}
        {s.devices.length > 0 && s.nearby.length > 0 && <div className="mx-2 my-2 h-px shrink-0 bg-border" />}
        {s.devices.length > 0 &&
          s.nearby.map((n) => (
            <Item key={n.host} icon={n.icon} label={n.name} alias={same(n) ? n.host : null} hint={t.addName(same(n) ? `${n.name} (${n.host})` : n.name)} trail={<Icon name="plus" size={14} className="text-muted-foreground" />} onClick={() => void add(n.host)} />
          ))}
      </div>
      <div className="flex flex-col gap-0.5 pt-2">
        {s.devices.length > 0 && <Item icon="pulse" label={t.diagnose} active={page === "diagnose"} onClick={() => go("diagnose")} />}
        <Item icon="gear" label={t.settings} active={page === "settings"} onClick={() => go("settings")} />
        <Item icon="info" label={t.about} active={page === "about"} onClick={() => go("about")} />
      </div>
    </nav>
  );
}
