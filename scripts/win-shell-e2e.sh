#!/usr/bin/env bash
# 原生 Windows 的网页 shell 联调（PLAN §4.26 WB1-Win，DESIGN 第 29 条）：真实 hc.exe + 交叉编译的
# crew.exe serve，不调用模型。在开了 Windows interop 的 WSL 里运行。
#
# 隔离（同 scripts/win-e2e.sh）：
# - hc.exe 一律带本脚本专用的 HC_SESSION（经 WSLENV 传给 Windows 进程），连到（并自动启动）专用的
#   测试 core。先确认 core 是本脚本新起的（scripts/lib/win-hc-session.sh），确认后才 kill / rm 其中的终端、
#   结束时 hc server stop 停掉它；确认不了就什么都不 kill，只打印手工清理命令。
# - 测试 core 由一个带 CREW_HOME、CREW_HC、CREW_STAFF、MARK_KEEP 的客户端拉起：模拟最坏情况
#   （core 的环境里有 crew 的变量），检查网页 shell 里删掉了 CREW_*、别的变量照留。
# - crew.exe、CREW_HOME、仓库都在 %TEMP%\crew-winshell-<时间戳>-<pid>\；crew serve 带
#   --exit-on-stdin-close，结束时关掉它的 stdin，再按 Windows pid 兜底 taskkill。不碰用户的 crew 桌面 app。
#
# 步骤（编号同 crew-rs-work/reports/2026-12-01-architect-windows-shell.md §3）：
# T0 不带 argv 的 terminal.run 起什么（只记录）；T7 起 crew serve，POST /api/terminals 起网页 shell
# （起点目录带空格和中文），在这个 shell 上测 T1 删变量、T2 argv 回读、T3 cwd、T4 label 与父终端；
# T3c（PLAN §4.26 V4）钩子 v2：Set-Location 后 attach 的原始输出里有 OSC 633 ; P ; Cwd；
# T5 terminal.run 的 env 取 "" / null（只记录）；T7 /api/instances 只列网页 shell，伪造 label 的终端
# kill 409 且仍在线；T8 钩子 v1 起的旧网页 shell 仍列在 shells 里、能结束；
# T6 网页 shell 里起的子进程随「退出」（hc kill）一起结束，kill 网页 shell 200。
#
# 用法：bash scripts/win-shell-e2e.sh；成功时最后一行是 `win-shell-e2e ok`。不进入 cargo test。
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=x86_64-pc-windows-gnu
. "$ROOT/scripts/lib/target-dir.sh"
HC_WIN='C:\Users\'"$(cd /mnt/c && cmd.exe /c 'echo %USERNAME%' 2>/dev/null | tr -d '\r')"'\AppData\Local\Programs\herdr-core\hc.exe'
HC=$(wslpath -u "$HC_WIN")
SYS32=/mnt/c/Windows/System32
CURL="$SYS32/curl.exe"
WINPS="$SYS32/WindowsPowerShell/v1.0/powershell.exe"

say() { printf '%s\n' "$*"; }
fail() { printf 'win-shell-e2e FAIL: %s\n' "$*" >&2; exit 1; }

command -v cmd.exe >/dev/null || fail "找不到 cmd.exe：要在开了 Windows interop 的 WSL 里运行"
command -v jq >/dev/null || fail "找不到 jq"
command -v python3 >/dev/null || fail "找不到 python3：用它和 hc connect 对话"
[ -x "$HC" ] || fail "找不到 hc.exe：$HC_WIN"
[ -x "$CURL" ] || fail "找不到 $CURL"

