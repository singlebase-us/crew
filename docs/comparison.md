# 附录：crew 与其他编排 / 记忆工具的对照

crew 的定位是 herdr 的团队层，见 [README](../README.md)；本页只回答「别的工具能不能做到同一件事」。

- **只按各产品的 README 判断，没有安装或实测任何一个产品。** 「README 没提」不等于没有：各产品的其他文档（例如 Orca 的 bots 文档、OpenRig 的 rig spec）没有读。
- README 快照：claude-mem、cmux 为 2026-11-25，其余为 2026-11-23。下表的「L行号」指快照里的行号，产品更新后会失效；引用时写「截至 2026-11 的 README」。
- 产品名在这里只用来标明出处，不评价好坏；这些工具和 crew 多数不在同一层，可以一起用的情况没有实测。

## 结论

单看任何一项，都有别的工具做到了：

| 说法 | 反例（README 位置） |
|---|---|
| agent 有长期身份 | OpenRig 的 seat（L405）、Paperclip 的 roles / titles（L265）、Orca 的 bot `SOUL.md`（L220） |
| agent 有自己的记忆 | Orca 的 bot `MEMORY.md`（L220） |
| 记忆写入有把关、能撤销 | PowerContext 的审核与可恢复修订（L57、L76、L98）；ai-memory 的隐私边界、审计日志、版本链（L68、L80、L96） |
| 按项目交接 | ai-memory 的 typed handoff（L33-34）；PowerContext 的 Handoff（L64-72） |
| 跨 pi / Claude Code / Codex | OpenRig（L381）、TeamAI（L131）、claude-mem（L191）、ai-memory（L143）、Orca（L251） |
| 数据是纯文件 | TeamAI 是 git 仓库（L22）；ai-memory 的本体是 Markdown（L61） |

所以 crew 不说「别人做不到」。下表核对的 8 个产品里，没有一个在 README 里**同时**做到这五件事：

1. 每个 agent 是有名字的员工，带自己的档案；
2. 记忆归这个员工，由它自己写，写入时把关（条数和字数上限、凭据拒写、改动记日志、可撤销）；
3. 每个项目一份交接，挂在「员工 × 项目」上；
4. 上岗时由同一个工具把档案、本项目的记忆和交接一起写进 pi / Claude Code / Codex 的系统提示；
5. 数据是本机的纯文本文件，没有数据库，也没有常驻进程。

## 明细

记号：✅ README 明确写了；🟡 部分做到或形式不同；— README 没提到（不等于没有）。

| 能力 | OpenRig | Paperclip | Orca | cmux | claude-mem | ai-memory | PowerContext | TeamAI |
|---|---|---|---|---|---|---|---|---|
| agent 身份 | ✅ seat「identity and authored context remain」（L405） | ✅ roles、titles、reporting lines（L265） | ✅ bot 的 `SOUL.md`（L220） | — | 🟡 按项目，不按 agent | 🟡 按人或项目（L56-58） | 🟡 Scope 不代表 agent（L40） | 🟡 agents 定义可共享（L22） |
| 个体记忆 | — | 🟡 路线图「Memory / Knowledge」（L523） | ✅ bot 的 `MEMORY.md`（L220） | — | 🟡 按项目，observer 自动写（L130、L273-275） | 🟡 按项目共享，handoff 按人（L56-58） | 🟡 按 Scope（L40） | 🟡 learnings，beta（L107） |
| 写入把关 | — | 🟡 有审批，针对任务和配置（L216） | — | — | 🟡 `<private>` 手动标注（L229） | 🟡 typed privacy boundary 清洗（L68） | ✅ Experience / Skill 先审后用（L76、L98） | — |
| 可撤销 / 历史 | 🟡 拓扑快照与恢复（L333、L408），针对拓扑 | 🟡 配置可回滚（L216） | — | — | — | ✅ 审计日志（L96），版本链 `restore-page`（L80） | ✅ forgotten 后可恢复、修订不可变（L57） | 🟡 git |
| 交接 | — | 🟡 上下文挂在任务上（L143、L214） | — | — | 🟡「human handoffs」（L226） | ✅ typed，有 owner、只能领取一次（L33-34） | ✅ 四步握手（L64-72） | — |
| pi / Claude Code / Codex | ✅（L381） | 🟡 Claude Code / Codex，未列 pi（L265） | ✅（L238-252） | 🟡 恢复会话支持 Claude Code / Codex 等（L298-308） | ✅（L130、L191） | ✅（L143 等） | 🟡 Claude Code / Codex | ✅（L131 等） |
| 存储 | SQLite（L375） | 内嵌 PostgreSQL（L420） | bot 记忆是 Markdown，其余未提 | — | SQLite + Chroma（L261、L289） | Markdown wiki 为本体，数据库是派生索引（L61） | SQLite / seekdb（L162） | git 仓库（L22） |
| 运行形态 | HTTP daemon（L366-371） | Node server（L43、L441） | 桌面 App，可配远程 server（L24、L80） | macOS App（L2） | 本地 worker HTTP 服务（L287） | server（L51、L479-482） | server（L174） | README 未提 |

