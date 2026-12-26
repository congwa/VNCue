/** 应用图标，深色外观下换用深色底。 */
export function AppIcon({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 120 120" role="img" aria-label="VNCue" className="block shrink-0 text-[#23272e] dark:text-[#f2f4f6]">
      <rect width="120" height="120" rx="28" className="fill-[#f4f6f8] dark:fill-[#24282e]" />
      <rect x=".75" y=".75" width="118.5" height="118.5" rx="27.4" fill="none" stroke="currentColor" strokeOpacity=".14" strokeWidth="1.5" />
      <circle cx="26" cy="58" r="9" fill="currentColor" />
      <path d="M39 58h24" stroke="var(--wired)" strokeWidth="7" strokeLinecap="round" />
      <rect x="66" y="39" width="38" height="30" rx="7" fill="none" stroke="currentColor" strokeWidth="7" />
      <path d="M76 83h18" stroke="currentColor" strokeWidth="7" strokeLinecap="round" />
    </svg>
  );
}
