> PLAN §4.19 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.19。

### 4.19 MI：记忆「索引常驻、正文按需取」

依据：DESIGN 第 8、22 条，QUESTIONS Q5、Q12，[ADR 0001](adr/0001-memory-index.md)；方案与证据见 `/home/p3g4s/crew-rs-runs/v2-memory-redesign/proposal.md`。用户 2026-11-26 拍板，方案中的 6 个待定问题全部按推荐。方案里的 S0–S5 在这里对应 MI0–MI5：PLAN 里 S1、S2 已经是 `crew serve` 的阶段名，所以改用 MI 前缀。

**上线顺序（硬约束）**：`Entry`、`Memory`、`Snapshot` 都有 `deny_unknown_fields`，加 `title` 之前的二进制读到带 `title` 的 `memory.toml` 会直接报错：旧 `crew mcp` 的工具全部失败，旧 `crew run` 拒绝上岗；读到带 `title` 的日志行时，会把它算进 `bad_lines` 跳过。所以：

1. MI1 合并进 main 后安装，期间没有任何入口会写 `title`，旧会话照常工作。
2. **MI2 只能在所有在岗员工都换到 MI1 二进制之后合并**。判据：`hc ls` 里每个 live 的 crew 终端（label `crew=1`），启动时间都晚于 MI1 的安装时间；做不到的就先 `crew revive` 或重新 `crew run`。Commander 在 MI2 的合并记录里附上这次核对的 `hc ls --json` 摘要。
3. MI2 合并后、MI4 合并前**不安装**：MI2 的 `POST …/memory` 要求带 `title`，旧网页不会发这个字段，新增记忆会得到 400。MI2 和 MI4 都合并后再一起安装；安装时最好没有员工在岗。

**额度与常量**（Q5 改写，`src/memory/mod.rs`）：`MAX_ENTRIES = 80`、`TITLE_MAX_CHARS = 60`、`ENTRY_MAX_CHARS = 800`（有标题的条目的正文）、`UNTITLED_MAX_CHARS = 300`、`INJECT_MAX_CHARS = 6000`（替换原来的 `TOTAL_MAX_CHARS`）。注入成本的算法：有标题且没有置顶的条目按标题字数算，其余条目按正文字数算；对全部条目求和。相似度阈值（`src/memory/similar.rs`）：`CANDIDATE_THRESHOLD = 0.15`（写入时拒绝），`LINT_THRESHOLD = 0.30`（lint 提示），`MAX_CANDIDATES = 3` 只限制被拒时一轮列几个候选。放行判定数的是**全部** ≥ 阈值的候选：候选 4 个以上时，把列出来的 3 个补进 `not_same_as` 再提交，会再被拒一次并列出剩下的（网页「仍然新增」、CLI 与 MCP 都是这个多轮行为，每轮至少补 3 个，不会死循环）。阈值依据是用真实 `memory.log` 回放 152 次 add：0.15 下触发 17 次，其中 0 次完全无关（`evidence/replay.out`）。

**MI0 文档**（本次）

- 内容：DESIGN 第 8、22 条与验证表、「memory.toml」一节、命令表；QUESTIONS Q5、Q12；本节；`docs/adr/0001-memory-index.md`。
- 验收：`make check` exit 0；Commander 审阅。

**MI1 只读兼容 + 相似库 + lint**（M，senior-be）

- 目标：`Entry.title: Option<String>`，读写都认，但还没有任何入口会写它；`Snapshot` 的 `title` 带 `#[serde(default)]` 和 `skip_serializing_if = "Option::is_none"`（没有标题的条目写日志时不带这个键，否则旧二进制的 `Snapshot` 因为 `deny_unknown_fields` 会把新日志算成坏行），旧日志行照常解析和 undo；新增 `memory::similar`，`crew lint` 的近重复提示改用它。
- `memory::similar`（L1 纯函数，只依赖 `memory::Entry`）：分词时 ASCII 按词切（`[A-Za-z0-9_]+`，转小写），汉字按相邻两字切（单个汉字自成一词），在本员工全部有效条目和候选新条目上算 TF-IDF 余弦；比较的文本是 `title` 与 `text` 拼在一起。对外提供 `score(a, b, corpus) -> f64` 和 `candidates(new, entries, threshold) -> Vec<Candidate { id, title, score }>`，按分数从高到低排。它挡住的变化是：换算法或调阈值只改这一个文件，写入路径和 lint 同时生效。
- lint：近重复提示改用 `similar` 和 `LINT_THRESHOLD`，替换掉现在的 `normalize` 全等或包含规则（`src/lint.rs` 的 `normalize`）。原样相同的条目分数是 1.0，照样会报出来。
- 文件：`src/memory/mod.rs`、`src/memory/log.rs`、`src/memory/similar.rs`（新）、`src/lint.rs`；`src/arch_tests.rs`（登记子模块，不新增顶层模块）。
- 验收：`memory::tests::entry_without_title_parses_and_roundtrips`、`memory::log::tests::old_record_without_title_still_undoes`、`memory::log::tests::title_change_undo_restores_previous_title`、`memory::similar::tests::cjk_bigrams_and_ascii_tokens`、`memory::similar::tests::paraphrase_pair_scores_at_least_candidate_threshold`（改写过的真实样例：托盘菜单两条、PowerShell BOM 两条）、`memory::similar::tests::unrelated_pair_below_candidate_threshold`、`memory::similar::tests::exact_readd_scores_one`；`cli_lint` 现有的近重复用例换成按分数判定后仍然通过。可观测：对真实数据的一份临时副本（`CREW_HOME=$(mktemp -d)`）跑 `crew lint`，在报告里贴出近重复提示的条数（预期 2–4 条）。

