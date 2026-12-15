#!/usr/bin/env bash
# 原生 Windows 联调（PLAN §3.6）：真实 hc.exe + Rust 假 agent，不调用模型。在 WSL 里运行：
# 交叉编译 crew.exe、fake-agent.exe，拷到 %TEMP%\crew-wine2e-<时间戳>-<pid>\，经 WSL interop 运行。
#
# 隔离：
# - hc.exe 一律带本脚本专用的 HC_SESSION（经 WSLENV 传给 Windows 进程），连到（并自动启动）
#   专用的测试 core。先确认 core 是本脚本新起的（scripts/lib/win-hc-session.sh），确认后才 kill / rm
#   其中的终端、结束时 hc server stop 停掉它；确认不了就什么都不 kill，只打印手工清理命令。
#   第 4 步另用 `<HC_SESSION>-broken` 的 core（见该步），同样先认领。
# - crew.exe 的 CREW_HOME、TEMP、TMP 都指向工作目录，提示文件写在工作目录的 tmp\crew 里，
#   不碰真实 %TEMP%\crew（那里可能有用户自己的提示文件，派活时的清理会删掉不在测试 core 里的实例的文件）。
#
# 步骤（W1c 起派活走 hc connect，PLAN §4.11 第 2 项）：
# 0. --dry-run 的两种形状：文本两行（`<hc> connect` + terminal.run 请求），--json 为 {hc, method, params}。
# 1. 真实派活：crew 经 hc connect 发 terminal.run。假 agent 把读到的提示文件字节数和 FNV-1a 摘要
#    打在屏幕上，hc read 核对；它记下的环境里有请求 env 的 CREW_HOME、CREW_STAFF、PI_PROGRAM_STATUS，
#    也仍有 core 的 SystemRoot、USERPROFILE（env 是叠加不是替换）；hc get 核对 labels、cwd、argv。
# 2. hc kill + rm 后，预置它的 hc 类文件（mtime 11 分钟前），另放一个在线实例的同龄文件，再派一次：
#    旧文件被删、在线实例的文件保留，派活成功。
# 3. 从 hc 终端里派活（不带 --report-to）：回报地址取 $HC_TERMINAL_ID，新终端的父终端就是它。
# 4. agent 不是有效的可执行文件：hc 启动终端失败，crew exit 3 且删掉本次写的提示文件（放最后，见该步注释）。
#
# 用法：bash scripts/win-e2e.sh；成功时最后一行是 `win-e2e ok`。不进入 cargo test。
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=x86_64-pc-windows-gnu
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$ROOT/scripts/lib/target-dir.sh"
HC_WIN='C:\Users\'"$(cd /mnt/c && cmd.exe /c 'echo %USERNAME%' 2>/dev/null | tr -d '\r')"'\AppData\Local\Programs\herdr-core\hc.exe'
HC=$(wslpath -u "$HC_WIN")

say() { printf '%s\n' "$*"; }
fail() { printf 'win-e2e FAIL: %s\n' "$*" >&2; exit 1; }

command -v cmd.exe >/dev/null || fail "找不到 cmd.exe：要在开了 Windows interop 的 WSL 里运行"
command -v jq >/dev/null || fail "找不到 jq"
[ -x "$HC" ] || fail "找不到 hc.exe：$HC_WIN"

export HC_SESSION="crew-wine2e-$$"
export WSLENV="HC_SESSION${WSLENV:+:$WSLENV}"
# 认领 / 清理 / 停掉测试 core（先确认是自己的）；演练开关 CREW_E2E_DRILL_DROP_SESSION=1 见该文件。
. "$ROOT/scripts/lib/win-hc-session.sh"
hcw() { win_hc "$@"; }

say "== 交叉编译 crew.exe 与 fake-agent.exe（$TARGET）"
(cd "$ROOT" && cargo build -q --target "$TARGET" --bin crew --examples) || fail "交叉编译失败"
DEBUG_DIR="$(cargo_target_dir "$ROOT")/$TARGET/debug"

WIN_TEMP=$(cd /mnt/c && cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')
[ -n "$WIN_TEMP" ] || fail "取不到 Windows 的 %TEMP%"
WORK="$(wslpath -u "$WIN_TEMP")/crew-wine2e-$(date +%Y%m%d-%H%M%S)-$$"
mkdir "$WORK" || fail "建不了 $WORK"
STARTED=()
cleanup() {
  local rc=$?
  set +e
  # 只在确认是本脚本的测试 core 之后，才 kill / rm 其中全部终端（crew 派活失败时 hc 可能也留下了终端）
  # 并停掉它；否则只打印手工命令。
  win_hc_release
  # 被 kill 的进程退出前，Windows 不让删它的 exe 和 cwd：重试一会儿。
  case "$WORK" in
    */crew-wine2e-*)
      for _ in $(seq 1 30); do
        rm -rf -- "$WORK" 2>/dev/null && break
        sleep 1
      done
      [ ! -e "$WORK" ] || say "未能删除工作目录：$WORK"
      ;;
  esac
  exit "$rc"
}
trap cleanup EXIT INT TERM

