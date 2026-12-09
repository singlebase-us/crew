// 全界面唯一的悬停提示（用户 2026-12-09：「我们要有自己的 tooltip 组件」，基于 Radix Tooltip；
// PLAN §4.14「悬停提示」）。原生 `title=` 在 Windows 上要等一秒才出来、样式跟不了主题，界面代码里
// 一律不写（`web/src/arch.test.ts` 拦）；要提示就套 `Hint`。
//
// 哪些东西有提示：图标按钮（说明按钮干什么）、状态图标与标记（说明记号的意思）、拖动条（说明怎么用）。
// 地址、cwd、完整 doing、汇报对象、模型这类内部信息不做提示（用户 2026-12-09）。
//
// 用法：`main.tsx` 最外层套一层 `<TooltipProvider>`（所有提示共用同一套延迟），触发元素写成
//
//   <Hint label={t("New tab with a shell")} keys={useKeyLabel("new_shell_tab").keys}>
//     <button className="icon-btn" aria-label={t("New tab with a shell")}>…</button>
//   </Hint>
//
// - `label` 是**已经翻译好**的字符串（调用方写 `t(...)`）。`keys` 是键位原文（和帮助对话框同一种写法，
//   不翻译），显示成 `<kbd>`；有命令的键位一律从键表取（`keymap/KeymapProvider.tsx` 的 `useKeyLabel`，
//   macOS 上是 Cmd），命令解绑时是 undefined、不显示。
// - 名字和提示的关系：图标按钮、状态图标的可访问名称一律写在触发元素的 `aria-label` 上（读屏、
//   verify-crew 的 `--name` 都靠它），提示只是给看得见的人的视觉补充；没有 `aria-label` 的图标不许只靠
//   提示说明自己。提示打开期间 Radix 给触发元素挂 `aria-describedby`（Radix 的 Slot 会把它和调用方的值
//   拼起来，关不掉），所以提示文字要么和名字相同，要么是名字之后值得念的补充（拖动条的「怎么用」）。
// - 触发元素必须能接 ref 和事件（DOM 元素，或转发了 ref 的组件）；Radix 会在它上面写 `data-state`
//   （closed / delayed-open / instant-open），元素自己写的 `data-state` 优先（`#lint-badge`，Radix 不读
//   它，无害）；别把 `Hint` 套在 DropdownMenu / Tabs 的触发器上（两个 Radix 原语抢同一个属性）。
// - 文字本来就显示着、只是可能被省略号截断的（标签名），写 `whenClipped`：放得下时不出。
// - 不在 React 树里的 DOM（xterm 画布里的链接、CodeMirror 造的元素）没有元素可套：xterm 调
//   `pointerHints.show(label, pointRect(x, y))`，CodeMirror 写 `data-hint="…"`，都由本文件的 `HintHost`
//   画成同一个气泡（`pointerHint.ts`）。React 代码不写 `data-hint`（arch.test 拦）。
// - 键盘：Tab 聚焦到触发元素时立即出现，Esc 关掉；只认 `:focus-visible` 的聚焦，鼠标点不弹。触屏：Radix
//   不理会 `pointerType === "touch"` 的移动，点按引起的聚焦不是 `:focus-visible`，点一下按钮不会冒气泡。
//   弹层打开时浏览器放的初始焦点可能算 `:focus-visible`（页面还没有过指针操作时），所以弹层的初始焦点
//   不放在带提示的元素上（`shell/Dialog.tsx` 的 `initialFocus`）。
// - Esc：提示开着时 Esc 只关提示，不再往下传（弹层、全屏、搜索框都收不到这一下）；触发元素自己就是
//   「按 Esc 退出」的东西时传 `onEscape`。
// - 位置默认在下方，放不下时 Radix 翻到对侧并在视口内留 8px（`collisionPadding`）。
//
// 气泡的样式在 `web/src/app.css` 的 `.tooltip`（颜色全取主题变量，`[data-state]` 挂淡入），不写
// 内联 style：严格 CSP 下 `style` 属性会被拦，Radix 自己只用 React 的 style prop（走 CSSOM，§4.16 FL3
// 实测 0 违规）。

