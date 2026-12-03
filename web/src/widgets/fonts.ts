// 字体与缩放的纯计算（设置页「界面」与「终端」，用户 2026-12-03：字体只能从本机已装的里选一个，可搜索、
// 不能直接输入；可改界面缩放）。没有 DOM、没有 IPC，`fonts.test.ts` 直接测。
//
// 字体只存一个族名（`""` = 默认）；用的时候在后面接上默认的回退栈，用户看不到、也改不了。

/** 界面默认字体栈：同 app.css 的 `--ui`（`fonts.test.ts` 核对两边一致）。 */
export const DEFAULT_UI_STACK = 'ui-sans-serif, system-ui, "Inter", "Noto Sans SC", "Microsoft YaHei", sans-serif';

/** 旧版终端设置的默认值；迁移时认出它就回到「默认」。 */
const OLD_DEFAULT_TERM_STACK = "'Cascadia Code', 'JetBrains Mono', 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', monospace";

/**
 * 终端里的中日韩字形用的字体，排在通用族 `monospace` 之前（用户 2026-12-03：「终端里中文变丑了」）。
 * 西文字体都没有中文字形；栈尾只有 `monospace` 时，WebView2 给中文挑的是 `monospace` 的中文回退（宋体类），
 * 旧设置没有接 `monospace` 才落到默认的雅黑。这里先放等宽的中文字体（更纪、Noto Sans Mono CJK），再按平台放
 * 各自的系统中文字体：Windows 雅黑、macOS 苹方、Linux Noto Sans CJK / 思源黑体。
 */
export const CJK_FALLBACK =
  "'Sarasa Mono SC', 'Noto Sans Mono CJK SC', 'Microsoft YaHei UI', 'Microsoft YaHei', 'PingFang SC', 'Hiragino Sans GB', 'Noto Sans CJK SC', 'Source Han Sans SC'";

/** 终端默认字体栈。写实际的字体名：WebGL 渲染器把字形画进画布，读不了 `var(--mono)`。 */
export const DEFAULT_TERM_STACK = `'Cascadia Code', 'JetBrains Mono', 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', ${CJK_FALLBACK}, monospace`;

/** CSS 里的一个族名：加引号，转义引号与反斜杠。 */
export function quoteFamily(name: string): string {
  return `"${name.replace(/["\\]/gu, "\\$&")}"`;
}

/** 选中的字体接上默认回退栈；`""` 就是默认栈本身。 */
export function fontStack(name: string, fallback: string): string {
  return name === "" ? fallback : `${quoteFamily(name)}, ${fallback}`;
}

/** 存下的一个族名是否像样（旧版终端设置是整串 font-family，迁移前不是这个形状）。 */
export function isFamilyName(value: unknown): value is string {
  return typeof value === "string" && value.length <= 200 && !/[,;'"\r\n\\]/u.test(value) && value.trim() === value;
}

/** 旧版的 font-family 串（逗号分隔、带引号）拆成族名，去掉 `monospace` 这类通用族。 */
export function familiesOf(list: string): string[] {
  const generic = new Set(["monospace", "sans-serif", "serif", "system-ui", "ui-monospace", "ui-sans-serif", "cursive", "fantasy"]);
  return list
    .split(",")
    .map((part) => part.trim().replace(/^(['"])(.*)\1$/u, "$2").trim())
    .filter((name) => name !== "" && !generic.has(name.toLowerCase()));
}

/**
 * 旧版终端字体（一整串 font-family）→ 一个族名（用户 2026-12-03）：取列表里第一个本机能用的，都不能用就回到
 * 默认（`""`）。原来就是旧的默认值时直接回到默认，不挑出一个具体字体。
 *
 * 「能用」不只看系统给的族名表：同一个字体在 CSS 里还认它的完整名（Nerd Font 的族名是 `JetBrainsMono NFM`，
 * 旧设置里写的是 `JetBrainsMono Nerd Font Mono`，WebView 两个都认，2026-12-03 真机）。所以表里没有时再问
 * `renders`（页面实际量一下能不能画出来），能画就原样保留这个名字。
 */
export function migrateFontList(list: string, installed: readonly string[], renders: (name: string) => boolean = () => false): string {
  if (list.trim() === "" || list.replace(/\s/gu, "") === OLD_DEFAULT_TERM_STACK.replace(/\s/gu, "")) return "";
  const have = new Map(installed.map((name) => [name.toLowerCase(), name]));
  for (const name of familiesOf(list)) {
    const found = have.get(name.toLowerCase());
    if (found !== undefined) return found;
    if (isFamilyName(name) && renders(name)) return name;
  }
  return "";
}

/**
 * 字体选择器的过滤：按空格切成几个词，每个词都要出现在名字里（不分大小写）；名字以第一个词开头的排前，
 * 其余保持原顺序。
 */
export function filterFonts(fonts: readonly string[], query: string): string[] {
  const words = query.toLowerCase().split(/\s+/u).filter((w) => w !== "");
  if (words.length === 0) return [...fonts];
  const hits = fonts.filter((name) => {
    const lower = name.toLowerCase();
    return words.every((w) => lower.includes(w));
  });
  const first = words[0] ?? "";
  return [...hits.filter((n) => n.toLowerCase().startsWith(first)), ...hits.filter((n) => !n.toLowerCase().startsWith(first))];
}

// ---- 缩放（整个界面，含终端，同 VS Code 的 window.zoomLevel）----

/** 缩放档位：50%–200%，同 Chromium 的整页缩放档。 */
export const ZOOM_STEPS: readonly number[] = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

/** 存下的缩放 → 档位里的一个值；坏的、不在档位里的回到 100%。 */
export function parseZoom(raw: string | null): number {
  const value = raw === null ? Number.NaN : Number(raw);
  return ZOOM_STEPS.includes(value) ? value : 1;
}

/** 按一次放大 / 缩小 / 复位之后的档位；到头就停住。 */
export function stepZoom(current: number, action: "in" | "out" | "reset"): number {
  if (action === "reset") return 1;
  const index = ZOOM_STEPS.indexOf(current);
  const at = index < 0 ? ZOOM_STEPS.indexOf(1) : index;
  const next = action === "in" ? Math.min(ZOOM_STEPS.length - 1, at + 1) : Math.max(0, at - 1);
  return ZOOM_STEPS[next] ?? 1;
}