export HC_SESSION="crew-winshell-$$"
export CREW_HOME CREW_HC MARK_KEEP=1
unset CREW_STAFF
export WSLENV="HC_SESSION:CREW_HOME:CREW_HC:CREW_STAFF:MARK_KEEP${WSLENV:+:$WSLENV}"
# 认领 / 清理 / 停掉测试 core（先确认是自己的）；演练开关 CREW_E2E_DRILL_DROP_SESSION=1 见该文件。
. "$ROOT/scripts/lib/win-hc-session.sh"
hcw() { win_hc "$@"; }
# 读 Windows 进程是否在：tasklist 的 CSV 里有没有这个 pid。
alive() { "$SYS32/tasklist.exe" /FI "PID eq $1" /NH /FO CSV 2>/dev/null | tr -d '\r' | grep -c "\"$1\""; }
# 在 Windows PowerShell 里查一个进程的 pid：命令走 -EncodedCommand（经 interop 传参时引号会被吃掉），
# 关掉进度输出（否则 stdout 上会有带数字的 CLIXML），只取整行是数字的那一行。
win_pid() {
  local script="\$ProgressPreference = 'SilentlyContinue'; $1"
  "$WINPS" -NoProfile -NonInteractive -EncodedCommand "$(printf '%s' "$script" | iconv -t UTF-16LE | base64 -w0)" 2>/dev/null \
    | tr -d '\r' | grep -E '^[0-9]+$' | head -1
}

say "== 交叉编译 crew.exe（$TARGET）"
(cd "$ROOT" && cargo build -q --target "$TARGET" --bin crew) || fail "交叉编译失败"
DEBUG_DIR="$(cargo_target_dir "$ROOT")/$TARGET/debug"

WIN_TEMP=$(cd /mnt/c && cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')
[ -n "$WIN_TEMP" ] || fail "取不到 Windows 的 %TEMP%"
STAMP="crew-winshell-$(date +%Y%m%d-%H%M%S)-$$"
WORK="$(wslpath -u "$WIN_TEMP")/$STAMP"
mkdir "$WORK" || fail "建不了 $WORK"
w() { wslpath -w "$1"; }
SERVE_PID=""
CREW_WINPID=""
FIFO_DIR=$(mktemp -d)
CHILD_PIDS=()
cleanup() {
  local rc=$?
  set +e
  # 关掉 crew serve 的 stdin（--exit-on-stdin-close），再按 Windows pid 兜底。
  exec 9>&- 2>/dev/null
  [ -n "$SERVE_PID" ] && { for _ in $(seq 1 30); do kill -0 "$SERVE_PID" 2>/dev/null || break; sleep 0.2; done; }
  if [ -n "$CREW_WINPID" ] && [ "$(alive "$CREW_WINPID")" != 0 ]; then
    "$SYS32/taskkill.exe" /PID "$CREW_WINPID" /F >/dev/null 2>&1
  fi
  rm -rf -- "$FIFO_DIR"
  for p in "${CHILD_PIDS[@]}"; do
    [ "$(alive "$p")" != 0 ] && "$SYS32/taskkill.exe" /PID "$p" /F >/dev/null 2>&1
  done
  # 只在确认是本脚本的测试 core 之后才 kill / rm 其中的终端并停掉它；否则只打印手工命令。
  win_hc_release
  case "$WORK" in
    */crew-winshell-*)
      for _ in $(seq 1 30); do rm -rf -- "$WORK" 2>/dev/null && break; sleep 1; done
      [ ! -e "$WORK" ] || say "未能删除工作目录：$WORK"
      ;;
  esac
  exit "$rc"
}
trap cleanup EXIT INT TERM

mkdir -p "$WORK"/{bin,crew,repo} "$WORK/带 空格 和 中文"
cp "$DEBUG_DIR/crew.exe" "$WORK/bin/" || fail "拷贝 crew.exe 失败"
GIT_CONFIG_GLOBAL=/dev/null git -C "$WORK/repo" -c init.defaultBranch=main init -q
CREW_HOME=$(w "$WORK/crew")
CREW_HC=$HC_WIN
START_DIR=$(w "$WORK/带 空格 和 中文")

# 测试 core 由本脚本带着 CREW_* 的第一次调用拉起（server status 不会自动启动 core）。CREW_STAFF 只给
# core：crew serve 带着它会把自己当成员工会话而拒绝启动。
CREW_STAFF=be win_hc_claim "$HC_SESSION" || fail "不能确认测试 core 是本脚本的，什么都不做"

