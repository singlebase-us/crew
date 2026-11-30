#!/usr/bin/env bash
# 被 source 的小工具：按 cargo 的实际输出目录取路径，不按 "$root/target" 猜。
# `cargo metadata` 的 target_directory 同时认 CARGO_TARGET_DIR 和调用目录及以上各级
# .cargo/config.toml 的 build.target-dir。
#
# 用法：. "$(dirname "$0")/lib/target-dir.sh"; dir=$(cargo_target_dir "$ROOT")
# 参数是运行 cargo 的目录（配置文件从它往上找）；失败时打印原因并返回 1。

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
