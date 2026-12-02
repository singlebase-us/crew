# ADR 0002：`crew serve` 把碰 hc 的请求挪出主循环，hc 调用一律带期限

- 状态：已接受（2026-12-02，用户选择「A–E 全做」，本条是其中的 A）；同日补充决定 2a 与写队列上限（架构评审 `crew-rs-work/reports/2026-12-02-architect-review-serve-concurrency.md` 的 R1、R3，Commander 同意）
- 范围：`crew serve` 的请求分发（PLAN §4.6「请求在单线程里逐个处理」改写）、`src/hc/` 调用 hc 的全部路径（CLI 调用、`hc connect` 握手）、假 hc
- 关联：DESIGN 第 13 条（只绑 127.0.0.1、校验不变）、第 14 条；PLAN §4.6、§4.23 第 10 条、§4.26 WB3（本条取代它）、§4.27（本条的落地与验收）
- 依据：`crew-rs-work/reports/2026-12-02-senior-be-herdr-compare.md` §3.1（实测）、`crew-rs-work/reports/2026-12-02-architect-herdr-compare.md`「总体结论」（排序第 1）

## 背景

`Server::run` 用一个 `for request in incoming_requests()` 按顺序处理所有请求（`src/serve/mod.rs:169-186`）。WebSocket 也在这个循环里同步 attach，完成后才交给泵线程（`src/serve/term.rs` 的 `terminal_stream`）。调用 hc 的 CLI 统一走 `invoke_output` → `Command::output()`，**没有期限**（`src/hc/invoke.rs:209-219`）；attach 握手里读 hello、读 attach 回复也都没有期限（`src/hc/stream.rs`）。另外，`/api/instances` 在调 hc 的整个过程中都持有 label 缓存和 shell 缓存两把锁（`src/serve/mod.rs:360-362`）。

高级后端实测（隔离 core 用 SIGSTOP 暂停）：`/api/instances` 卡住以后，本身不碰 hc 的 `/api/staff` 也 10 秒拿不到响应，客户端放弃之后服务端仍一直等。WSL 冷启动、core 重启、发行版刚被唤醒时，都会出现「core 暂时不应答」，整个网页一起没有响应，而且不会自己恢复。

## 决定

1. **主循环只做三件事**：鉴权（`serve::guard`，不变）、静态资源、分发。请求分成三类，各走各的路：
   - **读请求**（`GET`，静态资源以外）：交给固定大小的读线程池（4 个线程，有界队列 64 个；队列满时回 503，hint 写「crew serve is busy; retry in a moment」）。
   - **写请求**（`POST` / `PUT` / `DELETE`）：交给**唯一一个**写线程，按到达顺序逐个执行。写之间的先后关系和今天一样（招聘、删除、改档案、结束终端、起 shell 都不会并发），只是不再挡读请求。写队列同样有界（64），满了回 503（同读队列的 hint）：正常用法下排不满，但不让写请求无限堆积（补充，2026-12-02）。
   - **WebSocket**：每条连接一个线程，**attach 也在这个线程里做**。握手失败仍然回带 hint 的 HTTP 错误、成功才回 101（§4.23 第 10 条的约定不变），只是不在主循环里等。
2. **所有 hc CLI 调用都带 5 秒期限**：`invoke_output` 本身改成带期限的实现（`HC_CALL_DEADLINE = 5 s`），不再保留没有期限的版本，所以不需要再加一条「禁止无期限调用」的架构规则。超时就结束子进程，返回 `Error::external`，message 为 `hc did not answer within 5 s (hc <子命令>)`，hint 为 `check that the hc core is running (hc server status) and retry; if WSL is starting, wait a few seconds`。CLI 也一样：超时 exit 3 带 hint；serve 照现有映射回 502。
2a. **会起东西的调用另算**（补充，2026-12-02）：`hc run --bg`（`crew dispatch`、`crew revive`、网页新开 shell）和原生 Windows 的 `terminal.run`，超时时**结果是不确定的**——core 可能已经把终端起来了，只是回复慢；crew 结束的只是 `hc` 客户端，终端照样在跑。所以：
   - 期限放宽到 30 秒（`RUN_DEADLINE`）：启动本来就比查询慢，误判越少越好。在 serve 里它跑在写线程上，最多挡后面的写请求 30 秒；
   - 超时的 message 照旧（`hc did not answer within 30 s (hc run)`、`(hc connect, terminal.run)`），hint **不说重试**，改为 `the terminal may have started anyway; check crew brief (or hc ls) before retrying`；
   - crew 不自动重试，也不在超时后替用户去查、去结束：查到的「多出来的终端」可能是 core 恢复后正常起来的那个，判断交给看得到全局的人。
   只读查询（`ls`、`get`、`read`）和可以重复的写（`kill`、`label`）仍然是决定 2 的 5 秒加原 hint。依据：herdr-app 也是同样的判断（`src/window.rs` 的 `run_following_folder`：「The holder's timeout may still create a terminal, so never retry that ambiguous outcome」）。
