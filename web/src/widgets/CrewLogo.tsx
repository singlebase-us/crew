// 左栏顶部「crew」字样旁的 logo（几何与出处见 `crewLogo.ts`）。手写 SVG 是登记过的例外（AGENTS.md、
// PLAN §4.14）：这是项目自己的标志，lucide 里没有。旁边就是「crew」文字，图形只作装饰（aria-hidden）。
// 颜色不写内联样式（正式 app 是 `style-src 'self'`）：雁身跟 `currentColor`，头雁由 `app.css` 的
// `.crew-logo .lead` 用 `light-dark()` 取品牌色，深浅各一个值（不随主题换，颜色字面量的例外）。

import { LOGO_BLOCK, LOGO_BLOCKS, LOGO_RADIUS, LOGO_VIEWBOX } from "./crewLogo.ts";

export function CrewLogo() {
  return (
    <svg className="crew-logo" viewBox={LOGO_VIEWBOX} width={7} height={11} aria-hidden="true" focusable="false">
      {LOGO_BLOCKS.map((b) => (
        <rect
          key={`${b.x},${b.y}`}
          className={b.lead ? "lead" : undefined}
          x={b.x}
          y={b.y}
          width={LOGO_BLOCK}
          height={LOGO_BLOCK}
          rx={LOGO_RADIUS}
          fill={b.lead ? undefined : "currentColor"}
        />
      ))}
    </svg>
  );
}
