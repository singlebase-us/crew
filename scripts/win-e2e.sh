#!/usr/bin/env bash
# 原生 Windows 联调（PLAN §3.6）：真实 hc.exe + Rust 假 agent，不调用模型。在 WSL 里运行：
# 交叉编译 crew.exe、fake-agent.exe，拷到 %TEMP%\crew-wine2e-<时间戳>-<pid>\，经 WSL interop 运行。
#
# 隔离：
# - hc.exe 一律带本脚本专用的 HC_SESSION（经 WSLENV 传给 Windows 进程），连到（并自动启动）
#   专用的测试 core；只 kill / rm 这个 core 里本脚本启动的终端。不执行 hc server stop
#   （任务约定），测试 core 会留着，结尾打印它的 pid。
# - crew.exe 的 CREW_HOME、TEMP、TMP 都指向工作目录，提示文件写在工作目录的 tmp\crew 里，
#   不碰真实 %TEMP%\crew（那里可能有用户自己的提示文件，派活时的清理会删掉不在测试 core 里的实例的文件）。
#
# 步骤：
# 1. W1c 之前派活 argv 以 /usr/bin/env 开头，hc.exe 起不来。所以先 crew run --dry-run --json 写出提示文件，
#    去掉 env 前缀，用 hc.exe run 直接启动假 agent（只带 --append-system-prompt <路径>）；假 agent 把读到的
#    字节数和 FNV-1a 摘要打在屏幕上，hc read 核对：经 hc core 启动的进程读到的就是 crew 写的文件。
# 2. hc kill + hc rm 这个实例后，预置它的 hc 类文件（mtime 11 分钟前），另放一个在线实例的同龄文件，
#    再真实派一次活：crew 先 hc ls、清理，旧文件被删、在线实例的文件保留；hc.exe 起不来 /usr/bin/env，
#    crew exit 3，并删掉本次写的文件。
#
# 用法：bash scripts/win-e2e.sh；成功时最后一行是 `win-e2e ok`。不进入 cargo test。
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=x86_64-pc-windows-gnu
HC_WIN='C:\Users\'"$(cd /mnt/c && cmd.exe /c 'echo %USERNAME%' 2>/dev/null | tr -d '\r')"'\AppData\Local\Programs\herdr-core\hc.exe'
HC=$(wslpath -u "$HC_WIN")

say() { printf '%s\n' "$*"; }
fail() { printf 'win-e2e FAIL: %s\n' "$*" >&2; exit 1; }

command -v cmd.exe >/dev/null || fail "找不到 cmd.exe：要在开了 Windows interop 的 WSL 里运行"
command -v jq >/dev/null || fail "找不到 jq"
[ -x "$HC" ] || fail "找不到 hc.exe：$HC_WIN"

export HC_SESSION="crew-wine2e-$$"
export WSLENV="HC_SESSION${WSLENV:+:$WSLENV}"
hcw() { (cd /mnt/c && "$HC" "$@"); }

say "== 交叉编译 crew.exe 与 fake-agent.exe（$TARGET）"
(cd "$ROOT" && cargo build -q --target "$TARGET" --bin crew --examples) || fail "交叉编译失败"
DEBUG_DIR="$ROOT/target/$TARGET/debug"

WIN_TEMP=$(cd /mnt/c && cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')
[ -n "$WIN_TEMP" ] || fail "取不到 Windows 的 %TEMP%"
WORK="$(wslpath -u "$WIN_TEMP")/crew-wine2e-$(date +%Y%m%d-%H%M%S)-$$"
mkdir "$WORK" || fail "建不了 $WORK"
STARTED=()
cleanup() {
  local rc=$?
  set +e
  for t in "${STARTED[@]}"; do
    hcw kill "$t" >/dev/null 2>&1
    hcw rm "$t" >/dev/null 2>&1
  done
  # crew 派活失败时 hc 可能也留下了终端：只扫本脚本的测试 core。
  for t in $(hcw ls --json --all 2>/dev/null | jq -r '.terminals[].address' 2>/dev/null); do
    hcw kill "$t" >/dev/null 2>&1
    hcw rm "$t" >/dev/null 2>&1
  done
  say "测试 core（HC_SESSION=$HC_SESSION）未停止（不执行 hc server stop）：pid=$(hcw server status --json 2>/dev/null | jq -r .pid 2>/dev/null)"
  case "$WORK" in
    */crew-wine2e-*) rm -rf -- "$WORK" ;;
  esac
  exit "$rc"
}
trap cleanup EXIT INT TERM

