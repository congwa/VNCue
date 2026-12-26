import { cn } from "cn";
import type { ReactNode } from "react";
import type { Link } from "@/lib/contract";

/** 与菜单栏图标同一套线条，18 点网格。 */
const shapes = {
  screen: <><rect x="2.5" y="3" width="13" height="9.5" rx="2"/><path d="M6.5 15.2h5"/></>,
  terminal: <><rect x="2.5" y="3.5" width="13" height="11" rx="2.4"/><path d="M5.6 7l2.1 2-2.1 2M9.6 11h2.8"/></>,
  folder: <path d="M2.5 5.3A1.6 1.6 0 0 1 4.1 3.7h2.6l1.7 1.8h5.5a1.6 1.6 0 0 1 1.6 1.6v5.7a1.6 1.6 0 0 1-1.6 1.6H4.1a1.6 1.6 0 0 1-1.6-1.6z"/>,
  route: <><circle cx="4.2" cy="13.6" r="1.9"/><circle cx="13.8" cy="4.4" r="1.9"/><path d="M4.2 11.7V8.4a4 4 0 0 1 4-4h3.7"/></>,
  gear: <><path d="M2.8 5.8h5M12.2 5.8h3M2.8 12.2h3M10.2 12.2h5"/><circle cx="10" cy="5.8" r="2"/><circle cx="8" cy="12.2" r="2"/></>,
  pulse: <path d="M2 9.6h3l2.1-5.4 3.5 9.4 2-4H16"/>,
  info: <><circle cx="9" cy="9" r="6.5"/><path d="M9 8.4v3.8M9 5.7v.1"/></>,
  mini: <><rect x="2.3" y="6" width="13.4" height="6.4" rx="2"/><path d="M12.6 9.2v.1"/></>,
  imac: <><rect x="2.5" y="2.8" width="13" height="8.8" rx="1.8"/><path d="M9 11.6v3M6.3 15h5.4"/></>,
  studio: <><rect x="3.4" y="4" width="11.2" height="10" rx="2.2"/><path d="M6 11.2v.1M8.2 11.2v.1M11 11.2h1.4"/></>,
  laptop: <><rect x="3.8" y="4" width="10.4" height="7.4" rx="1.5"/><path d="M2 13.8h14"/></>,
  cable: <><rect x="5.4" y="2.4" width="7.2" height="5" rx="1.7"/><path d="M6.8 7.4v2.4a1 1 0 0 0 1 1h2.4a1 1 0 0 0 1-1V7.4M9 10.8v4.8"/></>,
  bolt: <path d="M10.2 2.4 4.6 10h4l-.9 5.6L13.4 8h-4z"/>,
  ethernet: <><rect x="2.8" y="2.8" width="12.4" height="12.4" rx="2.4"/><path d="M5.8 11.6V7.8h1.6V6.2h3.2v1.6h1.6v3.8z"/></>,
  wifi: <path d="M2.3 7.3a9.6 9.6 0 0 1 13.4 0M4.7 9.9a6.1 6.1 0 0 1 8.6 0M7 12.4a2.8 2.8 0 0 1 4 0M9 14.6v.1"/>,
  globe: <><circle cx="9" cy="9" r="6.5"/><path d="M2.5 9h13M9 2.5c2.4 2.2 2.4 10.8 0 13M9 2.5c-2.4 2.2-2.4 10.8 0 13"/></>,
  unknown: <><circle cx="9" cy="9" r="6.5" strokeDasharray="2.6 2.2"/><path d="M7.2 7.4a1.8 1.8 0 1 1 2.5 1.7c-.5.2-.7.5-.7 1M9 12.2v.1"/></>,
  search: <><circle cx="8" cy="8" r="4.8"/><path d="M11.6 11.6 15.2 15.2"/></>,
  plus: <path d="M9 3.6v10.8M3.6 9h10.8"/>,
  check: <path d="M3.8 9.6l3.4 3.3 7-7.6"/>,
  warn: <path d="M9 2.9 15.8 14.6H2.2zM9 7.4v3.4M9 12.6v.1"/>,
  copy: <><rect x="6.2" y="6.2" width="9" height="9" rx="2"/><path d="M3.9 11.6a1.6 1.6 0 0 1-1.1-1.5V4.8a2 2 0 0 1 2-2h5.3a1.6 1.6 0 0 1 1.5 1.1"/></>,
  arrow: <path d="M9 3.4v10.4M4.8 9.8 9 14l4.2-4.2"/>,
  down: <path d="M4.8 7 9 11.2 13.2 7"/>,
  updown: <path d="M6 7 9 4l3 3M6 11l3 3 3-3"/>,
  right: <path d="M7 4.6 11.4 9 7 13.4"/>,
  left: <path d="M11 4.6 6.6 9l4.4 4.4"/>,
  star: <path d="M9 2.7l1.9 4 4.4.6-3.2 3 .8 4.4L9 12.6l-3.9 2.1.8-4.4-3.2-3 4.4-.6z"/>,
  x: <path d="M5 5l8 8M13 5l-8 8"/>,
  refresh: <path d="M14.8 9.2a5.8 5.8 0 1 1-1.7-4.3M14.9 2.6v3h-3"/>,
  power: <path d="M9 2.6v5.6M5.3 5a5.6 5.6 0 1 0 7.4 0"/>,
  export: <path d="M9 11.2V3M6 5.8l3-3 3 3M3.8 9.4V13a2 2 0 0 0 2 2h6.4a2 2 0 0 0 2-2V9.4"/>,
  bell: <path d="M4 12.6c1-1 1.2-2.2 1.2-4.4a3.8 3.8 0 0 1 7.6 0c0 2.2.2 3.4 1.2 4.4zM7.6 14.8a1.5 1.5 0 0 0 2.8 0"/>,
  key: <><rect x="2.4" y="4.4" width="13.2" height="9.2" rx="2"/><path d="M5.3 7.5v.1M8 7.5v.1M10.7 7.5v.1M6 10.7h6"/></>,
  grid: <><rect x="2.8" y="2.8" width="5" height="5" rx="1.4"/><rect x="10.2" y="2.8" width="5" height="5" rx="1.4"/><rect x="2.8" y="10.2" width="5" height="5" rx="1.4"/><rect x="10.2" y="10.2" width="5" height="5" rx="1.4"/></>,
  eye: <><path d="M2 9s2.6-4.6 7-4.6S16 9 16 9s-2.6 4.6-7 4.6S2 9 2 9z"/><circle cx="9" cy="9" r="2"/></>,
  clock: <><circle cx="9" cy="9" r="6.5"/><path d="M9 5.4V9l2.4 1.6"/></>,
} satisfies Record<string, ReactNode>;

export type IconName = keyof typeof shapes;

export function Icon({ name, size = 18, weight = 1.5, className }: { name: IconName; size?: number; weight?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 18 18"
      fill="none"
      stroke="currentColor"
      strokeWidth={weight}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={cn("shrink-0", className)}
    >
      {shapes[name]}
    </svg>
  );
}

export const linkIcon: Record<Link, IconName> = {
  usb: "cable",
  thunderbolt: "bolt",
  ethernet: "ethernet",
  wifi: "wifi",
  other: "unknown",
  tailscale: "globe",
};

