<!-- i18n: source=docs/comparison.md source-sha256=6cb78845772a source-commit=b682d66 -->
# Appendix: crew compared with other tools

[中文](../comparison.md) | English

crew is the team layer for herdr, see [README](../../README.md); this page only answers "can another tool do the same thing". It lists tools inside the herdr ecosystem first, then orchestration / memory tools outside herdr.

- **Judged only from each product's README; no product was installed or tested.** "The README doesn't mention it" does not mean it's missing.
- Product names here only indicate the source, not a quality judgement; using them together with crew was not tested.

## Inside the herdr ecosystem

Compiled from each README's snapshot on 2026-11-25, not tested. ★ is a same-day snapshot, for relative reference only, **not evidence of popularity**. herdr has two lines: the old `herdr` terminal multiplexer and herdr-core (command `hc`); crew runs only on the latter; the "Binding" column below states which line each tool runs on.

| Tool | What it is (per the README) | Binding | Overlap with crew | License / ★ |
|---|---|---|---|---|
| [firstmate](https://github.com/kunchenguid/firstmate) | A first mate assigns tasks to crewmates, one disposable worktree per task, delivering a PR, a local merge, or a research report; optional resident secondmates, each with its own home and state; resumes from on-disk state after a restart | tmux by default; also an old herdr backend and an hc backend (experimental, needs herdr-core ≥ 0.1.14, see its `docs/hc-backend.md`) | High: also assigns over hc and has project state and its own memory governance. Different focus: firstmate works per task, crew per staff member (profile, staff × project memory and handoff) | MIT / 9,124 |
| [Shepherdr](https://github.com/eliasstravik/shepherdr) | Mission control on the web: each space can have its own Assistant with editable role instructions; tasks are set in chat, each task gets its own agent and worktree, and after review it opens a PR or merges | herdr-core ≥ 0.1.17 | Medium: the space-level Assistant and editable role instructions are close to a profile; the README does not mention staff × project memory, nor reusing the same agent identity across spaces | MIT / 1,113 |
| [brunna](https://github.com/imaknas/brunna) | A multi-project runner: agents take notes as they work, consolidated into project state every night; a mailbox between projects; human-only decisions are collected into a list | The core runs on its own; `integrations/herdr` is a mod panel | High: cross-session memory and handoff between projects. Difference: memory is per project, not per agent | Apache-2.0 / 2 |
| [agenttrail](https://github.com/sodiumsun/agenttrail) | "Local observability for AI coding agents": draws a card map from `PLAN.md` showing which agent is on which card; reads agent logs only | Ships its own Herdr desktop mod | Medium: the same kind as crew's Team flow (visibility only), not identity, memory, or handoff | MIT / 1,000 |
| [herdr-agent-flow](https://github.com/MarcozVD/herdr-agent-flow) | A live graph of agent relations in the current space: the orchestrator, the agents it assigned and their models, and the messages they exchange | herdr-app mod | High: almost exactly crew's Team flow | MIT / 11 |
| [control-tower](https://github.com/daderoode/control-tower) | A task board in a single Rust binary + SQLite, with manager / lead / task levels; agents can only write through checked commands | Old herdr CLI | Medium: assignment and report constraints; not memory or handoff | No LICENSE / 1 |
| [the-bowery](https://github.com/Techneosis/the-bowery) | "Courier network": every dispatched agent has a name, and every errand is recorded | Old herdr ≥ 0.9.5 | Medium: named agents and records | MIT / 0 |
| [posse](https://github.com/Thanhbinh1905/posse) | A Lead assigns work to several Workers, each in its own worktree, then reviews and delivers the results; says it was inspired by firstmate | Herdr protocol 22+ | Medium: assignment; not memory or handoff | MIT / 2 |

There is also a batch of mods / layouts that show "who is doing what", for example [herdr-kelpie](https://github.com/mjanjic01/herdr-kelpie) (a kanban board), [mothership](https://github.com/hassox/mothership) (an agent list nested by leader), and [herdr-coban](https://github.com/ozcberkay/herdr-coban)'s tab-notes (one Markdown note per tab).

Summary:

- **Assignment and visibility are already common in the ecosystem**: `hc run` / `hc send` / `hc wait` themselves, firstmate, Shepherdr, posse, and the panels and graphs above. crew's Team flow belongs to this group, not a point of difference.
- **None of the tools in the table stores memory and handoff per staff member**: memory is either per project (brunna) or tied to a task or space (firstmate, Shepherdr). crew's difference is: staff profiles, staff × project memory and handoff, injected together at start, and `crew revive` reattaching the original session after a restart.
- When using only hc, the most common approach is to write it yourself: AGENTS.md, status documents, scripts, or one agent acting as a housekeeper. For the difference, see the [FAQ](faq.md#other-questions) "why not just write it in AGENTS.md for the agents to read".

## Outside the herdr ecosystem

OpenRig, Paperclip, Orca, cmux, claude-mem, ai-memory, PowerContext, and TeamAI do not run on herdr; most start their own processes or ship a resident service.

- "The README doesn't mention it" does not mean it's missing: other documents of each product (for example Orca's bots docs, OpenRig's rig spec) were not read.
- README snapshots: claude-mem and cmux on 2026-11-25, the rest on 2026-11-23. "L" line numbers in the table below refer to lines in the snapshot and go stale after a product update; when quoting, write "the README as of 2026-11".
- Most of these tools are not at the same layer as crew.

### Conclusion

Taken one at a time, some other tool has done each item:

| Claim | Counterexample (README location) |
|---|---|
| an agent has a long-lived identity | OpenRig's seat (L405), Paperclip's roles / titles (L265), Orca's bot `SOUL.md` (L220) |
| an agent has its own memory | Orca's bot `MEMORY.md` (L220) |
| memory writes are gated and can be undone | PowerContext's review and recoverable revisions (L57, L76, L98); ai-memory's privacy boundary, audit log, version chain (L68, L80, L96) |
| handoff per project | ai-memory's typed handoff (L33-34); PowerContext's Handoff (L64-72) |
| works across pi / Claude Code / Codex | OpenRig (L381), TeamAI (L131), claude-mem (L191), ai-memory (L143), Orca (L251) |
| data is plain files | TeamAI is a git repository (L22); ai-memory's body is Markdown (L61) |

So crew does not claim "nobody else can do this". Among the 8 products checked in the table below, none does all five of these **at the same time** in its README:

1. every agent is a named staff member with its own profile;
2. memory belongs to that staff member and is written by it, with checks on write (entry count and character limits, secrets refused, changes logged, undoable);
3. one handoff per project, attached to staff × project;
4. at start the same tool writes the profile, this project's memory, and the handoff into the system prompt of pi / Claude Code / Codex;
5. the data is plain text files on the local machine, with no database and no resident process.

### Details

Key: ✅ the README states it explicitly; 🟡 partially done or a different form; — not mentioned in the README (not the same as missing).

| Capability | OpenRig | Paperclip | Orca | cmux | claude-mem | ai-memory | PowerContext | TeamAI |
|---|---|---|---|---|---|---|---|---|
| agent identity | ✅ seat "identity and authored context remain" (L405) | ✅ roles, titles, reporting lines (L265) | ✅ the bot's `SOUL.md` (L220) | — | 🟡 per project, not per agent | 🟡 per person or project (L56-58) | 🟡 Scope does not represent an agent (L40) | 🟡 agent definitions can be shared (L22) |
| individual memory | — | 🟡 roadmap "Memory / Knowledge" (L523) | ✅ the bot's `MEMORY.md` (L220) | — | 🟡 per project, the observer writes automatically (L130, L273-275) | 🟡 shared per project, handoff per person (L56-58) | 🟡 per Scope (L40) | 🟡 learnings, beta (L107) |
| write gating | — | 🟡 approvals exist, for tasks and config (L216) | — | — | 🟡 manual `<private>` marking (L229) | 🟡 typed privacy boundary scrubbing (L68) | ✅ Experience / Skill are reviewed before use (L76, L98) | — |
| undo / history | 🟡 topology snapshots and restore (L333, L408), for topology | 🟡 config can be rolled back (L216) | — | — | — | ✅ audit log (L96), version chain `restore-page` (L80) | ✅ recoverable after forgotten, revisions are immutable (L57) | 🟡 git |
| handoff | — | 🟡 context attached to tasks (L143, L214) | — | — | 🟡 "human handoffs" (L226) | ✅ typed, with an owner, claimable once (L33-34) | ✅ four-step handshake (L64-72) | — |
| pi / Claude Code / Codex | ✅ (L381) | 🟡 Claude Code / Codex, pi not listed (L265) | ✅ (L238-252) | 🟡 session restore supports Claude Code / Codex and others (L298-308) | ✅ (L130, L191) | ✅ (L143 etc.) | 🟡 Claude Code / Codex | ✅ (L131 etc.) |
| storage | SQLite (L375) | Embedded PostgreSQL (L420) | bot memory is Markdown, the rest not mentioned | — | SQLite + Chroma (L261, L289) | a Markdown wiki is the body, the database is a derived index (L61) | SQLite / seekdb (L162) | git repository (L22) |
| runtime form | HTTP daemon (L366-371) | Node server (L43, L441) | desktop app, can be configured with a remote server (L24, L80) | macOS app (L2) | local worker HTTP service (L287) | server (L51, L479-482) | server (L174) | not mentioned in the README |

Product repositories (README taken from the default branch):
[mvschwarz/openrig](https://github.com/mvschwarz/openrig) ·
[paperclipai/paperclip](https://github.com/paperclipai/paperclip) ·
[stablyai/orca](https://github.com/stablyai/orca) ·
[manaflow-ai/cmux](https://github.com/manaflow-ai/cmux) ·
[thedotmack/claude-mem](https://github.com/thedotmack/claude-mem) ·
[akitaonrails/ai-memory](https://github.com/akitaonrails/ai-memory) ·
[oceanbase/powercontext](https://github.com/oceanbase/powercontext) ·
[Tencent/teamai-cli](https://github.com/Tencent/teamai-cli)

## Sources for the crew column

| Claim | Source |
|---|---|
| staff members have profiles | `~/.crew/staff/<name>/profile.toml`, `PROFILE.md` ([DESIGN "Directory"](../DESIGN.md#目录) (Chinese)) |
| memory belongs to the staff member and is written by it | one `memory.toml` per staff member; entries may carry `project` and are filtered by the current project at injection ([DESIGN item 8](../DESIGN.md#决定) (Chinese), `Memory::for_injection`, `src/memory/mod.rs`); staff write through `crew mem` or the `crew_mem_*` tools of `crew mcp` (`src/mcp/tools.rs`) |
| write limits | 300 characters per entry, 6000 characters total, at most 40 entries (`ENTRY_MAX_CHARS` / `TOTAL_MAX_CHARS` / `MAX_ENTRIES`, `src/memory/mod.rs`) |
| secrets refused on write | writes to memory, handoff, and profile all pass `secrets::check` (`src/memory/log.rs`, `src/handoff.rs`, `src/staff/profile.rs`, `src/manage.rs`, `src/staff/hire.rs`) |
| change log and undo | `memory.log` (JSONL, append-only) records the entry before and after each change; `crew mem <staff> log` / `undo`, and an undo can itself be undone (`src/memory/log.rs`) |
| staff × project handoff | `handoffs/<project-key>.md`; written with `crew handoff <staff> --from <file>` or the MCP tool `crew_handoff_write` |
| injected once at start | `crew run` computes the system prompt on the fly: member protocol, profile, this project's memory, handoff (handoff limit `HANDOFF_MAX_CHARS = 8000`, `src/launch/prompt.rs`) |
| supported agents | pi is a first-class citizen, claude and codex are best-effort; differences are listed in `crew agents` ([DESIGN item 7](../DESIGN.md#决定) (Chinese)) |
| no resident process | [DESIGN item 1](../DESIGN.md#决定) (Chinese): `crew serve` runs in the foreground, `crew mcp` is started per session by the agent over stdio |
| no sandbox | [DESIGN item 9](../DESIGN.md#决定) (Chinese) |
| parallelism and processes are left to herdr | [DESIGN item 3](../DESIGN.md#决定) (Chinese) |
