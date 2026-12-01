#!/usr/bin/env bash
# T5.4 MCP 联调（只读握手，不调模型）：用真实客户端确认它们接受 crew 注册的 crew mcp，
# 并尽量让客户端真正拉起 crew mcp、列出工具。
#
# - 注册内容取自 `crew dispatch --dry-run --json`：claude 的 --mcp-config JSON、codex 的 -c 覆盖，
#   保证检查的就是上岗时真正传的参数。
# - 每个客户端都同时把 HOME 和自己的配置目录变量（CLAUDE_CONFIG_DIR / CODEX_HOME /
#   PI_CODING_AGENT_DIR）指到临时目录，即使客户端不认那个变量也碰不到用户配置；
#   网络相关的非必要流量全部关掉。只用 list / get / add 这类不启动会话的子命令。
# - 前后比对用户配置文件的哈希，并检查里面没有出现本次的临时路径。
#
# 用法：bash scripts/e2e-mcp.sh；不进入 cargo test。

set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$ROOT/scripts/lib/target-dir.sh"
TARGET_DIR=$(cargo_target_dir "$ROOT")
CREW="$TARGET_DIR/debug/crew"
FAKE_AGENT="$TARGET_DIR/debug/examples/fake-agent"
SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/crew-mcp.XXXXXX")
H="$SCRATCH/home"
mkdir -p "$H" "$SCRATCH/crew/staff/fe-dev" "$SCRATCH/crew/staff/be-dev" "$SCRATCH/work"

cleanup() {
  case "$SCRATCH" in */crew-mcp.*) rm -rf "$SCRATCH" ;; esac
}
trap cleanup EXIT INT TERM

USER_FILES=("$HOME/.claude.json" "$HOME/.claude/settings.json" "$HOME/.codex/config.toml"
  "$HOME/.pi/agent/mcp.json" "$HOME/.pi/agent/settings.json")
user_hashes() {
  for f in "${USER_FILES[@]}"; do
    if [ -f "$f" ]; then
      # ~/.claude.json 会被正在运行的 claude 会话随时改写，只比对它的 MCP 相关字段。
      if [ "$f" = "$HOME/.claude.json" ]; then
        printf '%s mcp=%s\n' "$f" "$(jq -S -c '{mcpServers, p: [.projects[]?.mcpServers]}' "$f" | sha256sum | cut -c1-16)"
      else
        printf '%s %s\n' "$f" "$(sha256sum "$f" | cut -c1-16)"
      fi
    else
      printf '%s absent\n' "$f"
    fi
  done
}
BEFORE=$(user_hashes)

say() { printf '%s\n' "$*"; }
section() { printf '\n== %s\n' "$*"; }
fails=0

say "== 准备：临时 CREW_HOME、两个员工（claude、codex）"
(cd "$ROOT" && cargo build -q --bin crew --examples) || exit 1
for pair in "fe-dev claude" "be-dev codex"; do
  set -- $pair
  printf 'name = "%s"\nagent = "%s"\nscope = "global"\n' "$1" "$2" >"$SCRATCH/crew/staff/$1/profile.toml"
done
printf '# 任务\n' >"$SCRATCH/task.md"
crew_env() {
  env CREW_HOME="$SCRATCH/crew" CREW_CLAUDE="$FAKE_AGENT" CREW_CODEX="$FAKE_AGENT" \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 "$@"
}
crew_env "$CREW" mem fe-dev add --title "联调记忆" "联调记忆" >/dev/null 2>&1
DRY_CLAUDE=$(cd "$SCRATCH/work" && crew_env "$CREW" dispatch fe-dev --task "$SCRATCH/task.md" --report-to t-x --dry-run --json)
DRY_CODEX=$(cd "$SCRATCH/work" && crew_env "$CREW" dispatch be-dev --task "$SCRATCH/task.md" --report-to t-x --dry-run --json)
MCP_JSON=$(jq -r 'index("--mcp-config") as $i | .[$i+1]' <<<"$DRY_CLAUDE")
mapfile -t CODEX_OVERRIDES < <(jq -r '. as $a | range(0; length) | select($a[.] == "-c" and ($a[.+1] | startswith("mcp_servers."))) | $a[.+1]' <<<"$DRY_CODEX")
say "claude --mcp-config：$MCP_JSON"
say "codex -c：${CODEX_OVERRIDES[*]}"
CREW_SERVER=$(jq -c '.mcpServers.crew' <<<"$MCP_JSON")

