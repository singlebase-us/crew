> PLAN §4.22 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.22。

### 4.22 DH：取消交接（handoff）

依据：DESIGN 第 23 条（用户 2026-11-27 决定）。crew 不再保存、注入、解析交接。本节取代 §4.21 里存交接的部分和那两条交接提示、§4.2 T2.2 的 `crew handoff`；§1–§3、§4.0、§4.20 已在本次同步改写，§4.1–§4.17 里提到交接的地方是当时的实施记录，不改。

**方案对比**

| 方案 | 代价 | 风险 | 回滚 | 结论 |
|---|---|---|---|---|
| 什么都不改 | 无 | 过期交接继续注入、误导；Commander 每次验收都要员工写一节没人读的 `## 交接` | — | 不选：用户已决定取消 |
| 只停写入（protocol 不要求、accept 不存），注入与 CLI 保留 | 改 2 个文件 | 已有 30 份过期交接照旧注入；命令、MCP 工具、网页页还在，等于功能半死 | 好退 | 不选：误导的来源（注入）没去掉 |
| **整个删掉（选定）**：模块、命令、MCP 工具、注入段、网页页、lint 检查一起删 | 4 个代码提交，删的多、加的少 | 正在跑的旧会话调 `crew_handoff_write` 会报未知工具；外部脚本调 `crew handoff` 会 exit 2 | 各提交整体 revert；crew 不删 `handoffs/`，数据原样 | 选定 |

放弃了什么：用户不经 Commander 直接起员工时，员工不知道上次做到哪（DESIGN 第 23 条接受的代价）；旧交接里的凭据不再被 `crew lint` 扫到（由 Commander 手工归档时一并处理）。

**要删的东西**（按 `grep -rli 'handoff\|交接' src tests prompts web/src desktop skills docs` 在 `4e70bbf` 的结果，`desktop/`、`pi-extension/` 没有命中）

