// 写入合批（PLAN §4.23）：WS 推来的字节先攒着，每一帧画面只 `write` 一次。
//
// TUI 重绘一屏会拆成很多段送到，逐段写就会画出半屏的中间状态。程序用同步输出
// （`ESC[?2026h` … `ESC[?2026l`）括起一次重绘时，等到结束标记再写；标记一直不来就在
// `SYNC_HOLD_MS` 之后照写，不让画面卡住。
//
// 纯逻辑：定时器由调用方给（浏览器里是 `requestAnimationFrame` / `setTimeout`），`web-test` 用假的。

/** 等同步输出结束标记的最长时间。 */
export const SYNC_HOLD_MS = 500;
/** 攒到这么多就立刻写：后台标签页不跑 `requestAnimationFrame`，不能让它一直攒下去。 */
export const MAX_PENDING_BYTES = 1024 * 1024;

/** `ESC [ ? 2 0 2 6`，后面跟 `h`（开始）或 `l`（结束）。 */
const SYNC_PREFIX = [0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36];
const SYNC_BEGIN = 0x68;
const SYNC_END = 0x6c;

export interface BatchTimers {
  /** 下一帧画面之前调用一次；返回取消函数。 */
  frame(callback: () => void): () => void;
  /** `ms` 毫秒后调用一次；返回取消函数。 */
  timeout(callback: () => void, ms: number): () => void;
}

export class WriteBatcher {
  private readonly write: (data: Uint8Array) => void;
  private readonly timers: BatchTimers;
  private chunks: Uint8Array[] = [];
  private pending = 0;
  /** 上一段的末尾几个字节：同步标记可能正好被切在两段之间。 */
  private carry: number[] = [];
  private holding = false;
  private cancelFrame: (() => void) | null = null;
  private cancelHold: (() => void) | null = null;
  private disposed = false;

  constructor(write: (data: Uint8Array) => void, timers: BatchTimers) {
    this.write = write;
    this.timers = timers;
  }

  push(chunk: Uint8Array): void {
    if (this.disposed || chunk.length === 0) return;
    this.chunks.push(chunk);
    this.pending += chunk.length;
    this.track(chunk);
    if (this.pending >= MAX_PENDING_BYTES) {
      this.flush();
      return;
    }
    if (this.holding) {
      this.cancelFrame?.();
      this.cancelFrame = null;
      this.cancelHold ??= this.timers.timeout(() => {
        this.cancelHold = null;
        // 结束标记没来：放弃这一次同步，后面的照常按帧写。
        this.holding = false;
        this.flush();
      }, SYNC_HOLD_MS);
      return;
    }
    this.cancelHold?.();
    this.cancelHold = null;
    this.cancelFrame ??= this.timers.frame(() => {
      this.cancelFrame = null;
      this.flush();
    });
  }

  /** 把攒着的字节一次写出去（没有就什么都不做）。 */
  flush(): void {
    this.cancelFrame?.();
    this.cancelFrame = null;
    this.cancelHold?.();
    this.cancelHold = null;
    if (this.disposed || this.chunks.length === 0) return;
    const data = concat(this.chunks, this.pending);
    this.chunks = [];
    this.pending = 0;
    this.write(data);
  }

  /** 丢掉攒着的字节并停掉定时器；之后的 `push` 不再起作用。 */
  dispose(): void {
    this.disposed = true;
    this.cancelFrame?.();
    this.cancelFrame = null;
    this.cancelHold?.();
    this.cancelHold = null;
    this.chunks = [];
    this.pending = 0;
  }

  /** 看这一段里最后一个同步标记是开始还是结束。 */
  private track(chunk: Uint8Array): void {
    const carried = this.carry.length;
    // 下标都在范围内（循环只走到 `total`）；`?? 0` 只是给类型检查的。
    const at = (index: number): number => (index < carried ? this.carry[index] : chunk[index - carried]) ?? 0;
    const total = carried + chunk.length;
    for (let start = 0; start + SYNC_PREFIX.length < total; start += 1) {
      if (at(start) !== SYNC_PREFIX[0]) continue;
      let matched = true;
      for (let offset = 1; offset < SYNC_PREFIX.length; offset += 1) {
        if (at(start + offset) !== SYNC_PREFIX[offset]) {
          matched = false;
          break;
        }
      }
      if (!matched) continue;
      const final = at(start + SYNC_PREFIX.length);
      if (final === SYNC_BEGIN) this.holding = true;
      else if (final === SYNC_END) this.holding = false;
    }
    const keep = Math.min(SYNC_PREFIX.length, total);
    const tail: number[] = [];
    for (let index = total - keep; index < total; index += 1) tail.push(at(index));
    this.carry = tail;
  }
}

// RIS：整个终端复位（画面、回滚区、模式），等于一个新建的终端，但不重建 xterm。
export const RESET = "\x1bc";
const encoder = new TextEncoder();
// 清屏和新画面放进同一段同步输出（xterm 6 支持 `?2026`）：中间那一帧不会被画出来。
const REPLACE_BEGIN = encoder.encode(`${RESET}\x1b[?2026h`);
const REPLACE_END = encoder.encode("\x1b[?2026l");

/** 换到另一个终端后，新连接的第一批字节：复位终端再画，整段一次写入（PLAN §4.23 第 11 条）。 */
export function replacing(data: Uint8Array): Uint8Array {
  const out = new Uint8Array(REPLACE_BEGIN.length + data.length + REPLACE_END.length);
  out.set(REPLACE_BEGIN, 0);
  out.set(data, REPLACE_BEGIN.length);
  out.set(REPLACE_END, REPLACE_BEGIN.length + data.length);
  return out;
}

function concat(chunks: Uint8Array[], total: number): Uint8Array {
  const [only] = chunks;
  if (only !== undefined && chunks.length === 1) return only;
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}