import * as Tooltip from "@radix-ui/react-tooltip";
import { useEffect, useRef, useState, useSyncExternalStore, type FocusEvent, type ReactElement, type ReactNode } from "react";
import { HINT_OPEN_DELAY, HINT_SKIP_DELAY, pointerHints } from "./pointerHint.ts";

/**
 * 所有提示共用的延迟。提示里没有可点的东西，指针离开触发元素就关（`disableHoverableContent`）。
 * 顺带挂上 `HintHost`：不在 React 树里的 DOM 的提示也画在这里。
 */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <Tooltip.Provider delayDuration={HINT_OPEN_DELAY} skipDelayDuration={HINT_SKIP_DELAY} disableHoverableContent>
      {children}
      <HintHost />
    </Tooltip.Provider>
  );
}

export interface HintProps {
  /** 已经翻译好的提示文字（调用方 `t(...)`）。 */
  label: string;
  /** 快捷键原文，如 `Ctrl+Shift+T`；多个键序用空格隔开（`Ctrl+K Ctrl+\`），各显示成一个 `<kbd>`。undefined = 不显示。 */
  keys?: string | undefined;
  /** 首选方位，放不下时自动翻到对侧。 */
  side?: "top" | "right" | "bottom" | "left";
  /**
   * 只在触发元素自己的文字被截断（`scrollWidth > clientWidth`）时才出：标签名这类本来就显示着的文字，
   * 放得下就没什么可提示的。打开那一刻量一次，不挂 ResizeObserver。
   */
  whenClipped?: boolean;
  /**
   * 提示开着时 Esc 先被它的 DismissableLayer 拦下（`preventDefault`，弹层的 cancel 与 `keys/` 的 `escape`
   * 命令都收不到）。触发元素自己就是「按 Esc 退出」的东西时（协作图的全屏按钮），把那个动作传进来：
   * 同一下 Esc 既关提示也执行它。其余提示保持「Esc 只关提示」（WCAG 1.4.13）。
   */
  onEscape?: () => void;
  children: ReactElement;
}

/** 元素里的文字是否被横向截断（省略号）。 */
export function clipped(el: Pick<HTMLElement, "scrollWidth" | "clientWidth"> | null): boolean {
  return el !== null && el.scrollWidth > el.clientWidth;
}

/**
 * Radix 在任何不是鼠标按下引起的聚焦上都开提示：触屏点按（浏览器补发的 mousedown 晚于 pointerup，
 * Radix 的「刚按下」标记已经清掉）、弹层打开时脚本挪焦点，都会冒气泡。只认键盘那种聚焦
 * （`:focus-visible`）：在它前面 `preventDefault()`，Radix 的处理就跳过（它的 `composeEventHandlers`
 * 先跑我们的、看 `defaultPrevented`）。
 */
function onlyVisibleFocus(event: FocusEvent<HTMLElement>) {
  if (!event.currentTarget.matches(":focus-visible")) event.preventDefault();
}

