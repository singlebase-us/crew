#!/usr/bin/env bash
# WB2 联调：实测 hc 的 `terminal.attach` 的 `history` 语义（PLAN §4.26 WB2）。
#
# 隔离（hc --skill：“Tests need their own HC_SESSION and scratch XDG paths”）：
# 所有 hc 调用都经 iso()——env -i 清掉调用方的 HC_TERMINAL_SOCKET、HC_TERMINAL_ID 等，
# 只给 PATH、HOME、临时 XDG_* 和本脚本专用的 HC_SESSION，于是连的是
# $SCRATCH/run/herdr-core/<session>.sock 上自动起的专用 core，与用户的 core 没有交集。
# 收尾：kill/rm 本 session 的全部终端、stop 本 session 的 core、删临时目录；不碰用户的 core。
#
# 断言的语义（PLAN §4.26 WB2 的实测段）：单位是行、历史在前含当前屏幕、按握手 cols 重排、
# 受 256 KiB 流控且回执能续上、重复 attach 不叠加、大值按可用行数给。
# 成功时最后一行是 `e2e-history ok`。不进入 cargo test。

set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SESSION="crew-history-$$"
SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/crew-history.XXXXXX")
TEST_SOCKET="$SCRATCH/run/herdr-core/$SESSION.sock"
mkdir -p "$SCRATCH"/{run,config,state,data,cache}
chmod 700 "$SCRATCH/run"

say() { printf '%s\n' "$*"; }
fail() { printf 'e2e-history FAIL: %s\n' "$*" >&2; exit 1; }

iso() {
  env -i PATH="$PATH" HOME="$HOME" LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$SCRATCH/run" XDG_CONFIG_HOME="$SCRATCH/config" \
    XDG_STATE_HOME="$SCRATCH/state" XDG_DATA_HOME="$SCRATCH/data" \
    XDG_CACHE_HOME="$SCRATCH/cache" HC_SESSION="$SESSION" "$@"
}

cleanup() {
  local rc=$?
  set +e
  if [ -S "$TEST_SOCKET" ]; then
    for t in $(iso hc ls --json --all | jq -r '.terminals[].address' 2>/dev/null); do
      iso hc kill "$t" >/dev/null 2>&1
      iso hc rm "$t" >/dev/null 2>&1
    done
    iso hc server stop >/dev/null 2>&1
  fi
  case "$SCRATCH" in
    */crew-history.*) rm -rf "$SCRATCH" ;;
  esac
  exit "$rc"
}
trap cleanup EXIT INT TERM

# framed attach 探针：发 hello + terminal.attach，收 millis 毫秒。
# mode：none 不回执；each 每帧按字节数回执；pause 在第 2–6 秒不回执，其余时间逐帧回执。
# 输出一行 JSON：bytes、lines（\r\n 计数）、frames、head、tail、text 文件。
cat > "$SCRATCH/probe.py" <<'PY'
import json, os, re, select, struct, subprocess, sys, time

address, cols, rows, history, millis, mode, out = (
    sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]),
    int(sys.argv[5]), sys.argv[6], sys.argv[7])
proc = subprocess.Popen(["hc", "connect"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
hello = json.dumps({"jsonrpc": "2.0", "id": 0, "method": "hello",
                    "params": {"generation": 1, "framed": True}}).encode() + b"\n"
proc.stdin.write(hello)
proc.stdin.flush()
if not proc.stdout.readline().strip():
    raise SystemExit("hello failed")
request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "terminal.attach",
                      "params": {"terminal": address, "cols": cols, "rows": rows,
                                 "observe": False, "history": history,
                                 "resize_notifications": False}}).encode()
proc.stdin.write(struct.pack("<IBI", 0, 0, len(request)) + request)
proc.stdin.flush()
deadline = time.time() + millis / 1000
started = time.time()
buf = b""
data = bytearray()
channel = 1
frames = 0