3. **`hc connect` 握手带 10 秒期限**（`ATTACH_DEADLINE = 10 s`）：从起子进程到收到 attach 回复，包括 hello 往返；原生 Windows 的 `terminal.run`（`src/hc/connect.rs`）同样适用。超时就结束子进程，回 502，hint 同上。泵线程里正常的数据流不加期限（那由 §4.23 的 ping / pong 看门狗管）。
4. **缓存锁不跨 hc 调用**：label 缓存和 shell 缓存采用「锁内取快照 → 锁外调 hc → 锁内合并」的方式，不在持锁时调用 hc。这样两个并发的读请求不会因为一个卡在 hc 上而互相等待。
5. **退出**：`--exit-on-stdin-close` 读到 EOF 后，主循环不再接新请求，最多等 `STOP_GRACE` 让在途的读、写请求完成，然后退出（今天是只等「当前那一个」请求）。WebSocket 线程照旧随进程结束。
6. **测试不新增 `CREW_*` 变量**：期限在库里是常量，单测直接调带 deadline 参数的内部函数，用短期限测；集成测试接受真实的 5 秒等待（只有两条）。理由：新增 `CREW_*` 变量会改变网页 shell 包装命令里 unset 的清单，进而改变 argv，旧 shell 就会失认（`crew-rs-work/reports/2026-12-01-architect-review-v4.md` R1）。
7. **假 hc 加挂起开关** `FAKE_HC_HANG_ON=<键>`，键的写法与 `FAKE_HC_EXIT_ON` 相同（`ls`、`ls-shell`、`get`、`kill`、`run`，以及 `connect` 模式下的 `hello`、`attach`）。命中时睡 600 秒，不输出任何东西。

**放弃了什么**：请求之间不再严格串行（只有写与写之间仍然串行）；serve 多了 5 个常驻线程。tiny_http 的 `Request` 是 `Send`，不需要换 HTTP 库，也不需要异步运行时（AGENTS.md：主 crate 不引入 tokio）。

## 备选与不选的理由

| 备选 | 不选的理由 |
|---|---|
| 什么都不改 | core 一卡住整个网页就不可用，而且不会自己恢复（实测） |
| 只加期限、仍然单线程 | 卡住的时间有了上限（最多几个 5 秒），但期间所有请求都要排队；页面每 3 秒轮询一次在岗列表、每格还要读目录，排队会越堆越长 |
| 只把 attach 挪出主循环（原 WB3） | 解决不了 `hc ls` 卡住；实测卡住的正是 `/api/instances` |
| 每个请求一个线程，不设上限 | core 卡住时，轮询加上每格读目录会不断新开线程，最多能堆到几十个线程，每个等 5 秒；有界线程池加队列能给出确定的上限 |
| 读写都进同一个线程池、可以并发 | 写路径（招聘、删除、改档案）今天隐含串行的前提，并发要逐个重新论证锁的范围；收益很小（写很少），风险大 |
| 换异步 HTTP 栈（hyper + tokio） | 违反「主 crate 不引入异步运行时」的依赖约束 |
| 期限做成可配置（环境变量或 config.toml） | 新增 `CREW_*` 变量会改变网页 shell 的 argv（见决定第 6 条）；也说不出用户要调它的场景 |

