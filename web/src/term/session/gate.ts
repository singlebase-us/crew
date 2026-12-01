// 握手闸门（PLAN §4.26 失败模式「同时恢复多个面板」）：同一时刻只放一个握手，上一个 open 或失败后再放
// 下一个；排队的里面等着拿焦点的先放。serve 在主线程上同步 attach，一下子发 8 个握手会挡住
// `/api/instances`。
//
// 上限（WK2 阶段 B 架构评审 R2）：一个握手 `timeoutMs` 内没有结果（serve 卡在一个慢 attach 上），闸门就
// 交给下一个，不再等它；它自己照旧等自己的结果（不报错，界面上停在 `connecting`），之后 open 或失败都
// 不再影响闸门。计时器注入，单测用假计时器（`gate.test.ts`）。

export interface GateTimers {
  set(callback: () => void, ms: number): number;
  clear(handle: number): void;
}

export const HANDSHAKE_TIMEOUT_MS = 3000;

export class HandshakeGate<S> {
  private holder: S | null = null;
  private timer: number | null = null;
  private waiting: S[] = [];

  /** 轮到它了：去连（连不上——没挂载、停放、已结束——就什么都不做，闸门接着往下给）。 */
  private readonly resume: (session: S) => void;
  /** 等着拿焦点：排队时排在前面。 */
  private readonly eager: (session: S) => boolean;
  /** 已经结束的会话不再占着闸门。 */
  private readonly ended: (session: S) => boolean;
  private readonly timers: GateTimers;
  private readonly timeoutMs: number;

  // 不用构造函数参数属性：`make web-test` 用 node 的 strip-only 模式直接跑，不支持那种写法。
  constructor(
    resume: (session: S) => void,
    eager: (session: S) => boolean,
    ended: (session: S) => boolean,
    timers: GateTimers,
    timeoutMs = HANDSHAKE_TIMEOUT_MS,
  ) {
    this.resume = resume;
    this.eager = eager;
    this.ended = ended;
    this.timers = timers;
    this.timeoutMs = timeoutMs;
  }

  /** 拿闸门：拿到就去连；拿不到就排队，返回 `false`。 */
  claim(session: S): boolean {
    if (this.holder === null || this.holder === session || this.ended(this.holder)) {
      this.take(session);
      return true;
    }
    if (!this.waiting.includes(session)) this.waiting.push(session);
    return false;
  }

  /** 握手有结果了（open、失败、被丢掉）：是闸门主人就交给下一个；超时后才回来的不算。 */
  done(session: S): void {
    if (this.holder !== session) return;
    this.pass();
  }

  /** 会话结束：从队里拿掉，拿着闸门就交出去。 */
  forget(session: S): void {
    this.waiting = this.waiting.filter((entry) => entry !== session);
    this.done(session);
  }

  /** 现在拿着闸门的会话（单测用）。 */
  get current(): S | null {
    return this.holder;
  }

  private take(session: S): void {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.holder = session;
    this.waiting = this.waiting.filter((entry) => entry !== session);
    this.timer = this.timers.set(() => {
      this.timer = null;
      if (this.holder === session) this.pass();
    }, this.timeoutMs);
  }

  private pass(): void {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
    this.holder = null;
    while (this.holder === null && this.waiting.length > 0) {
      const next = this.waiting.find((entry) => this.eager(entry)) ?? this.waiting[0];
      if (next === undefined) return;
      this.waiting = this.waiting.filter((entry) => entry !== next);
      // 它连得上就会再来 `claim`、拿走闸门；连不上就接着给下一个。
      this.resume(next);
    }
  }
}
