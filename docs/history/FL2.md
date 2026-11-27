> PLAN §4.17 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.17。

### 4.17 FL2：`/api/flow/activity`（读 agent 会话文件）

DESIGN 第 20 条。只读、不取正文、不写文件；会话文件读到哪只存在 `crew serve` 进程内存里。

分工：senior-be 做后端（`src/agent/transcript/`、`src/flow.rs` 的 activity、路由）；fe-dev 在 `useFlow.ts` 接上，ui-designer 补连线和日志的视觉，senior-fe 评审。依赖 FL1a 的 `flow::node_set` 和 `LabelCache`（`src/flow.rs`）；`src/agent/transcript/` 的解析与测试不依赖 FL1，可以先做。

#### 接口

`GET /api/flow/activity`，无参数。和其他接口一样先过 `serve::guard`。

- 节点集合用 `flow::node_set`，和 `/api/flow/graph` 同一个函数（§4.16），地址可以直接对上。
- 这里不重复节点的终端字段和 profile 字段，只给出会话解析的结果。
- 每次返回完整快照，不做增量协议。前端每次整体替换，比做 diff 简单；快照大小有上限，见「性能上限」。

```json
{
  "generated_ms": 1764036000000,
  "sessions": [
    {"address": "t14m", "agent": "pi", "model": "claude-opus-5-5",
     "session": {"match": "exact", "by": "label", "file": "/home/u/.pi/agent/sessions/--home-u-proj--/2026-11-25T01-58-10-892Z_01a2….jsonl"},
     "parse": {"status": "ok", "format": "pi session v3", "read_bytes": 183204, "skipped_bytes": 0}},
    {"address": "t12j", "agent": "pi", "model": "claude-opus-5-5",
     "session": {"match": "guess", "by": "cwd", "file": "/home/u/.pi/agent/sessions/--home-u-crew-rs--/….jsonl"},
     "parse": {"status": "format_changed", "format": "pi session v4",
               "missing": ["message.content[].arguments.command"], "bad_rows": 12, "rows": 40}},
    {"address": "t15a", "agent": "codex", "model": null,
     "session": {"match": "none", "by": null, "file": null},
     "parse": {"status": "not_located", "hint": "this instance has no crew.session label, and 2 codex sessions are in the same directory; none is guessed"}}
  ],
  "edges": [
    {"from": "t12j", "to": "t14m", "count": 3, "last_ms": 1764035990000, "seen_by": "sender"}
  ],
  "activity": [
    {"address": "t14m", "ts_ms": 1764035995000, "kind": "tool", "tool": "edit", "hint": "DESIGN.md", "repeat": 3},
    {"address": "t14m", "ts_ms": 1764035999000, "kind": "send", "to": "t12j", "to_address": "t12j"},
    {"address": "t14m", "ts_ms": 1764035000000, "kind": "recv", "from": "t12j"}
  ]
}
```

**`sessions`**：每个节点一条。

- `agent` 是 hc 检测到的 agent 名。
- `model` 是会话里最后一次出现的模型，读不出时为 `null`。各 agent 的取法：
  - pi：`model_change.modelId`，或 assistant 的 `message.model`；
  - claude：assistant 的 `message.model`；
  - codex：`turn_context.payload.model`。

  前端显示模型时优先用这里的值，为 `null` 时退回 graph 的 profile 配置模型。
- `session.match`：`exact`、`guess`（界面标 `≈`）或 `none`。`by`：`label`、`codex_window`（cwd 加创建时间窗内唯一）或 `cwd`。`file` 是绝对路径，只用于排障显示。
- `parse.status`：
  - `ok`；
  - `format_changed`：带 `format`、`missing`（最多 5 条字段路径）、`bad_rows`、`rows`；
  - `not_located`：带 `hint`；
  - `unsupported`：agent 不是 pi、claude、codex，例如组头是 zsh；
  - `error`：读文件出错，带 `error` 和 `hint`，例如权限不够。

  一个节点出错不影响其他节点，整个响应仍然返回 200。

**`edges`**：一个方向一条。

- `count` 是已读部分里的次数，`last_ms` 是最近一次的时间。
- **同一条消息不重复计数**：发送方会话的 `parse.status = ok` 时，只用发送方的 `send`（`seen_by: "sender"`）；否则用接收方的 `recv`（`seen_by: "receiver"`）。两端都读不出就没有这条边。
- 两端都是节点地址才成边。

**`activity`**：

