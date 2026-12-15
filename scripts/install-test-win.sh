#!/usr/bin/env bash
# install/install.ps1 的测试（make install-test-win；ADR 0012 §7）：WSL 里经 interop 调 powershell.exe，
# 只跑不装东西的两条路：-DryRun 打印计划、sha256 不符被拒绝（再加清单 schema 与缺平台的拒绝）。
# 真正跑 setup.exe 的完整安装在真机清单里（PLAN §4.41.7 UP6），这里不做：不碰真实的 %LOCALAPPDATA%\Programs\crew 与注册表。
# 假 release 与安装目录都在 Windows 的 %TEMP% 下的临时目录，用完即删；不联网。
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
command -v powershell.exe >/dev/null 2>&1 || { printf 'crew: powershell.exe is not on PATH\nhint: run this from WSL with Windows interop enabled, or skip install-test-win\n' >&2; exit 1; }
command -v wslpath >/dev/null 2>&1 || { printf 'crew: wslpath not found\nhint: install-test-win runs inside WSL only\n' >&2; exit 1; }

wtemp=$(powershell.exe -NoProfile -NonInteractive -Command '[IO.Path]::GetTempPath()' | tr -d '\r\n')
work=$(mktemp -d "$(wslpath -u "$wtemp")crew-install-test.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT
wwork=$(wslpath -m "$work")        # C:/Users/…/crew-install-test.XXXX
wwin=$(wslpath -w "$work")         # C:\Users\…
cp "$root/install/install.ps1" "$work/install.ps1"

passed=0
failed=0
sha_of() { sha256sum "$1" | cut -d' ' -f1; }
contains() { case $1 in *"$2"*) return 0 ;; *) return 1 ;; esac; }

# mkrelease <schema> <是否带 windows app> [资产名 [内容文件]]：$work/rel/{download/v0.1.0,latest/download}
# 资产缺省是一个不是程序的假 setup.exe；传 .cmd 与批处理内容时，是一个能按 /D= 写文件的假安装包。
mkrelease() {
  local schema=$1 with_app=$2 name=${3:-crew-0.1.0-x64-setup.exe} d=$work/rel/download/v0.1.0 assets=""
  rm -rf "$work/rel"
  mkdir -p "$d" "$work/rel/latest"
  if [ -n "${4:-}" ]; then cp "$4" "$d/$name"; else printf 'fake setup\n' >"$d/$name"; fi
  if [ "$with_app" = 1 ]; then
    assets='{"name":"'$name'","kind":"app","os":"windows","arch":"x86_64","target":"x86_64-pc-windows-gnu","size":11,"sha256":"'$(sha_of "$d/$name")'"},'
  fi
  assets=$assets'{"name":"install.sh","kind":"installer","os":null,"arch":null,"target":null,"size":1,"sha256":"'$(printf '%064d' 0)'"}'
  printf '{"schema":%s,"name":"crew","version":"0.1.0","tag":"v0.1.0","assets":[%s],"missing":[]}\n' "$schema" "$assets" >"$d/crew-release.json"
  cp -r "$d" "$work/rel/latest/download"
}
# ps <参数…>：结果在 $out、$err、$code。
ps() {
  # TEMP/TMP point into $work: install.ps1 writes crew-update-<stamp>.log and its download dir to the temp dir,
  # and a test must not leave those in the real %TEMP%.
  mkdir -p "$work/tmp"
  CREW_RELEASES_URL="file:///$wwork/rel" TEMP="$wwin\\tmp" TMP="$wwin\\tmp" WSLENV=CREW_RELEASES_URL:TEMP:TMP powershell.exe -NoProfile -NonInteractive \
    -ExecutionPolicy Bypass -File "$wwin\\install.ps1" "$@" >"$work/out" 2>"$work/err"
  code=$?
  out=$(tr -d '\r' <"$work/out")
  err=$(tr -d '\r' <"$work/err")
}
run_test() {
  local name=$1 bad=""
  fail_msgs=""
  "$name"
  if [ -z "$fail_msgs" ]; then echo "ok   ${name#test_}"; passed=$((passed + 1)); else
    echo "FAIL ${name#test_}"; printf '%s' "$fail_msgs"
    printf '     stdout: %s\n     stderr: %s\n     exit: %s\n' "$out" "$err" "$code"; failed=$((failed + 1)); fi
}
check() { local what=$1; shift; "$@" || { fail_msgs="$fail_msgs  - $what"$'\n'; return 1; }; }