def need(n):
    global buf
    while len(buf) < n:
        left = deadline - time.time()
        if left <= 0:
            raise EOFError
        ready, _, _ = select.select([proc.stdout], [], [], left)
        if not ready:
            raise EOFError
        chunk = os.read(proc.stdout.fileno(), n - len(buf))
        if not chunk:
            raise EOFError
        buf += chunk
    value, buf = buf[:n], buf[n:]
    return value

def credit(payload):
    proc.stdin.write(struct.pack("<IBI", channel, 1, 4) + struct.pack("<I", len(payload)))
    proc.stdin.flush()

try:
    while True:
        chan, kind, length = struct.unpack("<IBI", need(9))
        payload = need(length)
        if chan == 0 and kind == 0:
            reply = json.loads(payload)
            if reply.get("error"):
                print(json.dumps({"error": reply["error"]}, ensure_ascii=False))
                sys.exit(1)
            channel = reply.get("result", {}).get("channel", 1)
            continue
        if kind == 2:
            break
        if kind == 0:
            data += payload
            frames += 1
            elapsed = time.time() - started
            if mode == "each" or (mode == "pause" and not 2 < elapsed < 6):
                credit(payload)
except EOFError:
    pass
text = data.decode("utf-8", errors="replace")
open(out, "w", encoding="utf-8").write(text)
first = re.search(r"(?:line|big)\d{3,5}_", text)
print(json.dumps({"bytes": len(data), "lines": text.count("\r\n"), "frames": frames,
                  "head": text[:80].replace("\x1b", "\\e").replace("\r", "\\r").replace("\n", "\\n"),
                  "tail": text[-40:].replace("\x1b", "\\e").replace("\r", "\\r").replace("\n", "\\n"),
                  "first_logical": first.group(0) if first else "",
                  }, ensure_ascii=False))
PY

# probe <address> <cols> <rows> <history> <millis> <mode> → JSON 行；正文在 $SCRATCH/last.txt
probe() {
  iso python3 "$SCRATCH/probe.py" "$1" "$2" "$3" "$4" "$5" "$6" "$SCRATCH/last.txt"
}
# 有界等待终端打出某段文字：`hc wait --output` 只认等待开始之后打印的文本，所以先看屏幕上有没有，
# 已经有就不等（免得白等到超时），没有就等到上限；等不到算失败。比固定 sleep 稳，也不依赖机器的快慢。
wait_output() { # wait_output <地址> <文本>
  local screen
  screen=$(iso hc read "$1" 2>/dev/null || true)
  if printf '%s' "$screen" | grep -qF "$2"; then return 0; fi
  iso hc wait "$1" --output "$2" --timeout 60 >/dev/null ||
    fail "等不到 $2：终端 $1 没有打出它"
}

field() { jq -r ".$1" <<<"$2"; }
expect() { # expect <名称> <jq 表达式> <实际 JSON>
  local name=$1 expr=$2 json=$3
  jq -e "$expr" <<<"$json" >/dev/null || fail "$name：$json"
  printf '   %-46s %s\n' "$name" "$json"
}

say "== 隔离 core：$SESSION（$TEST_SOCKET）"
iso hc server status --json >/dev/null || fail "测试 core 起不来"

say "== 终端 A：400 行 48 字符 + READY，再长睡"
iso hc run --bg --json --name lines --cwd "$SCRATCH" -- bash -c \
  'i=1; while [ $i -le 400 ]; do printf "line%03d_%s\n" "$i" "0123456789012345678901234567890123456789"; i=$((i+1)); done; echo READY; sleep 900' \
  | jq -r .address > "$SCRATCH/a"
A=$(cat "$SCRATCH/a")
wait_output "$A" READY