- 按时间倒序，全局最多 200 条，每个节点最多 50 条。
- 同一节点**连续**出现的同一 `(kind, tool, hint)` 折叠成一条，用 `repeat` 计数，前端显示 `×N`。
- `send.to` 是命令里的原文（`t7`、终端名或 `machine/t7`）；`to_address` 是解析后的本机地址，解析不了为 `null`。远端地址一律为 `null`，判断同 `hc::is_remote_address`。
- `recv.from` 取 `<hc from="…">` 引号里的第一个词。实测有两种写法：`t4x` 和 `t7 demo-agent`。

**错误**：hc 调用失败时，和 `/api/flow/graph` 一样返回 502 和 `{"error","hint"}`。

**前端怎么用**（用户 2026-11-25 拍板）：

- 连线一律画出，实例在岗期间不消失。
- 按 `last_ms` 分三档：90 秒内高亮，10 分钟内正常，更早的淡化。档位常量在 `web/src/flow/model.ts`，取自 agent-flow 的 90 秒和 10 分钟。
- 线上只显示次数。连线说明里**明示「最近」**，例如「最近的消息次数（`crew serve` 启动以来，首次只读每个会话的尾部）」，因为重启后只从尾部重读（见「性能上限」），次数不是全量。
- `match = guess` 的节点在名字旁标 `≈`。
- `format_changed` 的节点照常画，旁边标「⚠ 格式已变化」，悬停时列出 `format` 和 `missing`。
- `not_located` 的节点标「未定位」。
- 收到 404（FL2 还没合并）时，不画连线和日志，图下方显示「消息连线未启用」。

#### 会话文件定位（本机 2026-11-25 实测：pi 会话格式 v3、claude 2.1.329、codex 0.169.0）

`<home>` = `crate::home`（unix `HOME`，原生 Windows `USERPROFILE`）。不支持 `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME`（与 §4.15 相同）。

| agent | 位置 | 文件里的 cwd | 按 ID 精确找 |
|---|---|---|---|
| pi | `<home>/.pi/agent/sessions/--<cwd 把 / 换成 ->--/<ISO 时间，: 和 . 换成 ->_<id>.jsonl`，例：`--home-u-crew-rs--/2026-11-25T01-58-10-892Z_01a2073a-….jsonl` | 第一行 `{"type":"session","version":3,"id":…,"cwd":…}` | `AgentKind::session_file`（`src/agent/session.rs:54`，`sessions/*/*_<id>.jsonl`） |
| claude | `<home>/.claude/projects/<cwd 把 / 和 . 换成 ->/<id>.jsonl`，例：`-home-u--cache-proj/<id>.jsonl` | 各行的 `cwd`（另有 `sessionId`、`version`） | 同上（`projects/*/<id>.jsonl`） |
| codex | `<home>/.codex/sessions/YYYY/MM/DD/rollout-YYYY-MM-DDTHH-MM-SS-<id>.jsonl` | 第一行 `session_meta` 的 `payload.cwd`（另有 `payload.id`、`cli_version`） | `codex::session_file`（`src/agent/codex.rs:125`） |