| 位置 | 删 / 改什么 | 提交 |
|---|---|---|
| `src/handoff.rs`、`src/handoff/tests.rs` | 整个模块（`MAX_CHARS`、`SECTION_TITLE`、`prepare` / `save` / `save_if` / `load` / `parse`、`mentioned_branches`、`header_root`、`.prev.md` 轮转） | 4 |
| `src/lib.rs` | `pub mod handoff` 与模块注释里的交接 | 4 |
| `src/arch_tests.rs` | 层号表里的 `handoff`；`AGENT_FACING` 的 `"上次交接"`、`"交接"`；`han_rules_flag_violations` 的夹具字面量 `"## 交接"`、`"交接"` 换成别的中文词（如「记忆」）；`shells_do_not_take_staff_lock` 里提到 `handoff::save` 的注释 | 4 |
| `src/infra/home.rs` | `handoffs_dir` / `handoff` / `handoff_prev` 与测试；`project_key_cannot_escape_handoffs_dir` 改成断言 §4.20 预渲染文件路径（`prompts/<staff>/<key>.md`）不越界，§4.20 还没合并时直接删 | 4 |
| `src/infra/project.rs` | `branches` / `branches_with`（只给 lint 的分支提示用）及测试 `branches_lists_local_and_remote_names`；注释里的交接 | 2 |
| `src/infra/fsutil.rs`、`src/error.rs`、`src/manage.rs`、`src/launch/revive.rs`、`src/agent/codex.rs` | 只有注释提到交接，改措辞 | 4 |
| `src/launch/prompt.rs`、`src/launch/prompt/tests.rs` | `HANDOFF_MAX_CHARS`、`Input.handoff`、「上次交接」段、`SECTION_LABELS` 的 `("上次交接", "handoff")`、超限 hint 里的 handoff；`INTERACTIVE_SESSION` 删「需要留交接时，按用户要求用 crew 的 MCP 工具 `crew_handoff_write` 保存。」一句；测试删 `handoff_at_storage_limit_still_launches`、`handoff_section_omitted_when_absent`，改 `section_order_fixed`（只剩规程 → 档案 → 记忆）、`interactive_session_section_after_protocol`、`no_unrendered_placeholders`（第 342 行断言的规程原句） | 4（规程原句在 2） |
| `src/launch/run.rs` | 不再 `handoff::load`；§4.20 第 1 个提交合并后是 `Sources::load` 里那一处 | 4 |
| `src/launch/cmdline.rs` | Windows 命令行超长的 hint（第 90、108、305 行）改成「精简记忆或 PROFILE.md」 | 4 |
| `src/launch/accept.rs`、`src/launch/accept/tests.rs`、`src/cli/accept.rs` | 见下面「`crew accept`」 | 2 |
| `src/lint.rs` | `check_handoffs`（缺头部行、交接里的凭据）、`has_project_header`、`branch_hints`、`acceptance_hints`、`live_instances`；lint 从此不调 hc | 2 |
| `prompts/protocol.md` | 见下面「报告格式」 | 2 |
| `src/cli/handoff.rs`、`src/cli/mod.rs` | 子命令 `Handoff`、`check_write("handoff")`；`accept`、`serve` 帮助文字里的交接 | 3 |
| `src/cli/staff.rs`、`src/view/mod.rs` | 文本输出的 `handoff: yes/none`；`crew staff <name> --json` 的 `handoff`、`handoff_file`；`handoff_written_json`、`handoff_text` | 3 |
| `src/mcp/tools.rs`、`src/mcp/mod.rs` | 工具 `crew_handoff_write`；`assert_eq!(tools.len(), 10)` → 9 | 3 |
| `src/staff/session.rs` | 员工会话拒绝写入的 hint 里列的 `crew_handoff_write` | 3 |
| `src/serve/staff_api.rs`、`src/serve/mod.rs`、`src/serve/guard.rs`、`src/serve/body.rs`、`src/cli/serve.rs` | `GET/PUT/DELETE /api/staff/<name>/docs/handoff`、`GET /api/staff/<name>/handoff`（删后落到已有的 404 分支）；`/api/meta` 的 `limits.handoff_chars`；`save_handoff`；hint 里的「PROFILE.md and the handoff」改成只说 PROFILE.md，`body.rs` 删掉「use If-Match: "absent" for a new handoff」半句 | 3 |
| `web/src/pages/HandoffTab.tsx` | 删文件 | 1 |
| `web/src/pages/StaffPage.tsx`、`ProfileTab.tsx`、`ArchiveDialog.tsx`、`App.tsx`、`shell/HelpDialog.tsx`、`widgets/DocPane.tsx`（`kind` 只剩 `"profile"`，删 `clearHandoff`）、`widgets/dirty.ts`、`widgets/docSave.ts`、`editor/markdown.ts`、`api/client.ts`、`api/endpoints.ts`、`api/types.ts`（`StaffDetail.handoff` / `handoff_file`、`Limits.handoff_chars`）、`app.css` | 交接标签页、接口与类型、文案 | 1 |
| `web/src/i18n/zh-CN.ts` | 交接相关词条（`make web-test` 的 i18n check 会报多余 key 的话一并删） | 1 |
| `tests/cli_handoff.rs`、`tests/cli_lint_handoff.rs` | 整个文件删 | 3、2 |
| `tests/cli_accept.rs`、`tests/cli_lint.rs` | 见下面各节 | 2 |
| `tests/cli_staff.rs`、`tests/cli_english.rs`、`tests/cli_session.rs`、`tests/cli_mcp.rs`、`tests/serve_api.rs`、`tests/serve_write.rs` | `detail_reports_memory_and_current_handoff` → `detail_reports_memory`；`cli_english` 三个测试去掉 `handoff` 的帮助、成功、拒绝用例；`cli_session` 两个测试去掉 handoff 写入；`cli_mcp::scripted_session` 去掉工具；`serve_write` 删 `handoff_put_then_clear_rotates_prev`、`handoff_stale_if_match_returns_409_and_file_unchanged`（409 已有 `profile_md_stale_if_match_returns_409_and_file_unchanged`），`handoff_put_without_if_match_returns_428` 改成 `profile_md_put_without_if_match_returns_428`（PROFILE.md 原来没有 428 的测试）；`serve_api::staff_detail_matches_cli_json` 跟随新结构 | 3 |
| `tests/cli_run.rs`、`tests/cli_revive.rs` | `system_for`、`expected_system` 不再拼「上次交接」段 | 4 |
| `scripts/e2e-run.sh` | 第 102–103 行（写报告再 `crew handoff`）和第 147 行检查 `## 上次交接` 的 needle | 3 |

