#!/usr/bin/env bash
# make gc-worktrees：列出分支已合并进 main、工作区干净的 worktree（可以删的）；CONFIRM=1 才删。
#
# 删用 git worktree remove（不加 --force：有未提交改动、未跟踪文件时 git 会拒绝），只删 worktree 目录，
# 不删分支。主 checkout、当前所在的 worktree、detached HEAD 的 worktree 都不碰。
set -u
cd "$(dirname "$0")/.." || exit 1
main_root=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
here=$(git rev-parse --show-toplevel)
found=0
while IFS= read -r line; do
  case "$line" in
    "worktree "*) path=${line#worktree }; branch= ;;
    "branch refs/heads/"*) branch=${line#branch refs/heads/} ;;
    "")
      if [ -n "${path:-}" ] && [ -n "${branch:-}" ] && [ "$path" != "$main_root" ] && [ "$path" != "$here" ] &&
         [ "$branch" != main ] && git merge-base --is-ancestor "$branch" main 2>/dev/null &&
         [ -z "$(git -C "$path" status --porcelain 2>/dev/null)" ]; then
        found=1
        echo "$path  ($branch, merged, clean, $(du -sh "$path" 2>/dev/null | cut -f1))"
        if [ "${CONFIRM:-0}" = 1 ]; then
          git worktree remove "$path" && echo "  removed"
        fi
      fi
      path=; branch= ;;
  esac
done < <(git worktree list --porcelain; echo)
if [ "$found" = 0 ]; then
  echo "no merged, clean worktrees"
elif [ "${CONFIRM:-0}" != 1 ]; then
  echo "nothing removed; run make gc-worktrees CONFIRM=1 to remove the worktrees listed above (branches are kept)"
fi