原生 Windows：同样的相对路径接在 `%USERPROFILE%` 下（`%USERPROFILE%\.pi\agent\sessions\…`、`%USERPROFILE%\.claude\projects\…`、`%USERPROFILE%\.codex\sessions\…`）。**未实测**：本机 `C:\Users\<u>` 下没有这三个目录；目录名里 `C:\` 怎么编码不知道，所以按 ID 找时用 `*` 匹配目录名（现有函数就是这样），按 cwd 猜时也不拼目录名，而是比较文件里记录的 cwd。

**定位顺序**（DESIGN 第 20 条）：

1. `hc get <addr> --json`（`hc::get_terminal`，与 graph 共用 `LabelCache`，终端存在期间不再调）里有 label `crew.session`，其次 argv 里的会话参数（`agent::session_from_argv`，`src/agent/session.rs:39`，与 `crew revive` 同一顺序）→ 按 ID 找文件，`match = exact, by = label`。
2. agent 是 codex 且没有 label → `codex::find_session(home, cwd, created_ms)`（`src/agent/codex.rs:147`，时间窗 [−5 s, +10 min]）。窗内唯一 → `exact, by = codex_window`；`find_session` 现在多个候选时取最早的，这里要区分「唯一」和「多个」，senior-be 给它加一个返回候选数的变体，`crew revive` 的行为不变。
3. 其余（RV 之前上岗、没有 `crew.session` 的员工，和 Commander 这类根）→ 在该 agent 的会话目录里找 mtime ≥ 终端 `created_ms − 5 s`、文件里的 cwd 等于终端 cwd 的文件。**恰好一个候选，且 `hc ls --json --all` 里该 cwd 下只有一个同 agent 的 live 终端**时采用，`guess, by = cwd`；否则 `none`。候选只按 mtime 过滤后才读文件头（每个文件最多读 64 KiB 找 cwd），目录列表本身不读内容。
4. 定位结果（含 `none`）按地址缓存；`none` 每 60 秒重试一次（终端刚起、会话文件还没写的情况）。

#### 各格式里要找的记录（最小样例，正文已删）

只解析下面列出的记录类型，其他类型跳过（不算格式变化）。重复副本必须忽略，否则一条消息会算两次。

**pi**（`message.role` 区分）：

```jsonl
{"type":"message","timestamp":"2026-11-25T02:00:00.000Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"toolCall","id":"…","name":"bash","arguments":{"command":"hc send t12j \"…\""}}]}}
{"type":"message","timestamp":"…","message":{"role":"user","content":[{"type":"text","text":"<hc from=\"t12j\">…</hc>"}]}}
{"type":"model_change","timestamp":"…","provider":"…","modelId":"claude-opus-5-5"}
```

- `hc send`：assistant 的 `toolCall`，`name = "bash"`，`arguments.command`。
- `<hc from=`：只认 `role = "user"` 的 `content[].text`。`role = "toolResult"` 里也会出现（`hc wait` / `hc read` 的输出），**不算**。
- 工具：每个 `toolCall` 一条，提示取 `arguments.path` 的文件名（read / write / edit），bash 取命令首行。

**claude**（`type` 区分）：

```jsonl
{"type":"assistant","timestamp":"…","cwd":"…","sessionId":"…","version":"2.1.329","message":{"model":"…","content":[{"type":"tool_use","id":"…","name":"Bash","input":{"command":"hc send t12j \"…\""}}]}}
{"type":"user","timestamp":"…","message":{"role":"user","content":"<hc from=\"t69\">…</hc>"}}
{"type":"attachment","timestamp":"…","attachment":{"type":"queued_command","prompt":"<hc from=\"t69\">…</hc>"}}
```

- `hc send`：`type = assistant` 的 `tool_use`，`name = "Bash"`，`input.command`。`api-request-blob`、`api-request` 和 `wireToolInputs` 里的副本**不算**。
- `<hc from=`：`type = user` 且 `message.content` 是字符串；agent 忙时进队列的消息只出现在 `type = attachment`、`attachment.type = queued_command` 的 `attachment.prompt`。`queue-operation` 和 `api-request-blob` 里的副本**不算**。
- 工具：`tool_use` 一条，提示取 `input.file_path` 的文件名（Read / Write / Edit），Bash 取命令首行。

**codex**（`type` + `payload.type` 区分）：

```jsonl
{"timestamp":"…","type":"session_meta","payload":{"id":"…","cwd":"…","cli_version":"0.169.0"}}
{"timestamp":"…","type":"turn_context","payload":{"model":"…"}}
{"timestamp":"…","type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"hc send t12j \\\"…\\\"\"}"}}
{"timestamp":"…","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<hc from=\"t4x\">…</hc>"}]}}
```

- `hc send`：`response_item` / `function_call`，`name = "exec_command"`，`arguments` 是 JSON **字符串**，再解析一次取 `cmd`。`custom_tool_call`（`apply_patch`）的 `input` 是补丁原文，里面出现的 `hc send` 字样**不算**。
- `<hc from=`：`response_item` / `message`，`role = "user"`，`content[].input_text`。`event_msg`、`compacted`、`function_call_output` 里的副本**不算**。
- 工具：`function_call` 一条（提示同 bash 取 `cmd` 首行）；`custom_tool_call` 的 `apply_patch` 只取补丁里 `*** Add|Update|Delete File: <path>` 行的文件名，补丁内容不进内存。

**`hc send` 目标解析**（`src/agent/transcript/mod.rs`，三种格式共用）：命令按 shell 规则切词（引号、反斜杠；`&&`、`;`、`|`、换行分段），每段里第一个词的文件名是 `hc`、第二个词是 `send` 的，跳过选项（`--force`、`--json`、`--wait` 不带值；`--if`、`--timeout` 带一个值，也接受 `--if=idle` 写法；以 `hc send --help` 为准），第一个位置参数就是目标。一条命令里有几次 `hc send` 就算几次。只解析工具调用的命令，不管它执行成功没有（失败的发送也会算一次，见风险）。

**提示（hint）规则**：文件类工具只取文件名（不要目录）；shell 类取命令第一行的前 48 个字符；命令含 `hc send` 时不记工具条目（只记 send）；其他工具没有提示。提示过 `secrets::scan`，命中就整条提示置空（不回显，也不报模式名，只标 `hint: null`）。消息、提示词、思考、工具输出的正文不进内存。

#### 性能上限与内存状态

- 前端只在 `#flow` 页、`document.visibilityState = "visible"` 时每 5 秒请求一次 `/api/flow/activity`；后端不起后台线程，只在请求时读。
- 每个会话文件在内存里记：路径、`(dev, ino)` 或 Windows 文件 ID、已读偏移、折叠后的计数和最近活动。**第一次**读只读尾部 2 MiB（从尾部 2 MiB 后的第一个换行开始），`skipped_bytes` 报跳过了多少；之后从偏移读到文件尾。
- 每个文件每次最多读 1 MiB，每次请求所有文件合计最多读 8 MiB；超过的文件这次只读到上限、下次接着读。一次追加超过 2 MiB 时（agent 刚大量输出）直接跳到尾部 2 MiB，跳过的计入 `skipped_bytes`。
- 最后一行没有换行（agent 正在写）不消费，偏移停在最后一个换行。文件变短或文件 ID 变了 → 当作新文件，重新读尾部。
- 内存上限：每个节点最多 50 条活动；终端从 `hc ls` 里消失就删掉它的全部状态。估算（未实测）：10 个节点、每 5 秒一次，平常每次只读几 KiB 新增内容，读文件的耗时远小于两次 `hc ls`；第一次打开页面最多读 `2 MiB × 节点数`。本机实测最大的会话文件：pi 7.6 MB、claude 26 MB、codex 35.7 MB，都只读尾部。
- 状态放在 `crew serve` 的 `Server` 里（`Mutex<flow::State>`；tiny_http 单线程逐个处理请求，锁只是为了保持 `&self` 签名）。**不写任何文件**（DESIGN 第 20 条）：进程重启后从尾部重新开始，连线次数会变少，这是有意的。

