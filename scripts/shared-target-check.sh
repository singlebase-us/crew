#!/usr/bin/env bash
# 多个 worktree 共用一个 CARGO_TARGET_DIR 时，B 里构建出来的必须是 B 的代码（make check 里跑）。
#
# 两部分，任一不满足就 exit 1：
# 1. 本仓库的防护还在：.cargo/config.toml 给每个 worktree 一个不同的 BUILD_WORKTREE_ROOT，
#    build.rs 与 desktop/build.rs 用 rerun-if-env-changed 盯住它。
# 2. 这套防护在当前 cargo 上真的管用：在临时目录里造两个同名小 crate（a、b，照搬本仓库的
#    .cargo/config.toml 与那一行 rerun-if-env-changed），b 的源码比 a 的产物旧，共用一个 target；
#    先编 a 再编 b，b 的二进制必须打印 b。2026-12-02 实测：去掉防护时打印的是 a（cargo 判 b「已是
#    最新」，只因为 b 的文件比 a 上次的产物旧）。
# 不联网、不碰本仓库的 target；小 crate 没有依赖，几秒内跑完，临时目录用完即删。
set -u
cd "$(dirname "$0")/.." || exit 1
fail() { printf 'crew: %s\nhint: %s\n' "$1" "$2" >&2; exit 1; }
hint='see the comment in .cargo/config.toml; without it a build in one worktree can silently reuse another worktree'"'"'s code'

grep -q '^BUILD_WORKTREE_ROOT = { value = ".", relative = true }$' .cargo/config.toml 2>/dev/null ||
  fail ".cargo/config.toml does not set BUILD_WORKTREE_ROOT per worktree" "$hint"
for f in build.rs desktop/build.rs; do
  grep -q 'rerun-if-env-changed=\(BUILD_WORKTREE_ROOT\|{WORKTREE_ENV}\)' "$f" ||
    fail "$f does not rerun when BUILD_WORKTREE_ROOT changes" "$hint"
done

# Makefile 里跑主 crate 测试的每一行，都要在同一次加锁里先编假程序：测试会用 debug/examples/ 下的假 hc、
# 假 agent，分两次加锁（或不编）时，用到的可能是别的 worktree 刚编的那份。桌面外壳（-p crew-desktop）不用假程序。
while IFS= read -r line; do
  case "$line" in
    *'-p crew-desktop'*) continue ;;
  esac
  case "$line" in
    *'$(LOCK) sh -c '*'$(CARGO) build --examples && $(CARGO) test'*) ;;
    *) fail "Makefile runs the main crate's tests without building the fake programs under the same lock: $line" \
         "write it as \$(LOCK) sh -c '\$(CARGO) build --examples && \$(CARGO) test …' like the test and test-file targets" ;;
  esac
done < <(grep -E '^\s+.*\$\(CARGO\) test' Makefile)

tmp=$(mktemp -d "${TMPDIR:-/tmp}/crew-shared-target.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
for w in a b; do
  mkdir -p "$tmp/$w/src" "$tmp/$w/.cargo"
  printf '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2021"\n\n[workspace]\n' > "$tmp/$w/Cargo.toml"
  cp .cargo/config.toml "$tmp/$w/.cargo/config.toml"
  printf 'fn main() { println!("cargo:rerun-if-env-changed=BUILD_WORKTREE_ROOT"); }\n' > "$tmp/$w/build.rs"
  printf 'fn main() { println!("%s"); }\n' "$w" > "$tmp/$w/src/main.rs"
done
touch -d '1 hour ago' "$tmp/b/src/main.rs" "$tmp/b/build.rs"
build() { (cd "$tmp/$1" && CARGO_TARGET_DIR="$tmp/target" cargo build -q --offline 2>&1) || fail "cannot build the probe crate $1" "check that cargo works offline"; }
build a
build b
got=$("$tmp/target/debug/probe")
[ "$got" = b ] || fail "a build in worktree b produced worktree a's binary (printed '$got')" "$hint"
build a
got=$("$tmp/target/debug/probe")
[ "$got" = a ] || fail "switching back to worktree a kept b's binary (printed '$got')" "$hint"
echo "shared-target-check: ok"
