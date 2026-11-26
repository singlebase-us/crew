<!-- i18n: source=docs/coding_agents/claude.md source-sha256=70dc149b7990 source-commit=9da90d1 -->
# claude (Claude Code)

[中文](../../coding_agents/claude.md) | English

> Last checked: 2026-11-26 / `9da90d1` (local Claude Code 2.1.329). For the mechanisms shared by all three see [README](README.md).

claude is **best effort**: features are roughly on par with pi; the difference is mainly that skills are appended through a plugin directory.

## Support

| Feature | Supported | Notes |
|---|---|---|
| System prompt | ✅ | `--append-system-prompt <text>`; on native Windows `--append-system-prompt-file <temp file>` instead |
| First message (assign) | ✅ | `-- "任务文件：<path>\n\n<full text>"` at the end of argv (arguments such as `--mcp-config` take several values, so `--` is required as a separator) |
| Model | ✅ | `model` → `--model <value>` |
| Session ID | ✅ preset by crew | `--session-id <uuid>`, also written to the hc label `crew.session` |
| `crew revive` reattach | ✅ | `--resume <id>` (reattaching on a real claude was **not measured**; only the fake-agent argv test) |
| Team flow | ✅ | keeps no version list; only reports "⚠ format changed" when the bad-row ratio is too high |

**Measured argv** (`crew run cl-dev --task task.md --dry-run`, long arguments elided):

<!-- i18n: translated-code -->
```text
hc run --bg --json --name cl-dev-proj --cwd <project> \
  --label crew=1 --label crew.staff=cl-dev --label crew.project=<key> --label crew.session=<uuid> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=cl-dev \
  claude --session-id <uuid> \
     --append-system-prompt "## 成员规程 …（about 1500 characters）" \
     --model opus \
     --plugin-dir <CREW_HOME>/cache/claude-plugin/cl-dev \
     --mcp-config '{"mcpServers":{"crew":{…},"docs":{…},"kanzo":{…}}}' \
     -- "任务文件：<task file>\n\n<full task text>"
```

<details><summary>Evidence</summary>

- `src/agent/claude.rs`; tests `agent::claude::tests::argv_exact`, `agent::claude::tests::session_args`, `agent::claude::tests::interactive_argv_exact`, `agent::claude::tests::windows_argv_uses_prompt_file_flag`; `revive_claude_and_codex_resume_args` in `tests/cli_revive.rs`.
- PLAN §3.4, §3.6, §4.15 risks.
</details>

## MCP support

- **Memory and handoff**: crew uses `--mcp-config` to register `crew mcp` for this one session (name `crew`, identity fixed by the start argument `--staff <staff>`), and the staff member sees the nine tools `crew_profile`, `crew_mem_list`, `crew_mem_search`, `crew_mem_add`, `crew_mem_update`, `crew_mem_retire`, `crew_mem_undo`, `crew_mem_log`, `crew_handoff_write`. In a staff session the `crew` CLI is read-only (DESIGN item 22), so memory and handoff can only be written through these tools.
- **Extra MCP for a staff member** is merged into the same `--mcp-config` JSON: stdio servers use `command` / `args` / `env`, HTTP servers use `"type":"http"`, `url`, `headers`. Measured:

  <!-- i18n: translated-code -->
  ```json
  {"mcpServers":{
    "crew":{"command":"<absolute path to crew>","args":["mcp","--staff","cl-dev"],"env":{"CREW_HOME":"…"}},
    "docs":{"type":"http","url":"http://127.0.0.1:9000/mcp","headers":{}},
    "kanzo":{"command":"kanzo-mcp","args":["--stdio"],"env":{"KANZO_PROFILE":"dev"}}}}
  ```

- `--mcp-config` is **additive**: MCP you configure in `~/.claude.json` or a project's `.mcp.json` is still loaded.
- crew does not change claude's tool permissions; whether the first call of an MCP tool needs your approval is decided by claude's own permission settings (**not measured**).
- Whether `${VAR}` in `env` and `headers` is expanded by claude: **not measured**; crew passes it through as-is.

<details><summary>Evidence</summary>

- MCP config generation in `src/agent/claude.rs`; tests `agent::claude::tests::mcp_config_registers_crew_with_identity_and_home`, `agent::claude::tests::extra_mcp_in_config_json`.
- Tool list: `src/mcp/tools.rs`, QUESTIONS Q12; identity: `src/cli/mcp.rs`. PLAN §3.5.
</details>

## Skill support

- **Pinned skills supported, appended.** On every start crew rebuilds a plugin directory `<CREW_HOME>/cache/claude-plugin/<staff>/` (`.claude-plugin/plugin.json` names it `crew-<staff>`, `skills/` holds the staff member's skills; symlinks on Linux / macOS / WSL, copies on native Windows) and loads it with `--plugin-dir`.
- claude scans `~/.claude/skills` itself; skills already there are not put into the plugin directory. In the measurement above `code-review` (in `~/.agents/skills`) and `my-check` both went into the plugin directory.
- claude has no argument to "hide user-level skills"; the staff member sees all your user-level skills.
- The same-name override warning rule is the same as in [README](README.md#pinned-skills-rules-shared-by-all-three).

<details><summary>Evidence</summary>

- DESIGN item 11; plugin directory generation in `src/agent/claude.rs`; tests `agent::claude::tests::plugin_dir_layout`, `agent::claude::tests::plugin_dir_copies_skills_on_windows`, `agent::tests::native_skill_dirs_per_agent`.
</details>

## Limitations

- `runtime_changes=no` in `crew agents`: claude does not support changing the prompt or the tools at runtime; crew only injects once at start anyway.
- Skill names inside the plugin must be valid names, otherwise `crew run` errors out and refuses to start.
- The session directory is fixed at `~/.claude/projects/`; when `CLAUDE_CONFIG_DIR` is set, neither `crew revive` nor Team flow can find the session.
- Team flow keeps no version list: when claude changes the session format but the fields are still complete there is no warning, only possibly fewer message links.
- Starting real claude on native Windows was **not measured**; claude's `.exe` must be on `PATH` or given with `CREW_CLAUDE`.

<details><summary>Evidence</summary>

- `capability` in `src/agent/mod.rs`, `session_file` in `src/agent/session.rs`; the format-change condition in `src/flow/reader.rs`; DESIGN "later".
</details>

## Caveats

- **Trust confirmation on the first entry into a directory**: claude may stop at a "do you trust this folder" style confirmation the first time it starts in a project directory; crew adds no skip flag. After assigning, look with `hc read <address>` first and deal with the confirmation instead of resending the task (**not measured in this check**; based on the experience entry "after assigning" in the teamup manual).
- The system prompt and the `--mcp-config` JSON are both in argv and visible to `ps`; tokens in the MCP config appear as-is and crew neither checks nor blocks them (user decision 2026-11-25); if they must stay secret, have the server read them from its own config or from the caller's environment.
- Do not put `--model`, `--plugin-dir`, `--mcp-config`, `--resume`, `--continue` and the like into `args` in `profile.toml`; crew refuses to start.
- Do not hand-edit the contents of `<CREW_HOME>/cache/claude-plugin/`; they are rebuilt on every start.
