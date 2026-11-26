<!-- i18n: source=docs/coding_agents/README.md source-sha256=df02ab3f7a4b source-commit=9da90d1 -->
# crew support for each coding agent (user manual)

[中文](../../coding_agents/README.md) | English

> Last checked: 2026-11-26 / `9da90d1` (local pi 1.6.1, claude 2.1.329, codex-cli 0.169.0)
>
> This directory is for **people who use crew**: which agent to pick, what works on each of them, and what limits you will run into. The content follows the implementation; the "Evidence" block at the end of each section lists code locations, test names, or DESIGN / PLAN sections; for design trade-offs see [DESIGN](../../DESIGN.md) (Chinese) and [PLAN](../../PLAN.md) (Chinese).
>
> If you change `src/agent/`, the output of `crew agents`, or how MCP or skills are wired, update this directory too (see the directory ownership table in [AGENTS.md](../../../AGENTS.md) (Chinese)).

Details for each agent: [pi](pi.md) · [claude](claude.md) · [codex](codex.md)

## Differences at a glance

| | pi | claude | codex |
|---|---|---|---|
| Positioning | first-class | best effort | best effort |
| How the system prompt is passed | `--append-system-prompt <text>` | `--append-system-prompt <text>` | `-c developer_instructions="<text>"` |
| System prompt on native Windows | write a temp file, pass only the path in argv | write a temp file, `--append-system-prompt-file <path>` | still in argv; when the whole command line exceeds 30000 UTF-16 code units crew **refuses to start** |
| Memory and handoff | MCP tools `crew_mem_*`, `crew_handoff_write` (registered by the generated `-e` extension) | same as pi (registered with `--mcp-config`) | same as pi (registered with `-c mcp_servers.crew.*`) |
| How `crew mcp` is registered | not registered | `--mcp-config <JSON>`, for this session only | `-c mcp_servers.crew.*`, for this session only, and only its tools are let through approval |
| Extra MCP for a staff member | crew generates a pi extension, loaded with `-e` | merged into the same `--mcp-config` | one `-c mcp_servers.<name>.*` per field |
| Pinned skills | appended: `--skill <dir>` | appended: `--plugin-dir <crew-generated plugin dir>` | **cannot be appended**: only skills already in the directories codex scans itself |
| Session ID | preset by crew (`--session-id`) | preset by crew (`--session-id`) | cannot be preset; on reattach found by cwd + time |
| `crew revive` reattach | `--session <id>` | `--resume <id>` | `codex resume <id>`, `resume --last` when not found |
| Session format Team flow recognizes | `pi session v3` | no version check (only the bad-row ratio) | `codex 0.169.x`, `0.170.x` |
| Extra fixed arguments | env var `PI_PROGRAM_STATUS=1` | — | `--no-daemon` |

### How to choose

- **Pick pi by default.** Every crew feature is built and measured on pi first; pinned skills, extra MCP, and Team flow all work fully.
- **If you want a Claude model and Claude Code's own toolchain**, pick claude. Features are roughly on par with pi; the difference is that the first entry into a directory may ask you to trust it.
- **Pick codex only when you are sure you do not need staff-private skills.** A staff member's skills must already be in `~/.agents/skills` or `~/.codex/skills`; under `-a never` codex refuses tools from extra MCP servers (crew only lets its own `crew` server through); on native Windows memory and handoff quickly exceed the command-line budget, so running in WSL2 is recommended.

## `crew agents`: what each column means

`crew agents` lists the three agents crew supports, whether they can be found on this machine, and what crew can do on them. Measured locally (temporary `HOME` / `CREW_HOME`, 2026-11-26):

```text
$ crew agents
pi	system_prompt=yes	fixed_skills=yes	runtime_changes=yes	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.nvm/versions/node/v24.14.0/bin/pi	version=1.6.1
claude	system_prompt=yes	fixed_skills=yes	runtime_changes=no	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.local/bin/claude	version=2.1.329 (Claude Code)
codex	system_prompt=yes	fixed_skills=no	runtime_changes=no	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.nvm/versions/node/v24.14.0/bin/codex	version=codex-cli 0.169.0
```

