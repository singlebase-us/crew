#!/usr/bin/env bash
# 网页 shell 的 shell integration 联调（PLAN §4.26「后端」V4）：真实 hc + 真实 crew serve，
# bash / zsh / fish 各用一个隔离的 HC_SESSION、临时 XDG 目录和临时 HOME（里面放带标记的 rc）。
#
#   S1 用户 rc 生效（标记变量可见；bash 用户自己的 PROMPT_COMMAND 仍在）
#   S2 `cd sub` 后 hc attach 的原始输出里有 ESC ]633;P;Cwd=<…/sub>
#   S3 CREW_* 都不在（core 的环境里故意带着它们）
#   S4 zsh：ZDOTDIR、HISTFILE 是用户的，嵌套 `zsh -i` 读用户配置
#   S5 a. serve 写不出脚本（cache/shell-integration 被文件占着）：仍能起 shell、S1 成立、没有 OSC 633
#      b. v2 argv 但脚本文件不在：包装命令退回 exec "$SHELL"，S1 成立、没有 OSC 633
#   S6 用 v1 argv 起的旧 shell 仍列在 /api/instances 的 shells 里、能经网页接口结束
#
# 不进 cargo test。本机没有的 shell 打印 UNVERIFIED 并跳过。只停自己用隔离 HC_SESSION 起的 core。
# 用法：bash scripts/shell-integration-e2e.sh [bash] [zsh] [fish]（缺省三种都跑）
# 多个 worktree 共用一个 cargo 输出目录时，别的 worktree 可能刚覆盖了 debug/crew：
# 用自己的 CARGO_TARGET_DIR 跑（例如 CARGO_TARGET_DIR=/tmp/crew-si-target bash scripts/…）。
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/scripts/lib/target-dir.sh"
TARGET_DIR=$(cargo_target_dir "$ROOT") || exit 1
CREW="$TARGET_DIR/debug/crew"
HC=$(command -v hc) || { echo "e2e: hc is not on PATH" >&2; exit 1; }
SHELLS=("$@")
[ ${#SHELLS[@]} -gt 0 ] || SHELLS=(bash zsh fish)

echo "== 构建 crew"
(cd "$ROOT" && cargo build -q --bin crew) || exit 1

FAILS=0
RESULTS=()
ok() { RESULTS+=("PASS $CASE $*"); printf 'ok   %s %s\n' "$CASE" "$*"; }
bad() { RESULTS+=("FAIL $CASE $*"); printf 'FAIL %s %s\n' "$CASE" "$*"; FAILS=$((FAILS + 1)); }

SCRATCH=
SESSION=
SERVE_PID=
cleanup_case() {
  [ -n "$SERVE_PID" ] && kill "$SERVE_PID" 2>/dev/null && wait "$SERVE_PID" 2>/dev/null
  SERVE_PID=
  if [ -n "$SCRATCH" ] && [ -S "$SCRATCH/run/herdr-core/$SESSION.sock" ]; then
    for t in $(iso hc ls --json --all | jq -r '.terminals[].address'); do
      iso hc kill "$t" >/dev/null 2>&1
      iso hc rm "$t" >/dev/null 2>&1
    done
    iso hc server stop >/dev/null 2>&1
  fi
  case "$SCRATCH" in
    */crew-si.*) chmod -R u+w "$SCRATCH" 2>/dev/null; rm -rf "$SCRATCH" ;;
  esac
  SCRATCH=
}
trap 'cleanup_case' EXIT INT TERM

# 隔离环境：core 第一次由这里拉起，所以 core 的环境（网页 shell 的环境）里有 SHELL 和故意带上的 CREW_*。
iso() {
  env -i PATH="$PATH" HOME="$SCRATCH/home" LANG=C.UTF-8 TERM=xterm-256color \
    XDG_RUNTIME_DIR="$SCRATCH/run" XDG_CONFIG_HOME="$SCRATCH/config" \
    XDG_STATE_HOME="$SCRATCH/state" XDG_DATA_HOME="$SCRATCH/data" \
    XDG_CACHE_HOME="$SCRATCH/cache" HC_SESSION="$SESSION" SHELL="$SHELL_PATH" \
    CREW_HOME="$SCRATCH/crew" CREW_HC="$HC" GIT_CONFIG_GLOBAL=/dev/null "$@"
}
# 拉起 core 的那一次再多带一个 CREW_STAFF（crew serve 自己带着它会拒绝启动）。
iso_core() { iso env CREW_STAFF=leaked-staff "$@"; }

api() { curl -s -H "Host: $HOSTPORT" -H "X-Crew-Token: $TOKEN" "http://$HOSTPORT$1"; }
api_post() {
  curl -s -X POST -H "Host: $HOSTPORT" -H "X-Crew-Token: $TOKEN" -H "Origin: http://$HOSTPORT" \
    -H "X-Crew-Request: 1" -H "Content-Type: application/json" --data-binary "$2" "http://$HOSTPORT$1"
}

# 屏幕上出现某个文本（不含命令本身：命令里写的是变量名，输出才是值）。
wait_screen() { # <地址> <文本> [秒]
  local i
  for i in $(seq 1 $((${3:-10} * 10))); do
    iso hc read "$1" 2>/dev/null | grep -aqF -- "$2" && return 0
    sleep 0.1
  done
  return 1
}

# hc attach 的原始字节（经 script 的 pty），同时往终端里打一行命令。
capture() { # <地址> <命令> <输出文件>
  (sleep 4 | iso script -qfec "hc attach --observe $1" "$3" >/dev/null 2>&1) &
  local pid=$!
  sleep 1
  iso hc send "$1" "$2" >/dev/null
  sleep 1.5
  kill "$pid" 2>/dev/null
  wait "$pid" 2>/dev/null
}

open_shell() { # 经网页接口开 shell，回显地址
  api_post /api/terminals '{}' | jq -r .address
}

# S1 + S3：rc 标记可见、CREW_* 不在。
check_rc_and_env() { # <地址> <标签>
  local t=$1 tag=$2
  iso hc send "$t" 'echo "S1:$E2E_RC_MARK:${E2E_PC-none}"' >/dev/null
  if wait_screen "$t" "S1:$RC_MARK:$PC_MARK" 5; then ok "S1$tag 用户 rc 生效"; else bad "S1$tag 用户 rc 没生效"; iso hc read "$t" | tail -5; fi
  iso hc send "$t" 'echo "S3:$(env | grep -c "^CREW_")"' >/dev/null
  if wait_screen "$t" "S3:0" 5; then ok "S3$tag 没有 CREW_ 变量"; else bad "S3$tag 有 CREW_ 变量"; iso hc read "$t" | tail -5; fi
}

run_case() {
  local name=$1
  CASE=$name
  SHELL_PATH=$(command -v "$name") || { RESULTS+=("UNVERIFIED $name: not installed on this machine"); echo "UNVERIFIED $name: not installed"; return; }
  SESSION="crew-si-$name-$$"
  SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/crew-si.XXXXXX")
  mkdir -p "$SCRATCH"/{run,config,state,data,cache,home,crew,repo/sub}
  chmod 700 "$SCRATCH/run"
  git -C "$SCRATCH/repo" -c init.defaultBranch=main init -q
  local repo
  repo=$(cd "$SCRATCH/repo" && pwd -P)
  local home="$SCRATCH/home"
  RC_MARK="$name-rc"
  PC_MARK=none
  case "$name" in
    bash)
      PC_MARK=1
      cat >"$home/.bashrc" <<'RC'
export E2E_RC_MARK=bash-rc
PS1='E2E> '
PROMPT_COMMAND='E2E_PC=1'
RC
      ;;
    zsh)
      RC_MARK="zsh-env+zsh-rc"
      cat >"$home/.zshenv" <<'RC'
