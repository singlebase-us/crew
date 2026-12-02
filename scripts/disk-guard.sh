#!/usr/bin/env bash
# make 的重型目标（check、check-all、win-*、install-*、desktop-*、release）开始前的磁盘护栏。
#
#   disk-guard.sh <最少可用 GB> [要检查的目录…]
#
# 检查 / 、cargo 的 target 目录所在的文件系统；在 WSL 里再检查 Windows 的 C:（/mnt/c）。
# WSL 的 ext4.vhdx 放在 C: 上，/ 显示的可用空间是虚拟磁盘的上限，不是 C: 的真实剩余：
# 2026-12-02 用户机器就是 / 还显示几百 GB、C: 却被写满而死机。任一处低于阈值就 exit 1。
# 阈值由 Makefile 的 MIN_FREE_GB 传入（默认 20），可以 make <目标> MIN_FREE_GB=<数> 覆盖。
set -u
min=${1:?usage: disk-guard.sh <min-free-GB> [dir…]}
shift
dirs=(/ "$@")
if grep -qi microsoft /proc/version 2>/dev/null && [ -d /mnt/c ]; then
  dirs+=(/mnt/c)
fi
low=0
for d in "${dirs[@]}"; do
  [ -e "$d" ] || d=$(dirname "$d")
  [ -e "$d" ] || continue
  # df -P：一行一个文件系统，第 4 列是以 1K 为单位的可用空间。
  kb=$(df -Pk "$d" 2>/dev/null | awk 'NR==2 {print $4}')
  [ -n "$kb" ] || continue
  gb=$((kb / 1024 / 1024))
  if [ "$gb" -lt "$min" ]; then
    printf 'crew: only %s GB free on the filesystem of %s (need %s GB before a heavy build)\n' "$gb" "$d" "$min" >&2
    low=1
  fi
done
if [ "$low" -ne 0 ]; then
  printf 'hint: free space first: make clean-cache (crew-rs build cache only), make gc-worktrees (lists merged worktrees), or set MIN_FREE_GB=<n> if you know the space is enough\n' >&2
  exit 1
fi