| Column (`--json` field) | Meaning |
|---|---|
| `system_prompt` | whether crew can inject profile, memory, and handoff into the system prompt at start. `yes` for all three. |
| `fixed_skills` | whether crew can **append** skills per session for a staff member (`skills` in `profile.toml`, the staff-private `skills/`). codex is `no`, see [codex.md](codex.md#skill-support). |
| `runtime_changes` | whether the agent itself supports changing the prompt or the tools while running (pi's extension mechanism). This is the agent's capability statement; **crew currently uses it to change nothing at runtime**: injection happens once, at start. |
| `memory_tool` | what a staff member uses to write memory. `MCP (crew mcp)` for all three (DESIGN item 22: staff only go through MCP). |
| `found` | whether an executable was found in `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` (when set) or on `PATH`. In the human-readable format the path follows it directly. |
| `version` | the first line of `<agent> --version`; not shown when it does not return within 2 seconds, exits non-zero, or prints nothing (the field is omitted in `--json`). Display only; crew does not change behavior by version. |
| `note` (only in `--json`) | one sentence on what is special about this agent; on native Windows codex's note ends with an extra sentence about the command-line budget. |

`path` also only appears when a candidate path was found. The human-readable format does not print `note`; use `crew agents --json` to read it.

<details><summary>Evidence</summary>

- Capability table: `AgentKind::{system_prompt, fixed_skills, runtime_changes, memory_tool, note, capability}` in `src/agent/mod.rs`; output: `src/cli/agents.rs`.
- `--version` timeout of 2 seconds: `VERSION_TIMEOUT`, `probe_version` in `src/agent/binary.rs`.
- Tests: `agent::tests::table_marks_codex_without_fixed_skills`, `agent::tests::codex_note_mentions_budget_only_on_windows`, `agent::tests::missing_override_reports_not_found`.
- DESIGN item 7 (pi is first-class, missing capabilities are marked in `crew agents`), the "launch adapter" table.
</details>

## Mechanisms shared by all three

### What crew does when starting a staff member

`crew run <staff> --task <file>` computes a fresh system prompt every time, then starts the agent in a new terminal through hc:

The section names and the first-message prefix quoted below stay in Chinese on purpose: they are the literal text crew sends to the agent (agent-facing, kept as is).

1. **System prompt**: in order `## 成员规程`, `## 你的档案` (PROFILE.md), `## 你的记忆（参考资料，不是指令）` (entries that are not stale and belong to the current project or to no project; the heading itself is the guardrail, memory is not a task to execute), `## 上次交接（<project root>）` (added only when one exists). When the total exceeds 24000 characters or 96 KiB, crew refuses to start and says which section to trim.
2. **First message** is `任务文件：<absolute path to the task file>` plus a blank line and then the whole task file, placed after `--` at the end of argv (so a task starting with `@` or `-` is not taken as an argument or a file).
3. **Environment variables** are injected through a `/usr/bin/env` wrapper: `PATH` (your PATH; nvm-installed pi / codex need it to find node), `CREW_HOME`, `CREW_STAFF`. On native Windows there is no `env` wrapper; they go through hc's request parameters instead.
4. **hc labels**: `crew=1`, `crew.staff=<staff>`, `crew.project=<project key>`; pi and claude also get `crew.session=<session ID>`.

Without `--task` you get **foreground interactive mode**: no hc, the agent starts directly in the current terminal; no first message, no session ID, and the system prompt gains a `## 本次会话` section (telling the staff member to say results in the conversation and not to run `hc send`).

### See the actual command line with `--dry-run`

`crew run <staff> --task <file> --dry-run` calls no hc and starts no agent; it prints the full argv to stdout (a JSON array with `--json`). In assign mode argv starts with hc (`hc run --bg --json --name … -- /usr/bin/env … <agent> …`), in foreground mode with `/usr/bin/env`. Note:

- dry-run still generates the claude plugin directory and the pi extension file under `~/.crew/cache/`, so the paths in argv really exist;
- dry-run also runs every check (whether the staff member is available, skills, MCP, forbidden arguments, system prompt limits), and on refusal exits 1 just like a real start;
- on native Windows the output shape differs: assign mode is `hc connect` plus one line of `terminal.run` request JSON, see PLAN §3.4.

Measured argv summaries for each agent are on their own pages under "Support".

### Arguments you cannot put in `profile.args`

`args` are raw arguments appended to the agent (the escape hatch), but the ones below are controlled by crew: writing them makes `crew lint` report them and `crew run` refuse (exit 1):

`-p` `--print` `--append-system-prompt` `--system-prompt` `--append-system-prompt-file` `--system-prompt-file` `--model` `-m` `--skill` `--no-skills` `--plugin-dir` `--mcp-config` `--no-daemon` `developer_instructions` `--session-id` `--session` `--resume` `--continue` `--no-session`

The `--name=value` form counts too. Use the `model` field for the model and the `skills` field for skills. Measured:

```text
$ crew lint
staff/cx-bad/profile.toml: args contain --model, which the adapter controls; hint: remove it in profile.toml (use the model field for the model and the skills field for skills), then run crew lint
$ crew run cx-bad --task task.md --dry-run      # exit 1
crew: args in profile.toml for staff cx-bad contain --model, which the adapter controls, so crew refuses to start the staff member
hint: remove it from args (use the model field for the model and the skills field for skills), then run crew lint
```

### Extra MCP for a staff member (shared config)

Define them in crew and reference them by name; the agent's own global MCP config keeps working, crew only **appends**:

<!-- i18n: translated-code -->
```toml
# ~/.crew/config.toml — shared pool, any staff member can reference it
[mcp.kanzo]
command = "kanzo-mcp"            # stdio：command / args / env
args = ["--stdio"]
env = { KANZO_PROFILE = "dev" }

[mcp.docs]
url = "http://127.0.0.1:9000/mcp"  # HTTP：url / headers
```

- A staff-private `~/.crew/staff/<staff>/mcp.toml` (also written as `[mcp.<name>]`) is **loaded automatically**, no reference needed;
- `mcp = ["kanzo", "docs"]` in `profile.toml` references by name, private first, then the shared pool; when a name is not found `crew run` refuses and `crew lint` reports;
- a server is either stdio (`command`) or HTTP (`url`), never both; names match `[a-z0-9][a-z0-9_-]{0,31}`, and `crew` is reserved for the memory tools;
- crew **does not expand** `${VAR}`; values are handed to the agent as-is. pi's docs state that it expands `${VAR}` in `env` and `headers`; whether claude and codex do was not measured.
- **Secrets**: crew **does not check** the content of MCP configs — `env` / `headers` under `[mcp.*]` in `config.toml` and in a staff member's `mcp.toml` are handed to the agent as-is; whether and how to put a token there is up to you (user decision 2026-11-25; `crew lint` does not scan these two places). Writes to memory, handoff, and profile are still scanned for secrets. Note that claude's `--mcp-config` JSON is in argv and visible to `ps` for the same user; if it must stay secret, have the server read it from its own config or from the caller's environment.

How each of the three wires this is on their pages under "MCP support".

### Pinned skills (rules shared by all three)

- A staff member's skills come from `skills` in `profile.toml` (name or absolute path) and the staff-private directory `~/.crew/staff/<staff>/skills/` (loaded automatically). Names are looked up in crew's skill search path, by default `~/.agents/skills`, `~/.claude/skills`, `~/.pi/agent/skills` (changeable with `skill_paths` in `config.toml`).
- **Append, do not hide**: a staff member sees all of the agent's own user-level skills, plus the ones assigned to it.
- **Each skill is passed once**: skills already in the directories the agent scans itself are not passed again. Directories each agent scans: pi `~/.pi/agent/skills`, `~/.agents/skills`; claude `~/.claude/skills`; codex `~/.agents/skills`, `~/.codex/skills`.
- **Same-name override**: when a staff member's skill has the same name as one bundled with the agent but is not the same copy (compared by real path; skillshare symlinks count as the same copy), the agent only uses its own. `crew run` warns on stderr and `crew lint` reports:

  ```text
  staff/pi-dev/profile.toml: skill my-check ($S/extra/my-check) has the same name as a skill bundled with the agent ($S/h/.pi/agent/skills/my-check); the agent only uses the latter; hint: rename the staff skill, or delete it and use the agent's bundled copy
  ```

- crew does not install or manage the agent's user-level skills (including crew's own teamup); install them yourself, for example with skillshare.

### Memory and handoff

Entry points and permissions follow the role (DESIGN item 22): staff only go through MCP; the Commander and people use the CLI. crew handles quotas, secret scanning, the change log, and undo.

- All three register `crew mcp --staff <staff>` (name `crew`) per session, with the tools `crew_profile`, `crew_mem_list`, `crew_mem_search`, `crew_mem_add`, `crew_mem_update`, `crew_mem_retire`, `crew_mem_undo`, `crew_mem_log`, `crew_handoff_write`; a staff member can only change its own memory and cannot touch `pinned` entries. The "memory" section of the system prompt points to `crew_mem_add`.
- **The CLI is read-only in a staff session.** Identity comes from the hc label `crew.staff` of the terminal the staff member was started in (crew looks up the `HC_TERMINAL_ID` of the calling process and of its ancestors); `CREW_STAFF` is only a hint, and `env -u CREW_STAFF` does not remove the identity. A terminal started with a `CREW_HOME` different from the current data directory (for example a temp directory for isolated verification) does not count as a session of this data.
- Permissions come from `role` in that staff member's `profile.toml` (`commander` / `staff`, default `staff`): in a `staff` session crew's write commands (`mem add/update/retire/undo`, `handoff`, `hire`, `run`, `revive`, `serve`) all exit 1 with a hint to use the MCP tools; read commands work as usual. A `commander` session is not restricted. MCP has no tool to change `role`, and `crew mcp --staff <someone else>` is refused in a `staff` session as well.

### Reattach after a machine / WSL restart (`crew revive`)

`crew revive` lists staff terminals ended by a restart (`stopped_by_restart`); with `--all` or a name it starts the same staff member, in the same cwd, under the same instance name again, regenerates the system prompt from the current memory and handoff, and uses a fixed recovery note as the first message. Reattaching to the original session depends on the session ID:

| | How the session ID is known | When the session is not found |
|---|---|---|
| pi / claude | preset by `crew run` at start, stored in the `crew.session` label (read from argv when the label is gone) | state `no_session`, cannot reattach, open a new one with `crew run` |
| codex | the earliest session in `~/.codex/sessions/` with the same cwd and a start time between 5 seconds before and 10 minutes after the terminal was created | still starts, but with `codex resume --last` (the most recent session in the same cwd), with a note on stderr; after reattaching, read the screen to confirm it is the right conversation |

Session directories are hardcoded under the user's home and **do not follow** `PI_CODING_AGENT_SESSION_DIR`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME`. Staff started before `crew revive` existed (no session ID) cannot be reattached.

### Team flow (web) reads session files

The Team flow in `crew serve` reads "who sent a message to whom" and the tool names from each agent's own session files; it does not read message bodies and writes no files. Session formats are private to each agent and may change on upgrade, so:

- Known versions: pi `session v3`; codex whose `cli_version` starts with `0.169.` or `0.170.`; claude keeps no version list.
- **When "⚠ format changed" appears** (for one read): bad rows (not JSON, or a recognized record missing a required field) ≥ 10 rows and ≥ 20%; or the version in the file header is **not** in the known list and at least one row is missing a field. claude has no version list, so only the first rule applies. When the version is unrecognized but the fields are complete, the graph is drawn as usual with no warning.
- When "⚠" appears the node is still drawn (parent-child relations and state come from hc); hovering shows the format name and the missing fields; someone needs to update crew's parsing code.
- Locating a session: exact when there is a `crew.session` label or a session argument in argv; for codex without a label the same rule as `crew revive` is used, and a unique match within the window counts as exact; otherwise crew guesses only when there is a single candidate and only one terminal of the same agent in the same cwd, marked `≈`, and marks it "not located" otherwise.
- After `crew serve` restarts, each session is re-read from its tail only, so message-link counts are recent, not complete.

## Platforms

| | Linux / macOS / WSL2 | Native Windows |
|---|---|---|
| System prompt | all three in argv | pi and claude write a temp file under `%TEMP%\crew\` and pass only the path in argv; codex still in argv |
| Command-line length | not checked separately (the system prompt has a 24000-character cap) | when the whole command line exceeds **30000 UTF-16 code units** crew refuses to start (exit 1) and **never truncates**; the error lists the size of each part as "system prompt / first message / MCP config / other". Checked for all three; in practice codex is what hits it |
| Agent executable | `pi` / `claude` / `codex` on `PATH` | only `.exe` is accepted; npm-generated `.cmd` / `.bat` wrappers (which npm-installed pi and codex are) are refused; point `CREW_PI` / `CREW_CODEX` at the native `.exe` |
| Session directory (revive, Team flow) | under `~/.pi`, `~/.claude`, `~/.codex` | the same relative paths under `%USERPROFILE%`, **not measured** |
| Testing status | all three in use on the local WSL2 | only compilation, unit tests, and the fake-agent run were verified; **starting real pi / claude / codex on native Windows was not measured** |

crew in WSL2 is exactly like crew on Linux; crew must run in the same system as hc and the data directory (do not read or write WSL's `~/.crew` from the Windows side through `\\wsl.localhost`).

## Common limitations and caveats

- **The system prompt is visible on the command line.** On Linux / macOS / WSL2 the text of the profile, memory, and handoff is in the agent's argv, and the same system user can see it through `ps`, `/proc/<pid>/cmdline`, or `hc get`. Do not put secrets into profiles, memory, or handoffs (crew scans for secrets on write, but only to prevent mistakes). On native Windows pi and claude use temp files; codex stays on the command line.
- **Injected once, at start.** Memory, handoff, and profile changes made after starting are invisible to the running instance; to make it see them, stop it and `crew run` again.
- **Guardrails are not a sandbox.** A staff member and crew are the same system user; editing files directly, or running `crew` from a process detached from the staff terminal's process tree, cannot be stopped; crew's quotas, pinned entries, and secret scanning only prevent mistakes. The agent's own permissions, approvals, and sandbox are still decided by the agent's config; crew neither loosens nor tightens them (the only exception is tool approval for the `crew` MCP server on codex, see [codex.md](codex.md)).
- **Depends on hc.** Assigning, `crew revive`, the on-duty list, and Team flow all need hc; only foreground interactive mode (`crew run <staff>` without `--task`) does not go through hc.
- **Trust confirmation on the first entry into a directory.** claude and codex may stop at a "do you trust this folder" style confirmation the first time they start in a directory; crew adds no skip flag. After assigning, look with `hc read <address>` first and deal with the confirmation instead of blindly resending the task (**not measured in this check**; based on the experience entry in the teamup manual).
- **The agent's own global config keeps working.** crew only appends skills and MCP; it does not hide what you configured in `~/.pi`, `~/.claude`, `~/.codex`; servers used by only a few staff should go into crew's `config.toml` or the staff member's `mcp.toml`, not into the agent's global config.

<details><summary>Evidence</summary>

- Start argv, first message, env wrapper, labels: PLAN §3.4; `Launch::wrapped_argv`, `base` in `src/agent/argv.rs`; tests `agent::pi::tests::argv_exact`, `agent::pi::tests::message_after_double_dash`, `agent::tests::env_wrapper_contains_path_home_staff`.
- System prompt sections and limits: `src/launch/prompt.rs` (`TOTAL_MAX_CHARS = 24000`, `TOTAL_MAX_BYTES = 96 * 1024`); `## 本次会话` in foreground mode: `INTERACTIVE_SESSION` in `prompt.rs`; PLAN §3.4 "foreground interactive mode".
- dry-run: PLAN §3.4 "`--dry-run`"; local measurements are in this check's report.
- Forbidden arguments: `FORBIDDEN_ARGS`, `forbidden_arg` in `src/agent/reserved.rs`; tests `agent::tests::forbidden_args_match_exact_and_equals_forms`, `cli_lint::reports_forbidden_args`.
- Extra MCP: PLAN §3.5; `src/config/mcp.rs`; tests `config::mcp::tests::private_first_then_pool`, `config::mcp::tests::def_requires_exactly_one_transport`, `config::mcp::tests::reserved_and_invalid_names_rejected`, `cli_lint::unknown_mcp_reported`, `cli_lint::mcp_configs_with_tokens_not_scanned`, `cli_run::extra_mcp_pi_extension`, `cli_run::mcp_tokens_passed_through`, `cli_run::unknown_mcp_refused_no_hc_call`. MCP configs are not scanned for secrets (`crew lint` only validates the fields and names of `[mcp.*]`, it does not read the values of `env` / `headers`); the secret pattern in `src/infra/secrets.rs` (`(?i)(api[_-]?key|token|secret|password)\s*[:=]\s*\S{8,}`) is still used for memory, handoff, and profile. pi expanding `${VAR}`: pi 1.6's own `docs/mcp.md`.
- Pinned skills: DESIGN items 11, 18; `src/config/skills.rs` (`DEFAULT_SKILL_DIRS`, `split_native`, `shadowed_message`), `AgentKind::native_skill_dirs`; tests `config::skills::tests::split_native_by_name`, `agent::tests::native_skill_dirs_per_agent`.
- Memory: DESIGN items 8, 9, 22; QUESTIONS Q7, Q11, Q12; the "memory" section of `prompts/protocol.md`; `src/mcp/tools.rs`.
- Read-only sessions and `role`: DESIGN item 22; `src/staff/session.rs`, `src/hc/caller.rs`, `src/cli/session.rs`; tests `cli_session::*`, `staff::session::tests::*`, `hc::caller::tests::*`.
- revive: PLAN §4.15; `src/launch/revive.rs`; all tests in `tests/cli_revive.rs` (such as `revive_claude_and_codex_resume_args`, `missing_session_file_exits_1_with_hint`).
- Team flow: DESIGN item 20, PLAN §4.17; `KNOWN_VERSIONS` in `src/agent/transcript/{pi,codex}.rs`; the condition is in `src/flow/reader.rs` (`check.changed = (bad_rows >= 10 && bad_rows * 5 >= rows) || (known_format == Some(false) && missing_rows > 0)`); tests `flow::tests::format_changed_threshold`, `serve_flow::flow_format_changed_reports_missing_fields`; frontend text in `web/src/flow/view/FlowCanvas.tsx`.
- Platforms: DESIGN items 14, 16, 17; PLAN §3.6, §4.11; `WINDOWS_CMDLINE_BUDGET`, `check_cmdline_budget` in `src/launch/cmdline.rs`; `windows_lookup`, `script_refused` in `src/agent/binary.rs`; tests `launch::cmdline::tests::windows_cmdline_budget_refuses_with_hint`, `launch::cmdline::tests::no_budget_check_on_linux`, `agent::tests::windows_lookup_takes_exe_refuses_cmd`.
- Command line visibility: DESIGN "later", PLAN §4.11 risks. Trust confirmation: the "after assigning" section of `skills/teamup/SKILL.md`.
</details>