test_dry_run_prints_the_plan() {
  mkrelease 1 1
  ps -DryRun -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 0" [ "$code" = 0 ] || return
  local want="crew 0.1.0
asset: crew-0.1.0-x64-setup.exe
url: file:///$wwork/rel/download/v0.1.0/crew-0.1.0-x64-setup.exe
sha256: $(sha_of "$work/rel/download/v0.1.0/crew-0.1.0-x64-setup.exe")
install dir: $wwin\\dest
path: unchanged
dry run: nothing was downloaded or changed"
  check "exact plan" [ "$(printf '%s\n' "$out" | grep -v '^Reading ')" = "$want" ]
  check "install dir not created" [ ! -e "$work/dest" ]
}

test_sha256_mismatch_is_refused() {
  mkrelease 1 1
  printf 'tampered' >>"$work/rel/download/v0.1.0/crew-0.1.0-x64-setup.exe"
  ps -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 1" [ "$code" = 1 ] || return
  check "says checksum mismatch" contains "$err" "checksum mismatch for crew-0.1.0-x64-setup.exe"
  check "has a hint" contains "$err" $'\nhint: '
  check "install dir not created" [ ! -e "$work/dest" ]
  check "temp download removed" [ -z "$(ls -d "$work"/tmp/crew-install-* 2>/dev/null)" ]
}

test_unknown_manifest_schema_is_refused() {
  mkrelease 2 1
  ps -DryRun -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 1" [ "$code" = 1 ] || return
  check "names the schema" contains "$err" "schema 2"
  check "has a hint" contains "$err" $'\nhint: '
}

test_a_release_without_the_windows_app_is_reported() {
  mkrelease 1 0
  ps -DryRun -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 1" [ "$code" = 1 ] || return
  check "names the problem" contains "$err" "crew 0.1.0 has no Windows x64 app"
  check "has a hint" contains "$err" $'\nhint: build from source'
}

test_a_missing_release_exits_3() {
  mkrelease 1 1
  ps -DryRun -Version 9.9.9 -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 3" [ "$code" = 3 ] || return
  check "names the url" contains "$err" "download/v9.9.9/crew-release.json"
  check "has a hint" contains "$err" $'\nhint: '
}

test_a_failing_setup_puts_every_old_file_back() {
  mkrelease 1 1   # the fake setup.exe is not a program: starting it fails after the renames
  mkdir -p "$work/dest"
  for f in crew.exe crew-desktop.exe WebView2Loader.dll; do printf 'old %s' "$f" >"$work/dest/$f"; done
  ps -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 3" [ "$code" = 3 ] || return
  local f
  for f in crew.exe crew-desktop.exe WebView2Loader.dll; do
    check "$f is back with its old content" [ "$(cat "$work/dest/$f" 2>/dev/null)" = "old $f" ]
  done
  check "no .old file is left" [ -z "$(ls "$work/dest" | grep '\.old$')" ]
}

# 假安装包：按 /D= 取出目录（批处理把 = 当分隔符，目录是第三个参数），把三个载荷文件写成新内容，再以给定退出码结束。
# $1 退出码，$2 crew.exe 写什么（new = 文本；copy = 拷一个会运行、但不打印 crew 版本的真 exe）。
fake_setup() {
  local crew_line='echo new crew.exe>"%D%\\crew.exe"'
  [ "$2" = copy ] && crew_line='copy /Y "%SystemRoot%\\System32\\whoami.exe" "%D%\\crew.exe" >nul'
  printf '@echo off\r\nset D=%%~3\r\n%s\r\necho new crew-desktop.exe>"%%D%%\\crew-desktop.exe"\r\necho new WebView2Loader.dll>"%%D%%\\WebView2Loader.dll"\r\nexit /b %s\r\n' \
    "$crew_line" "$1" >"$work/setup.cmd"
}
old_files() {
  mkdir -p "$work/dest"
  for f in crew.exe crew-desktop.exe WebView2Loader.dll; do printf 'old %s' "$f" >"$work/dest/$f"; done
}
all_back() {
  local f
  for f in crew.exe crew-desktop.exe WebView2Loader.dll; do
    check "$f is back with its old content" [ "$(cat "$work/dest/$f" 2>/dev/null)" = "old $f" ]
  done
  check "no .old file is left" [ -z "$(ls "$work/dest" | grep '\.old$')" ]
}

test_setup_that_wrote_new_files_and_failed_is_rolled_back() {
  fake_setup 2 new
  mkrelease 1 1 crew-0.1.0-x64-setup.cmd "$work/setup.cmd"
  old_files
  ps -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 3" [ "$code" = 3 ] || return
  check "names the setup exit code" contains "$err" "setup.exe exited with 2"
  all_back
}