say "== 终端 B：5000 行 209 字符 + READY，再长睡"
iso hc run --bg --json --name big --cwd "$SCRATCH" -- bash -c \
  'i=1; while [ $i -le 5000 ]; do printf "big%05d_%s\n" "$i" "$(printf "%0200d" 0 | tr 0 x)"; i=$((i+1)); done; echo READY; sleep 900' \
  | jq -r .address > "$SCRATCH/b"
B=$(cat "$SCRATCH/b")
wait_output "$B" READY
say "   A=$A B=$B"

say "== 单位是行：A 有 400 行可给，屏幕 30 行时一次重画 28 行"
base=$(probe "$A" 100 30 0 1500 each)
expect "history=0 只有屏幕" '.lines == 28 and (.head | contains("[!p"))' "$base"
expect "history=10 多 10 行" '.lines == 38' "$(probe "$A" 100 30 10 1500 each)"
expect "history=100 多 100 行" '.lines == 128' "$(probe "$A" 100 30 100 1500 each)"
expect "history=1000 只给可用 400 行" '.lines == 400' "$(probe "$A" 100 30 1000 1500 each)"

say "== 顺序：最老的历史在前，当前屏幕在最后"
tail_json=$(probe "$A" 100 30 1000 1500 each)
expect "首行是最老的 line001" '.first_logical == "line001_"' "$tail_json"
expect "末帧是屏幕上的 READY" '.tail | contains("READY")' "$tail_json"

say "== 按握手 cols 重排后取行（B：209 字符一行）"
r100=$(probe "$B" 100 30 300 3000 each)
r200=$(probe "$B" 200 30 300 3000 each)
rows100=$(field lines "$r100"); rows200=$(field lines "$r200")
first100=$(field first_logical "$r100"); first200=$(field first_logical "$r200")
[ "$rows100" = "$rows200" ] || fail "同一 history 的行数应与 cols 无关：$rows100 vs $rows200"
num100=${first100#big0}; num100=$((10#${num100%_})); num200=${first200#big0}; num200=$((10#${num200%_}))
[ "$num100" -gt "$num200" ] || fail "cols 窄时行更短、同样 history 行覆盖更少逻辑行，首个逻辑行应更靠后：$first100 vs $first200"
say "   history=300、30 行屏：cols=100 ${rows100} 行（首行 $first100）／cols=200 ${rows200} 行（首行 $first200）"

say "== 流控：不回执停在 256 KiB，逐帧回执能拿全部，停 4 秒再回执照样拿全部"
none=$(probe "$B" 100 30 5000 3000 none)
expect "不回执停在 262144 字节" '.bytes == 262144' "$none"
each=$(probe "$B" 100 30 5000 8000 each)
expect "逐帧回执拿到全部（末帧 READY）" '.bytes > 262144 and (.tail | contains("READY"))' "$each"
pause=$(probe "$B" 100 30 5000 12000 pause)
expect "中途停 4 秒后仍能拿全部" '.bytes > 262144 and (.tail | contains("READY"))' "$pause"

say "== 可用历史有上限：B 只剩最老的一行起一段（最早一行顶部截断）"
expect "第一行是可用历史的中间一行" '.first_logical | test("^big0[0-9]{4}_$")' "$each"
oldest=$(grep -m1 -o 'big0[0-9]\{4\}_' "$SCRATCH/last.txt")
say "   最早的可用行：$oldest（5000 行里只留下这一段）"

say "== 重复 attach 不叠加"
r1=$(probe "$A" 200 20 100 1500 each)
r2=$(probe "$A" 200 20 100 1500 each)
[ "$(field bytes "$r1")" = "$(field bytes "$r2")" ] || fail "两次 attach 字节不同：$r1 vs $r2"
say "   两次都是 $(field bytes "$r1") 字节、$(field lines "$r1") 行"

say "== 荒谬大值按可用行数给"
for h in 5001 100000 4294967295; do
  expect "history=$h 与可用 400 行相同" '.lines == 400' "$(probe "$A" 100 30 "$h" 3000 each)"
done

say "e2e-history ok"
