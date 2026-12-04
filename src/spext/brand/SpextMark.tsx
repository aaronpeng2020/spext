/**
 * SPEXT 的图形标：三根声波竖条 + 一根文字光标（和 assets/brand/mark.svg 同一个图形），单色，跟随文字颜色。
 * 替换上游的 Handy 手形图标（侧栏「通用」、拖文件进来时的提示）。
 */
const SpextMark = ({
  width,
  height,
  className,
}: {
  width?: number | string;
  height?: number | string;
  className?: string;
}) => (
  <svg
    width={width ?? 24}
    height={height ?? width ?? 24}
    viewBox="0 0 64 64"
    fill="currentColor"
    aria-hidden="true"
    className={className}
  >
    <rect x="7" y="22" width="7" height="20" rx="3.5" />
    <rect x="19" y="14" width="7" height="36" rx="3.5" />
    <rect x="31" y="19" width="7" height="26" rx="3.5" />
    <rect x="47.5" y="10" width="5" height="44" rx="2.5" />
    <rect x="42" y="10" width="16" height="5" rx="2.5" />
    <rect x="42" y="49" width="16" height="5" rx="2.5" />
  </svg>
);

export default SpextMark;
