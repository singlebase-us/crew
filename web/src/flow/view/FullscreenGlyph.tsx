// 全屏按钮的图形：四角括号向外是「全屏」，向内是「退出全屏」。颜色跟 currentColor，线型在 app.css。

export function FullscreenGlyph({ exit }: { exit: boolean }) {
  const d = exit
    ? "M4.5,1 V4.5 H1 M7.5,1 V4.5 H11 M4.5,11 V7.5 H1 M7.5,11 V7.5 H11"
    : "M1,4.5 V1 H4.5 M7.5,1 H11 V4.5 M1,7.5 V11 H4.5 M7.5,11 H11 V7.5";
  return (
    <svg className="fs-glyph" width={12} height={12} viewBox="0 0 12 12" aria-hidden="true" focusable="false">
      <path d={d} />
    </svg>
  );
}
