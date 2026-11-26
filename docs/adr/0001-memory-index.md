# ADR 0001：记忆改为「索引常驻、正文按需取」

- 状态：已接受（2026-11-26，用户拍板，6 个待定问题全部按推荐）
- 范围：数据模型（`memory.toml` 新增字段）、跨模块接口（MCP 工具、CLI、serve 接口、系统提示的记忆段）
- 关联：DESIGN 第 8、22 条与「memory.toml」一节；QUESTIONS Q5、Q12；PLAN §4.19（MI0–MI5）
- 方案全文与证据：`/home/p3g4s/crew-rs-runs/v2-memory-redesign/proposal.md`、同目录 `evidence/`（统计脚本与输出）

## 背景

上岗时 `memory.toml` 里可注入的条目会全文写进系统提示。额度原来是单条 300 字、总量 6000 字、最多 40 条，对全部条目计算（Q5 原决定）。2026-11-26 只读统计了真实数据：

- senior-be 有 37 条、4749 字，条数已用到 92%；在 crew-rs 上岗时注入 27 条，共 3358 字。
- 重复的条目大多是同一件事换了说法，并不是原样复制：rustfmt 折行误报有 6 条，分散在 translator 和 junior-be 两个员工的记忆里。现有 lint 的「去标点后全等或包含」规则一条也抓不到。
- `update` 只能改正文、改不了 `project`，所以 fe-dev 一类员工改 project 只能「重新 add 再 retire」，留下了 8 次原样重加。

## 决定

1. **存储格式不变，仍是一个 `memory.toml`，条目加一个可选字段 `title`**（不超过 60 字，单行）。新写入（add）必须带 `title`，旧条目可以没有。不加类型字段。「为什么 / 怎么用」作为正文的写法约定，不做成字段，也不强制。
2. **注入**：置顶条目和没有标题的条目注入全文；有标题且没有置顶的条目只注入一行 `- [id] 标题`。正文通过新增的 MCP 工具 `crew_mem_get {ids}` 按 id 取，只读 CLI `crew mem <staff> show <id>…` 作为退路。
3. **额度**（改写 Q5）：最多 80 条；标题不超过 60 字；有标题的条目正文不超过 800 字，没有标题的仍是 300 字；注入成本对全部条目求和不超过 6000（`INJECT_MAX_CHARS`）。注入成本的算法：有标题且没有置顶的条目按标题字数算，其余条目按正文字数算。
4. **相似检测**：新增纯函数模块 `memory::similar`，在本员工的条目内算 TF-IDF 余弦（ASCII 词 + 中文相邻两字），不加依赖。`add` 在持锁的事务里检测，分数不低于 0.15 就拒绝写入，并列出前 3 个候选；调用方可以改为 update 某个候选，或者带上 `not_same_as` 覆盖全部候选后重新提交。`crew lint` 复用同一个函数，用 0.30 的阈值给出近重复提示。
5. `update` 能改 `text`、`title`、`project`、`until`（至少改一项），改 project 不再需要「重新 add 再 retire」。
6. MCP 工具从 9 个增加到 10 个（新增 `crew_mem_get`），仍然只作用于调用者自己（Q12）。
7. 本轮不做跨员工去重，也不做团队共享记忆：这和第 8 条「只有一层」、Q12「员工之间互不读」冲突。

## 备选与不选的理由

| 备选 | 不选的理由 |
|---|---|
| 什么都不改，只调大额度 | 系统提示随记忆条数线性增长，重复的条目照样进来 |
| 一条一个文件（照 Claude Code） | Claude Code 拆文件是因为它只能用 Read 工具取正文；crew 已经有 MCP，三家员工都能用（第 22 条），按需取只需要多一个工具。单文件下的锁、原子写、日志、undo、`update_if` 都能原样复用；拆成文件要重写这些并做双读迁移 |
| 本项目条目注入全文，其他条目只注入索引，不加字段 | senior-be 在 crew-rs 的 27 条里有 21 条属于本项目，只省约 15%；没有标题的话，索引只能靠截断正文生成，截掉的正好是「怎么做」 |
| 自动截断正文当标题 | 截断后只剩主题词（例如「Tauri/WebKitGTK 里从 tauri」），起不到索引的作用 |
| 复用 `crew_mem_search` 按 id 取正文 | 多个词之间是 AND，传多个 id 会什么都搜不到；而且语义混在一起 |
| 员工直接 Read `memory.toml` | 绕开了 MCP 的边界（第 22 条），也等于把全部记忆又读了一遍 |
| 只提示相似、照常写入 | agent 常常忽略成功返回值里附带的信息，挡不住重复 |
| 向量库、嵌入模型 | 违反依赖约束（AGENTS.md「依赖」） |
| 加类型字段（user / feedback / project / reference） | senior-be 的 37 条里约 33 条是「工具或环境的坑 + 解法」，归不进这 4 类；这个字段不改变任何行为，说不出它能挡住哪种变化 |

## 后果

- 存在没有标题的旧条目时，注入量不变；补上标题以后才会变小。senior-be 补完标题后，在 crew-rs 上岗注入的字数从 3358 降到约 1256（按手写的标题样例估算），验收线定为 dry-run 记忆段不超过 1700 字。
- **新旧二进制不能混跑**：`Entry` 有 `deny_unknown_fields`，旧二进制读到带 `title` 的 `memory.toml` 会报错（旧 `crew mcp` 的工具全部失败，旧 `crew run` 拒绝上岗）。所以 MI1（只读兼容）要先合并并安装，等所有在岗员工都换到 MI1 的二进制之后，才能合并 MI2（写入 `title`）。详见 PLAN §4.19。
- 员工如果只看索引、不去取正文，就可能漏掉细节。缓解办法：标题写成「何时用 + 怎么做」；索引的小标题提示「沾边时先取正文」。MI3 之后用三家真实 agent 演示，统计 `crew_mem_get` 的调用情况，调用得少就退回「本项目条目注入全文」。
- `crew serve` 的 `limits` 删除 `memory_total_chars`，新增 `memory_title_chars`、`memory_untitled_chars`、`memory_inject_chars`。`--json` 的结构变化视为接口变更，已知没有外部使用者。

## 回滚

- MI1：直接 revert，数据没有变化。
- MI2 及以后：退回 MI1 的二进制即可，MI1 能读带 `title` 的数据。要退回到 MI1 之前，先用脚本删掉 `memory.toml` 里的 `title = …` 行，并把正文超过 300 字的条目压短（否则旧版 lint 会报超限）。日志里带 `title` 的行，旧版会算作 `bad_lines` 跳过，不影响其他行。
- MI3：revert 以后回到全文注入，`title` 不影响注入结果。

## 验证

逐条列在 PLAN §4.19 各步的验收里。关键几条：

- `memory::log::tests::old_record_without_title_still_undoes`：旧日志行没有 `title`，照样能 undo。
- `memory::similar::tests::paraphrase_pair_scores_at_least_candidate_threshold`：用真实样例改写出的重复对，分数不低于候选阈值。
- `prompt::tests::inject_quota_bounds_memory_section`：额度保证记忆段不超过 `MEMORY_MAX_CHARS`。
- `mcp::tests::mem_get_returns_full_entries_only_for_self`：`crew_mem_get` 只返回调用者自己的条目。