# hc connect：发 hello 和一个请求，打印该请求的整条回复。
cat >"$WORK/rpc.py" <<'PY'
import json, subprocess, sys
hc, method, params = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
p = subprocess.Popen([hc, "connect"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd="/mnt/c", text=True, encoding="utf-8")
def call(i, m, pa):
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": m, "params": pa}) + "\n")
    p.stdin.flush()
    while True:
        line = p.stdout.readline()
        if not line:
            return {"closed": True}
        msg = json.loads(line)
        if msg.get("id") == i:
            return msg
call(1, "hello", {})
print(json.dumps(call(2, method, params), ensure_ascii=False))
p.stdin.close()
p.wait()
PY
rpc() { python3 -I "$WORK/rpc.py" "$HC" "$@"; }

# hc connect 的 framed attach（同 src/hc/stream.rs）：收 <秒> 秒画面的原始字节写进 <文件>，
# 每收一帧回一个 CREDIT，hc 才会接着发。
cat >"$WORK/attach.py" <<'PY'
import json, struct, subprocess, sys, threading, time
hc, address, seconds, out = sys.argv[1], sys.argv[2], float(sys.argv[3]), sys.argv[4]
p = subprocess.Popen([hc, "connect"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd="/mnt/c")
def frame(channel, kind, payload):
    return struct.pack("<IBI", channel, kind, len(payload)) + payload
p.stdin.write((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {"generation": 1, "framed": True}}) + "\n").encode())
p.stdin.flush()
p.stdout.readline()
attach = {"jsonrpc": "2.0", "id": 2, "method": "terminal.attach", "params": {"terminal": address, "cols": 120, "rows": 30, "observe": True, "history": 0, "resize_notifications": False}}
p.stdin.write(frame(0, 0, json.dumps(attach).encode()))
p.stdin.flush()
data = bytearray()
def pump():
    while True:
        head = p.stdout.read(9)
        if len(head) < 9:
            return
        channel, kind, length = struct.unpack("<IBI", head)
        payload = p.stdout.read(length)
        if channel != 0 and kind == 0:
            data.extend(payload)
            try:
                p.stdin.write(frame(channel, 1, struct.pack("<I", len(payload))))
                p.stdin.flush()
            except OSError:
                return
threading.Thread(target=pump, daemon=True).start()
time.sleep(seconds)
open(out, "wb").write(bytes(data))
p.kill()
PY

# 等屏幕上出现某段文字（PowerShell 提示符、echo 的结果）。
screen_has() {
  for _ in $(seq 1 100); do
    hcw read "$1" 2>/dev/null | tr -d '\r' | grep -qF -- "$2" && return 0
    sleep 0.1
  done
  return 1
}

say "== T0 不带 argv 的 terminal.run（只记录）"
R0=$(rpc terminal.run "$(jq -nc --arg cwd "$START_DIR" '{name:"ref",cwd:$cwd,labels:{},env:{}}')")
say "argv=$(jq -c .result.argv <<<"$R0")"
hcw kill ref >/dev/null 2>&1; hcw rm ref >/dev/null 2>&1

say "== T7 起 crew serve"
# /mnt/c 上建不了 fifo：放在 Linux 的临时目录。
mkfifo "$FIFO_DIR/stdin"
(cd "$WORK/repo" && exec "$WORK/bin/crew.exe" serve --port 0 --no-open --exit-on-stdin-close) \
  <"$FIFO_DIR/stdin" >"$WORK/url.txt" 2>"$WORK/serve.err" &
