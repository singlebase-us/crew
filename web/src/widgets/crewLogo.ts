// crew 的 logo（「雁阵提示符」，ui-designer 2026-12-09 方向稿 A；用户 2026-12-09 定为项目 logo）的几何。
// 源文件是 `desktop/icons/crew-logo.svg`（应用图标、安装包图标也由它生成），这里抄一份块坐标给网页画，
// 两边一致由 `crewLogo.test.ts` 读那个 SVG 比对。16 × 16 网格，左栏只画雁阵、不画底板。

export interface LogoBlock {
  x: number;
  y: number;
  /** 头雁（V 的尖端），用 logo 的蓝色；其余用前景色。 */
  lead: boolean;
}

/** 每块的边长与圆角（网格单位）。 */
export const LOGO_BLOCK = 3;
export const LOGO_RADIUS = 0.4;

/** 画的顺序：头雁最后，叠在相邻两块上面。 */
export const LOGO_BLOCKS: readonly LogoBlock[] = [
  { x: 5, y: 2, lead: false },
  { x: 7, y: 4, lead: false },
  { x: 7, y: 8, lead: false },
  { x: 5, y: 10, lead: false },
  { x: 9, y: 6, lead: true },
];

/** 只框住雁阵的 viewBox（不含底板四周的留白）。 */
export const LOGO_VIEWBOX = "5 2 7 11";