# server status 不会自动启动 core（ls 等才会）：认领时先确认连不上，再显式 start。
win_hc_claim "$HC_SESSION" || fail "不能确认测试 core 是本脚本的，什么都不做"

mkdir -p "$WORK"/{bin,crew/staff/e2e-pi,repo,tmp}
cp "$DEBUG_DIR/crew.exe" "$DEBUG_DIR/examples/fake-agent.exe" "$WORK/bin/" || fail "拷贝可执行文件失败"
cat >"$WORK/crew/staff/e2e-pi/profile.toml" <<'TOML'
name = "e2e-pi"
title = "联调员工"
agent = "pi"
scope = "global"
TOML
printf '# 联调员工\n\n档案正文，含中文与 "引号"。\n' >"$WORK/crew/staff/e2e-pi/PROFILE.md"
printf '# 任务\n\n联调。\n' >"$WORK/task.md"
GIT_CONFIG_GLOBAL=/dev/null git -C "$WORK/repo" -c init.defaultBranch=main init -q

w() { wslpath -w "$1"; }
export CREW_HOME CREW_PI CREW_HC TEMP TMP
CREW_HOME=$(w "$WORK/crew")
CREW_PI=$(w "$WORK/bin/fake-agent.exe")
CREW_HC=$HC_WIN
TEMP=$(w "$WORK/tmp")
TMP=$TEMP
WSLENV="$WSLENV:CREW_HOME:CREW_PI:CREW_HC:TEMP:TMP"
crew() { (cd "$WORK/repo" && "$WORK/bin/crew.exe" "$@"); }
RUN=(dispatch e2e-pi --task "$(w "$WORK/task.md")" --cwd "$(w "$WORK/repo")" --report-to t-e2e)
PROMPT_DIR="$WORK/tmp/crew"

# 每一步的员工实例名带这个前缀，便于在测试 core 里辨认。
N=w1c-e2e

fnv() {
  python3 - "$1" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
h = 0xcbf29ce484222325
for b in data:
    h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
print(f"fake-agent: prompt {len(data)} bytes fnv1a64={h:016x}")
PY
}

# 等某个终端的屏幕出现假 agent 的摘要行。
screen_line() {
  local seen=""
  for _ in $(seq 1 100); do
    seen=$(hcw read "$1" 2>/dev/null | tr -d '\r' | grep -m1 'fake-agent: prompt' || true)
    [ -n "$seen" ] && break
    sleep 0.1
  done
  printf '%s' "$seen"
}

say "== 0. --dry-run 的形状（不调 hc）"
crew "${RUN[@]}" --name "$N-a" --dry-run >"$WORK/dry.txt" || fail "dry-run 失败"
[ "$(wc -l <"$WORK/dry.txt")" = 2 ] || fail "文本 dry-run 应为两行：$(cat "$WORK/dry.txt")"
[ "$(head -1 "$WORK/dry.txt" | tr -d '\r')" = "$HC_WIN connect" ] || fail "第一行应是「$HC_WIN connect」：$(head -1 "$WORK/dry.txt")"
tail -1 "$WORK/dry.txt" | jq -e '.method == "terminal.run" and .id == 2 and .params.name == "'"$N-a"'"' >/dev/null \
  || fail "第二行应是 terminal.run 请求：$(tail -1 "$WORK/dry.txt" | cut -c1-200)"
crew "${RUN[@]}" --name "$N-a" --dry-run --json >"$WORK/dry.json" || fail "dry-run --json 失败"
jq -e --arg hc "$HC_WIN" '(keys == ["hc","method","params"]) and .hc == [$hc, "connect"]
  and .method == "terminal.run" and (.params.argv[0] | endswith("fake-agent.exe"))
  and .params.env.CREW_STAFF == "e2e-pi" and .params.env.PI_PROGRAM_STATUS == "1"' "$WORK/dry.json" >/dev/null \
  || fail "--dry-run --json 形状不对：$(cut -c1-300 "$WORK/dry.json")"
[ "$(hcw ls --json --all | jq '.terminals | length')" = 0 ] || fail "--dry-run 不应启动终端"
say "ok：两种 dry-run 形状正确，没有启动终端"

say "== 1. 真实派活经 hc connect"
hcw run --bg --name t-e2e --cwd "$(w "$WORK/repo")" -- cmd.exe /d /c ping -n 600 127.0.0.1 >/dev/null || fail "启动汇报目标失败"
crew "${RUN[@]}" --name "$N-a" --json >"$WORK/run-a.json" 2>"$WORK/run-a.err" \
  || fail "派活失败：$(cat "$WORK/run-a.err")"
