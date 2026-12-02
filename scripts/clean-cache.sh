#!/usr/bin/env bash
# make clean-cache：只清 crew-rs 自己的 cargo 编译缓存，不碰别的项目。
#
#   clean-cache.sh            删掉本仓库在用的 target 目录（cargo metadata 的 target_directory），
#                             并列出各 worktree 里遗留的 <worktree>/target 及大小
#   ALL=1 clean-cache.sh      连同那些遗留的 <worktree>/target 一起删
#
# 只删两类路径：$HOME/.cache/cargo-target/ 下名字含 crew-rs 的目录，和本仓库某个 worktree 根下的
# target/。别的路径一律拒绝（防止 CARGO_TARGET_DIR 指到了共享目录或别的项目）。
# 别的员工正在编译时删共享缓存，他们的下一次编译会从头来（不出错，只是慢），所以只在磁盘告急时用。
set -u
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=lib/target-dir.sh
. scripts/lib/target-dir.sh
target=$(cargo_target_dir .) || exit 1

worktrees=$(git worktree list --porcelain | sed -n 's/^worktree //p')
allowed() {
  case "$1" in
    "$HOME"/.cache/cargo-target/*crew-rs*) return 0 ;;
  esac
  local w
  for w in $worktrees; do
    [ "$1" = "$w/target" ] && return 0
  done
  return 1
}

size() { du -sh "$1" 2>/dev/null | cut -f1; }

if [ -d "$target" ]; then
  if allowed "$target"; then
    echo "removing $target ($(size "$target"))"
    rm -rf -- "$target"
  else
    printf 'crew: refusing to remove %s: not a crew-rs build cache\nhint: unset CARGO_TARGET_DIR or point it at $HOME/.cache/cargo-target/crew-rs\n' "$target" >&2
    exit 1
  fi
else
  echo "no build cache at $target"
fi

for w in $worktrees; do
  t="$w/target"
  [ -d "$t" ] && [ "$t" != "$target" ] || continue
  if [ "${ALL:-0}" = 1 ]; then
    echo "removing $t ($(size "$t"))"
    rm -rf -- "$t"
  else
    echo "left over: $t ($(size "$t")) — make clean-cache ALL=1 removes it"
  fi
done
