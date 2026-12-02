#!/usr/bin/env bash
# 被 source 的小工具：按 cargo 的实际输出目录取路径，不按 "$root/target" 猜。
# `cargo metadata` 的 target_directory 同时认 CARGO_TARGET_DIR 和调用目录及以上各级
# .cargo/config.toml 的 build.target-dir。
#
# 用法：. "$(dirname "$0")/lib/target-dir.sh"; dir=$(cargo_target_dir "$ROOT")
# 参数是运行 cargo 的目录（配置文件从它往上找）；失败时打印原因并返回 1。

# 本仓库默认所有 worktree 共用一个编译缓存（与 Makefile 的 CARGO_TARGET_DIR 默认值一致；AGENTS.md「构建」）。
# 直接 bash scripts/… 时也落到同一处，不会去找各 worktree 里的 target/。环境里已有 CARGO_TARGET_DIR 就用它。
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target/crew-rs}"

cargo_target_dir() {
  local dir=${1:?cargo_target_dir 需要一个目录}
  local cargo=${CARGO:-cargo}
  local meta path
  meta=$( cd "$dir" && "$cargo" metadata --format-version 1 --no-deps --quiet ) || {
    printf 'crew: cannot read cargo metadata in %s\nhint: run `%s metadata --format-version 1 --no-deps` there to see the error\n' \
      "$dir" "$cargo" >&2
    return 1
  }
  path=$(printf '%s' "$meta" | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') || {
    printf 'crew: cannot parse target_directory from cargo metadata in %s\nhint: python3 is required to parse the JSON; run `%s metadata --format-version 1 --no-deps` to check\n' \
      "$dir" "$cargo" >&2
    return 1
  }
  printf '%s\n' "$path"
}

# 本 worktree 的 crew 与假程序副本所在目录（与 Makefile 的 BIN_DIR 同一个算法：worktree 绝对路径的 cksum）。
# make cli / make examples 编完在锁内复制到这里；别的 worktree 重编 target/debug/crew 不会换掉它。
# 用法：dir=$(worktree_bin_dir "$ROOT")，ROOT 是 worktree 根（跑 make 的目录）。
worktree_bin_dir() {
  local root target key
  root=$(cd "${1:?worktree_bin_dir 需要一个目录}" && pwd -P) || return 1
  target=$(cargo_target_dir "$root") || return 1
  key=$(printf '%s' "$root" | cksum | cut -d' ' -f1)
  printf '%s/by-worktree/%s-%s\n' "$target" "$(basename "$root")" "$key"
}