**MI2 写入路径、MCP、CLI、serve**（L，senior-be；MI1 的安装判据满足后才能合并）

- 库：
  - `memory::add` 返回 `Result<AddOutcome>`，`AddOutcome::Added(Applied) | Similar(Vec<Candidate>)`。用返回值而不是 `crew::Error`，是因为 `Error` 只有 message 和 hint，装不下结构化的候选列表。相似检测在 `log::transact` 的 plan 闭包里、持锁时做，候选和写入看到的是同一份数据。`not_same_as` 必须覆盖全部候选（分数 ≥ `CANDIDATE_THRESHOLD` 的那些）才放行；漏了任何一个都照样返回 `Similar`，返回的是还没核对的前 `MAX_CANDIDATES` 个（过滤在截断之前，判定看全部、展示才截断）。被拒时什么都不写，也不写日志。`not_same_as` 不落盘。
  - `add` 必须带 `title`：非空、单行、不超过 `TITLE_MAX_CHARS`。
  - `update_if` 可以改 `text`、`title`、`project`、`until`，至少改一项；`project` 和 `until` 传空串表示清除（与 Q6 一致）。`title` 一旦设了就不能清空，否则正文上限会从 800 掉回 300。只改正文、不改标题时，返回值里提醒核对标题（CLI 写 stderr，MCP 写在结果文本里）。
  - 新增 `memory::get(ids) -> Result<Vec<Entry>>`，一次 1–10 个；只要有一个 id 不存在就整体报 not found，hint 提示用 search 的 `all` 查历史条目。
  - 额度改为 Q5 的新数值（注入成本）；单条上限按有没有标题，分别用 `ENTRY_MAX_CHARS` 或 `UNTITLED_MAX_CHARS`。
  - **凭据**：`title` 并入 `check_written_entry`（`src/memory/log.rs`）的扫描字段，与 `text`、`source` 一样，命中就拒绝，不回显原文。lint 的凭据检查也要覆盖 `title`。