export function Hint({ label, keys, side = "bottom", whenClipped = false, onEscape, children }: HintProps) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  // 弹层是原生 `<dialog>` + `showModal()`（`shell/Dialog.tsx`），在浏览器的顶层（top layer）里：气泡挂在
  // body 上会被它整个盖住。触发元素在弹层里时，气泡挂进同一个 `<dialog>`。打开那一刻找一次。
  const [container, setContainer] = useState<HTMLElement | null>(null);
  const chords = keys === undefined ? [] : keys.split(" ").filter((k) => k !== "");
  const onOpenChange = (next: boolean) => {
    const el = trigger.current;
    if (next) setContainer(el?.closest("dialog") ?? null);
    if (whenClipped) setOpen(next && clipped(el));
  };
  // 只有 `whenClipped` 受控（开之前要量）；其余交给 Radix 自己管开关。受控时 Radix 的
  // useControllableState 拿「新值 vs 还没更新的 prop」比较，同一批里先开后关的「关」会被它吞掉、提示留着
  // （评审 P1-1 复测时在弹层初始焦点上撞到），所以不必要时不受控。
  const control = whenClipped ? { open } : {};
  return (
    <Tooltip.Root {...control} onOpenChange={onOpenChange}>
      <Tooltip.Trigger asChild ref={trigger} onFocus={onlyVisibleFocus}>
        {children}
      </Tooltip.Trigger>
      <Tooltip.Portal container={container}>
        <Tooltip.Content className="tooltip" side={side} sideOffset={6} collisionPadding={8} onEscapeKeyDown={onEscape}>
          <span className="tooltip-label">{label}</span>
          {chords.length > 0 ? (
            <span className="tooltip-keys">
              {chords.map((chord, i) => (
                <kbd key={i}>{chord}</kbd>
              ))}
            </span>
          ) : null}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

/** 手指按下之后这么久（ms）里补发的鼠标事件不算悬停。 */
const TOUCH_QUIET_MS = 1000;

/** `data-hint` 的元素（CodeMirror 这类自己造 DOM 的地方用它代替 `title`）。 */
function hintTarget(target: EventTarget | null): HTMLElement | null {
  return target instanceof Element ? target.closest<HTMLElement>("[data-hint]") : null;
}

/**
 * 不在 React 树里的提示（`pointerHint.ts`）：xterm 链接报的指针位置，以及页面里任何带 `data-hint`
 * 的元素（委托监听 `mouseover` / `focusin`，和 `Hint` 一样鼠标悬停、键盘聚焦都出）。用一个不接收
 * 指针的定位点当 Radix 的触发元素，气泡还是同一个 `.tooltip`。
 */
function HintHost() {
  const hint = useSyncExternalStore(pointerHints.subscribe, pointerHints.snapshot);

  useEffect(() => {
    // 触屏点按也会补发 mouseover / focusin：最近一次按下是手指的，这一阵子不出（同 `Hint` 不理触屏）。
    let touchedAt = -Infinity;
    const over = (event: Event) => {
      if (performance.now() - touchedAt < TOUCH_QUIET_MS) return;
      if (event.type === "focusin" && !(event.target instanceof Element && event.target.matches(":focus-visible"))) return;
      const el = hintTarget(event.target);
      const label = el?.dataset.hint;
      if (el === null || label === undefined || label === "") return;
      pointerHints.show(label, el.getBoundingClientRect());
    };
    const out = (event: Event) => {
      const from = hintTarget(event.target);
      const to = hintTarget((event as FocusEvent | MouseEvent).relatedTarget);
      if (from !== null && from !== to) pointerHints.hide();
    };
    const down = (event: PointerEvent) => {
      if (event.pointerType === "touch") touchedAt = performance.now();
      pointerHints.hide();
    };
    document.addEventListener("mouseover", over);
    document.addEventListener("mouseout", out);
    document.addEventListener("focusin", over);
    document.addEventListener("focusout", out);
    document.addEventListener("pointerdown", down, true);
    return () => {
      document.removeEventListener("mouseover", over);
      document.removeEventListener("mouseout", out);
      document.removeEventListener("focusin", over);
      document.removeEventListener("focusout", out);
      document.removeEventListener("pointerdown", down, true);
      pointerHints.hide();
    };
  }, []);

  const rect = hint?.rect;
  return (
    <Tooltip.Root open={hint !== null} onOpenChange={(open) => (open ? undefined : pointerHints.hide())}>
      <Tooltip.Trigger asChild>
        <span
          className="hint-anchor"
          aria-hidden="true"
          style={rect === undefined ? undefined : { left: rect.x, top: rect.y, width: rect.width, height: rect.height }}
        />
      </Tooltip.Trigger>
      <Tooltip.Portal>
        {/* 定位点会跟着换（从一个链接移到下一个），每帧重算位置；只在开着时跑。 */}
        <Tooltip.Content className="tooltip" side="bottom" sideOffset={6} collisionPadding={8} updatePositionStrategy="always">
          <span className="tooltip-label">{hint?.label}</span>
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
