// WebGL 渲染器的两件事：用不用 WebGL（设置 `terminal.gpu_acceleration`，照 VS Code 的
// `terminal.integrated.gpuAcceleration`），以及图集合并后让每个 WebGL 终端重传全部字形贴图。
//
// 为什么要重传（2026-12-08 复现，报告 `~/.crew/reports/term-glyph-atlas.md`）：`@xterm/addon-webgl` 0.19 的
// 字形图集页数到上限（`MAX_TEXTURE_IMAGE_UNITS`，常见 16–32）时把 4 页合成一页、后面的页往前挪；显卡上的贴图
// 按「第 i 格上次传的版本号 == 第 i 页现在的版本号」决定要不要重传，而版本号是每页各自从 0 数的，页挪位后
// 两个数碰巧相等就不重传，按新坐标取到的是别的字的碎片。上游修复是 xtermjs/xterm.js#5883（dc726a2a，
// 「Fix webgl rendering corruption from atlas page merges」：版本号改成全局单调），截至 2026-12-08 只在 0.20.0 beta
// 里，没有正式版（用户 2026-12-08 决定不上 beta 线）。在那之前：合并一发生（`onRemoveTextureAtlasCanvas`），就让
// 每个 WebGL 终端把 `windowOptions` 换成内容相同的新对象。xterm 按 `!==` 判选项变了；0.19 里任何选项变化都会
// 走 `WebglRenderer._handleOptionsChanged → _refreshCharAtlas`（配置没变，还是同一份图集）→ `GlyphRenderer.setAtlas`，
// 把每一格的版本号记成 -1，下一帧全部重传；`RenderService` 同时整屏重画。选 `windowOptions` 是因为它不含颜色、
// 没有监听者（只在处理 CSI t 时读）。不能重设 `theme`：`ThemeService` 会按主题对象整套重算颜色，把程序用
// OSC 4 / 10 / 11 设的配色冲掉；换了主题对象之后，`Engine.apply` 的逐项比较也永远不相等，每次改设置都再冲一遍。
// 思路同 Tabby 切回标签页时的 `redraw()`（它调私有的 `_renderService.handleResize`，会把画布清掉一帧）；这里只用
// 公开 API，也不清画布。
// 删除：`@xterm/addon-webgl` 升到含 dc726a2a 的正式版时，`glAtlas.test.ts` 的守卫（lib 里出现 `nextVersion`）
// 会失败，按 PLAN §4.26 删掉这段并用 `make web-mock` 的 `mockCjk` 步骤复核。
//
// 图集是同配置（字体、字号、配色、DPR、格子）的终端共用的，合并在哪个终端里发生，别的终端的贴图一样旧，所以
// 重传对所有 WebGL 终端做；一次合并会让每个共用的终端各发几次事件，合到同一个微任务里只做一遍。

import type { GpuAcceleration } from "../../prefs/appToml.ts";

/**
 * 这次要不要试 WebGL（`terminal.gpu_acceleration`，PLAN §4.36.2）：`auto` = 能用就用，这个页面里 WebGL 加载
 * 失败过（`failed`）就不再试（VS Code 的 `_suggestedRendererType`）；`on` = 总是试；`off` = DOM。
 */
export function wantsGl(setting: GpuAcceleration, failed: boolean): boolean {
  return setting === "on" || (setting === "auto" && !failed);
}

/** 只用到终端的这一点：把 `windowOptions` 换成内容相同的新对象。 */
export interface Reatlasable {
  options: { windowOptions?: object | undefined };
}

/** 在用 WebGL 的终端；图集合并时 `atlasMerged()` 让它们都重传贴图。 */
export class AtlasWatch {
  private readonly live = new Set<Reatlasable>();
  private queued = false;
  private readonly later: (callback: () => void) => void;

  // 默认值包一层：`queueMicrotask` 存成字段再以 `this.later(…)` 调，`this` 是这个对象，浏览器报 Illegal invocation。
  constructor(later: (callback: () => void) => void = (callback) => queueMicrotask(callback)) {
    this.later = later;
  }

  /** 登记一个刚加载了 WebGL 的终端；返回撤销函数（卸下 WebGL、终端销毁时调）。 */
  add(terminal: Reatlasable): () => void {
    this.live.add(terminal);
    return () => {
      this.live.delete(terminal);
    };
  }

  /**
   * 某个终端的图集删了一页（合并）。合并发生在那一帧画到一半时，所以排到微任务里：这一帧画完再让所有终端
   * 重传，下一帧就是对的。
   */
  atlasMerged(): void {
    if (this.queued) return;
    this.queued = true;
    this.later(() => {
      this.queued = false;
      for (const terminal of this.live) terminal.options.windowOptions = { ...terminal.options.windowOptions };
    });
  }
}
