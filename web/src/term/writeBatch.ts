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
// 清屏和新画面放进同一段同步输出（xterm 6 支持 `?2026`）：中间那几帧不会被画出来。
const REPLACE_BEGIN = encoder.encode(`${RESET}\x1b[?2026h`);
const SYNC_ON = encoder.encode("\x1b[?2026h");
const SYNC_OFF = encoder.encode("\x1b[?2026l");

/** 重放停下这么久（没有新字节到达）就算画完了，结束同步输出、把新画面一次画出来。 */
export const REPLAY_QUIET_MS = 60;
/**
 * 最多包这么久：程序一直在输出时重放和实时输出分不开，到点就放手。比 xterm 自己的同步输出超时（1 秒）短，
 * 由我们结束、不靠它兜底。
 */
export const REPLAY_MAX_MS = 800;

/**
 * 会让 xterm 结束同步输出的序列：RIS（`ESC c`）、DECSTR（`ESC [ ! p`，软复位把私有模式全清掉）、
 * `ESC [ ? 2026 l`。hc attach 的重放就以 `CAN ESC[!p ESC[?2026l …` 开头（实测 hc 0.1.22）。
 */
const SYNC_BREAKERS: readonly number[][] = [
  [0x1b, 0x63],
  [0x1b, 0x5b, 0x21, 0x70],
  [0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x6c],
];
const BREAKER_MAX = Math.max(...SYNC_BREAKERS.map((b) => b.length));

/**
 * `data` 里最后一个会结束同步输出的序列在哪儿结束（`data` 内的下标，序列之后的第一个字节）；没有时为 `-1`。
 * `carry` 是上一段的末尾几个字节：序列可能被切在两段之间，只算结束在 `data` 里的。
 */
export function lastSyncBreak(data: Uint8Array, carry: readonly number[] = []): number {
  const at = (index: number): number => (index < carry.length ? carry[index] : data[index - carry.length]) ?? -1;
  const total = carry.length + data.length;
  let last = -1;
  for (let start = 0; start < total; start += 1) {
    if (at(start) !== 0x1b) continue;
    for (const breaker of SYNC_BREAKERS) {
      const end = start + breaker.length;
      if (end > total || end <= carry.length) continue;
      if (breaker.every((byte, offset) => at(start + offset) === byte)) last = Math.max(last, end - carry.length);
    }
  }
  return last;
}

/**
 * 换一条新连接时，把 hc 的整段重放包在一次同步输出里（PLAN §4.23 第 11 条）：先复位、开同步，重放里
 * 的复位前导会把同步关掉，就在它后面再开一次；字节停止到达 `REPLAY_QUIET_MS`（或满 `REPLAY_MAX_MS`）才关。
 * 「停止到达」按收到的每一段算（`arrived`），不按合批写入算：合批要等下一帧，帧慢的时候会误判成停了。
 * 关之前先把还攒在合批里的字节写进去（`flushPending`），否则它们会在同步之外再画一帧。
 * 这期间 xterm 不重画，屏上一直是换之前的画面，然后一帧换成新画面。
 *
 * 只包第一批不够：重放常常分好几帧送到（外壳、IPC 一段段转），后面几批会把「清了屏、只画了一半历史」的
 * 中间状态画出来（逐帧截图实测）。
 */
export class ReplayHold {
  private readonly write: (data: Uint8Array, done?: () => void) => void;
  private readonly timers: BatchTimers;
  private readonly now: () => number;
  private readonly flushPending: () => void;
  private phase: "first" | "holding" | "open" = "first";
  private startedAt = 0;
  private carry: number[] = [];
  private cancelQuiet: (() => void) | null = null;

  constructor(
    write: (data: Uint8Array, done?: () => void) => void,
    timers: BatchTimers,
    now: () => number,
    flushPending: () => void = () => {},
  ) {
    this.write = write;
    this.timers = timers;
    this.now = now;
    this.flushPending = flushPending;
  }

  /** 连接上又到了一段字节（还没写进 xterm）：还在包着的话，重新开始等「停下」。 */
  arrived(): void {
    if (this.phase === "open") return;
    if (this.phase === "first") this.startedAt = this.now();
    this.armQuiet();
  }

  /** 还在包着（还没把新画面放出来）。 */
  get holding(): boolean {
    return this.phase !== "open";
  }

  push(data: Uint8Array, done?: () => void): void {
    if (this.phase === "open") {
      this.write(data, done);
      return;
    }
    const resynced = resync(data, this.carry);
    this.carry = tail(this.carry, data);
    if (this.phase === "first") {
      this.phase = "holding";
      this.write(concat([REPLACE_BEGIN, resynced], REPLACE_BEGIN.length + resynced.length), done);
    } else {
      this.write(resynced, done);
    }
    if (this.now() - this.startedAt >= REPLAY_MAX_MS) {
      this.finish();
      return;
    }
    if (this.cancelQuiet === null) this.armQuiet();
  }

  private armQuiet(): void {
    this.cancelQuiet?.();
    this.cancelQuiet = this.timers.timeout(() => {
      this.cancelQuiet = null;
      this.flushPending();
      this.finish();
    }, REPLAY_QUIET_MS);
  }

  /** 结束同步输出，把攒着的新画面画出来（连接断了、重放停了、到点了）。 */
  finish(): void {
    this.cancelQuiet?.();
    this.cancelQuiet = null;
    if (this.phase !== "holding") {
      this.phase = "open";
      return;
    }
    this.phase = "open";
    this.write(SYNC_OFF);
  }
}

/** `data` 里最后一个结束同步输出的序列之后，再开一次同步输出。 */
function resync(data: Uint8Array, carry: readonly number[]): Uint8Array {
  const cut = lastSyncBreak(data, carry);
  if (cut < 0) return data;
  const out = new Uint8Array(data.length + SYNC_ON.length);
  out.set(data.subarray(0, cut), 0);
  out.set(SYNC_ON, cut);
  out.set(data.subarray(cut), cut + SYNC_ON.length);
  return out;
}

/** 上一段末尾留几个字节，接到下一段前面找被切开的序列。 */
function tail(carry: readonly number[], data: Uint8Array): number[] {
  const joined = [...carry, ...data.subarray(Math.max(0, data.length - BREAKER_MAX))];
  return joined.slice(Math.max(0, joined.length - (BREAKER_MAX - 1)));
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