不改：`TOTAL_MAX_CHARS = 24000`、`TOTAL_MAX_BYTES` 不跟着降（是保护上限，不是预算，降了会让以前能上岗的长档案 + 记忆上不了岗）；label `crew.project`（`crew revive`、`crew brief` 还在用）；project-key 的算法（§3.3，交接以外还有 label 和 §4.20 的文件名在用）。

**报告格式与 `prompts/protocol.md`**

- 删第 17 行「`## 交接` 写做到哪、关键决定、剩余步骤、注意点，无则 `- 无`。」，**不换成别的节**：报告写什么由任务定，crew 只解析首部两行（§4.18）。不选「改成 `## 剩余步骤`」：crew 不读它，规程里写一个 crew 不检查的固定节就是第二个 `## 交接`，规则要能失败（AGENTS 的成员规程）。
- 第 8 行「不把凭据写进报告、交接、记忆、文件。」→「不把凭据写进报告、记忆、文件。」，`no_unrendered_placeholders` 第 342 行同步。
- 规程从 1531 字节降到约 1440 字节，`≤ 1536` 的断言不变。
- 用户覆盖过的 `<CREW_HOME>/protocol.md` 里如果还写着 `## 交接`，crew 不报错（它只是一段文字）；teamup 手册提醒 Commander 自己删。

**`crew accept`（取代 §4.21 的第 1–4 步）**

```text
crew accept <hc 地址> --report <报告文件> [--json]
```

1. 读报告，`report::parse` 解析首部；格式错 exit 1 + hint，什么都不做。不再要求 `## 交接` 节。
2. 远端地址拒绝；`hc get <addr> --json` 取 label `crew.staff`（缺失、为空或名字非法 → exit 1）。**不再按 cwd 算项目、不再比对 `crew.project`**：那一步只为防止交接存错地方；去掉后 worktree 已删也能验收。
3. 取验收时间，`hc label <addr> crew.report=<报告绝对路径> crew.verdict=<结论> crew.accepted_at=<时间>`。失败 exit 3；crew 自己什么都没写，所以直接重跑即可（幂等）。
4. 结论不是 PASS 时照样打 label，exit 1，stdout / stderr 与现在相同；员工会话里照样拒绝。

- 去掉：`Accepted.project`、`Accepted.handoff`；`check_project` 与 `Conflict`「交接会存错地方」；`target()` 里建议改用 `crew handoff` 的两条 hint 改成「给终端手动打 label：`hc label <addr> crew.staff=<name>`」。
- `--json`：`{address, staff, cwd, report, declared, verdict, pass, unverified, accepted_at, labels}`，比现在少 `project` 和 `handoff` 两个键，其余键和值不变。调用方只有 teamup 手册（随提交 5 改）；网页、pi 扩展不调。
- 测试：`accept_pass_saves_handoff_and_labels_without_kill` → `accept_pass_labels_without_kill`（报告没有 `## 交接`，`CREW_HOME` 下没有新文件）；`accept_without_handoff_section_refused`、`accept_project_label_mismatch_refused` 删；`accept_label_failure_reports_saved_handoff` → `accept_label_failure_exits_3_and_rerun_succeeds`；`accept_json_structure` 断言新键集；`launch::accept::tests::check_report_requires_handoff_section` 删。

**`crew lint` 与旧数据**

- 用户的 `~/.crew/staff/*/handoffs/` 由 Commander 手工备份归档（例如整个目录打包挪走）；crew 不写迁移代码，也不删它（`crew archive` 照旧整目录搬走员工，里面有就一起搬）。
- 删代码后 lint 不知道 `handoffs/` 是什么：**忽略，不报错、不提示**。lint 现在本来就不检查员工目录里的未知文件，删掉 `check_handoffs` 后自然如此，不加代码。新增 `cli_lint::residual_handoffs_dir_is_ignored`：员工目录里放一个 `handoffs/x.md`（内容含凭据模式、没有头部行），`crew lint` exit 0，stdout / stderr 都不含 `handoffs`。不选「提示一次可以删」：提示会一直出现到用户删掉为止，而 crew 不读这个目录，留着无害。
- 同时删的 lint 提示：交接里的分支已不存在、验收后没存交接（§4.21 的两条）。lint 从此不调 hc，`hc_failure_does_not_break_lint` 随文件删。