- MCP（`src/mcp/tools.rs`）：`crew_mem_add` 新增必填 `title`、可选 `not_same_as: [id]`；遇到相似条目返回 `isError`，正文逐行列出 `[id] 标题 (分数)`，hint 写「先用 `crew_mem_update` 更新其中一条；确实是不同的事，就带上 `not_same_as` 再调一次」。`crew_mem_update` 的 `text` 改为可选，新增 `title`、`project`、`until`。新增 `crew_mem_get {ids}`，返回结构与 `crew_mem_list` 的条目相同（含 `injected`）。`crew_mem_list` 和 `crew_mem_search` 的输出新增 `title`；search 同时匹配 `title` 和 `text`。工具描述用英文（DESIGN 第 21 条），`crew_mem_add` 的 `title` 参数说明写清「when to use it + what to do, one line」，正文说明写清「details and why」；`not_same_as` 的说明写清「阈值及以上都要列」与一轮最多列几个，数字由 `CANDIDATE_THRESHOLD`、`MAX_CANDIDATES` 用 `format!` 生成，不写死。
- CLI（`src/cli/mem.rs`）：`add --title <T> <text> [--not-same-as <id>]…`，不带 `--title` 时 exit 2；遇到相似条目时 exit 1，stderr 列出候选并带 `\nhint: `。`update <id> [<text>] [--title T] [--project P] [--until D]`，一项都不给时 exit 2。新增 `show <id>… [--json]`，只读，员工会话里也能用（MCP 出问题时的退路）。`list` 和 `search` 的人读输出在有标题时显示标题。lint 的 worktree 提示改为建议 `crew mem <s> update <id> --project <主仓库根>`，不再是「重新 add 再 retire」。lint 新增一条提示级检查：每个员工有没有标题的条目时报一条（只报条数，不逐条列出），MI5 用它来观察进度。
- serve：`POST …/memory` 的请求体加必填 `title` 和可选 `not_same_as`，缺 `title` 返回 400；遇到相似条目返回 **409** `{error, hint, similar:[{id,title,score}]}`。这和版本冲突的 409 用 `similar` 字段区分，版本冲突那边是 `"conflict": true`。`PUT …/memory/<id>` 的请求体加可选 `title`、`project`、`until`，`text` 改为可选。`/api/meta` 的 `limits` 改为 `memory_entry_chars: 800`、`memory_entries: 80`，新增 `memory_title_chars: 60`、`memory_untitled_chars: 300`、`memory_inject_chars: 6000`。**`memory_total_chars` 先保留**，值等于 `INJECT_MAX_CHARS`，到 MI4 和前端一起删除，这样 MI2 和 MI4 的前后端不用同时改字段名。`docs/arch/04-flow-edit-memory.md` 补上相似条目的 409 分支。
- 同一个 PR 里：teamup skill 的命令示例改成带 `--title`，并升 `skills/teamup/SKILL.md` 的 `version`；`docs/coding_agents/`（记忆工具一节，`crew_mem_get`）更新内容和顶部的核对日期与 commit；`crew agents` 的输出如果写了工具数，也要同步。
- 文件：`src/memory/{mod,ops,log}.rs`、`src/mcp/tools.rs`、`src/cli/mem.rs`、`src/view/mod.rs`、`src/serve/staff_api.rs`、`src/serve/mod.rs`、`src/lint.rs`、`tests/cli_mem.rs`、`tests/cli_mcp.rs`、`tests/serve_write.rs`、`skills/teamup/`、`docs/coding_agents/`、`docs/arch/04-flow-edit-memory.md`。
- 验收：`memory::tests::add_refused_when_similar_lists_candidates`、`memory::tests::add_with_not_same_as_covering_candidates_succeeds`、`memory::tests::add_not_same_as_missing_a_candidate_refused`、`memory::tests::add_refused_when_a_fourth_candidate_is_not_covered`（候选 4 个、只核对前 3 个时拒绝并返回第 4 个）、`memory::tests::add_refusal_lists_at_most_three_uncovered_candidates`、`memory::similar::tests::candidates_are_sorted_and_include_every_match`、`memory::tests::update_title_only_logs_and_undoes`、`memory::tests::update_project_moves_entry_without_readd`、`memory::tests::quota_counts_title_not_body`、`memory::tests::untitled_body_still_capped_at_300`；`tests/cli_mem.rs` 的 `add_similar_exits_1_with_hint`、`add_without_title_exits_2`；`tests/serve_write.rs` 的 `memory_add_similar_returns_409_with_candidates`，现有的 `*_match_cli` 带上 `title` 后仍然通过；`lint::tests::worktree_hint_suggests_update`；`mcp::tests::tools_list_has_mem_get`、`mcp::tests::mem_get_returns_full_entries_only_for_self`。以下几条是 MI0 补充的，方案 §7 里没有：`memory::tests::credential_in_title_refused_nothing_written`（`memory.toml` 和日志的字节都不变）、`cli_mem::show_prints_full_entries`、`cli_lint::untitled_entries_hinted_once_per_staff`。

**MI3 注入索引**（M，senior-be；在 MI2 之后，可以和 MI4 并行）