SERVE_PID=$!
exec 9>"$FIFO_DIR/stdin"
for _ in $(seq 1 100); do [ -s "$WORK/url.txt" ] && break; sleep 0.1; done
URL=$(head -1 "$WORK/url.txt" | tr -d '\r')
[[ $URL =~ ^http://127\.0\.0\.1:([0-9]+)/\?token=(.+)$ ]] || fail "crew serve 没打印地址：$(cat "$WORK/serve.err")"
PORT=${BASH_REMATCH[1]}
TOKEN=${BASH_REMATCH[2]}
# 经 interop 起的进程，CommandLine 里没有路径（只有 `crew.exe serve …`），按 exe 所在的工作目录认。
CREW_WINPID=$(win_pid "(Get-CimInstance Win32_Process -Filter \"Name='crew.exe'\" | Where-Object { \$_.ExecutablePath -like '*\\$STAMP\\bin\\crew.exe' }).ProcessId")
[ -n "$CREW_WINPID" ] || fail "找不到 crew serve 的 Windows 进程"
say "crew serve：port=$PORT windows pid=$CREW_WINPID"

# 页面的写请求：Host、token、同源 Origin、X-Crew-Request、JSON 体（体从文件读，中文路径不经命令行）。
api() {
  local method=$1 path=$2 body=${3:-}
  local args=(-s -o "$(w "$WORK/resp.json")" -w '%{http_code}' -X "$method"
    -H "Host: 127.0.0.1:$PORT" -H "X-Crew-Token: $TOKEN")
  if [ -n "$body" ]; then
    printf '%s' "$body" >"$WORK/req.json"
    args+=(-H "Origin: http://127.0.0.1:$PORT" -H "X-Crew-Request: 1" -H "Content-Type: application/json"
      --data-binary "@$(w "$WORK/req.json")")
  fi
  (cd /mnt/c && "$CURL" "${args[@]}" "http://127.0.0.1:$PORT$path")
}

CODE=$(api POST /api/terminals "$(jq -nc --arg cwd "$START_DIR" '{cwd:$cwd}')")
[ "$CODE" = 201 ] || fail "POST /api/terminals 应 201，实际 $CODE：$(cat "$WORK/resp.json")"
SHELL_A=$(jq -r .address "$WORK/resp.json")
say "ok：201 $(cat "$WORK/resp.json")"
grep -q "crew: opened shell $SHELL_A in " "$WORK/serve.err" || fail "stderr 缺审计行：$(cat "$WORK/serve.err")"
screen_has "$SHELL_A" "PS $START_DIR>" || fail "网页 shell 没停在 PowerShell 提示符：$(hcw read "$SHELL_A" | tail -5)"

say "== T1 网页 shell 里没有 CREW_*，别的变量照留"
hcw send "$SHELL_A" 'echo "vars=[$env:CREW_HOME][$env:CREW_HC][$env:CREW_STAFF][$env:MARK_KEEP]"' >/dev/null
screen_has "$SHELL_A" 'vars=[][][][1]' || fail "环境不对：$(hcw read "$SHELL_A" | tr -d '\r' | grep vars= | tail -1)"
say "ok：vars=[][][][1]（core 里有 CREW_HOME、CREW_HC、CREW_STAFF、MARK_KEEP=1）"
hcw get "$SHELL_A" --json >"$WORK/get-a.json" || fail "hc get $SHELL_A 失败"
[ "$(jq -r .state "$WORK/get-a.json")" = live ] || fail "网页 shell 应 live"

say "== T2 argv 原样回读"
jq -c .argv "$WORK/get-a.json"
EXE=$(jq -r '.argv[0]' "$WORK/get-a.json")
[[ $EXE =~ ^[A-Za-z]:\\.*\\(pwsh|powershell)\.exe$ ]] || fail "程序应是 PowerShell 的绝对路径：$EXE"
# 包装命令的尾巴（hc::powershell_command）：删 CREW_*，再装 crew 的 prompt 钩子（T3b）。
# 钩子 v2（PLAN §4.26 V4）：提示符前带 OSC 633 ; P ; Cwd。v1 只同步 .NET 的当前目录（T8 用）。
REMOVE='Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + '"']633;P;Cwd='"' + $p.Replace('"'\\','\\\\'"').Replace('"';','\\x3b'"') + [char]7 + (& $global:__crew_prompt) }'
REMOVE_V1='Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath; & $global:__crew_prompt }'
jq -e --arg exe "$EXE" --arg rm "$REMOVE" '.argv == [$exe, "-NoLogo", "-NoExit", "-Command", $rm]' "$WORK/get-a.json" >/dev/null \
  || fail "argv 与包装命令不一致"
say "ok：程序 $EXE，其余 4 项逐字一致"

say "== T3 cwd"
jq -e --arg cwd "$START_DIR" '.cwd == $cwd' "$WORK/get-a.json" >/dev/null || fail "hc get 的 cwd 不对：$(jq -r .cwd "$WORK/get-a.json")"
hcw send "$SHELL_A" 'echo "loc=[$((Get-Location).Path)]"' >/dev/null
screen_has "$SHELL_A" "loc=[$START_DIR]" || fail "Get-Location 不对：$(hcw read "$SHELL_A" | tr -d '\r' | grep loc= | tail -1)"
say "ok：hc get 与 Get-Location 都是 $START_DIR"

say "== T3b cd 之后：.NET 的当前目录与 hc 的 foreground.cwd 跟着走（crew 的 prompt 钩子），/cwd 接口给出它"
mkdir -p "$WORK/带 空格 和 中文/sub dir"
SUB_DIR="$START_DIR\\sub dir"
hcw send "$SHELL_A" "Set-Location '$SUB_DIR'" >/dev/null
screen_has "$SHELL_A" "PS $SUB_DIR>" || fail "Set-Location 没生效"
hcw send "$SHELL_A" "echo \"net=[\$([IO.Path]::GetFullPath('x'))]\"" >/dev/null
screen_has "$SHELL_A" "net=[$SUB_DIR\\x]" || fail ".NET 的当前目录没跟上 cd：$(hcw read "$SHELL_A" | tr -d '\r' | grep net= | tail -1)"
say "ok：net=[$SUB_DIR\\x]；hc get 的 cwd=$(hcw get "$SHELL_A" --json | jq -r .cwd)（启动目录）"
# hc 的实时目录在 foreground.cwd：PowerShell 的 cd 不改进程目录，靠 crew 的钩子同步后才跟上（PLAN §4.26 WK4-cwd）。
CODE=$(api GET "/api/terminals/$SHELL_A/cwd")
[ "$CODE" = 200 ] || fail "GET /api/terminals/$SHELL_A/cwd 应 200，实际 $CODE：$(cat "$WORK/resp.json")"
jq -e --arg a "$SHELL_A" --arg cwd "$SUB_DIR" '. == {address: $a, cwd: $cwd, source: "foreground"}' "$WORK/resp.json" >/dev/null \
  || fail "当前目录接口应给 cd 之后的目录：$(cat "$WORK/resp.json")"
say "ok：GET /api/terminals/$SHELL_A/cwd → $(cat "$WORK/resp.json")"

say "== T3c 钩子 v2：Set-Location 后 attach 的原始输出里有 OSC 633 ; P ; Cwd（\\ → \\\\，; → \\x3b）"
mkdir -p "$WORK/带 空格 和 中文/a;b"
SEMI_DIR="$START_DIR\\a;b"
python3 -I "$WORK/attach.py" "$HC" "$SHELL_A" 4 "$WORK/attach.raw" &
ATTACH_PID=$!
sleep 1.5
hcw send "$SHELL_A" "Set-Location '$SEMI_DIR'" >/dev/null
wait "$ATTACH_PID"
WANT=$(printf '%s' "$SEMI_DIR" | sed -e 's/\\/\\\\/g' -e 's/;/\\x3b/g')
grep -aqF $'\e]633;P;Cwd='"$WANT"$'\a' "$WORK/attach.raw" \
  || fail "attach 输出里没有 OSC 633 Cwd=$WANT：$(grep -ao $'\e]633;[^\a]*' "$WORK/attach.raw" | od -c | head -5)"
say "ok：ESC]633;P;Cwd=$WANT BEL"
hcw send "$SHELL_A" "Set-Location '$SUB_DIR'" >/dev/null
screen_has "$SHELL_A" "PS $SUB_DIR>" || fail "回到 $SUB_DIR 失败"

say "== T4 label 与父终端"
jq -e '.labels == {"crew.shell":"1"} and .parent == null' "$WORK/get-a.json" >/dev/null \
  || fail "labels / parent 不对：$(jq -c '{labels,parent}' "$WORK/get-a.json")"
say "ok：labels={\"crew.shell\":\"1\"} parent=null；hc ls 的 agent=$(hcw ls --json | jq -r --arg a "$SHELL_A" '.terminals[] | select(.address==$a) | .agent')"

say "== T5 terminal.run 的 env 取 \"\" / null（只记录）"
PS_EXE=$(w "$WINPS")
for v in '""' null; do
  R5=$(rpc terminal.run "$(jq -nc --arg cwd "$START_DIR" --arg ps "$PS_EXE" --argjson v "$v" \
    '{argv:[$ps,"-NoLogo","-NoExit"],name:"env-probe",cwd:$cwd,labels:{},env:{MARK_KEEP:$v}}')")
  A5=$(jq -r '.result.address // empty' <<<"$R5")
  if [ -z "$A5" ]; then
    say "env MARK_KEEP=$v：$(jq -c '.error | {kind: .data.kind, message}' <<<"$R5")"
    continue
  fi
  screen_has "$A5" "PS " || true
  hcw send "$A5" 'echo "probe=[$(Test-Path Env:MARK_KEEP)][$env:MARK_KEEP]"' >/dev/null
  screen_has "$A5" "probe=[" || true
  say "env MARK_KEEP=$v：$(hcw read "$A5" | tr -d '\r' | grep -o 'probe=\[[^]]*\]\[[^]]*\]' | tail -1)"
  hcw kill "$A5" >/dev/null; hcw rm "$A5" >/dev/null
done

say "== T7 伪造 label 的终端不列、不结束"
RB=$(rpc terminal.run "$(jq -nc --arg cwd "$START_DIR" --arg ps "$PS_EXE" '{argv:[$ps,"-NoLogo","-NoExit"],name:"forged",cwd:$cwd,labels:{},env:{}}')")
FORGED=$(jq -r '.result.address // empty' <<<"$RB")
[ -n "$FORGED" ] || fail "起伪造终端失败：$RB"
hcw label "$FORGED" crew.shell=1 >/dev/null || fail "hc label 失败"
# T1 的正对照：不经包装命令的 PowerShell 里看得到 core 环境里的 CREW_*，说明 T1 的「空」是包装命令删的。
screen_has "$FORGED" "PS " || fail "伪造终端没起来"
hcw send "$FORGED" 'echo "ctl=[$env:CREW_HOME][$env:CREW_STAFF][$env:MARK_KEEP]"' >/dev/null
screen_has "$FORGED" "ctl=[$CREW_HOME][be][1]" || fail "正对照不成立（core 环境里没有 CREW_*）：$(hcw read "$FORGED" | tr -d '\r' | grep ctl= | tail -1)"
say "ok：正对照 ctl=[$CREW_HOME][be][1]（不经包装命令时 CREW_* 都在）"
CODE=$(api GET /api/instances)
[ "$CODE" = 200 ] || fail "GET /api/instances 应 200，实际 $CODE"
jq -e --arg a "$SHELL_A" '[.shells[].address] == [$a]' "$WORK/resp.json" >/dev/null \
  || fail "shells 应只有 $SHELL_A：$(jq -c .shells "$WORK/resp.json")"
say "ok：shells=$(jq -c '[.shells[].address]' "$WORK/resp.json")（$FORGED 带 crew.shell=1 但不在列）"
CODE=$(api POST "/api/terminals/$FORGED/kill" '{}')
[ "$CODE" = 409 ] || fail "kill 伪造终端应 409，实际 $CODE：$(cat "$WORK/resp.json")"
[ "$(hcw get "$FORGED" --json | jq -r .state)" = live ] || fail "伪造终端被结束了"
say "ok：kill $FORGED → 409，仍 live"

say "== T8 钩子 v1 起的旧网页 shell 仍认（PLAN §4.26 V4：包装命令的旧版本只增不删）"
R8=$(rpc terminal.run "$(jq -nc --arg cwd "$START_DIR" --arg ps "$EXE" --arg rm "$REMOVE_V1" \
  '{argv:[$ps,"-NoLogo","-NoExit","-Command",$rm],name:"old-shell",cwd:$cwd,labels:{"crew.shell":"1"},env:{}}')")
OLD=$(jq -r '.result.address // empty' <<<"$R8")
[ -n "$OLD" ] || fail "起旧 shell 失败：$R8"
screen_has "$OLD" "PS " || fail "旧 shell 没起来"
CODE=$(api GET /api/instances)
jq -e --arg a "$SHELL_A" --arg o "$OLD" '[.shells[].address] == [$a, $o]' "$WORK/resp.json" >/dev/null \
  || fail "shells 应有 $SHELL_A 和 $OLD：$(jq -c .shells "$WORK/resp.json")"
CODE=$(api POST "/api/terminals/$OLD/kill" '{}')
[ "$CODE" = 200 ] || fail "kill 旧 shell 应 200，实际 $CODE：$(cat "$WORK/resp.json")"
say "ok：钩子 v1 的 $OLD 列在 shells 里，kill → 200"

say "== T6 网页 shell 里的子进程随「退出」一起结束"
PIDF="$WORK/ping.pid"
hcw send "$SHELL_A" "\$p = Start-Process -WindowStyle Hidden -PassThru ping -ArgumentList '-t','127.0.0.1'; \$p.Id | Out-File -Encoding ascii '$(w "$PIDF")'" >/dev/null
for _ in $(seq 1 50); do [ -s "$PIDF" ] && break; sleep 0.2; done
PING_PID=$(tr -dc '0-9' <"$PIDF" 2>/dev/null)
[ -n "$PING_PID" ] || fail "网页 shell 里没起来 ping"
CHILD_PIDS+=("$PING_PID")
FG_CMD='ping -t 127.0.0.2'
hcw send "$SHELL_A" "$FG_CMD" >/dev/null
SHELL_PID=$(jq -r .pid "$WORK/get-a.json")
FG_PID=""
for _ in $(seq 1 30); do
  FG_PID=$(win_pid "(Get-CimInstance Win32_Process -Filter 'ParentProcessId=$SHELL_PID' | Where-Object { \$_.Name -eq 'PING.EXE' -and \$_.CommandLine -like '*127.0.0.2*' }).ProcessId")
  [ -n "$FG_PID" ] && break
  sleep 0.3
done
[ -n "$FG_PID" ] || fail "网页 shell 里没起来前台 ping"
CHILD_PIDS+=("$FG_PID")
[ "$(alive "$PING_PID")" = 1 ] && [ "$(alive "$FG_PID")" = 1 ] || fail "kill 之前 ping 应在运行"
say "PowerShell pid=$SHELL_PID；Start-Process 的 ping pid=$PING_PID；前台 ping pid=$FG_PID"
CODE=$(api POST "/api/terminals/$SHELL_A/kill" '{}')
[ "$CODE" = 200 ] || fail "kill 网页 shell 应 200，实际 $CODE：$(cat "$WORK/resp.json")"
say "ok：kill $SHELL_A → 200 $(cat "$WORK/resp.json")"
hcw get "$SHELL_A" --json | jq -e '.state == "finished" and .reason == "killed"' >/dev/null \
  || fail "网页 shell 应 finished/killed：$(hcw get "$SHELL_A" --json | jq -c '{state,reason,exit_code}')"
LEFT=""
for _ in $(seq 1 25); do
  LEFT=""
  for p in "$SHELL_PID" "$PING_PID" "$FG_PID"; do [ "$(alive "$p")" = 0 ] || LEFT+=" $p"; done
  [ -z "$LEFT" ] && break
  sleep 0.2
done
[ -z "$LEFT" ] || fail "kill 之后仍在运行的进程：$LEFT"
say "ok：PowerShell、Start-Process 的 ping、前台 ping 都已结束"

say "== 收尾：关掉 crew serve 的 stdin，它应自己退出（--exit-on-stdin-close）"
exec 9>&-
for _ in $(seq 1 50); do [ "$(alive "$CREW_WINPID")" = 0 ] && break; sleep 0.2; done
[ "$(alive "$CREW_WINPID")" = 0 ] || fail "crew serve（pid $CREW_WINPID）在 stdin 关闭后没有退出"
say "ok：crew serve 已退出"

say "win-shell-e2e ok"
