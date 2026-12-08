#!/usr/bin/env bash
# crew app 的前端开发模式（docs/dev/frontend.md）：vite dev server（热更新）+ 开发版 crew-desktop
# （`tauri.dev.conf.json` 的 devUrl 指向 vite，可开 devtools），后端是本 worktree 的 crew（`--stdio`），
# 或者 `--mock` 时不要 crew / hc。由 `make app-dev` / `app-mock` / `app-dev-windows` / `app-mock-windows` 调用。
#
#   scripts/app-dev.sh [--mock] [--windows]
#
#   --windows  只在 WSL 里用：交叉编译 Windows 开发版 crew-desktop.exe，放到 Windows 的
#              %LOCALAPPDATA%\crew-dev\ 启动；vite 跑在 WSL，经 localhost 转发给 Windows。
#   --mock     页面用 mock 后端（web/dev/mock），外壳不启动 crew serve。
#
# 环境：CREW_DEV_HOME（给 crew serve 的 CREW_HOME，默认新建临时目录）、CREW_DEV_APP_DIR（外壳放 app.toml 与
# cache.json 的目录，PLAN §4.36.2；默认 Linux 是本 worktree 的 $CARGO_TARGET_DIR/by-worktree/<worktree>/app-dir，
# --windows 是 %LOCALAPPDATA%\crew-dev\app-dir，不碰用户自己的设置）、CREW_DEV_HOST（vite 绑定的地址，
# NAT 下 Windows 连不到 127.0.0.1 时用 0.0.0.0，见文档）。Ctrl+C 结束 vite 与本脚本起的 crew-desktop。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
. "$ROOT/scripts/lib/target-dir.sh"

MOCK=0
WINDOWS=0
for arg in "$@"; do
  case "$arg" in
    --mock) MOCK=1 ;;
    --windows) WINDOWS=1 ;;
    *) printf 'app-dev: unknown option %s\nhint: scripts/app-dev.sh [--mock] [--windows]\n' "$arg" >&2; exit 2 ;;
  esac
done

fail() { printf 'app-dev: %s\nhint: %s\n' "$1" "$2" >&2; exit 1; }

TARGET=$(cargo_target_dir "$ROOT")
BIN=$(worktree_bin_dir "$ROOT")
LOCK=(flock -w 3600 "$TARGET/.crew-build.lock")
DEV_CONF=$(tr -d '\n' <"$ROOT/desktop/tauri.dev.conf.json")
PORT=5173

if [ "$WINDOWS" = 1 ] && ! grep -qi microsoft /proc/version 2>/dev/null; then
  fail "--windows only works inside WSL" "on native Windows follow docs/dev/frontend.md「原生 Windows」"
fi

# 1. 后端：本 worktree 的 crew（mock 不需要）。
if [ "$MOCK" = 0 ]; then
  (cd "$ROOT" && make --no-print-directory cli) >&2
  [ -x "$BIN/crew" ] || fail "no crew at $BIN/crew" "run make cli and check its output"
  export CREW_DEV_CREW="$BIN/crew"
  export CREW_DEV_HOME="${CREW_DEV_HOME:-$(mktemp -d "${TMPDIR:-/tmp}/crew-dev-home.XXXX")}"
  printf 'app-dev: crew = %s, CREW_HOME = %s\n' "$CREW_DEV_CREW" "$CREW_DEV_HOME" >&2
fi

# 2. 外壳：开发版（不带 tauri/custom-protocol，所以 devUrl 生效、devtools 开着），在锁里编完就复制出来。
if [ "$WINDOWS" = 1 ]; then
  win_target=x86_64-pc-windows-gnu
  "${LOCK[@]}" env TAURI_CONFIG="$DEV_CONF" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
    cargo build -p crew-desktop --target "$win_target" --manifest-path "$ROOT/Cargo.toml"
  local_app=$(wslpath "$(powershell.exe -NoProfile -Command '[Environment]::GetFolderPath("LocalApplicationData")' | tr -d '\r')")
  win_dir="$local_app/crew-dev"
  mkdir -p "$win_dir"
  powershell.exe -NoProfile -Command "Get-Process crew-desktop -ErrorAction SilentlyContinue | Where-Object { \$_.Path -like '*\\crew-dev\\*' } | Stop-Process -Force" >/dev/null 2>&1 || true
  for f in crew-desktop.exe WebView2Loader.dll; do
    cp "$TARGET/$win_target/debug/$f" "$win_dir/$f"
  done
  SHELL_EXE="$win_dir/crew-desktop.exe"
  # 开发版外壳的 app.toml：Windows 这边的目录（外壳跑在 Windows），不碰 %APPDATA% 里用户自己的。
  APP_DIR_WIN="${CREW_DEV_APP_DIR:-$(wslpath -w "$win_dir")\app-dir}"
else
  "${LOCK[@]}" env TAURI_CONFIG="$DEV_CONF" cargo build -p crew-desktop --manifest-path "$ROOT/Cargo.toml"
  mkdir -p "$BIN"
  cp "$TARGET/debug/crew-desktop" "$BIN/crew-desktop-dev"
  SHELL_EXE="$BIN/crew-desktop-dev"
  export CREW_DEV_APP_DIR="${CREW_DEV_APP_DIR:-$BIN/app-dir}"
fi

# 3. vite dev server（热更新）。
pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  if [ "$WINDOWS" = 1 ]; then
    powershell.exe -NoProfile -Command "Get-Process crew-desktop -ErrorAction SilentlyContinue | Where-Object { \$_.Path -like '*\\crew-dev\\*' } | Stop-Process -Force" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT INT TERM
(cd "$ROOT" && CREW_MOCK=$MOCK exec pnpm exec vite --config web/vite.config.ts) &
pids+=($!)
for _ in $(seq 1 50); do
  curl -fs "http://127.0.0.1:$PORT/app.html" >/dev/null 2>&1 && break
  sleep 0.2
done
curl -fs "http://127.0.0.1:$PORT/app.html" >/dev/null 2>&1 || fail "vite did not answer on port $PORT" "is something else on $PORT? (strictPort)"

# 4. 启动外壳。
if [ "$WINDOWS" = 1 ]; then
  win_exe=$(wslpath -w "$SHELL_EXE")
  # 环境变量经 PowerShell 设给子进程；路径是 WSL 里的路径（crew serve 跑在发行版里）。
  powershell.exe -NoProfile -Command "\$env:CREW_DEV_CREW='${CREW_DEV_CREW:-}'; \$env:CREW_DEV_HOME='${CREW_DEV_HOME:-}'; \$env:CREW_DEV_MOCK='$MOCK'; \$env:CREW_DEV_APP_DIR='$APP_DIR_WIN'; Start-Process -FilePath '$win_exe'" >&2
  printf 'app-dev: started %s on Windows; edit web/src and the window reloads. Ctrl+C stops vite and the window.\n' "$win_exe" >&2
  wait "${pids[0]}"
else
  CREW_DEV_MOCK=$MOCK "$SHELL_EXE" &
  pids+=($!)
  printf 'app-dev: started %s (app.toml in %s); edit web/src and the window reloads. Ctrl+C stops both.\n' "$SHELL_EXE" "$CREW_DEV_APP_DIR" >&2
  wait "${pids[1]}"
fi
