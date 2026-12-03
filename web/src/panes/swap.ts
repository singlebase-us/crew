// 预览标签换内容时的「双缓冲」（用户 2026-12-03 报的闪烁）：新的一页先藏着挂上、自己去载入，准备好之前旧的一页
// 一直显示；准备好了才换。纯函数，单测在 `swap.test.ts`。

/** 要挂着的页：正在显示的那页，加上想要但还没准备好的那页（藏着）。`key` 是内容键，`shown` 是不是显示的那页。 */
export function bufferedPages(shown: string, wanted: string): { key: string; shown: boolean }[] {
  if (shown === wanted) return [{ key: shown, shown: true }];
  return [
    { key: shown, shown: true },
    { key: wanted, shown: false },
  ];
}
