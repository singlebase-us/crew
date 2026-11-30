#!/usr/bin/env bash
# make install-windows：在 WSL 里把 Windows 安装包装到本机 Windows（PLAN §4.12「安装包」）。
#
#   install-windows.sh [--dry-run | --check] [<setup.exe>]
#
# - 不带参数：先用 scripts/desktop-installer.sh 构建安装包，再装。
# - <setup.exe>：装一个已经构建好的安装包，不再构建；校验用的产物取它同目录的 stage/。
# - --dry-run：只探测，打印探测到的 Windows 路径和将要执行的步骤；不构建、不复制、不安装。
# - --check：只探测并检查有没有 crew 在运行，不打印步骤（make install 用它在动手前把关）。
#
# Windows 上有 crew.exe / crew-desktop.exe 在运行时拒绝（exit 1），不替用户杀进程。
# stdout 只输出结果（安装目录和 crew.exe --version；--dry-run 时是探测结果和步骤）；进度写 stderr。
# 可用环境变量换掉探测用的程序：CMD_EXE（cmd.exe）、TASKLIST（tasklist.exe）。
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$root/scripts/lib/target-dir.sh"

# 与 desktop/installer/crew.nsi 的 APPID、InstallDir 一致。
uninst_key='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.herdrcrew.desktop'
default_subdir='Programs\crew'
installed_files=(crew-desktop.exe crew.exe WebView2Loader.dll)
images=(crew.exe crew-desktop.exe)

cmd=""
work=""

fail() {
  printf 'crew: %s\nhint: %s\n' "$1" "$2" >&2
  exit "${3:-3}"
}

say() { printf '%s\n' "$*" >&2; }

cleanup() {
  if [ -n "$work" ] && [ -d "$work" ]; then
    rm -rf "$work"
    say "== 已删除临时目录 $work"
  fi
}

# 找 cmd.exe：没有它就不是开了 Windows interop 的 WSL，装不了。
find_cmd() {
  local hint="make install-windows 只能在开了 Windows interop 的 WSL 里跑；只装 Linux 这边用 make install-linux"
  if [ -n "${CMD_EXE:-}" ]; then
    cmd=$CMD_EXE
  elif command -v cmd.exe >/dev/null; then
    cmd=$(command -v cmd.exe)
  elif [ -x /mnt/c/Windows/System32/cmd.exe ]; then
    cmd=/mnt/c/Windows/System32/cmd.exe
  else
    fail "找不到 cmd.exe，这里不是 WSL，或者没开 Windows interop" "$hint" 1
  fi
  [ -x "$cmd" ] || fail "cmd.exe 不能执行：$cmd" "$hint" 1
  command -v wslpath >/dev/null || fail "找不到 wslpath" "$hint" 1
  command -v iconv >/dev/null || fail "找不到 iconv" "安装 libc-bin（Ubuntu 自带）；用它把 cmd.exe 的输出转成 UTF-8"
  command -v sha256sum >/dev/null || fail "找不到 sha256sum" "安装 coreutils；装完要用它校验文件"
}

# 在 cmd.exe 里跑一条命令，输出转成 UTF-8、去掉 \r。
# /u 让输出是 UTF-16：路径里有非 ASCII 字符（例如中文用户名）时也不会按 OEM 代码页走样。
# 先进 cmd.exe 所在目录：cwd 是 WSL 路径时 cmd.exe 会抱怨 UNC 路径。
win_cmd() {
  local dir
  dir=$(dirname "$(readlink -f "$cmd")")
  (cd "$dir" && "$cmd" /d /u /c "$1" 2>/dev/null) | iconv -f UTF-16LE -t UTF-8 | tr -d '\r'
}

# 取一个 Windows 环境变量的值（Windows 写法的路径）。
win_env() {
  local value
  value=$(win_cmd "echo %$1%") || value=""
  # 变量没定义时 cmd.exe 原样回显 %NAME%。
  if [ -z "$value" ] || [ "$value" = "%$1%" ]; then
    fail "取不到 Windows 的 %$1%" "在 WSL 里跑 cmd.exe /c echo %$1% 看看输出；Windows interop 被关掉时会这样"
  fi
  printf '%s\n' "$value"
}

# Windows 路径 → WSL 路径，并确认目录存在。
win_dir() {
  local unix
  unix=$(wslpath -u "$1") || fail "wslpath 转不了 $1" "确认这个盘在 WSL 里挂载了（默认在 /mnt/<盘符>）"
  [ -d "$unix" ] || fail "目录不存在：$unix（Windows 的 $1）" "确认这个盘在 WSL 里挂载了（默认在 /mnt/<盘符>）"
  printf '%s\n' "$unix"
}

# 安装目录（Windows 写法）：装过就是注册表里的 InstallLocation（安装包沿用它），否则是默认位置。
install_dir() {
  local found
  found=$(win_cmd "for /f tokens^=2^,* %a in ('reg query $uninst_key /v InstallLocation 2^>nul') do @echo %b") || found=""
  if [ -n "$found" ]; then
    printf '%s\n' "$found"
  else
    printf '%s\\%s\n' "$1" "$default_subdir"
  fi
}

# 打印正在运行的 crew 进程（tasklist 的 CSV 行）；没有就什么都不打印。
running_crew() {
  local list image
  list=$("$1" /FO CSV /NH 2>/dev/null | tr -d '\r') \
    || fail "跑不了 tasklist：$1" "没法确认 Windows 上有没有 crew 在运行，所以不装；用 TASKLIST=<路径> 指定 tasklist.exe"
  for image in "${images[@]}"; do
    # 行首是带引号的映像名；Windows 文件名不分大小写。
    grep -i "^\"${image//./\\.}\"," <<<"$list" || true
  done
}