section "crew mcp 自身：手工握手（initialize → tools/list）"
printf '%s\n%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"e2e","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' |
  (cd "$SCRATCH/work" && crew_env "$CREW" mcp --staff fe-dev 2>/dev/null) |
  jq -c 'if .id == 1 then {id, protocolVersion: .result.protocolVersion, server: .result.serverInfo} else {id, tools: [.result.tools[].name]} end'

section "claude：HOME 与 CLAUDE_CONFIG_DIR 都在临时目录；mcp add-json（user 范围，写临时目录）→ mcp list → mcp get"
claude_iso() {
  (cd "$SCRATCH/work" && env HOME="$H" CLAUDE_CONFIG_DIR="$H/.claude" \
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_AUTOUPDATER=1 DISABLE_TELEMETRY=1 \
    timeout 90 claude "$@" </dev/null)
}
claude_iso mcp add-json -s user crew "$CREW_SERVER"; say "[add-json exit=$?]"
claude_iso mcp list; rc=$?; say "[list exit=$rc]"
claude_iso mcp get crew; say "[get exit=$?]"
say "临时配置目录里的文件：$(cd "$H" && find . -maxdepth 2 -name '*.json' | sort | tr '\n' ' ')"

section "codex：HOME 与 CODEX_HOME 都在临时目录；带上岗用的 -c 覆盖执行 mcp list / get"
codex_iso() {
  mkdir -p "$H/.codex"
  local args=()
  for o in "${CODEX_OVERRIDES[@]}"; do args+=(-c "$o"); done
  (cd "$SCRATCH/work" && env HOME="$H" CODEX_HOME="$H/.codex" timeout 60 codex mcp "$1" "${args[@]}" "${@:2}" </dev/null)
}
codex_iso list --json; say "[list exit=$?]"
codex_iso get crew --json; say "[get exit=$?]"
# JSON 视图不含 default_tools_approval_mode，文本视图会显示它。
codex_iso get crew; say "[get（文本）exit=$?]"

section "pi（Q11 不在上岗时注册，这里只借 pi 验证 crew mcp 能被真实客户端拉起并列出工具）"
pi_iso() {
  (cd "$SCRATCH/work" && env HOME="$H" PI_CODING_AGENT_DIR="$H/.pi/agent" PI_OFFLINE=1 \
    timeout 90 pi mcp "$@" </dev/null)
}
mkdir -p "$H/.pi/agent"
pi_iso add crew --env "CREW_HOME=$SCRATCH/crew" -- "$CREW" mcp --staff fe-dev; say "[add exit=$?]"
pi_iso list --json; rc=$?; say "[list exit=$rc]"
[ "$rc" = 0 ] || fails=$((fails + 1))

section "用户配置检查"
AFTER=$(user_hashes)
say "$AFTER"
if [ "$BEFORE" != "$AFTER" ]; then
  say "用户配置有变化：" ; diff <(echo "$BEFORE") <(echo "$AFTER"); fails=$((fails + 1))
else
  say "ok：用户配置哈希前后一致"
fi
leaks=$(grep -l -F "$SCRATCH" "${USER_FILES[@]}" 2>/dev/null)
if [ -n "$leaks" ]; then say "用户配置里出现了临时路径：$leaks"; fails=$((fails + 1)); else say "ok：用户配置里没有本次的临时路径"; fi

[ "$fails" = 0 ] && say "mcp e2e done" || { say "mcp e2e: $fails 项失败"; exit 1; }
