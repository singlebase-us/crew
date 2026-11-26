# 附录：crew 与其他工具的对照

中文 | [English](en/comparison.md)

crew 的定位是 herdr 的团队层，见 [README](../README.zh-CN.md)；本页只回答「别的工具能不能做到同一件事」。先列 herdr 生态内的工具，再列 herdr 之外的编排 / 记忆工具。

- **只按各产品的 README 判断，没有安装或实测任何一个产品。** 「README 没提」不等于没有。
- 产品名在这里只用来标明出处，不评价好坏；和 crew 一起用的情况没有实测。

## herdr 生态内

按各 README 2026-11-25 的快照整理，未实测。★ 是同日快照，只作相对参考，**不作热度证据**。herdr 有两条线：老的 `herdr` 终端复用器和 herdr-core（命令 `hc`），crew 只跑在后者上；下表「绑定」一列写明各工具跑在哪一条上。

| 工具 | 是什么（按 README） | 绑定 | 和 crew 的重叠 | 许可 / ★ |
|---|---|---|---|---|
| [firstmate](https://github.com/kunchenguid/firstmate) | 一个 first mate 把任务派给 crewmates，每个任务一个一次性 worktree，交付 PR、本地合并或调研报告；可选常驻 secondmates，各有自己的 home 和状态；重启后从磁盘状态接续 | 默认 tmux；另有老 herdr 后端，以及 hc 后端（实验性，需 herdr-core ≥ 0.1.14，见其 `docs/hc-backend.md`） | 高：同样在 hc 上派活，也有项目状态和自己的记忆治理。重心不同：firstmate 以任务为单位，crew 以员工为单位（档案、员工 × 项目的记忆与交接） | MIT / 9,124 |
| [Shepherdr](https://github.com/eliasstravik/shepherdr) | 网页上的 mission control：每个 space 可设自己的 Assistant，角色指令可自行修改；在聊天里定任务，每个任务起自己的 agent 和 worktree，复查后开 PR 或合并 | herdr-core ≥ 0.1.17 | 中：space 级的 Assistant 和可改的角色指令接近「档案」；README 未提按员工 × 项目的记忆，也未提跨 space 复用同一个 agent 身份 | MIT / 1,113 |
| [brunna](https://github.com/imaknas/brunna) | 多项目 runner：agent 边做边记笔记，每晚整理成项目状态；项目之间有 mailbox；只有人能决定的事列成清单 | 主体独立运行，`integrations/herdr` 是一个 mod 面板 | 高：跨会话记忆和项目间交接。差别：记忆按项目，不按 agent | Apache-2.0 / 2 |
| [agenttrail](https://github.com/sodiumsun/agenttrail) | 「Local observability for AI coding agents」：按 `PLAN.md` 画卡片地图，显示哪个 agent 在哪张卡上；只读 agent 日志 | 自带 Herdr 桌面 mod | 中：与 crew 的协作图同类（看得见），不管身份、记忆、交接 | MIT / 1,000 |
| [herdr-agent-flow](https://github.com/MarcozVD/herdr-agent-flow) | 当前 space 里 agent 关系的实时图：orchestrator、被派活的 agent 及其模型、互发的消息 | herdr-app mod | 高：几乎就是 crew 的协作图 | MIT / 11 |
| [control-tower](https://github.com/daderoode/control-tower) | Rust 单二进制 + SQLite 的任务板，manager / lead / task 三级，agent 只能经受检命令写 | 老 herdr CLI | 中：派活与汇报约束；不管记忆、交接 | 无 LICENSE / 1 |
| [the-bowery](https://github.com/Techneosis/the-bowery) | 「courier network」：派出去的 agent 都有名字，每趟差事都记账 | 老 herdr ≥ 0.9.5 | 中：有名字的 agent 和记录 | MIT / 0 |
| [posse](https://github.com/Thanhbinh1905/posse) | 一个 Lead 把工作派给多个 Worker，各在独立 worktree，收回来复查和交付；自称受 firstmate 启发 | Herdr 协议 22+ | 中：派活；不管记忆、交接 | MIT / 2 |

另外有一批 mod / layout 做「谁在干什么」的面板，例如 [herdr-kelpie](https://github.com/mjanjic01/herdr-kelpie)（看板）、[mothership](https://github.com/hassox/mothership)（按 leader 嵌套的 agent 列表）、[herdr-coban](https://github.com/ozcberkay/herdr-coban) 的 tab-notes（每个 tab 一份 Markdown 笔记）。

小结：

- **派活和「看得见」在生态里已经很多**：`hc run` / `hc send` / `hc wait` 本身、firstmate、Shepherdr、posse，以及上面的面板和图。crew 的协作图属于这一类，不是差异点。
- **以「员工」为单位存记忆和交接的，上表里没有**：记忆要么按项目（brunna），要么跟着任务或 space（firstmate、Shepherdr）。crew 的差异在于：员工档案，员工 × 项目的记忆与交接，上岗时一起注入，重启后 `crew revive` 接回原会话。
- 只用 hc 时最常见的做法是自己写：AGENTS.md、状态文档、脚本，或让一个 agent 当管家。和它的区别见[常见问题](faq.md#其他问题)「为什么不直接在 AGENTS.md 里写给 agent 看」。

## herdr 生态之外

OpenRig、Paperclip、Orca、cmux、claude-mem、ai-memory、PowerContext、TeamAI 这几个产品不跑在 herdr 上，多数自己起进程或带常驻服务。

- 「README 没提」不等于没有：各产品的其他文档（例如 Orca 的 bots 文档、OpenRig 的 rig spec）没有读。
- README 快照：claude-mem、cmux 为 2026-11-25，其余为 2026-11-23。下表的「L行号」指快照里的行号，产品更新后会失效；引用时写「截至 2026-11 的 README」。
- 这些工具和 crew 多数不在同一层。

### 结论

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

### 明细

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
| 记忆归员工，由员工自己写 | 每个员工一份 `memory.toml`；条目可选带 `project`，注入时按当前项目过滤（[DESIGN 第 8 条](DESIGN.md#决定)，`Memory::for_injection`，`src/memory/mod.rs`）；员工只经 `crew mcp` 的 `crew_mem_*` 工具写（`src/mcp/tools.rs`），员工会话里 `crew` 命令行只读（[DESIGN 第 22 条](DESIGN.md#决定)） |
| 写入上限 | 标题 60 字（必填）、正文 800 字（没有标题的条目 300 字）、注入成本 6000 字、最多 80 条（`TITLE_MAX_CHARS` / `ENTRY_MAX_CHARS` / `UNTITLED_MAX_CHARS` / `INJECT_MAX_CHARS` / `MAX_ENTRIES`，`src/memory/mod.rs`） |
| 凭据拒写 | 记忆、交接、档案的写入都过 `secrets::check`（`src/memory/log.rs`、`src/handoff.rs`、`src/staff/profile.rs`、`src/manage.rs`、`src/staff/hire.rs`） |
| 改动日志与撤销 | `memory.log`（JSONL，追加写）记每次改动的前后条目；`crew mem <staff> log` / `undo`，undo 本身也能再撤销（`src/memory/log.rs`） |
| 员工 × 项目的交接 | `handoffs/<project-key>.md`；`crew handoff <staff> --from <文件>` 或 MCP `crew_handoff_write` 写入 |
| 上岗一次注入 | `crew run` 现算系统提示：成员规程、档案、本项目的记忆、交接（交接上限 8000 字，存储与上岗注入共用同一个常量 `handoff::MAX_CHARS`，`src/handoff.rs`） |
| 支持的 agent | pi 是一等公民，claude、codex 尽力兼容，差异见 `crew agents`（[DESIGN 第 7 条](DESIGN.md#决定)） |
| 没有常驻进程 | [DESIGN 第 1 条](DESIGN.md#决定)：`crew serve` 在前台运行，`crew mcp` 由 agent 按会话经 stdio 拉起 |
| 不做沙箱 | [DESIGN 第 9 条](DESIGN.md#决定) |
| 并行和进程交给 herdr | [DESIGN 第 3 条](DESIGN.md#决定) |
