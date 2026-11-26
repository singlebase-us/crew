<!-- i18n: source=docs/coding_agents/codex.md source-sha256=ebed8dfffad3 source-commit=9da90d1 -->
# codex (Codex CLI)

[中文](../../coding_agents/codex.md) | English

> Last checked: 2026-11-26 / `9da90d1` (local codex-cli 0.169.0). For the mechanisms shared by all three see [README](README.md).

codex is **best effort** and the most limited: skills cannot be appended per session, the session ID cannot be preset, and native Windows is subject to a command-line length limit. Pick it only when a staff member does not need staff-private skills.

## Support

| Feature | Supported | Notes |
|---|---|---|
| System prompt | ✅ | `-c developer_instructions="<text>"` (TOML string escaping); on native Windows it is in argv **too** |
| First message (assign) | ✅ | `-- "任务文件：<path>\n\n<full text>"` at the end of argv (`-i/--image` takes several values, so `--` is required as a separator) |
| Model | ✅ | `model` → `-m <value>` |
| Session ID | ❌ cannot be preset | codex has no argument for a session ID; the hc label has no `crew.session` |
| `crew revive` reattach | ⚠ partial | find the session in `~/.codex/sessions/` by cwd + time and run `codex resume <id>`; otherwise `codex resume --last` |
| Standalone process | ✅ | `--no-daemon` is always added so codex runs as its own process and hc can track it |
| Team flow | ✅ | recognizes `codex 0.169.x`, `0.170.x` |

**Measured argv** (`crew run cx-dev --task task.md --dry-run`, with `args = ["-a", "never"]` in `profile.toml`, long arguments elided):

<!-- i18n: translated-code -->
```text
hc run --bg --json --name cx-dev-proj --cwd <project> \
  --label crew=1 --label crew.staff=cx-dev --label crew.project=<key> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=cx-dev \
  codex -c developer_instructions="## 成员规程\n\n…（about 1600 characters）" \
     -c mcp_servers.crew.command="<absolute path to crew>" \
     -c mcp_servers.crew.args=["mcp", "--staff", "cx-dev"] \
     -c mcp_servers.crew.env.CREW_HOME="…" \
     -c mcp_servers.crew.default_tools_approval_mode="approve" \
     -c mcp_servers.kanzo.command="kanzo-mcp" \
     -c mcp_servers.kanzo.args=["--stdio"] \
     -c mcp_servers.kanzo.env.KANZO_PROFILE="dev" \
     -c mcp_servers.docs.url="http://127.0.0.1:9000/mcp" \
     -m gpt-5 --no-daemon -a never \
     -- "任务文件：<task file>\n\n<full task text>"
```

On reattach, `resume <id>` or `resume --last` goes before all other arguments (the `codex resume` subcommand accepts the same `-c`, `-m`, `--no-daemon`).

<details><summary>Evidence</summary>

- `src/agent/codex.rs`; tests `agent::codex::tests::argv_exact_has_no_daemon`, `agent::codex::tests::resume_args`, `agent::codex::tests::developer_instructions_toml_roundtrip`, `agent::codex::tests::interactive_argv_exact`, `agent::codex::tests::find_session_by_cwd_and_time`.
- revive: PLAN §4.15; `revive_claude_and_codex_resume_args` in `tests/cli_revive.rs`.
</details>

## MCP support

- **Memory and handoff**: crew uses a set of `-c mcp_servers.crew.*` to register `crew mcp` for this one session, with the same tools as claude: `crew_profile`, `crew_mem_*`, `crew_handoff_write`. In a staff session the `crew` CLI is read-only (DESIGN item 22). Measured (codex-cli 0.169.0, `--sandbox workspace-write`, `CREW_HOME` outside the writable roots): `touch <CREW_HOME>/x` in the shell fails with `Read-only file system`, while `crew_mem_add` through MCP writes successfully — the MCP server is not inside codex's command sandbox.
- **Approval**: staff members commonly use `-a never` (never ask), while codex treats MCP tool calls as needing approval by default, so every `crew_mem_*` call was refused (the error from the trial: `MCP tool call requires approval, but approval policy is never`). So crew adds `mcp_servers.crew.default_tools_approval_mode="approve"` and lets it through **for the `crew` server only**; your global `approval_policy` and the approval of other servers are unchanged.
- **Extra MCP for a staff member**: one `-c` per field. stdio uses `command`, `args`, `env.<variable>`; HTTP uses `url`, `http_headers.<header>`. crew does **not** let extra servers through approval — under `-a never` codex refuses their tool calls (inferred from the trial error above, **not measured for extra servers**). If you need them, run the staff member in a mode that can approve, or set approval for that server in codex's own `config.toml` (which applies to all codex sessions).
- `-c` **appends / overrides** same-named keys: other `mcp_servers` you configured in `~/.codex/config.toml` are still loaded; same-named ones are overridden by crew's values.
- Whether `${VAR}` is expanded by codex: **not measured**; crew passes it through as-is.