# server status 不会自动启动 core（ls 等才会），先显式 start 本脚本的测试 core。
hcw server start >/dev/null 2>&1
STATUS=$(hcw server status --json) || fail "启动测试 core 失败"
[ "$(jq .live <<<"$STATUS")" = 0 ] || fail "测试 core 不是空的：$STATUS"
say "测试 core：pid=$(jq -r .pid <<<"$STATUS") HC_SESSION=$HC_SESSION"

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
RUN=(run e2e-pi --task "$(w "$WORK/task.md")" --cwd "$(w "$WORK/repo")" --report-to t-e2e)
PROMPT_DIR="$WORK/tmp/crew"

say "== 1. crew run --dry-run --json，写出 dry 类提示文件"
crew "${RUN[@]}" --name w1b-e2e-a --dry-run --json >"$WORK/dry.json" || fail "dry-run 失败"
PROMPT_WIN=$(jq -r '. as $a | ($a | index("--append-system-prompt")) as $i | $a[$i + 1]' "$WORK/dry.json")
PROMPT=$(wslpath -u "$PROMPT_WIN")
[ -f "$PROMPT" ] || fail "dry-run 打印的提示文件不存在：$PROMPT_WIN"
case "$(basename "$PROMPT")" in
  dry-w1b-e2e-a-*.md) ;;
  *) fail "文件名不是 dry-<实例>-<pid>-<ms>.md：$PROMPT_WIN" ;;
esac
grep -q '你是 `e2e-pi`\|e2e-pi' "$PROMPT" || fail "提示文件里没有员工名"
if jq -e --arg t "$(cat "$PROMPT")" 'index($t)' "$WORK/dry.json" >/dev/null; then
  fail "dry-run 的 argv 里不应出现系统提示原文"
fi
EXPECT=$(python3 - "$PROMPT" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
h = 0xcbf29ce484222325
for b in data:
    h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
print(f"fake-agent: prompt {len(data)} bytes fnv1a64={h:016x}")
PY
)
say "提示文件 $PROMPT_WIN：${EXPECT#fake-agent: }"

say "== 1b. hc.exe 直接启动假 agent，读同一个文件"
hcw run --bg --json --name w1b-e2e-a --cwd "$(w "$WORK/repo")" -- \
  "$CREW_PI" --append-system-prompt "$PROMPT_WIN" >"$WORK/run-a.json" || fail "hc run 失败：$(cat "$WORK/run-a.json")"
STARTED+=(w1b-e2e-a)
SEEN=""
for _ in $(seq 1 100); do
  SEEN=$(hcw read w1b-e2e-a 2>/dev/null | tr -d '\r' | grep -m1 'fake-agent: prompt' || true)
  [ -n "$SEEN" ] && break
  sleep 0.1
done
[ "$SEEN" = "$EXPECT" ] || fail "hc 终端里假 agent 读到的与文件不符：屏幕「$SEEN」，期望「$EXPECT」"
say "ok：经 hc core 启动的假 agent 读到相同内容（$SEEN）"

say "== 2. hc kill + rm 后，过期的 hc 类文件被下一次派活删掉"
hcw kill w1b-e2e-a >/dev/null || fail "hc kill 失败"
hcw rm w1b-e2e-a >/dev/null || fail "hc rm 失败"
STARTED=()
hcw run --bg --json --name w1b-e2e-live --cwd "$(w "$WORK/repo")" -- "$CREW_PI" >/dev/null \
  || fail "启动在线实例失败"
STARTED+=(w1b-e2e-live)
DEAD="$PROMPT_DIR/hc-w1b-e2e-a-1-1.md"
LIVE="$PROMPT_DIR/hc-w1b-e2e-live-1-1.md"
cp "$PROMPT" "$DEAD" && cp "$PROMPT" "$LIVE" || fail "预置文件失败"
touch -d '11 minutes ago' "$DEAD" "$LIVE"
crew "${RUN[@]}" --name w1b-e2e-b --json >"$WORK/run-b.json" 2>"$WORK/run-b.err"
CODE=$?
say "crew run（真实派活）exit $CODE：$(tr '\n' ' ' <"$WORK/run-b.err" | cut -c1-200)"
[ "$CODE" = 3 ] || fail "W1c 之前 hc.exe 起不来 /usr/bin/env，期望 exit 3，实际 $CODE"
[ ! -e "$DEAD" ] || fail "不在线、超过 10 分钟的 hc 类文件应被删掉：$DEAD"
[ -e "$LIVE" ] || fail "在线实例的文件不应被删：$LIVE"
if compgen -G "$PROMPT_DIR/hc-w1b-e2e-b-*.md" >/dev/null; then
  fail "hc 启动失败后本次的提示文件应被删掉：$(ls "$PROMPT_DIR")"
fi
say "ok：$(basename "$DEAD") 已删，$(basename "$LIVE") 保留，失败的派活没留下文件"

say "win-e2e ok"