STARTED+=("$N-a")
jq -e '(keys == ["address","cwd","doing","instance","liaisons","project_key","prompt_bytes","reports_to","sent","session","staff"]) and (.session | length > 0)
  and .instance == "'"$N-a"'" and .staff == "e2e-pi" and .sent == null' "$WORK/run-a.json" >/dev/null \
  || fail "成功输出的字段不对：$(cat "$WORK/run-a.json")"
ADDR_A=$(jq -r .address "$WORK/run-a.json")
mapfile -t FILES < <(compgen -G "$PROMPT_DIR/hc-$N-a-*.md")
[ "${#FILES[@]}" = 1 ] || fail "应有一个 hc 类提示文件：$(command ls "$PROMPT_DIR")"
PROMPT=${FILES[0]}
EXPECT=$(fnv "$PROMPT")
SEEN=$(screen_line "$ADDR_A")
[ "$SEEN" = "$EXPECT" ] || fail "假 agent 读到的与文件不符：屏幕「$SEEN」，期望「$EXPECT」"
say "ok：$ADDR_A 里的假 agent 读到 crew 写的提示文件（${SEEN#fake-agent: }）"

# 假 agent 的日志在 $CREW_HOME/..：它能写到这里，本身就说明 env 里的 CREW_HOME 到了。
ENVF="$WORK/fake-agent.log.env"
for _ in $(seq 1 50); do [ -f "$WORK/fake-agent.log" ] && break; sleep 0.1; done
[ -f "$ENVF" ] || fail "假 agent 没有写出环境记录 $ENVF"
tr -d '\r' <"$ENVF" >"$WORK/agent-env.txt"
for kv in "CREW_HOME=$CREW_HOME" "CREW_STAFF=e2e-pi" "PI_PROGRAM_STATUS=1"; do
  grep -qxF "$kv" "$WORK/agent-env.txt" || fail "agent 的环境里缺 $kv"
done
for k in SystemRoot USERPROFILE PATH; do
  grep -qi "^$k=" "$WORK/agent-env.txt" || fail "agent 的环境里缺 $k（env 应叠加在 core 的环境上）"
done
[ "$(grep -ci '^PATH=' "$WORK/agent-env.txt")" = 1 ] || fail "agent 的环境里 PATH 不止一份"
hcw get "$ADDR_A" >"$WORK/get-a.json" || fail "hc get $ADDR_A 失败"
jq -e --arg cwd "$(w "$WORK/repo")" --arg session "$(jq -r .session "$WORK/run-a.json")" \
  '.labels == {"crew":"1","crew.staff":"e2e-pi","crew.project":.labels["crew.project"],"crew.session":$session,"crew.reports_to":"t-e2e"}
  and (.labels["crew.project"] | length > 0) and .cwd == $cwd and .parent == null' "$WORK/get-a.json" >/dev/null \
  || fail "终端的 labels / cwd / parent 不对：$(jq -c '{labels,cwd,parent}' "$WORK/get-a.json")"
[ "$(hcw ls --json --label crew.staff=e2e-pi | jq -r '[.terminals[].name] | join(",")')" = "$N-a" ] \
  || fail "hc ls --label crew.staff=e2e-pi 查不到 $N-a"
say "ok：env 叠加生效（CREW_HOME、CREW_STAFF、PI_PROGRAM_STATUS + SystemRoot、USERPROFILE），labels 可查"

say "== 2. hc kill + rm 后，过期的 hc 类文件被下一次派活删掉"
hcw kill "$ADDR_A" >/dev/null || fail "hc kill 失败"
hcw rm "$ADDR_A" >/dev/null || fail "hc rm 失败"
STARTED=()
hcw run --bg --json --name "$N-live" --cwd "$(w "$WORK/repo")" -- "$CREW_PI" >/dev/null \
  || fail "启动在线实例失败"
STARTED+=("$N-live")
DEAD="$PROMPT_DIR/hc-$N-a-1-1.md"
LIVE="$PROMPT_DIR/hc-$N-live-1-1.md"
rm -f "$PROMPT"
cp "$WORK/task.md" "$DEAD" && cp "$WORK/task.md" "$LIVE" || fail "预置文件失败"
touch -d '11 minutes ago' "$DEAD" "$LIVE"
crew "${RUN[@]}" --name "$N-b" --json >"$WORK/run-b.json" 2>"$WORK/run-b.err" \
  || fail "派活失败：$(cat "$WORK/run-b.err")"