<details><summary>Evidence</summary>

- MCP argument generation and its comments (why approval is let through) in `src/agent/codex.rs`; tests `agent::codex::tests::mcp_args_toml_parse`, `agent::codex::tests::extra_mcp_overrides_toml_parse`; `base_note` in `src/agent/mod.rs`.
- PLAN §3.5.
</details>

## Skill support

- **Skills cannot be appended per session** (`fixed_skills=no` in `crew agents`). codex only knows the `~/.agents/skills` and `~/.codex/skills` it scans itself; there is no argument to add another directory.
- So for codex staff, crew **only validates**: every skill of the staff member (`skills` in `profile.toml` and everything in the staff-private `skills/` directory) must already be in those two directories (compared by real path; skillshare symlinks count as the same copy). Otherwise `crew run` refuses to start (exit 1) and `crew lint` reports. Measured:

  ```text
  staff/cx-bad/profile.toml: codex cannot load skill my-check ($S/extra/my-check): codex only discovers skills in $S/h/.agents/skills, $S/h/.codex/skills; hint: put this skill into one of the directories above (e.g. sync it to ~/.agents/skills with skillshare), or remove it from skills in profile.toml / the staff-private skills/ directory, or switch the staff to pi / claude
  ```

- This means codex staff **have no truly private skills**: a skill put into `~/.agents/skills` is visible to all codex (and pi) sessions.

<details><summary>Evidence</summary>

- DESIGN item 11; `src/launch/run.rs` (refuses when `!kind.fixed_skills()` and `split.pass` is non-empty); `unloadable` in `src/config/skills.rs`; `src/lint.rs`; tests `agent::tests::table_marks_codex_without_fixed_skills`, `agent::tests::native_skill_dirs_per_agent`.
</details>

## Limitations

- **The session ID cannot be preset.** `crew revive` finds "the earliest session in `~/.codex/sessions/` with the same cwd and a start time between 5 seconds before and 10 minutes after the terminal was created"; with several codex sessions started in the same directory in a short time it may reattach to the wrong one. When none is found it falls back to `codex resume --last` (the most recent session in the same cwd), with a note on stderr. After reattaching, use `hc read` to confirm it is the right conversation. `resume --last -- <message>` on a real codex was **not measured**.
- The session directory is fixed at `~/.codex/sessions/`; when `CODEX_HOME` is set, neither `crew revive` nor Team flow can find the session.
- Team flow only recognizes session files whose `cli_version` starts with `0.169.` or `0.170.`; a newer codex is still drawn as long as the fields are complete, and shows "⚠ format changed" when fields are missing.
- **On native Windows the system prompt cannot go through a file.** When the whole command line exceeds 30000 UTF-16 code units crew **refuses to start** (exit 1) and **does not truncate**; the error lists the size of each part as "system prompt / first message / MCP config / other" and suggests trimming memory or handoff, or running in WSL2. Memory and handoff grow quickly and easily exceed it, so running codex staff in WSL2 is recommended. On native Windows the `note` of `crew agents --json` ends with a reminder about this.
- Native Windows: the npm-installed `codex.cmd` does not work, point `CREW_CODEX` at the native `.exe`; starting real codex on native Windows was **not measured**.

<details><summary>Evidence</summary>

- `find_session` in `src/agent/codex.rs`; `KNOWN_VERSIONS` in `src/agent/transcript/codex.rs`; `src/flow/reader.rs` (the format-change condition).
- `WINDOWS_CMDLINE_BUDGET` (30_000), `check_cmdline_budget` in `src/launch/cmdline.rs`; tests `launch::cmdline::tests::codex_prompt_over_windows_budget_refused_with_hint`, `launch::cmdline::tests::codex_prompt_within_windows_budget_allowed`, `agent::tests::codex_note_mentions_budget_only_on_windows`; DESIGN item 16.
</details>

## Caveats

- **Trust confirmation on the first entry into a directory**: codex may stop at a trust confirmation the first time it starts in a project directory; crew adds no skip flag. After assigning, look with `hc read <address>` first (**not measured in this check**; based on the experience entry "after assigning" in the teamup manual).
- Approval / sandbox arguments such as `-a never` can go into `args` in `profile.toml` (crew does not care); `--model`, `-m`, `--no-daemon`, `developer_instructions`, `--resume` and the like are controlled by crew, and writing them makes crew refuse to start. When using `crew hire` with an argument that starts with `-`, write it as `--arg=-a --arg=never` (`--arg -a` is taken as another option).
- The system prompt and the MCP config are both in argv and visible to `ps` on any platform.
- Do not expect a running codex staff member to see memory or handoff you just changed: it is injected only once, at start.