test_a_setup_that_leaves_a_crew_that_does_not_report_its_version_is_rolled_back() {
  fake_setup 0 copy
  mkrelease 1 1 crew-0.1.0-x64-setup.cmd "$work/setup.cmd"
  old_files
  ps -InstallDir "$wwin\\dest" -NoModifyPath
  check "exit 3" [ "$code" = 3 ] || return
  check "says --version did not print crew 0.1.0" contains "$err" "the installed crew.exe does not run"
  all_back
}

test_missing_option_values_are_usage_errors() {
  mkrelease 1 1
  ps -Version
  check "-Version without a value exits 2" [ "$code" = 2 ] || return
  check "has a hint" contains "$err" $'\nhint: '
  ps -WaitPid abc
  check "-WaitPid abc exits 2" [ "$code" = 2 ]
  check "-WaitPid abc has a hint" contains "$err" $'\nhint: '
  ps -Bogus
  check "unknown option exits 2" [ "$code" = 2 ]
}

test_old_files_are_named_after_the_installed_version() {
  fake_setup 2 new   # fails after the renames; the log names every backup
  mkrelease 1 1 crew-0.1.0-x64-setup.cmd "$work/setup.cmd"
  old_files
  # A real exe with a version resource stands in for crew-desktop.exe.
  cp /mnt/c/Windows/System32/whoami.exe "$work/dest/crew-desktop.exe"
  local want log
  want=$(powershell.exe -NoProfile -NonInteractive -Command "(Get-Item '$wwin\\dest\\crew-desktop.exe').VersionInfo.FileVersion" | tr -d '\r' | grep -o '^[0-9]*\.[0-9]*\.[0-9]*')
  check "the stand-in has a version" [ -n "$want" ] || return
  rm -f "$work"/tmp/crew-update-*.log   # earlier tests wrote logs here too
  ps -InstallDir "$wwin\\dest" -NoModifyPath
  log=$(cat "$work"/tmp/crew-update-*.log 2>/dev/null | tr -d '\r')
  check "crew-desktop.exe is renamed to <name>.<version>.old" contains "$log" "renamed $wwin\\dest\\crew-desktop.exe to $wwin\\dest\\crew-desktop.exe.$want.old"
  check "crew.exe takes the same version" contains "$log" "to $wwin\\dest\\crew.exe.$want.old"
  check "no .old.old name" [ -z "$(printf '%s' "$log" | grep '\.old\.old')" ]
}

# 与外壳（desktop/src/update.rs 的 SPAWN_FLAGS）完全相同的创建标志真起 powershell.exe -File：探针脚本必须写出文件。
# 标志值从源码那一行读，不另写一份；有人加回 DETACHED_PROCESS（0x8），PowerShell 5.1 退出码 0 却不跑脚本，这条就红。
test_the_updater_flags_really_run_a_powershell_script() {
  local flags
  flags=$(sed -n 's/^const SPAWN_FLAGS: u32 = \(0x[0-9A-Fa-f_]*\);.*/\1/p' "$root/desktop/src/update.rs" | tr -d '_')
  check "SPAWN_FLAGS is found in desktop/src/update.rs" [ -n "$flags" ] || return
  rm -f "$work/probe-ran.txt"
  printf 'Set-Content -LiteralPath "%s" -Value ran\r\n' "$wwin\\probe-ran.txt" >"$work/probe.ps1"
  cp "$root/scripts/install-test-spawn.ps1" "$work/spawn.ps1"
  powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$wwin\\spawn.ps1" -Flags "$flags" -Probe "$wwin\\probe.ps1" >"$work/out" 2>"$work/err"
  code=$?
  out=$(tr -d '\r' <"$work/out"); err=$(tr -d '\r' <"$work/err")
  check "spawn.ps1 ran with flags $flags" [ "$code" = 0 ] || return
  check "the probe script was run by powershell.exe -File with flags $flags" [ -f "$work/probe-ran.txt" ]
}

for t in test_dry_run_prints_the_plan test_sha256_mismatch_is_refused test_unknown_manifest_schema_is_refused \
  test_a_release_without_the_windows_app_is_reported test_a_missing_release_exits_3 \
  test_a_failing_setup_puts_every_old_file_back test_setup_that_wrote_new_files_and_failed_is_rolled_back test_a_setup_that_leaves_a_crew_that_does_not_report_its_version_is_rolled_back test_missing_option_values_are_usage_errors test_old_files_are_named_after_the_installed_version test_the_updater_flags_really_run_a_powershell_script; do
  run_test "$t"
done
echo "install-test-win: $passed passed, $failed failed"
[ "$failed" = 0 ]
