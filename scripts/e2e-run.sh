#!/usr/bin/env bash
# T3.5 端到端联调：真实 hc + 假 agent（PLAN §4.3、§5.4）。
#
# 隔离（hc --skill：“Tests need their own HC_SESSION and scratch XDG paths”）：
# 所有测试用的 hc 调用都经 iso() 运行——env -i 清掉调用方的 HC_TERMINAL_SOCKET、
# HC_TERMINAL_ID、HC_SCOPE 等，只给 PATH、HOME、临时 XDG_* 目录和本脚本专用的 HC_SESSION。
# 于是 hc 连接（并自动启动）的是 $SCRATCH/run/herdr-core/<session>.sock 上的专用 core，
# 与用户的 core 和终端没有任何交集。
# 收尾（无论成败）：kill 并 rm 测试 core 里的全部终端，再停掉测试 core，删除临时目录。
# 绝不对用户的 core 执行 server stop/restart；只对它做只读的 ls / server status，
# 而且只在它的 socket 已存在时才做（否则 hc 会顺手启动一个 core）。
#
# 用法：bash scripts/e2e-run.sh；成功时最后一行是 `e2e ok`。不进入 cargo test。

set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$ROOT/scripts/lib/target-dir.sh"
TARGET_DIR=$(cargo_target_dir "$ROOT")
FAKE_AGENT="$TARGET_DIR/debug/examples/fake-agent"
SESSION="crew-e2e-$$"
SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/crew-e2e.XXXXXX")
TEST_SOCKET="$SCRATCH/run/herdr-core/$SESSION.sock"
USER_SOCKET="${HC_TERMINAL_SOCKET:-${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/herdr-core/${HC_SESSION:-default}.sock}"
mkdir -p "$SCRATCH"/{run,config,state,data,cache,bin}
chmod 700 "$SCRATCH/run"

say() { printf '%s\n' "$*"; }
fail() { printf 'e2e FAIL: %s\n' "$*" >&2; exit 1; }

# 测试 core 专用环境。
iso() {
  env -i PATH="$PATH" HOME="$HOME" LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$SCRATCH/run" XDG_CONFIG_HOME="$SCRATCH/config" \
    XDG_STATE_HOME="$SCRATCH/state" XDG_DATA_HOME="$SCRATCH/data" \
    XDG_CACHE_HOME="$SCRATCH/cache" HC_SESSION="$SESSION" "$@"
}

# crew 也在隔离环境里跑：它调用的 hc 因此连到测试 core。
CREW="$TARGET_DIR/debug/crew"
crew_iso() {
  iso env CREW_HOME="$SCRATCH/crew" CREW_PI="$FAKE_AGENT" \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 "$CREW" "$@"
}

# 用户 core 的只读快照：socket 不存在就不碰（hc 任何命令都会顺手启动 core）。
user_snapshot() {
  if [ -S "$USER_SOCKET" ]; then
    local pid crew1
    pid=$(hc server status --json | jq -r .pid)
    crew1=$(hc ls --json --label crew=1 | jq '.terminals | length')
    printf 'pid=%s crew1=%s' "$pid" "$crew1"
  else
    printf 'absent'
  fi
}

cleanup() {
  local rc=$?
  set +e
  if [ -S "$TEST_SOCKET" ]; then
    for t in $(iso hc ls --json --all | jq -r '.terminals[].address'); do
      iso hc kill "$t" >/dev/null 2>&1
      iso hc rm "$t" >/dev/null 2>&1
    done
    iso hc server stop >/dev/null 2>&1
  fi
  case "$SCRATCH" in
    */crew-e2e.*) rm -rf "$SCRATCH" ;;
  esac
  exit "$rc"
}
trap cleanup EXIT INT TERM

USER_BEFORE=$(user_snapshot)
say "用户 core（只读）：$USER_BEFORE"

say "== 构建 crew"
(cd "$ROOT" && cargo build -q --bin crew --examples)