## 后果

- core 卡住时：不碰 hc 的接口（员工列表、档案、记忆、设置、静态资源）照常响应；碰 hc 的接口最多 5 秒（attach 最多 10 秒）就回 502 并带 hint。前端照现有逻辑显示错误：轮询失败保留上一次数据并显示错误，终端走 §4.23 的重试；core 恢复后自动恢复。
- 极慢但能完成的 hc 调用（超过 5 秒）会被当成失败。目前没有已知的合法情形；如果以后出现，加一个专用的长期限函数，不放宽通用期限。
- 失败模式：
  - 读线程池全部卡在 hc 上：最多 4 × 5 秒后释放，期间新的读请求排队，队列满了回 503；
  - 写线程卡在 hc 上：后面的写请求最多多等 5 秒；卡在会起东西的调用上（决定 2a）最多 30 秒；
  - 期限到了而子进程结束不掉：记一行 stderr，不阻塞调用方（只调用 `kill`，不再 `wait` 下去）。
- 回滚：这些改动只在 `src/serve/mod.rs` 的分发、`src/hc/invoke.rs` / `stream.rs` / `connect.rs` 的期限、假 hc 的开关里，没有数据格式和接口形状的变化，回退提交即可。

## 验证

| 决定 | 验证 |
|---|---|
| 1 读请求不被卡住的 hc 挡住 | 集成测试（短名）`hung_hc_ls_does_not_block_other_requests`：`FAKE_HC_HANG_ON=ls`，先发 `/api/instances`，随后的 `/api/staff` 在 1 秒内回 200 |
| 1 写请求仍按顺序 | `writes_run_one_at_a_time_in_arrival_order`：两个写请求，假 hc 的调用日志顺序与到达顺序一致，且没有交叠 |
| 1 WebSocket 的 attach 不挡别的请求 | `hung_attach_does_not_block_other_requests`：`FAKE_HC_HANG_ON=attach` 时，另一条 REST 请求照常 200 |
| 1 队列满时回 503 | `full_read_queue_is_503_with_hint`（单测：线程池与队列的纯逻辑） |
| 2 CLI 调用 5 秒期限 | 单测 `invoke_gives_up_after_the_deadline_and_kills_the_child`（200 ms 期限，进程确实已结束）；集成测试 `instances_time_out_with_502_and_hint`（真实 5 秒）；CLI 的 `brief_times_out_with_exit_3_and_hint` |
| 2a 会起东西的调用 30 秒，超时不叫人重试 | 单测（短名）`run_timeout_says_the_terminal_may_have_started`（短期限，假 hc 挂在 `run` 上，断言 message 与 hint 全文，hint 里没有 `retry;`）、`connect_run_timeout_says_the_terminal_may_have_started`（Windows 的 `terminal.run`，同样断言）；`RUN_DEADLINE` 只用在 `hc run` 与 `terminal.run` 两处（`git grep -n RUN_DEADLINE -- src/` 只出现在 `src/hc/`） |
| 1 写队列满了回 503 | `full_write_queue_is_503_with_hint`（同读队列那条，换成写线程） |
| 3 握手 10 秒期限 | 单测 `attach_handshake_gives_up_after_the_deadline`、`connect_run_gives_up_after_the_deadline`（短期限、假 hc 挂在 hello / attach） |
| 4 缓存锁不跨 hc 调用 | `concurrent_instances_polls_do_not_wait_on_each_other`：第一次轮询挂在 `get` 上时，第二次轮询的 `ls` 照常执行（假 hc 日志里看得到） |
| 5 退出时等在途请求 | `stdin_eof_waits_for_in_flight_requests_then_exits` |
| 6 没有新增 `CREW_*` 变量 | `arch_tests::crew_env_literals_are_listed` 不变；`hc::tests::shell_argv_is_exact` 的期望值不变 |
| 整体 | 用真实 hc 复现高级后端的 exp8（隔离 core 加 SIGSTOP）：`/api/staff` 不受影响，`/api/instances` 5 秒左右回 502；`SIGCONT` 之后下一次轮询恢复 200 |