STARTED+=("$N-b")
[ ! -e "$DEAD" ] || fail "不在线、超过 10 分钟的 hc 类文件应被删掉：$DEAD"
[ -e "$LIVE" ] || fail "在线实例的文件不应被删：$LIVE"
compgen -G "$PROMPT_DIR/hc-$N-b-*.md" >/dev/null || fail "本次派活的提示文件应保留"
say "ok：$(basename "$DEAD") 已删，$(basename "$LIVE") 保留，派活成功（$(jq -r .address "$WORK/run-b.json")）"

say "== 3. 从 hc 终端里派活：父终端和回报地址都是调用方"
cat >"$WORK/boss.cmd" <<CMD
@echo off
set CREW_HOME=$CREW_HOME
set CREW_PI=$CREW_PI
set CREW_HC=$CREW_HC
set TEMP=$TEMP
set TMP=$TMP
"$(w "$WORK/bin/crew.exe")" dispatch e2e-pi --task "$(w "$WORK/task.md")" --cwd "$(w "$WORK/repo")" --name $N-d --json > "$(w "$WORK/run-d.json")" 2> "$(w "$WORK/run-d.err")"
echo %ERRORLEVEL% > "$(w "$WORK/run-d.code")"
ping -n 600 127.0.0.1 > nul
CMD
sed -i 's/$/\r/' "$WORK/boss.cmd"
hcw run --bg --json --name "$N-boss" --cwd "$(w "$WORK/repo")" -- cmd.exe /d /c "$(w "$WORK/boss.cmd")" >"$WORK/run-boss.json" \
  || fail "启动调用方终端失败"
STARTED+=("$N-boss")
BOSS=$(jq -r .address "$WORK/run-boss.json")
for _ in $(seq 1 150); do [ -s "$WORK/run-d.code" ] && break; sleep 0.1; done
[ "$(tr -d '\r ' <"$WORK/run-d.code" 2>/dev/null)" = 0 ] || fail "终端里的 crew dispatch 失败：$(cat "$WORK/run-d.err" 2>/dev/null)"
STARTED+=("$N-d")
ADDR_D=$(jq -r .address "$WORK/run-d.json")
PARENT=$(hcw get "$ADDR_D" | jq -r .parent)
[ "$PARENT" = "$BOSS" ] || fail "新终端的父终端应是调用方 $BOSS，实际 $PARENT"
mapfile -t FILES < <(compgen -G "$PROMPT_DIR/hc-$N-d-*.md")
[ "${#FILES[@]}" = 1 ] || fail "应有一个 $N-d 的提示文件"
jq -e --arg boss "$N-boss" '.reports_to == $boss' "$WORK/run-d.json" >/dev/null \
  || fail "汇报结果：$(jq -c . "$WORK/run-d.json")"
hcw get "$ADDR_D" | jq -e --arg boss "$N-boss" '.labels["crew.reports_to"] == $boss' >/dev/null \
  || fail "终端汇报标签应为 $BOSS"
say "ok：$ADDR_D 的父终端是 $BOSS，汇报对象是 $N-boss"

# hc 0.1.22 的已知问题：启动一个不是有效映像的 .exe 失败后，同一个 core 之后的启动、kill 都报
# 「the holder did not answer」（不存在的路径不会）。所以这一步放在最后，并换一个只用于这一步的
# 测试 core（只保留汇报目标），主测试 core 的终端照常由 cleanup 清理。
say "== 4. hc 启动终端失败：exit 3，删掉本次的提示文件"
printf 'not a program\n' >"$WORK/bin/broken.exe"
BROKEN_SESSION="$HC_SESSION-broken"
win_hc_claim "$BROKEN_SESSION" || fail "不能确认第 4 步的测试 core 是本脚本的"
HC_SESSION=$BROKEN_SESSION hcw run --bg --name t-e2e --cwd "$(w "$WORK/repo")" -- cmd.exe /d /c ping -n 600 127.0.0.1 >/dev/null || fail "启动汇报目标失败"
HC_SESSION=$BROKEN_SESSION CREW_PI=$(w "$WORK/bin/broken.exe") \
  crew "${RUN[@]}" --name "$N-c" --json >"$WORK/run-c.json" 2>"$WORK/run-c.err"
CODE=$?
say "crew dispatch exit $CODE：$(tr '\n' ' ' <"$WORK/run-c.err" | cut -c1-240)"
[ "$CODE" = 3 ] || fail "期望 exit 3，实际 $CODE"
grep -q '^hint: ' "$WORK/run-c.err" || fail "失败信息应带提示"
if compgen -G "$PROMPT_DIR/hc-$N-c-*.md" >/dev/null; then
  fail "hc 启动失败后本次的提示文件应被删掉：$(command ls "$PROMPT_DIR")"
fi
[ "$(HC_SESSION=$BROKEN_SESSION hcw ls --json --all | jq '.terminals | length')" = 1 ] \
  || fail "启动失败不应留下终端"
say "ok：失败的派活 exit 3，没留下文件"

say "win-e2e ok"
