/**
 * SPEXT 的应用图标（和 assets/brand/app-icon.svg 同一个图形，去掉了外圈留白）。
 * 替换上游引导页里的 Handy 吉祥物。
 */
const SpextBadge = ({ className }: { className?: string }) => (
  <svg viewBox="100 100 824 824" aria-hidden="true" className={className}>
    <defs>
      <linearGradient id="spext-badge-bg" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0" stopColor="#4338CA" />
        <stop offset="1" stopColor="#0EA5A4" />
      </linearGradient>
    </defs>
    <rect
      x="100"
      y="100"
      width="824"
      height="824"
      rx="186"
      fill="url(#spext-badge-bg)"
    />
    <g fill="#FFFFFF">
      <rect x="262" y="402" width="68" height="220" rx="34" />
      <rect x="368" y="312" width="68" height="400" rx="34" />
      <rect x="474" y="372" width="68" height="280" rx="34" />
      <rect x="668" y="296" width="44" height="432" rx="22" />
      <rect x="612" y="296" width="156" height="44" rx="22" />
      <rect x="612" y="684" width="156" height="44" rx="22" />
    </g>
  </svg>
);

export default SpextBadge;