say "== 启动测试 core（HC_SESSION=$SESSION）"
TEST_STATUS=$(iso hc server status --json)
TEST_PID=$(jq -r .pid <<<"$TEST_STATUS")
[ -S "$TEST_SOCKET" ] || fail "测试 core 的 socket 不在临时目录里：$TEST_SOCKET"
[ "$(jq '.live' <<<"$TEST_STATUS")" = 0 ] || fail "测试 core 不是空的：$TEST_STATUS"
case "$USER_BEFORE" in
  pid=*) [ "pid=$TEST_PID" != "${USER_BEFORE%% *}" ] || fail "测试 core 与用户 core 是同一个进程" ;;
esac
say "测试 core pid=$TEST_PID socket=$TEST_SOCKET"

say "== 准备数据目录与仓库"
mkdir -p "$SCRATCH/crew/staff/fe-dev" "$SCRATCH/repo"
cat >"$SCRATCH/crew/staff/fe-dev/profile.toml" <<'TOML'
name = "fe-dev"
title = "前端工程师"
agent = "pi"
scope = "global"
args = ["--offline"]
TOML
printf '# 前端工程师\n\n负责页面与组件。\n' >"$SCRATCH/crew/staff/fe-dev/PROFILE.md"
git -C "$SCRATCH/repo" -c init.defaultBranch=main init -q
REPO=$(cd "$SCRATCH/repo" && pwd -P)
crew_iso mem fe-dev add --title "联调用记忆" "联调用记忆：脚本里用 command ls" >/dev/null 2>&1
printf -- '- 以短横线开头的任务正文\n\n请实现注册页。\n' >"$SCRATCH/task.md"
RUN_ARGS=(dispatch fe-dev --task "$SCRATCH/task.md" --cwd "$REPO" --report-to t-e2e)

say "== crew dispatch --dry-run --json（不调用 hc）"
crew_iso "${RUN_ARGS[@]}" --dry-run --json >"$SCRATCH/dry.json"

say "== crew dispatch --json"
crew_iso "${RUN_ARGS[@]}" --json >"$SCRATCH/run.json"
ADDRESS=$(jq -r .address "$SCRATCH/run.json")
INSTANCE=$(jq -r .instance "$SCRATCH/run.json")
KEY=$(jq -r .project_key "$SCRATCH/run.json")
say "上岗：address=$ADDRESS instance=$INSTANCE project_key=$KEY sent=$(jq -c .sent "$SCRATCH/run.json")"

LOG="$SCRATCH/fake-agent.log"
for _ in $(seq 1 150); do
  [ -f "$LOG" ] && break
  sleep 0.1
done
[ -f "$LOG" ] || fail "15 秒内 fake-agent 没有写出 argv（hc read $ADDRESS 查看终端）"

say "== 检查 hc 里的实例、label 与 cwd"
LS=$(iso hc ls --json --label crew.staff=fe-dev)
[ "$(jq '.terminals | length' <<<"$LS")" = 1 ] || fail "按 crew.staff=fe-dev 应找到 1 个终端：$LS"
[ "$(jq -r '.terminals[0].name' <<<"$LS")" = "$INSTANCE" ] || fail "实例名不符：$LS"
[ "$(jq -r '.terminals[0].cwd' <<<"$LS")" = "$REPO" ] || fail "cwd 不符：$LS"
N=$(iso hc ls --json --label crew=1 --label "crew.project=$KEY" | jq '.terminals | length')
[ "$N" = 1 ] || fail "按 crew=1 + crew.project=$KEY 应找到 1 个终端，实际 $N"
say "ok：实例 $INSTANCE，cwd $REPO，label crew=1 / crew.staff=fe-dev / crew.project=$KEY"

say "== 检查 fake-agent 收到的 argv 与 --dry-run 逐字一致（会话 ID 与 --json 的 session 一致）"
python3 - "$SCRATCH/dry.json" "$LOG" "$FAKE_AGENT" "$SCRATCH/run.json" <<'PY'
import json, sys
dry = json.load(open(sys.argv[1]))
got = open(sys.argv[2], "rb").read().split(b"\0")
assert got[-1] == b"", "argv 日志应以 NUL 结尾"
got = [a.decode() for a in got[:-1]]
want = dry[dry.index(sys.argv[3]) + 1:]
# 会话 ID 每次上岗现生成（PLAN §4.15），dry-run 和真实派活各是一个：这一项改为和
# `crew dispatch --json` 的 session 字段比，其余逐字比较。
session = json.load(open(sys.argv[4]))["session"]
if "--session-id" in want:
    i = want.index("--session-id") + 1
    assert got[i - 1] == "--session-id" and got[i] == session, (got[i - 1 : i + 1], session)
    want[i] = session
