#!/usr/bin/env bash
# commit-trailers-check.sh 的测试：临时仓库里有该行必须失败、没有必须通过、无 main 必须跳过。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
check="$here/commit-trailers-check.sh"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com
fail() { echo "FAIL: $*" >&2; exit 1; }

# 没有 main：跳过，exit 0
git init -q -b work "$tmp/nomain"
git -C "$tmp/nomain" commit -q --allow-empty -m "feat: x"
out=$(bash "$check" "$tmp/nomain" 2>&1) || fail "no main must exit 0: $out"
case $out in *skipped*) ;; *) fail "no main must say skipped: $out";; esac

r="$tmp/r"
git init -q -b main "$r"
git -C "$r" commit -q --allow-empty -m "chore: base"
git -C "$r" checkout -q -b topic
git -C "$r" commit -q --allow-empty -m "feat: clean"
bash "$check" "$r" >/dev/null 2>&1 || fail "clean branch must pass"

git -C "$r" commit -q --allow-empty -m "feat: dirty" -m "Co-authored-by: Someone <a@b.c>"
rc=0; out=$(bash "$check" "$r" 2>&1) || rc=$?
[ "$rc" = 1 ] || fail "dirty branch must exit 1, got $rc: $out"
case $out in *"feat: dirty"*) ;; *) fail "must list the subject: $out";; esac
case $out in *"feat: clean"*) fail "must not list clean commit: $out";; esac
case $out in *"hint: "*) ;; *) fail "must carry a hint: $out";; esac

# 提交在 main 上（已合入）不算
git -C "$r" checkout -q main
git -C "$r" merge -q --ff-only topic
bash "$check" "$r" >/dev/null 2>&1 || fail "commits already on main must not count"
echo "commit-trailers-check-test: ok"