各产品仓库（README 取自默认分支）：
[mvschwarz/openrig](https://github.com/mvschwarz/openrig) ·
[paperclipai/paperclip](https://github.com/paperclipai/paperclip) ·
[stablyai/orca](https://github.com/stablyai/orca) ·
[manaflow-ai/cmux](https://github.com/manaflow-ai/cmux) ·
[thedotmack/claude-mem](https://github.com/thedotmack/claude-mem) ·
[akitaonrails/ai-memory](https://github.com/akitaonrails/ai-memory) ·
[oceanbase/powercontext](https://github.com/oceanbase/powercontext) ·
[Tencent/teamai-cli](https://github.com/Tencent/teamai-cli)

## crew 这一列的依据

| 说法 | 依据 |
|---|---|
| 员工有档案 | `~/.crew/staff/<name>/profile.toml`、`PROFILE.md`（[DESIGN「目录」](DESIGN.md#目录)） |
| 记忆归员工，由员工自己写 | 每个员工一份 `memory.toml`；条目可选带 `project`，注入时按当前项目过滤（[DESIGN 第 8 条](DESIGN.md#决定)，`Memory::for_injection`，`src/memory.rs`）；员工通过 `crew mem` 或 `crew mcp` 的 `crew_mem_*` 工具写（`src/mcp/tools.rs`） |
| 写入上限 | 单条 300 字、总量 6000 字、最多 40 条（`ENTRY_MAX_CHARS` / `TOTAL_MAX_CHARS` / `MAX_ENTRIES`，`src/memory.rs`） |
| 凭据拒写 | 记忆、交接、档案的写入都过 `secrets::check`（`src/memlog.rs`、`src/handoff.rs`、`src/profile.rs`、`src/staff_edit.rs`、`src/hire.rs`） |
| 改动日志与撤销 | `memory.log`（JSONL，追加写）记每次改动的前后条目；`crew mem <staff> log` / `undo`，undo 本身也能再撤销（`src/memlog.rs`） |
| 员工 × 项目的交接 | `handoffs/<project-key>.md`；`crew handoff <staff> --from <文件>` 或 MCP `crew_handoff_write` 写入 |
| 上岗一次注入 | `crew run` 现算系统提示：成员规程、档案、本项目的记忆、交接（交接上限 `HANDOFF_MAX_CHARS = 8000`，`src/prompt.rs`） |
| 支持的 agent | pi 是一等公民，claude、codex 尽力兼容，差异见 `crew agents`（[DESIGN 第 7 条](DESIGN.md#决定)） |
| 没有常驻进程 | [DESIGN 第 1 条](DESIGN.md#决定)：`crew serve` 在前台运行，`crew mcp` 由 agent 按会话经 stdio 拉起 |
| 不做沙箱 | [DESIGN 第 9 条](DESIGN.md#决定) |
| 并行和进程交给 herdr | [DESIGN 第 3 条](DESIGN.md#决定) |