refuse_if_running() {
  local found
  found=$(running_crew "$1")
  if [ -n "$found" ]; then
    printf '%s\n' "$found" >&2
    fail "Windows 上有 crew 在运行，没有安装" "先从托盘菜单「退出」crew（命令行里的 crew.exe 也要结束），再重跑；这里不替你结束进程" 1
  fi
}

# 比对两个目录里安装文件的 sha256；不一致的逐个写到 stderr，返回 1。
verify_sha256() {
  local expected_dir=$1 actual_dir=$2 f want got bad=0
  for f in "${installed_files[@]}"; do
    if [ ! -f "$actual_dir/$f" ]; then
      say "缺少 $actual_dir/$f"
      bad=1
      continue
    fi
    want=$(sha256sum "$expected_dir/$f" | cut -d' ' -f1)
    got=$(sha256sum "$actual_dir/$f" | cut -d' ' -f1)
    if [ "$want" = "$got" ]; then
      say "  一致 $f $got"
    else
      say "  不一致 $f：应为 $want，装上的是 $got"
      bad=1
    fi
  done
  return "$bad"
}

main() {
  local mode=install installer="" arg
  for arg in "$@"; do
    case "$arg" in
      --dry-run) mode=dry-run ;;
      --check) mode=check ;;
      -h | --help)
        sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
      -*) fail "未知选项 $arg" "用法：install-windows.sh [--dry-run | --check] [<setup.exe>]" 2 ;;
      *)
        [ -z "$installer" ] || fail "多余的参数 $arg" "用法：install-windows.sh [--dry-run | --check] [<setup.exe>]" 2
        installer=$arg
        ;;
    esac
  done

  find_cmd
  local win_temp win_local win_root temp_dir tasklist win_inst
  win_temp=$(win_env TEMP)
  win_local=$(win_env LOCALAPPDATA)
  win_root=$(win_env SystemRoot)
  temp_dir=$(win_dir "$win_temp")
  win_dir "$win_local" >/dev/null
  tasklist=${TASKLIST:-$(win_dir "$win_root")/System32/tasklist.exe}
  win_inst=$(install_dir "$win_local")

  local version planned=$installer
  if [ -z "$planned" ]; then
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/desktop/Cargo.toml" | head -n 1)
    planned="$(cargo_target_dir "$root")/installer/crew-${version:-<版本>}-x64-setup.exe"
  fi

  if [ "$mode" = dry-run ]; then
    cat <<EOF
cmd.exe:        $cmd
%TEMP%:         $win_temp  ->  $temp_dir
%LOCALAPPDATA%: $win_local
tasklist:       $tasklist
安装目录:       $win_inst
安装包:         $planned
将要执行的步骤：
  1. 确认 Windows 上没有 ${images[*]} 在运行（有就 exit 1，不结束进程）
EOF
    if [ -z "$installer" ]; then
      echo "  2. bash scripts/desktop-installer.sh 构建安装包，再确认一次没有 crew 在运行"
    else
      echo "  2. 不构建，用给定的安装包；校验用的产物取 $(dirname "$installer")/stage/"
    fi
    cat <<EOF
  3. 把安装包复制到 $temp_dir/crew-install.XXXXXX/（结束时删除，失败也删）
  4. 在那里运行 $(basename "$planned") /S
  5. 比对安装目录与 stage/ 里 ${installed_files[*]} 的 sha256，不一致就 exit 1
  6. 运行安装目录里的 crew.exe --version
EOF
  fi

  refuse_if_running "$tasklist"
  if [ "$mode" != install ]; then
    [ "$mode" = check ] || say "dry-run：Windows 上没有 crew 在运行；没有构建、复制或安装任何东西"
    exit 0
  fi

  if [ -z "$installer" ]; then
    installer=$(bash "$root/scripts/desktop-installer.sh")
    # 构建要几分钟，这期间用户可能又把 crew 打开了。
    refuse_if_running "$tasklist"
  fi
  [ -f "$installer" ] || fail "安装包不存在：$installer" "先跑 make desktop-installer，或者不带参数让本脚本自己构建" 1
  local stage f
  stage=$(dirname "$installer")/stage
  for f in "${installed_files[@]}"; do
    [ -f "$stage/$f" ] || fail "缺少 $stage/$f，装完没法校验" "用 make desktop-installer 构建安装包：它把打包用的产物留在安装包同目录的 stage/ 里" 1
  done

  trap cleanup EXIT
  work=$(mktemp -d "$temp_dir/crew-install.XXXXXX")
  local name rc=0
  name=$(basename "$installer")
  say "== 复制安装包到 $work"
  cp "$installer" "$work/$name"
  chmod +x "$work/$name"
  say "== 运行 $name /S"
  (cd "$work" && "./$name" /S) || rc=$?
  [ "$rc" -eq 0 ] || fail "安装程序退出码 $rc，没有装上" "安装目录里的程序正在运行时它会取消：先从托盘菜单「退出」crew 再重跑；其他情况双击 $installer 看它的提示"

  # 安装程序会把实际安装目录写进注册表，以它为准。
  win_inst=$(install_dir "$win_local")
  local inst_dir shown
  inst_dir=$(win_dir "$win_inst")
  say "== 校验 $win_inst"
  verify_sha256 "$stage" "$inst_dir" \
    || fail "安装目录里的文件和 $stage 不一致" "确认没有别的程序在改 $win_inst；安装包和 stage/ 不是同一次构建时，重跑 make install-windows" 1
  shown=$("$inst_dir/crew.exe" --version | tr -d '\r') \
    || fail "$win_inst\\crew.exe --version 跑不起来" "在 Windows 的终端里直接运行它，看报什么错"
  printf '%s\n%s\n' "$win_inst" "$shown"
}

# 被 source 时只定义函数，方便单独试某一个。
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
