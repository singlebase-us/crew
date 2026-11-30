// 带修饰键的回车（Shift+Enter 等）怎么编码：和 hc 自己的按键编码一致（`hc keys <t> shift+enter`，
// herdr 窗口同一套），由终端里程序当前的键盘模式决定。实测 hc 0.1.21（报告 report-3.md 追加 11）：
//
// - 程序开了 kitty 键盘协议（`CSI > flags u` 等）：`CSI 13 ; <修饰> u`，Shift+Enter = `ESC [ 13 ; 2 u`；
// - 没开：xterm modifyOtherKeys 的写法 `CSI 27 ; <修饰> ; 13 ~`；只按 Alt 时是 `ESC CR`，
//   程序开了 modifyOtherKeys（`CSI > 4 ; n m`，n > 0）时 Alt 也走 `CSI 27 ; 3 ; 13 ~`。
//
// xterm.js 6 不实现 kitty 键盘协议，带修饰的回车一律发 `\r`，程序分不出「换行」和「提交」。
// 程序的模式由 hc 转给页面：attach 时先发一次当前值（`CSI = flags ; 1 u`），之后程序发的
// push / pop / set（以及 modifyOtherKeys）原样转过来；页面跟着记（[`KeyboardMode`]）。纯函数模块，`web-test` 用 node 跑。

/** kitty 键盘协议栈的深度上限；协议规定实现自定，满了丢最老的一层。 */
const STACK_LIMIT = 16;

/**
 * 终端里程序的 kitty 键盘模式（progressive enhancement 的标志位），按协议的 set / push / pop 记。
 * 主屏和备用屏各一栈的细节不跟：hc 每次 attach 都会给出当前值。
 */
export class KeyboardMode {
  private stack: number[] = [];
  flags = 0;
  /** xterm 的 modifyOtherKeys 级别（`CSI > 4 ; n m`；`CSI > 4 m` 回到 0）。 */
  otherKeys = 0;

  /** `CSI = flags ; mode u`：mode 1 覆盖、2 置位、3 清位；省略 mode 当 1。 */
  set(flags: number, mode: number): void {
    if (mode === 2) this.flags |= flags;
    else if (mode === 3) this.flags &= ~flags;
    else this.flags = flags;
  }

  /** `CSI > flags u`：当前值压栈，换成 `flags`。 */
  push(flags: number): void {
    this.stack.push(this.flags);
    if (this.stack.length > STACK_LIMIT) this.stack.shift();
    this.flags = flags;
  }

  /** `CSI < n u`：弹 n 层（省略当 1）；弹空了回到 0。 */
  pop(count: number): void {
    for (let i = 0; i < Math.max(1, count); i += 1) {
      this.flags = this.stack.pop() ?? 0;
    }
  }

  /** 换了终端或 RIS：回到没开协议的状态。 */
  reset(): void {
    this.stack = [];
    this.flags = 0;
    this.otherKeys = 0;
  }
}

/** xterm 的 CSI 参数（`(number | number[])[]`）取第 `at` 个整数，缺省或子参数时用 `fallback`。 */
export function csiParam(params: readonly (number | number[])[], at: number, fallback: number): number {
  const value = params[at];
  return typeof value === "number" && value > 0 ? value : fallback;
}

/** 判断按键要用到的那几个字段（`KeyboardEvent` 的子集，测试里直接造）。 */
export interface EnterKey {
  key: string;
  shiftKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  isComposing?: boolean;
}

/**
 * 带 Shift / Alt / Ctrl 的回车要发的字节；不是这种键（没修饰的回车、Cmd/Win+回车、输入法组字中、
 * 别的键）返回 `null`，交回 xterm 照常处理。`mode` 是终端里程序当前的键盘模式。
 */
export function modifiedEnter(event: EnterKey, mode: Pick<KeyboardMode, "flags" | "otherKeys">): string | null {
  if (event.key !== "Enter" || event.isComposing === true || event.metaKey) return null;
  const bits = (event.shiftKey ? 1 : 0) | (event.altKey ? 2 : 0) | (event.ctrlKey ? 4 : 0);
  if (bits === 0) return null;
  const modifier = 1 + bits;
  if (mode.flags !== 0) return `\x1b[13;${modifier}u`;
  if (bits === 2 && mode.otherKeys === 0) return "\x1b\r";
  return `\x1b[27;${modifier};13~`;
}
