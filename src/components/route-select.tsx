import type { DeviceView, Link, RoutePolicy } from "@/lib/contract";
import { formatMs, linkName, policyName } from "@/lib/i18n";
import { useLang, useT } from "@/lib/text";
import { Icon, linkIcon } from "./icon";
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "./ui/select";

const LINKS: Link[] = ["usb", "thunderbolt", "ethernet", "wifi", "tailscale"];
const FOLLOW = "follow";

const toKey = (p: RoutePolicy | null) => (p === null ? FOLLOW : p.kind === "only" ? p.link : p.kind);

function toPolicy(key: string): RoutePolicy | null {
  if (key === FOLLOW) return null;
  if (key === "auto" || key === "wiredOnly") return { kind: key };
  return { kind: "only", link: key as Link };
}

/** 线路选择。`follow` 有值时可以跟随默认线路。 */
export function RouteSelect({ label, value, device, follow, onChange, onOpenChange }: {
  label: string;
  value: RoutePolicy | null;
  device?: DeviceView;
  follow?: RoutePolicy;
  onChange: (p: RoutePolicy | null) => void;
  onOpenChange?: (open: boolean) => void;
}) {
  const lang = useLang();
  const t = useT();
  const latency = (link: Link) => device?.routes.find((r) => r.link === link)?.latencyMs;
  // 只列出这台设备有过的线路，另加已选的那条。
  const links = device ? LINKS.filter((l) => l === "wifi" || device.routes.some((r) => r.link === l) || (value?.kind === "only" && value.link === l)) : LINKS;
  return (
    <Select value={toKey(value)} onValueChange={(k) => onChange(toPolicy(k))} onOpenChange={onOpenChange}>
      <SelectTrigger aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {follow && <SelectItem value={FOLLOW}>{`${t.followDefault} · ${policyName(lang, follow)}`}</SelectItem>}
        <SelectItem value="auto">{t.automatic}</SelectItem>
        <SelectItem value="wiredOnly">{t.wiredOnly}</SelectItem>
        <SelectSeparator />
        {links.map((l) => {
          const ms = latency(l);
          return (
            <SelectItem key={l} value={l}>
              <Icon name={linkIcon[l]} size={16} />
              {linkName(lang, l)}
              {ms != null && <span className="tabular-nums opacity-70">{formatMs(ms)}</span>}
            </SelectItem>
          );
        })}
      </SelectContent>
    </Select>
  );
}