**与 §4.20 第三步（预渲染）的关系**

- 预渲染从一开始就不按交接选项目、不在交接写入处刷新、`sources` 里没有交接文件（§4.20 已按此改写）。
- §4.20 的第 1 个提交（`Sources::load`）要求 `cli_run::*` 期望值一字不改，所以在本节提交 4 之前它仍读交接；谁后合并谁负责：提交 4 在 §4.20 第 1 个提交之后合并，就从 `Sources::load` 删；之前合并，`Sources::load` 从一开始就没有交接（§4.20 第 1 个提交的作者 rebase 时去掉，`cli_run::*` 的期望值以届时的 main 为准）。
- Commander 的长期知识原来存在自己的交接里（teamup 铁律 8），改成写进自己的记忆；直接 `pi --commander` 的预渲染里因此只有档案、记忆两段。

**兼容矩阵**

| 调用方 | 变化 | 旧数据能否读 | 处理 |
|---|---|---|---|
| teamup 手册、`scripts/e2e-run.sh`、`.claude/skills/verify-crew` 里的 `crew handoff` | 子命令没了，exit 2 | — | 提交 3（脚本）、提交 5（手册、skill）一起改 |
| 在跑的旧会话里的 `crew_handoff_write` | `crew mcp` 每个会话按 `current_exe()` 起，`cargo install` 新版后新起的会话没有这个工具；已在跑的旧会话还连着旧进程，下次上岗消失 | — | 不做灰度：工具消失只让员工那一次写入失败，不丢别的数据 |
| `crew staff --json`（teamup 读 `handoff_file`） | 少 `handoff`、`handoff_file` | — | 提交 5 改手册；网页随提交 1 改；pi 扩展不读 |
| `crew accept --json` | 少 `project`、`handoff` | — | 同上 |
| `/api/staff/<name>/docs/handoff`、`/handoff`、`limits.handoff_chars` | 404 / 缺键 | — | 网页与 serve 同一个二进制，提交 1 先让前端不再调用 |
| `~/.crew/staff/*/handoffs/` | 不读、不写、不删 | 文件原样，revert 后照旧注入 | Commander 手工归档 |

下线时间点：提交 1–5 合并、用户授权 `cargo install` 之后即生效，没有双写期（只有删除，没有新格式要写）。

**提交与验收**（每个提交另加通用验收：`make check` exit 0；分支基于当时的 main）

| # | 提交 | 分工 | 规模 | 关键检查（除 `make check`） |
|---|---|---|---|---|
| 1 | `refactor(web): 删交接页与交接接口调用` | fe-dev | S | `git grep -nIiE 'handoff\|交接' -- web/src` 无输出；`make web-test`（i18n check）exit 0 |
| 2 | `refactor: crew accept 不存交接，lint 去掉交接检查，规程不要求交接节` | junior-be | M | `git grep -nIiE 'handoff\|交接' -- prompts src/lint.rs src/launch/accept.rs src/launch/accept src/cli/accept.rs src/infra/project.rs` 无输出；`tests/cli_lint_handoff.rs` 已删；`cli_accept::accept_pass_labels_without_kill`、`cli_lint::residual_handoffs_dir_is_ignored` 通过 |
| 3 | `refactor: 删 crew handoff、MCP crew_handoff_write 与 serve 的交接接口` | junior-be | M | `git grep -lIiE 'handoff\|交接' -- src/cli src/mcp src/serve src/view src/staff scripts` 无输出；`tests/cli_handoff.rs` 已删；`mcp::tests::tools_list_has_mem_get` 断言 9 个；`crew --help` 不含 `handoff` |
| 4 | `refactor: 系统提示去掉上次交接段并删除 handoff 模块` | senior-be（与 §4.20 第 1 个提交同一人，处理合并顺序） | M | `git grep -nIiE 'handoff\|交接' -- src prompts web/src pi-extension scripts` 无输出；`git grep -lIiE 'handoff\|交接' -- tests` 只有 `tests/cli_lint.rs`；`prompt::tests::section_order_fixed` 通过 |
| 5 | `docs: 随取消交接同步手册与文档` | architect（`README.md` 由译员重译） | — | `git grep -lIiE 'handoff\|交接' -- docs skills .claude AGENTS.md README.zh-CN.md` 只剩 `docs/DESIGN.md`、`docs/PLAN.md`、`docs/QUESTIONS.md`、`docs/retro/`；teamup `version` 升 3.0.0 |