**格式变化的判定**：一次读取里能解析成 JSON 但缺必要字段（三种格式各自的 `type` / `timestamp`，以及上面列的字段路径）的行 ≥ 10 且占本次行数 ≥ 20%，或第一行（pi `session`、codex `session_meta`）的版本字段不在已知列表里且同时有缺字段的行 → `format_changed`。不是合法 JSON 的整行（不含最后半行）也算在 `bad_rows` 里。阈值和 agent-flow 的「≥ 10 行缺 `type` / `timestamp` / `message.model`」一致，再加比例防止长会话里零星的新记录类型误报。

#### 代码归属与依赖方向

```
src/agent/transcript/mod.rs    Event 类型、hc send 目标解析、提示规则、格式检查的计数（纯函数）
src/agent/transcript/pi.rs     pub fn parse_line(line: &str) -> Line   （pi 格式只在这里）
src/agent/transcript/claude.rs 同上（claude）
src/agent/transcript/codex.rs  同上（codex）
src/agent/session.rs           AgentKind::transcript_line(self, line) 分派；session_file 已有
src/flow.rs                    graph（FL1a）；activity：定位、偏移、读文件、计数、折叠、组装 JSON（不调 hc，hc 结果由 serve 传入）
src/serve/mod.rs               (Get, "/api/flow/graph") / (Get, "/api/flow/activity")：调 instances::list、hc 已有的 list_*/get_terminal，交给 flow
```

- `Line` = `Send { to, ts } | Recv { from, ts } | Tool { name, hint, ts } | Model(String) | Meta { cwd, version } | Skip | Bad { missing: &'static str }`；`src/agent/transcript/` 不做 IO，输入一行文本，输出事件。
- `src/flow.rs` 不出现 pi / claude / codex 的字段名（AGENTS.md：参数名和格式只在 `src/agent/`）；`src/serve/` 只路由。`src/hc.rs` 不加 `send` / `read` 封装（§4.0 S3 规定）——`hc send` 的命令解析在 `src/agent/transcript/`，它只读文本，不调用 hc。
- 检查：`git grep -nE '"(toolCall|tool_use|function_call|exec_command|queued_command)"' -- src/ ':!src/agent/'` 无输出；`git grep -nE 'fs::write|fsutil::' -- src/flow/ src/agent/transcript/` 无输出；`grep -n '^pub fn' src/hc/mod.rs` 没有 `read` / `send`。
- 依赖：不新增 crate。JSON 用已有的 `serde_json`，时间戳用已有的 `chrono`，shell 切词手写（只要引号和分隔符，`shlex` 不处理 `&&` / `;` 分段，引入不划算）。

#### 失败模式