if got != want:
    for i, (g, w) in enumerate(zip(got, want)):
        if g != w:
            sys.exit(f"第 {i} 个参数不同：\n收到 {g!r}\n期望 {w!r}")
    sys.exit(f"参数个数不同：收到 {len(got)}，期望 {len(want)}")
sp = got[got.index("--append-system-prompt") + 1]
for needle in ("## 成员规程", "## 你的档案", "## 你的记忆", "联调用记忆", "hc send t-e2e"):
    assert needle in sp, f"系统提示缺少 {needle!r}"
assert got[-2] == "--" and got[-1].startswith("任务文件："), got[-2:]
print(f"ok：{len(got)} 个参数逐字一致；系统提示 {len(sp.encode())} 字节；首条消息首行 {got[-1].splitlines()[0]!r}")
PY

say "== 检查 fake-agent 的环境"
ENV_FILE="$LOG.env"
grep -qx 'CREW_STAFF=fe-dev' "$ENV_FILE" || fail "env 里没有 CREW_STAFF=fe-dev"
grep -qx "CREW_HOME=$SCRATCH/crew" "$ENV_FILE" || fail "env 里的 CREW_HOME 不符"
grep -qx 'PI_PROGRAM_STATUS=1' "$ENV_FILE" || fail "env 里没有 PI_PROGRAM_STATUS=1"
grep -qx "PATH=$PATH" "$ENV_FILE" || fail "env 里的 PATH 不是调用方的 PATH"
say "ok：CREW_STAFF、CREW_HOME、PI_PROGRAM_STATUS、PATH 都已注入"

say "== Q13：同名假 agent 直接启动 vs 套 env 启动时的 first_message"
MSG="任务文件：$SCRATCH/task.md"
for agent in pi claude codex; do
  ln -s "$FAKE_AGENT" "$SCRATCH/bin/$agent"
  iso hc run --bg --json --name "q13-$agent-direct" --cwd "$REPO" --label crew=1 -- \
    "$SCRATCH/bin/$agent" -- "$MSG" >"$SCRATCH/q13-$agent-direct.json"
  iso hc run --bg --json --name "q13-$agent-env" --cwd "$REPO" --label crew=1 -- \
    /usr/bin/env CREW_STAFF=fe-dev "$SCRATCH/bin/$agent" -- "$MSG" >"$SCRATCH/q13-$agent-env.json"
  say "$agent 直接启动：$(jq -c '{agent, first_message}' "$SCRATCH/q13-$agent-direct.json")"
  say "$agent 套 env：  $(jq -c '{agent, first_message}' "$SCRATCH/q13-$agent-env.json")"
done
say "crew dispatch（套 env 的 pi）：$(jq -c '{sent}' "$SCRATCH/run.json")"
sleep 3
for agent in pi claude codex; do
  for mode in direct env; do
    say "3 秒后 hc get q13-$agent-$mode：$(iso hc get "q13-$agent-$mode" --json | jq -c '{state, first_message}')"
  done
done

say "== 收尾：kill 并 rm 测试 core 里的终端，停掉测试 core"
for t in $(iso hc ls --json --all | jq -r '.terminals[].address'); do
  iso hc kill "$t" >/dev/null
  iso hc rm "$t" >/dev/null
done
[ "$(iso hc ls --json --all | jq '.terminals | length')" = 0 ] || fail "测试 core 里还有终端"
iso hc server stop >/dev/null
sleep 0.5
if kill -0 "$TEST_PID" 2>/dev/null; then fail "测试 core（pid $TEST_PID）没有停掉"; fi
say "ok：测试终端已清理，测试 core 已停止"

USER_AFTER=$(user_snapshot)
say "用户 core（只读）：$USER_AFTER"
[ "$USER_AFTER" = "$USER_BEFORE" ] || fail "用户 core 的状态变了：$USER_BEFORE → $USER_AFTER"
case "$USER_AFTER" in
  *crew1=0 | absent) ;;
  *) fail "用户 core 里有 crew=1 的终端：$USER_AFTER" ;;
esac
say "e2e ok"