- 1 与 2、3 可以并行；3 依赖 1（前端先不调接口）；4 依赖 2、3；5 依赖 1–4 合并（手册描述的是合并后的 CLI）。
- 合并后由 tester 用 verify-crew 在隔离 `CREW_HOME`（放一个残留 `handoffs/`）走一遍：员工页没有交接标签、`crew lint` exit 0 无 handoffs 字样、`crew accept` 对假 hc 终端成功；证据放报告目录。

**提交 5 要改的文档**（行号按 `4e70bbf`）

- `AGENTS.md` 第 89–90 行：受管文件去掉 `handoffs/`，「记忆或交接」→「记忆」。
- `docs/QUESTIONS.md`：Q1（第 11、30–35 行）、Q2（65、67）、Q3（81、84）、Q12（154、156）、附录 A 第 203 行（`.prev.md`）在原文后加「2026-11-27 起不做交接（DESIGN 第 23 条）」，不改原推荐（记录当时的决定）。
- `docs/coding_agents/README.md` 第 20、48、72、141、145、184、185 行；`pi.md` 第 46、84–85、102、107、119 行；`claude.md` 第 42 行；`codex.md` 第 50、83、97 行：「记忆与交接」→「记忆」，系统提示组成去掉交接，MCP 工具清单去掉 `crew_handoff_write`；各文件顶部「最后核对」更新。
- `docs/faq.md`（第 8–99 行共 14 处）、`docs/comparison.md`（16–97 行共 14 处）：删交接相关问答与对比格；comparison 的「组合」口径照旧（逐格附出处）。
- `docs/arch/02-lib-data-process.md` 第 7、11 行：模块与数据节点去掉 handoff。
- `docs/i18n/glossary.md` 第 20 行删「交接 / handoff」；`docs/i18n/style.md` 第 31 行删「交接的解析关键字」。
- `README.zh-CN.md` 第 18、19、77、80–95、112、131 行改中文源；`README.md` 由译员按 i18n 流程重译（改了中文源后 `make i18n-release-check` 在重译前必然失败，提交 5 的检查不含它）。
- `skills/teamup/SKILL.md`（2.12.3 → 3.0.0，删了命令和 JSON 键，按不兼容升主版本）：铁律 7、8（第 29–30 行：长期知识写进自己的记忆，不再「存进你自己的交接」）；第 47、49、51、56、57 行；第 58 行「一个员工在一个项目上同时最多一个实例」的理由（见报告里的拍板问题）；第 68、71 行（`handoff_file`）；§4.1 轮换第 1 步（第 81 行，改成「长期知识写进记忆」）；第 133、153 行；任务模板第 178 行删 `- ## 交接`；§6 `crew accept`（第 225–233 行：不存交接、`--json` 键、去掉 `crew handoff --cwd` 的退路）；第 254 行「kill 前确认存过交接」→「kill 前确认验收过（`crew.accepted_at`）」；第 279 行。
- `.claude/skills/verify-crew/`：删 `references/features/handoff.md`；`SKILL.md`（第 3、9、14、92、102、130、143、202、245–247、258 行）、`references/features/README.md` 第 47 行、`staff.md`、`lint.md` 第 3 行、`scripts/crew-verify` 第 52、169、336 行。
- `docs/retro/2026-11-26-teamup-retro-review.md` 是历史记录，不改。

**验收**：DESIGN 第 23 条验证表那一行；以上 5 个提交的检查全部通过；tester 的 verify-crew 证据。