| 情况 | 行为 |
|---|---|
| hc 调用失败 | 502 + `{"error","hint"}`，同 `/api/instances`；前端保留上一次的图，顶部显示错误 |
| 会话文件不存在 / 被删 | 该节点 `not_located`，下次请求重新定位 |
| 读文件出错（权限、IO） | 该节点 `error`，其他节点照常 |
| 格式变化 | 该节点 `format_changed`，已有计数保留，不崩、不 5xx |
| 文件被截断或替换 | 重新读尾部 |
| 一次请求读到上限 | 剩下的下次读；响应照常 |
| `crew serve` 重启 | 内存状态清空，从尾部重来 |
| `/api/flow/activity` 不存在（FL2 没合并） | 前端收到 404 → 不画连线和日志，图下方显示「消息连线未启用」；graph 照常 |

#### 迁移与回滚

纯新增：新接口、新模块，不改现有接口的 JSON（含 FL1 的 `/api/flow/graph`），不写数据。回滚 = 去掉 `/api/flow/activity` 路由，前端自动退回第一期（404 分支）。兼容矩阵：`/api/instances`、`/api/staff`、`crew staff --json`、`/api/flow/graph` 都不变；`/api/flow/activity` 只有协作图页一个调用方。

#### 验收

- 夹具：`tests/fixtures/sessions/{pi,claude,codex}/` 下的最小假会话（按上面的样例构造，不拷真实会话），所有正文字段放哨兵串 `SENTINEL-BODY-<n>`；集成测试把它们拷进 `Sandbox` 的 `HOME`，假 hc 用 `FAKE_HC_LS_REPLY`、`FAKE_HC_LS_ALL_REPLY`、`FAKE_HC_GET_DIR`（§5.3）给出终端和 label。
- 单元测试（测试名即验收名）：
  - `transcript::tests::hc_send_target_skips_option_values`（`--if idle`、`--timeout 5`、`--if=idle`、`--force`）、`transcript::tests::hc_send_in_chain_counts_each`、`transcript::tests::hint_truncated_to_48_chars`、`transcript::tests::hint_with_secret_is_dropped`；
  - `transcript::pi::tests::send_target_from_bash_command`、`transcript::pi::tests::recv_only_from_user_role_not_tool_result`；
  - `transcript::claude::tests::recv_from_queued_command_attachment`、`transcript::claude::tests::ignores_api_request_copies`；
  - `transcript::codex::tests::send_from_exec_command_cmd`、`transcript::codex::tests::apply_patch_text_not_counted`；
  - `flow::tests::guess_only_when_single_candidate`、`flow::tests::edge_counted_once_when_both_ends_read`、`flow::tests::first_read_tail_only`、`flow::tests::incremental_read_from_offset`、`flow::tests::partial_last_line_not_consumed`、`flow::tests::truncated_file_rereads_tail`、`flow::tests::per_request_byte_cap`、`flow::tests::repeat_folds_consecutive_same_tool`、`flow::tests::format_changed_threshold`。
- 集成测试 `tests/serve_flow.rs`：
  - `flow_three_agents_edges_and_activity`（`/api/flow/activity`，三种 agent 各一个节点，边、计数、活动、`model` 断言完整 JSON）；
  - `flow_never_echoes_message_body`（响应里一个 `SENTINEL-BODY-` 都没有）；
  - `flow_writes_no_files`（请求前后沙箱 `HOME`、`CREW_HOME`、`TMPDIR` 的文件清单与 mtime 一致）；
  - `flow_format_changed_reports_missing_fields`（200，`parse.status = "format_changed"`，`missing` 含缺的字段路径）；
  - `flow_unlocated_session_marked_none`；`flow_activity_hc_failure_returns_502_with_hint`；`flow_activity_requires_token`。
- 前端：同 §4.16 的验收，另加 verify-crew 在真实 hc + 真实会话下截图（消息连线、`×N`、`≈` 标记）；`format_changed` 用改坏的夹具起一个隔离的 crew 截图。
- `make check` exit 0；上面三条 `git grep` 检查无输出。

#### 风险与未验证项

- 三种格式都是私有的，测试只证明「按今天的格式能读」和「读不出时会说」；agent 升级后要由人看到「⚠ 格式已变化」再改解析。
- 原生 Windows 的会话目录未实测（本机没有），按 ID 精确定位不依赖目录名编码，按 cwd 猜的分支在 Windows 上未验证。
- `hc send` 失败（目标不存在、`--if` 不满足）也会计一次；要准确就得读工具输出，与「不取正文」冲突，不做。
- 进程重启后只读尾部 2 MiB，连线次数是「最近一段」而不是全量（用户 2026-11-25 接受，界面明示「最近」）。
- 性能数字是估算，第二期验收时在 verify-crew 报告里贴 `curl -w '%{time_total}'` 的实测值。