export E2E_ZSHENV=zsh-env
RC
      cat >"$home/.zshrc" <<'RC'
export E2E_RC_MARK="$E2E_ZSHENV+zsh-rc"
PROMPT='E2E> '
HISTFILE=${ZDOTDIR:-$HOME}/.zsh_history
RC
      ;;
    fish)
      mkdir -p "$SCRATCH/config/fish"
      cat >"$SCRATCH/config/fish/config.fish" <<'RC'
set -gx E2E_RC_MARK fish-rc
function fish_prompt; echo -n 'E2E> '; end
RC
      ;;
  esac

  echo
  echo "== $name（$SHELL_PATH，HC_SESSION=$SESSION）"
  iso_core hc server status --json >/dev/null || { bad "test core did not start"; cleanup_case; return; }
  [ -S "$SCRATCH/run/herdr-core/$SESSION.sock" ] || { bad "test core socket is not in the scratch dir"; cleanup_case; return; }
  (cd "$repo" && iso "$CREW" serve --port 0 --no-open >"$SCRATCH/serve.url" 2>"$SCRATCH/serve.err") &
  SERVE_PID=$!
  local i
  for i in $(seq 1 100); do [ -s "$SCRATCH/serve.url" ] && break; sleep 0.1; done
  local url
  url=$(head -1 "$SCRATCH/serve.url")
  TOKEN=${url##*token=}
  HOSTPORT=${url#http://}
  HOSTPORT=${HOSTPORT%%/*}

  # 注入的 shell
  local t
  t=$(open_shell)
  if [ -z "$t" ] || [ "$t" = null ]; then bad "POST /api/terminals failed: $(cat "$SCRATCH/serve.err")"; cleanup_case; return; fi
  wait_screen "$t" 'E2E>' 10 || { bad "no prompt in $t"; iso hc read "$t" | tail -5; }
  local dir
  dir=$(iso hc get "$t" --json | jq -r '.argv[4] // empty')
  case "$dir" in
    "$SCRATCH/crew/cache/shell-integration/"????????????????) ok "包装命令 v2（\$1=$dir）" ;;
    *) bad "argv is not v2: $(iso hc get "$t" --json | jq -c .argv)" ;;
  esac
  check_rc_and_env "$t" ""
  capture "$t" "cd sub" "$SCRATCH/attach.raw"
  if grep -aqF $'\e]633;P;Cwd='"$repo/sub" "$SCRATCH/attach.raw"; then ok "S2 cd sub 后报 OSC 633 Cwd=$repo/sub"; else bad "S2 没有 OSC 633 Cwd=…/sub"; od -c "$SCRATCH/attach.raw" | tail -8; fi
  # 转义同 VS Code：; → \x3b（空格照原样）。
  mkdir -p "$repo/a;b c"
  capture "$t" "cd '$repo/a;b c'" "$SCRATCH/attach-esc.raw"
  if grep -aqF $'\e]633;P;Cwd='"$repo/a\\x3bb c" "$SCRATCH/attach-esc.raw"; then ok "S2 目录里的 ; 转成 \\x3b"; else bad "S2 转义不对"; grep -ao $'\e]633;P;Cwd=[^\a]*' "$SCRATCH/attach-esc.raw" | od -c | head -5; fi
  if [ "$name" = zsh ]; then
    iso hc send "$t" 'echo "S4:${ZDOTDIR-unset}:$HISTFILE:${CREWSH_USER_ZDOTDIR-gone}"' >/dev/null
    if wait_screen "$t" "S4:unset:$home/.zsh_history:gone" 5; then ok "S4 ZDOTDIR 还原（unset）、HISTFILE 在用户目录"; else bad "S4 ZDOTDIR/HISTFILE 不对"; iso hc read "$t" | tail -5; fi
    iso hc send "$t" 'zsh -i -c '"'"'echo "S4n:$E2E_RC_MARK:${ZDOTDIR-unset}"'"'" >/dev/null
    if wait_screen "$t" "S4n:zsh-env+zsh-rc:unset" 5; then ok "S4 嵌套 zsh -i 读用户配置"; else bad "S4 嵌套 zsh 不对"; iso hc read "$t" | tail -5; fi
    # 用户自己设了 ZDOTDIR：注入后还是它。
    mkdir -p "$home/zdot"
    printf 'export E2E_ZSHENV=zdot-env\n' >"$home/zdot/.zshenv"
    printf 'export E2E_RC_MARK="$E2E_ZSHENV+zdot-rc"\nPROMPT="E2E> "\n' >"$home/zdot/.zshrc"
  fi

  # S5b：v2 argv，但脚本目录不在 → 包装命令退回 exec "$SHELL"
  local missing="$SCRATCH/crew/cache/shell-integration/0000000000000000"
  local argv_v2
  argv_v2=$(iso hc get "$t" --json | jq -c '.argv')
  local t5b
  t5b=$(iso hc run --bg --json --no-parent --name s5b --cwd "$repo" --label crew.shell=1 -- \
    "$(jq -r '.[0]' <<<"$argv_v2")" "$(jq -r '.[1]' <<<"$argv_v2")" "$(jq -r '.[2]' <<<"$argv_v2")" crew-shell "$missing" | jq -r .address)
  wait_screen "$t5b" 'E2E>' 10 || { bad "S5b no prompt"; iso hc read "$t5b" | tail -5; }
  CASE="$name/S5b"
  check_rc_and_env "$t5b" "(S5b)"
  capture "$t5b" "cd sub" "$SCRATCH/attach5b.raw"
  if grep -aq $'\e]633;' "$SCRATCH/attach5b.raw"; then bad "S5b 不该有 OSC 633"; else ok "S5b 脚本不在：不注入、没有 OSC 633"; fi
  if api /api/instances | jq -e --arg a "$t5b" '.shells | map(.address) | index($a)' >/dev/null; then ok "S5b v2 argv 的 shell 列在 shells 里"; else bad "S5b 没列在 shells 里"; fi
  CASE=$name

  # S5a：serve 写不出脚本 → v1
  rm -rf "$SCRATCH/crew/cache/shell-integration"
  mkdir -p "$SCRATCH/crew/cache"
  printf 'blocked\n' >"$SCRATCH/crew/cache/shell-integration"
  local t5a
  t5a=$(open_shell)
  wait_screen "$t5a" 'E2E>' 10 || { bad "S5a no prompt"; iso hc read "$t5a" | tail -5; }
  if [ "$(iso hc get "$t5a" --json | jq '.argv | length')" = 4 ]; then ok "S5a 写不出脚本：退回 v1 argv"; else bad "S5a argv 不是 v1：$(iso hc get "$t5a" --json | jq -c .argv)"; fi
  if grep -qF "crew: shell integration is off for $t5a: " "$SCRATCH/serve.err"; then ok "S5a stderr: $(grep -F "is off for $t5a" "$SCRATCH/serve.err")"; else bad "S5a stderr 没有那一行"; fi
  CASE="$name/S5a"
  check_rc_and_env "$t5a" "(S5a)"
  capture "$t5a" "cd sub" "$SCRATCH/attach5a.raw"
  if grep -aq $'\e]633;' "$SCRATCH/attach5a.raw"; then bad "S5a 不该有 OSC 633"; else ok "S5a 没有 OSC 633"; fi
  CASE=$name
  rm -f "$SCRATCH/crew/cache/shell-integration"

  # S6：v1 argv 的旧 shell（就是 S5a 那个）列在 shells 里、能经网页接口结束
  if api /api/instances | jq -e --arg a "$t5a" '.shells | map(.address) | index($a)' >/dev/null; then ok "S6 v1 argv 的旧 shell 列在 shells 里"; else bad "S6 v1 shell 没列出"; fi
  local killed
  killed=$(api_post "/api/terminals/$t5a/kill" '' | jq -r .address)
  if [ "$killed" = "$t5a" ]; then ok "S6 v1 shell 能经网页接口结束"; else bad "S6 结束失败：$killed"; fi

  if [ "$name" = zsh ]; then
    # S4（续）：用户的环境里本来就有 ZDOTDIR。新终端的环境是 core 的（hc run 调用方的不传过去），
    # 所以在 argv 前面加 env ZDOTDIR=…，后面照旧是 v2 包装命令。
    local tz
    tz=$(iso hc run --bg --json --no-parent --name s4z --cwd "$repo" -- env ZDOTDIR="$home/zdot" \
      "$(jq -r '.[0]' <<<"$argv_v2")" "$(jq -r '.[1]' <<<"$argv_v2")" "$(jq -r '.[2]' <<<"$argv_v2")" crew-shell "$dir" | jq -r .address)
    wait_screen "$tz" 'E2E>' 10 || { bad "S4z no prompt"; iso hc read "$tz" | tail -5; }
    iso hc send "$tz" 'echo "S4z:$E2E_RC_MARK:${ZDOTDIR-unset}"' >/dev/null
    if wait_screen "$tz" "S4z:zdot-env+zdot-rc:$home/zdot" 5; then ok "S4 用户的 ZDOTDIR=$home/zdot 被还原、其中的 rc 生效"; else bad "S4 用户 ZDOTDIR 没还原"; iso hc read "$tz" | tail -5; fi
  fi
  cleanup_case
}

for s in "${SHELLS[@]}"; do
  run_case "$s"
done

echo
echo "== 汇总"
printf '%s\n' "${RESULTS[@]}"
[ "$FAILS" = 0 ] && echo "e2e OK" || echo "e2e FAILED: $FAILS"
[ "$FAILS" = 0 ]
