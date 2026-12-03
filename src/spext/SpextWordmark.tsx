import { APP_NAME } from "./branding";

/** 侧栏顶部的产品名。正式 Logo 出来之前先用文字。 */
const SpextWordmark = ({
  width,
  className,
}: {
  width?: number;
  className?: string;
}) => (
  <div
    style={{ width }}
    className={`text-center text-3xl font-bold tracking-[0.2em] text-logo-primary select-none ${className ?? ""}`}
  >
    {APP_NAME}
  </div>
);

export default SpextWordmark;
