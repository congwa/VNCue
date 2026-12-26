import icon from "@/assets/icon.png";

/** 应用图标，由 site/media 里的 3D 模型渲染。 */
export function AppIcon({ size }: { size: number }) {
  return <img src={icon} width={size} height={size} role="img" alt="VNCue" draggable={false} className="block shrink-0" />;
}
