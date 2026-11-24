#!/usr/bin/env bash
# 检查 windows/*.ps1 都带 UTF-8 BOM。
#
# 为什么必须带：Windows PowerShell 5.1 在没有 BOM 时按系统 ANSI 代码页读 .ps1，
# 中文注释里的字节会被当成乱码，紧跟其后的那一行会被吞进注释（表现为 install.ps1
# 报 “no setup in …”，或 run.ps1 静默不执行）。PowerShell 7 默认按 UTF-8 读，
# 但验证要在用户机器上的 5.1 里跑，所以按 5.1 的要求来。
#
# 用法：scripts/windows/check-ps1-bom.sh [目录]；退出码 0 = 全部带 BOM，1 = 有文件缺 BOM。

set -euo pipefail

dir=${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}
[ -d "$dir" ] || { printf 'check-ps1-bom: 目录不存在：%s\n' "$dir" >&2; exit 2; }

missing=()
shopt -s nullglob
for f in "$dir"/*.ps1; do
  # 读前三个字节，比对 EF BB BF。
  head=$(head -c 3 "$f" | od -An -tx1 | tr -d ' \n')
  [ "$head" = "efbbbf" ] || missing+=("$f")
done

if [ ${#missing[@]} -eq 0 ]; then
  printf 'check-ps1-bom: %s 下的 .ps1 都带 UTF-8 BOM\n' "$dir"
  exit 0
fi

printf 'check-ps1-bom: 这些 .ps1 缺 UTF-8 BOM，Windows PowerShell 5.1 会吞掉中文注释后面的行：\n' >&2
printf '  %s\n' "${missing[@]}" >&2
printf '提示：for f in %s/*.ps1; do printf "\\xEF\\xBB\\xBF" | cat - "$f" > "$f.bom" && mv "$f.bom" "$f"; done\n' "$dir" >&2
exit 1