- 目标：`memory_section`（`src/launch/prompt.rs`）按 DESIGN「memory.toml」一节分成「全文」和「索引」两组。两组的小标题是固定的中文字面量：`### 全文` 和 `### 索引（沾边时先取正文：MCP crew_mem_get 传 id，或 crew_mem_search 按词搜）`，登记进 `arch_tests` 的 `AGENT_FACING`。记忆段的字数仍按 crew 的口径算：有标题的条目算注入成本，小标题和 `- [id] ` 前缀不计，和现在一样。
- **成员规程写明标题必填**（`prompts/protocol.md`）：`launch::prompt::tests::no_unrendered_placeholders` 要求内置规程不超过 1536 字节，原来 1486 字节。MI2 合并后在「记忆」一节写了两句：`crew_mem_add` 必带一行标题（何时用、做什么）；被提示相似时先 `crew_mem_update`，确认是另一件事才加 `not_same_as`（2026-11-26 追加）。为腾位把「规则要能失败」与「加规则就删或合并一条旧的」合成一条，其余只缩短措辞，规则一条没删；现在 1531 字节。「沾边先取正文」写在上面的索引小标题里；「标题怎么写、被拒后怎么办」除了规程，也写在 `crew_mem_add` 的工具描述和拒绝时的 hint 里。
- 文件：`src/launch/prompt.rs`、`src/launch/prompt/tests.rs`、`src/arch_tests.rs`、`tests/cli_run.rs`。
- 验收：`prompt::tests::memory_section_titled_entries_as_index`、`prompt::tests::untitled_entries_injected_in_full`、`prompt::tests::pinned_entries_full_text_first`、`prompt::tests::inject_quota_bounds_memory_section`（断言 `INJECT_MAX_CHARS <= MEMORY_MAX_CHARS`，并且最坏情况下渲染出的记忆段不超限）；没有标题的数据，`cli_run` 现有完整 argv 的期望值不变，有标题的数据另加期望值（`cli_run::titled_memory_injected_as_index`，记忆段逐字写出、不经库函数）。只有一组时也写它的小标题，所以全是旧条目的员工上岗时记忆段多出 `### 全文` 一行（真实数据副本上 senior-be 由 3627 字变为 3635 字）。
- 演示（会调用模型、产生费用，用户同意后才做，不进 `cargo test`）：pi、claude、codex 各起一个员工，都经 `crew run` 上岗，用联调脚本自己的 `HC_SESSION`。员工的记忆里放一条有标题的条目，任务里提到这条标题的主题，然后检查会话文件里有没有 `crew_mem_get` 或 `crew_mem_search` 调用。三家里只要有一家没调用，就回到 ADR 0001 的「后果」一节，决定是否退回「本项目条目注入全文」。

**MI4 网页**（M，fe-dev；Commander 截图验收）

- 目标：记忆页加标题列，可以编辑；新增表单加标题输入框，带字数计数，上限取 `limits.memory_title_chars`；后端返回 409 并带 `similar` 时，列出候选，每个候选有「更新这条」，另有「仍然新增」按钮（把全部候选 id 作为 `not_same_as` 重新提交）；用量显示改为「条数 / 注入成本」，前端类型和后端一起删除 `memory_total_chars`。英文为源，中文写进 `web/src/i18n/zh-CN.ts`。
- 文件：`web/src/pages/MemoryTab.tsx`、`web/src/pages/memoryForm.ts`（计数、注入成本、编辑时要发的字段，纯函数）、`web/src/api/types.ts`、`web/src/api/client.ts`（`HttpError.similar`）、`web/src/api/endpoints.ts`（`update` 只发改了的字段）、`web/src/i18n/zh-CN.ts`、`src/serve/mod.rs`（删 `memory_total_chars`）、`tests/serve_write.rs`。
- 验收：`make web-test`（标题字数计数做成纯函数并有测试：`web/src/pages/memoryForm.test.ts`；409 候选解析：`web/src/api/client.test.ts` 的 `parseSimilar`），`pnpm exec tsc --noEmit`；Commander 截图验收三张：新增、相似 409、编辑标题。

**MI5 数据整理**（Commander 派活，不改代码）

- Commander 给 senior-be、junior-be、fe-dev、translator 各派一个「整理记忆」任务：用 `crew_mem_update` 给旧条目补标题，合并相近的条目（合并后 retire 多余的）。其余员工以后被派活时顺手补。不做自动截断。
- 验收：在真实数据的临时副本里跑 `crew run senior-be --dry-run`（`CREW_HOME` 指向副本，`CREW_HC` 指向 `target/debug/examples/fake-hc`），在 `/home/p3g4s/crew-rs` 下记忆段不超过 1700 字（方案按手写标题估算是 1525 字加约 60 字的小标题）；`crew lint` 的「没有标题」提示条数下降。每次改动都在日志里，可以逐条 undo。

**风险**

- 员工会不会真的去取正文没有验证过，整个方案都建立在这个前提上，所以 MI3 安排了演示。
- 阈值只用一份真实日志回放来定，有 2 对改写过的 rustfmt 条目会漏掉（分数 0.11、0.13）。漏掉的靠 MI5 的人工整理兜底，不追求全部抓到。
- `not_same_as` 不落盘，所以员工声明过「不是同一件事」的一对条目，分数 ≥ 0.30 时仍会出现在 lint 的近重复提示里。lint 只给提示、不改退出码，可以接受。
- 新旧二进制混跑会失败，这是从 `deny_unknown_fields` 推出来的，没有实际跑旧二进制验证；靠上面的上线顺序规避。
