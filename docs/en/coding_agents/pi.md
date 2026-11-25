<!-- i18n: source=docs/coding_agents/pi.md source-sha256=df3751eb01af source-commit=ad11052 -->
# pi

[中文](../../coding_agents/pi.md) | English

> Last checked: 2026-11-26 / `e69fb05` (local pi 1.6.0). For the mechanisms shared by all three see [README](README.md).

pi is crew's **first-class citizen**: every feature is designed and measured on pi first. When in doubt, pick it.

## Support

| Feature | Supported | Notes |
|---|---|---|
| System prompt | ✅ | `--append-system-prompt <text>`; on native Windows the path to a temp file is passed (pi reads the file when the argument is an existing file) |
| First message (assign) | ✅ | `-- "任务文件：<path>\n\n<full text>"` at the end of argv |
| Model | ✅ | `model` in `profile.toml` → `--model <value>` |
| Session ID | ✅ preset by crew | `--session-id <uuid>`, also written to the hc label `crew.session` |
| `crew revive` reattach | ✅ | `--session <id>` |
| Status reporting | ✅ | an extra env var `PI_PROGRAM_STATUS=1` is injected; pi reports "working / idle" to hc, which is what lets `hc wait` wait for it to go idle |
| Team flow | ✅ | recognizes `pi session v3` |

**Measured argv** (`crew run pi-dev --task task.md --dry-run`, temporary `HOME` / `CREW_HOME`, long arguments elided):

<!-- i18n: translated-code -->
```text
hc run --bg --json --name pi-dev-proj --cwd <project> \
  --label crew=1 --label crew.staff=pi-dev --label crew.project=<key> --label crew.session=<uuid> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=pi-dev PI_PROGRAM_STATUS=1 \
  pi --session-id <uuid> \
     --append-system-prompt "## 成员规程 …（about 1500 characters）" \
     --model prov/m1 \
     --skill <CREW_HOME>/staff/pi-dev/skills/notes \
     -e <CREW_HOME>/cache/pi-extension/pi-dev.js \
     -- "任务文件：<task file>\n\n<full task text>"
```

Foreground interactive mode (without `--task`) starts with `/usr/bin/env` and has no `--session-id`, no `--`, and no first message.

<details><summary>Evidence</summary>

- `src/agent/pi.rs`; tests `agent::pi::tests::argv_exact`, `agent::pi::tests::session_args`, `agent::pi::tests::message_after_double_dash`, `agent::pi::tests::windows_argv_uses_prompt_path`.
- DESIGN item 7, PLAN §3.4, §4.15.
- Measurement: this check used a fake agent plus `--dry-run`, see the check report.
</details>

## MCP support

- **Memory and handoff do not go through MCP.** pi has no start argument to register an MCP server for one session only, and a global registration would make all your pi sessions start `crew mcp`, so crew does not register `crew mcp` for pi. A staff member uses the CLI form given in the system prompt:

  <!-- i18n: translated-code -->
  ```text
  <absolute path to crew> mem pi-dev add "<one sentence>" [--project <project root>]
  <absolute path to crew> handoff pi-dev --from <handoff file> [--cwd <project directory>]
  ```

  Identity comes from `CREW_STAFF`, injected at start.
- **Extra MCP for a staff member** (`[mcp.*]` in `config.toml`, the staff-private `mcp.toml`, `mcp = [...]` in the profile): crew rewrites a pi extension `<CREW_HOME>/cache/pi-extension/<staff>.js` on every start and loads it with `-e`. Each server is one line `pi.registerMcpServer(...)` in the extension and only applies to this session. Measured output:

  <!-- i18n: translated-code -->
  ```js
  // extra MCP extension crew generates for the staff member pi-dev: rewritten on every start, do not edit by hand
  pi.registerMcpServer("kanzo", {"command":"kanzo-mcp","args":["--stdio"],"env":{"KANZO_PROFILE":"dev"}});
  pi.registerMcpServer("docs", {"url":"http://127.0.0.1:9000/mcp"});
  ```

  When a staff member has no extra MCP, `-e` is not passed and the old extension file is removed.
- MCP you configure in `~/.pi/agent/mcp.json` (and in a trusted project's `.pi/mcp.json`) keeps working; crew does not touch it.
- `${VAR}` in `env` and `headers` is expanded by pi (stated in pi 1.6's docs; crew passes it through as-is).

<details><summary>Evidence</summary>

- DESIGN item 8, QUESTIONS Q11 (option C: pi uses the CLI); `AgentKind::memory_tool`, `base_note` in `src/agent/mod.rs`; the "memory" section of `prompts/protocol.md`.
- Extension: `src/agent/pi.rs`; tests `agent::pi::tests::extension_flag_after_skills`, `agent::pi::tests::extension_file_registers_servers`. PLAN §3.5.
- pi 1.6's own `docs/mcp.md` (`registerMcpServer` only affects the current session; `${VAR}` expansion).
</details>

## Skill support

- **Pinned skills fully supported, appended.** For every skill of a staff member (`skills` in `profile.toml`, the staff-private `skills/`) that pi cannot discover by itself, crew passes one `--skill <dir>`; crew does not pass `--no-skills`, so the staff member still sees your user-level skills.
- pi scans `~/.pi/agent/skills` and `~/.agents/skills` itself; skills already there are not passed again (in the measurement above `code-review` is in `~/.agents/skills`, so it is not in argv).
- A skill with the same name but not the same copy is overridden by the one pi bundles; `crew run` warns on stderr and `crew lint` reports (example in [README](README.md#pinned-skills-rules-shared-by-all-three)).

<details><summary>Evidence</summary>

- DESIGN item 11; `native_skill_dirs` in `src/agent/mod.rs`; `split_native`, `shadowed_message` in `src/config/skills.rs`; tests `agent::tests::native_skill_dirs_per_agent`, `config::skills::tests::split_native_by_name`.
</details>

## Limitations

- Memory and handoff are CLI only; `crew_mem_*` does not appear in the staff member's MCP tool list.
- `runtime_changes=yes` in `crew agents` only says that pi has an extension mechanism; crew does not use it to change the prompt or the tools at runtime, and memory and handoff are injected once at start.
- The session directory is fixed at `~/.pi/agent/sessions/`; when `PI_CODING_AGENT_SESSION_DIR` is set, neither `crew revive` nor Team flow can find the session.
- Team flow only recognizes `pi session v3`; after pi changes its session format it may show "⚠ format changed" and crew needs updating.
- Native Windows: the npm-installed `pi.cmd` does not work, point `CREW_PI` at the native `.exe`; starting real pi on native Windows was **not measured**.

<details><summary>Evidence</summary>

- `session_file` in `src/agent/session.rs`, `windows_lookup`, `script_refused` in `src/agent/binary.rs`; `KNOWN_VERSIONS` in `src/agent/transcript/pi.rs`; DESIGN "later".
</details>

## Caveats

- The system prompt is in argv and visible to `ps` / `/proc/<pid>/cmdline`; do not put secrets into profiles, memory, or handoffs.
- Do not put `--model`, `--skill`, `--session-id`, `--append-system-prompt` and the like into `args` in `profile.toml`; crew refuses to start (full list in [README](README.md#arguments-you-cannot-put-in-profileargs)).
- Do not put servers used by only one staff member into pi's global MCP config; put them into crew's `config.toml` or the staff member's `mcp.toml`.
- Do not hand-edit the files under `<CREW_HOME>/cache/pi-extension/`; they are rewritten on every start.
