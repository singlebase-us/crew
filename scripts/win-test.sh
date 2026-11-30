#!/usr/bin/env bash
# 原生 Windows 测试（PLAN §4.11「编译与测试方式」）：在 WSL 里交叉编译 x86_64-pc-windows-gnu
# 的测试二进制，拷到 %TEMP%\crew-wintest-<时间戳>\ 下经 WSL interop 运行，汇总结果。
#
# - 不进 cargo test；需要 rustup target x86_64-pc-windows-gnu 和 mingw（x86_64-w64-mingw32-gcc）。
# - 保持 debug/crew.exe、debug/deps/<测试>.exe、debug/examples/fake-*.exe 的相对布局：
#   测试按 current_exe() 找 crew 和假 hc / 假 agent。
# - 结束时（无论成败）只删自己建的目录。
# - 额外参数原样传给每个测试二进制，例如 `bash scripts/win-test.sh --test-threads=1`。
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=x86_64-pc-windows-gnu
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$ROOT/scripts/lib/target-dir.sh"

say() { printf '%s\n' "$*" >&2; }
fail() { say "win-test: $*"; exit 1; }

command -v cmd.exe >/dev/null || fail "找不到 cmd.exe：要在开了 Windows interop 的 WSL 里运行"
command -v wslpath >/dev/null || fail "找不到 wslpath：要在 WSL 里运行"
command -v python3 >/dev/null || fail "找不到 python3：用它解析 cargo 的 JSON 输出"

say "== 交叉编译测试二进制（$TARGET）"
JSON=$(cd "$ROOT" && cargo test --no-run --target "$TARGET" --message-format=json) \
  || fail "cargo test --no-run --target $TARGET 失败"

# compiler-artifact 里带 executable 的：测试二进制（profile.test）和 crew.exe、examples。
mapfile -t ARTIFACTS < <(python3 -c '
import json, sys
for line in sys.stdin:
    try:
        msg = json.loads(line)
    except ValueError:
        continue
    if msg.get("reason") != "compiler-artifact" or not msg.get("executable"):
        continue
    kind = "test" if msg["profile"]["test"] else "bin"
    print(kind + "\t" + msg["executable"])
' <<<"$JSON")
[ "${#ARTIFACTS[@]}" -gt 0 ] || fail "cargo 没有报告任何可执行文件"

DEBUG_DIR="$(cargo_target_dir "$ROOT")/$TARGET/debug"
WIN_TEMP=$(cd /mnt/c && cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')
[ -n "$WIN_TEMP" ] || fail "取不到 Windows 的 %TEMP%"
WORK="$(wslpath -u "$WIN_TEMP")/crew-wintest-$(date +%Y%m%d-%H%M%S)-$$"
mkdir "$WORK" || fail "建不了 $WORK"
cleanup() { rm -rf -- "$WORK"; }
trap cleanup EXIT

TESTS=()
for entry in "${ARTIFACTS[@]}"; do
  kind=${entry%%$'\t'*}
  exe=${entry#*$'\t'}
  rel=${exe#"$DEBUG_DIR"/}
  [ "$rel" != "$exe" ] || fail "$exe 不在 $DEBUG_DIR 下"
  mkdir -p "$WORK/debug/$(dirname "$rel")"
  cp "$exe" "$WORK/debug/$rel" || fail "拷贝 $rel 失败"
  [ "$kind" = test ] && TESTS+=("debug/$rel")
done
say "== 拷到 $(wslpath -w "$WORK")：${#TESTS[@]} 个测试二进制"

FAILED=()
TOTAL_PASSED=0
TOTAL_FAILED=0
TOTAL_IGNORED=0
for rel in "${TESTS[@]}"; do
  say "== $rel"
  out=$(cd "$WORK/$(dirname "$rel")" && "./$(basename "$rel")" "$@" 2>&1)
  code=$?
  summary=$(grep -E '^test result:' <<<"$out" | tail -1)
  if [ "$code" -ne 0 ] || [ -z "$summary" ]; then
    printf '%s\n' "$out" >&2
    FAILED+=("$rel（exit $code）")
  fi
  printf '%s\t%s\n' "$rel" "${summary:-（没有 test result 行）}"
  if [[ $summary =~ ([0-9]+)\ passed\;\ ([0-9]+)\ failed\;\ ([0-9]+)\ ignored ]]; then
    TOTAL_PASSED=$((TOTAL_PASSED + BASH_REMATCH[1]))
    TOTAL_FAILED=$((TOTAL_FAILED + BASH_REMATCH[2]))
    TOTAL_IGNORED=$((TOTAL_IGNORED + BASH_REMATCH[3]))
  fi
done

printf '合计\t%d passed; %d failed; %d ignored（%d 个测试二进制）\n' \
  "$TOTAL_PASSED" "$TOTAL_FAILED" "$TOTAL_IGNORED" "${#TESTS[@]}"
if [ "${#FAILED[@]}" -gt 0 ]; then
  say "win-test: 失败的测试二进制：${FAILED[*]}"
  exit 1
fi
