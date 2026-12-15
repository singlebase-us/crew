#!/usr/bin/env bash
# 检查分支上尚未合入 main 的提交信息里没有 Co-Authored-By 行（AGENTS.md「Git」）。
# 用法：commit-trailers-check.sh [仓库目录]（默认当前目录）；范围 origin/main..HEAD，没有就 main..HEAD，再没有就跳过。
set -u
repo=${1:-.}
g() { git -C "$repo" "$@"; }

if g rev-parse --verify -q origin/main >/dev/null; then base=origin/main
elif g rev-parse --verify -q main >/dev/null; then base=main
else
  echo "commit-trailers-check: skipped (neither origin/main nor main exists in $repo)"
  exit 0
fi

bad=0
for c in $(g rev-list "$base..HEAD"); do
  if g log -1 --format=%B "$c" | grep -qiE '^[[:space:]]*co-authored-by:'; then
    [ "$bad" = 0 ] && echo "crew: commit message has a Co-Authored-By line (range $base..HEAD):" >&2
    echo "  $(g log -1 --format='%h %s' "$c")" >&2
    bad=1
  fi
done
if [ "$bad" = 1 ]; then
  echo "hint: remove the line: git commit --amend for the last commit, or git rebase -i $base and reword the listed ones; AGENTS.md says no Co-Authored-By" >&2
  exit 1
fi
echo "commit-trailers-check: ok ($base..HEAD)"
