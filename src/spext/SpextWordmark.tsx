import { APP_NAME } from "./branding";
import SpextBadge from "./brand/SpextBadge";

/** 侧栏顶部、引导页的产品名：应用图标 + 文字。 */
const SpextWordmark = ({
  width,
  className,
  badge = true,
}: {
  width?: number;
  className?: string;
  /** 引导页旁边已经有图标了，只要文字。 */
  badge?: boolean;
}) => (
  <div
    style={{ width }}
    className={`flex items-center justify-center gap-2 select-none ${className ?? ""}`}
  >
    {badge && <SpextBadge className="h-7 w-7 shrink-0" />}
    <span className="text-2xl font-bold tracking-[0.18em] text-logo-primary">
      {APP_NAME}
    </span>
  </div>
);

export default SpextWordmark;
