#!/usr/bin/env bash
# install/install.sh 的测试（make install-test；ADR 0012 §3.5、§7，PLAN §4.41.7）。
#
# 假 release 是本地目录（CREW_RELEASES_URL=file://…），按清单 schema 1 的目录布局：
#   download/v<v>/{sha256.sum,crew-release.json,crew-<v>-<target>.tar.gz,crew-<v>-x64-setup.exe,install.sh}
#   latest/download -> download/v<最新>
# 假 crew 是只会打印 `crew <v>` 的脚本。不联网，HOME 与 TMPDIR 都是临时目录，不碰真实的 ~ 与 ~/.crew。
# 用法：scripts/install-test.sh [测试名…]（缺省全跑）。
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
installer=$root/install/install.sh
work=$(mktemp -d "${TMPDIR:-/tmp}/crew-install-test.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT

passed=0
failed=0
fail_msgs=""
check() { # check <描述> <条件命令…>
  local what=$1
  shift
  if ! "$@"; then
    fail_msgs="$fail_msgs  - $what"$'\n'
    return 1
  fi
}
contains() { case $1 in *"$2"*) return 0 ;; *) return 1 ;; esac; }
sha_of() { sha256sum "$1" | cut -d' ' -f1; }

# 假 uname：测试用环境变量决定平台，不依赖开发机。
mkdir -p "$work/fakebin"
cat >"$work/fakebin/uname" <<'U'
#!/bin/sh
case "$1" in
  -s) echo "${FAKE_UNAME_S:-Linux}" ;;
  -m) echo "${FAKE_UNAME_M:-x86_64}" ;;
  *) echo "${FAKE_UNAME_S:-Linux}" ;;
esac
U
chmod +x "$work/fakebin/uname"

# mkrelease <版本> [target…]：在 $rel 下生成这个版本的假 release；缺省只有 linux musl。
rel=$work/release
mkrelease() {
  local v=$1 d t pkg
  shift
  local targets=("$@")
  [ ${#targets[@]} -gt 0 ] || targets=(x86_64-unknown-linux-musl)
  d=$rel/download/v$v
  rm -rf "$d"
  mkdir -p "$d"
  : >"$d/sha256.sum"
  for t in "${targets[@]}"; do
    pkg=crew-$v-$t
    mkdir -p "$work/pkg/$pkg"
    printf '#!/bin/sh\necho "crew %s"\n' "$v" >"$work/pkg/$pkg/crew"
    chmod +x "$work/pkg/$pkg/crew"
    echo MIT >"$work/pkg/$pkg/LICENSE"
    tar -czf "$d/$pkg.tar.gz" -C "$work/pkg" "$pkg"
  done
  printf 'fake setup for %s\n' "$v" >"$d/crew-$v-x64-setup.exe"
  printf '#!/bin/sh\n' >"$d/install.sh"
  : >"$d/crew-release.json"
  printf '{"schema":1,"name":"crew","version":"%s","assets":[]}\n' "$v" >"$d/crew-release.json"
  (cd "$d" && for f in $(ls | grep -v '^sha256.sum$'); do printf '%s  %s\n' "$(sha_of "$f")" "$f"; done >sha256.sum)
  rm -rf "$rel/latest"
  mkdir -p "$rel/latest"
  ln -s "$d" "$rel/latest/download"
}

# run <HOME 之外的额外环境 KEY=VAL…> -- <参数…>：结果在 $out、$err、$code。
run() {
  local envs=()
  while [ "$1" != -- ]; do
    envs+=("$1")
    shift
  done
  shift
  mkdir -p "$home" "$home/tmp"
  env -i HOME="$home" TMPDIR="$home/tmp" PATH="${PATHX:-}$work/fakebin:/usr/bin:/bin" \
    CREW_RELEASES_URL="${URL:-file://$rel}" "${envs[@]}" sh "$installer" "$@" >"$work/out" 2>"$work/err"
  code=$?
  out=$(cat "$work/out")
  err=$(cat "$work/err")
}
fake_crew() { # fake_crew <目录> <版本>：已有的 crew
  mkdir -p "$1"
  printf '#!/bin/sh\necho "crew %s"\n' "$2" >"$1/crew"
  chmod +x "$1/crew"
}
no_leftovers() { [ -z "$(find "$1" -name '.crew.new.*' 2>/dev/null)" ] && [ -z "$(find "$home/tmp" -mindepth 1 2>/dev/null)" ]; }

test_installs_into_an_empty_dir() {
  run -- --dir "$work/d/bin"
  check "exit 0" [ "$code" = 0 ] || return
  check "prints the installed version" contains "$out" "Installed crew 0.1.0 to $work/d/bin/crew"
  check "binary runs" [ "$("$work/d/bin/crew" --version)" = "crew 0.1.0" ]
  check "binary is mode 755" [ "$(stat -c %a "$work/d/bin/crew" 2>/dev/null || stat -f %Lp "$work/d/bin/crew")" = 755 ]
  check "dir is not on PATH: says so, changes no profile" contains "$out" "is not on your PATH"
  check "tells how to install hc" contains "$out" "curl -fsSL https://releases.herdr.dev/core/install.sh | sh"
  check "no profile written" [ -z "$(find "$home" -maxdepth 1 -name '.*rc' -o -maxdepth 1 -name '.profile' -o -maxdepth 1 -name '.zprofile')" ]
  check "no leftovers" no_leftovers "$work/d/bin"
}

test_installs_into_the_default_dir() {
  run -- --quiet
  check "exit 0" [ "$code" = 0 ] || return
  check "lands in ~/.local/bin" [ "$("$home/.local/bin/crew" --version)" = "crew 0.1.0" ]
  check "quiet prints nothing" [ -z "$out" ]
}

test_installs_into_crew_install_dir() {
  run CREW_INSTALL_DIR="$work/d/env" -- --quiet
  check "exit 0" [ "$code" = 0 ] || return
  check "CREW_INSTALL_DIR used" [ -x "$work/d/env/crew" ]
  run CREW_INSTALL_DIR="$work/d/env" -- --quiet --dir "$work/d/flag"
  check "--dir beats CREW_INSTALL_DIR" [ -x "$work/d/flag/crew" ]
}

test_reinstall_replaces_atomically() {
  mkrelease 0.1.0
  run -- --quiet --dir "$work/d/bin"
  local before after
  before=$(stat -c %i "$work/d/bin/crew")
  exec 3<"$work/d/bin/crew"
  mkrelease 0.2.0
  run -- --quiet --dir "$work/d/bin"
  after=$(stat -c %i "$work/d/bin/crew")
  local held
  held=$(cat <&3)
  exec 3<&-
  check "exit 0" [ "$code" = 0 ] || return
  check "now runs 0.2.0" [ "$("$work/d/bin/crew" --version)" = "crew 0.2.0" ]
  check "a new inode took the name (rename, not overwrite)" [ "$before" != "$after" ]
  check "the old inode a running process holds is intact" contains "$held" 'crew 0.1.0'
  check "no leftovers" no_leftovers "$work/d/bin"
}

test_installs_a_given_version() {
  mkrelease 0.1.0
  mkrelease 0.2.0
  run -- --quiet --dir "$work/d/a" --version 0.1.0
  check "exit 0" [ "$code" = 0 ] || return
  check "0.1.0 although 0.2.0 is latest" [ "$("$work/d/a/crew" --version)" = "crew 0.1.0" ]
  run -- --quiet --dir "$work/d/b"
  check "latest is 0.2.0" [ "$("$work/d/b/crew" --version)" = "crew 0.2.0" ]
  run -- --dir "$work/d/c" --version 9.9.9
  check "unknown version exits 3" [ "$code" = 3 ]
  check "names the url" contains "$err" "download/v9.9.9/sha256.sum"
  check "has a hint" contains "$err" $'\nhint: '
  run -- --dir "$work/d/c" --version 1.2
  check "malformed version exits 2 (usage)" [ "$code" = 2 ]
  check "malformed version has a hint" contains "$err" $'\nhint: '
}

test_installs_the_given_dir_that_does_not_exist_yet() {
  run -- --quiet --dir "$work/d/deep/er/bin"
  check "exit 0" [ "$code" = 0 ] || return
  check "created" [ -x "$work/d/deep/er/bin/crew" ]
}

test_upgrades_the_crew_already_on_path() {
  mkrelease 0.2.0
  fake_crew "$work/d/onpath" 0.1.0
  PATHX="$work/d/onpath:" run -- --quiet
  check "exit 0" [ "$code" = 0 ] || return
  check "upgraded in place" [ "$("$work/d/onpath/crew" --version)" = "crew 0.2.0" ]
  check "default dir untouched" [ ! -e "$home/.local/bin/crew" ]
}

test_upgrades_falls_back_to_the_default_dir_when_the_path_crew_is_not_writable() {
  mkrelease 0.2.0
  fake_crew "$work/d/ro" 0.1.0
  chmod 555 "$work/d/ro"
  PATHX="$work/d/ro:" run -- --quiet
  chmod 755 "$work/d/ro"
  check "exit 0" [ "$code" = 0 ] || return
  check "the read-only dir's crew is untouched" [ "$("$work/d/ro/crew" --version)" = "crew 0.1.0" ]
  check "installed into the default dir" [ "$("$home/.local/bin/crew" --version)" = "crew 0.2.0" ]
}

test_installs_when_piped_to_sh() {
  mkdir -p "$home" "$home/tmp"
  env -i HOME="$home" TMPDIR="$home/tmp" PATH="$work/fakebin:/usr/bin:/bin" CREW_RELEASES_URL="file://$rel" \
    sh -c 'cat "$1" | sh -s -- --quiet --dir "$2"' sh "$installer" "$work/d/piped" >"$work/out" 2>"$work/err"
  code=$?
  out=$(cat "$work/out")
  err=$(cat "$work/err")
  check "exit 0" [ "$code" = 0 ] || return
  check "installed" [ "$("$work/d/piped/crew" --version)" = "crew 0.1.0" ]
}

test_help_prints_usage_even_when_piped() {
  mkdir -p "$home" "$home/tmp"
  env -i HOME="$home" TMPDIR="$home/tmp" PATH="$work/fakebin:/usr/bin:/bin" CREW_RELEASES_URL="file://$rel" \
    sh -c 'cat "$1" | sh -s -- --help' sh "$installer" >"$work/out" 2>"$work/err"
  code=$?
  out=$(cat "$work/out")
  err=$(cat "$work/err")
  check "exit 0" [ "$code" = 0 ] || return
  check "prints usage" contains "$out" "Usage: install.sh"
  check "installs nothing" [ ! -e "$home/.local/bin/crew" ]
}

test_ignores_a_crew_on_path_that_is_not_crew() {
  fake_crew "$work/d/other" 0.1.0
  printf '#!/bin/sh\necho "something else"\n' >"$work/d/other/crew"
  PATHX="$work/d/other:" run -- --quiet
  check "exit 0" [ "$code" = 0 ] || return
  check "left alone" [ "$("$work/d/other/crew")" = "something else" ]
  check "installed into the default dir" [ -x "$home/.local/bin/crew" ]
}

test_warns_when_another_crew_comes_first() {
  fake_crew "$work/d/first" 0.0.9
  PATHX="$work/d/first:$work/d/bin:" run -- --dir "$work/d/bin"
  check "exit 0" [ "$code" = 0 ] || return
  check "warning on stderr with its path" contains "$err" "another crew comes first on your PATH: $work/d/first/crew"
  check "the new one is still installed" [ "$("$work/d/bin/crew" --version)" = "crew 0.1.0" ]
}

test_sha256_mismatch_leaves_the_target_untouched() {
  mkrelease 0.3.0
  fake_crew "$work/d/bin" 0.1.0
  printf 'tampered' >>"$rel/download/v0.3.0/crew-0.3.0-x86_64-unknown-linux-musl.tar.gz"
  run -- --dir "$work/d/bin" --version 0.3.0
  check "exit 1" [ "$code" = 1 ] || return
  check "says checksum mismatch" contains "$err" "checksum mismatch for crew-0.3.0-x86_64-unknown-linux-musl.tar.gz"
  check "has a hint" contains "$err" $'\nhint: '
  check "target unchanged" [ "$("$work/d/bin/crew" --version)" = "crew 0.1.0" ]
  check "no leftovers" no_leftovers "$work/d/bin"
}

test_unsupported_platform_lists_the_supported_ones() {
  run FAKE_UNAME_S=FreeBSD -- --dir "$work/d/bin"
  check "exit 1" [ "$code" = 1 ] || return
  check "lists the supported combinations" contains "$err" "supported: linux x86_64, macos aarch64, macos x86_64"
  check "has a hint" contains "$err" $'\nhint: '
  run FAKE_UNAME_M=riscv64 -- --dir "$work/d/bin"
  check "unsupported arch exit 1" [ "$code" = 1 ]
  check "unsupported arch lists them" contains "$err" "supported: linux x86_64, macos aarch64, macos x86_64"
  check "nothing installed" [ ! -e "$work/d/bin/crew" ]
}

test_a_release_without_this_platform_is_reported() {
  mkrelease 0.4.0 aarch64-apple-darwin
  run -- --dir "$work/d/bin" --version 0.4.0
  check "exit 1" [ "$code" = 1 ] || return
  check "names the platform and release" contains "$err" "crew 0.4.0 has no build for linux x86_64"
  check "hint gives the source install" contains "$err" $'\nhint: build from source: cargo install --git'
  run -- --dir "$work/d/bin"
  check "latest without this platform exits 1" [ "$code" = 1 ]
  check "nothing installed" [ ! -e "$work/d/bin/crew" ]
}

test_installs_the_macos_build_on_darwin() {
  mkrelease 0.5.0 x86_64-unknown-linux-musl aarch64-apple-darwin x86_64-apple-darwin
  run FAKE_UNAME_S=Darwin FAKE_UNAME_M=arm64 -- --quiet --dir "$work/d/mac"
  check "exit 0" [ "$code" = 0 ] || return
  check "arm64 maps to the aarch64 build" [ "$("$work/d/mac/crew" --version)" = "crew 0.5.0" ]
}

test_a_downloaded_crew_that_does_not_run_leaves_the_target_untouched() {
  mkrelease 0.6.0
  local pkg=$work/pkg/crew-0.6.0-x86_64-unknown-linux-musl
  printf '#!/bin/sh\nexit 1\n' >"$pkg/crew"
  tar -czf "$rel/download/v0.6.0/crew-0.6.0-x86_64-unknown-linux-musl.tar.gz" -C "$work/pkg" crew-0.6.0-x86_64-unknown-linux-musl
  (cd "$rel/download/v0.6.0" && for f in $(ls | grep -v '^sha256.sum$'); do printf '%s  %s\n' "$(sha_of "$f")" "$f"; done >sha256.sum)
  fake_crew "$work/d/bin" 0.1.0
  run -- --dir "$work/d/bin" --version 0.6.0
  check "exit 3" [ "$code" = 3 ] || return
  check "has a hint" contains "$err" $'\nhint: '
  check "target unchanged" [ "$("$work/d/bin/crew" --version)" = "crew 0.1.0" ]
  check "no leftovers" no_leftovers "$work/d/bin"
}

test_other_schemes_are_refused() {
  URL=http://example.invalid/releases run -- --dir "$work/d/bin"
  check "exit 1" [ "$code" = 1 ] || return
  check "says which schemes work" contains "$err" "must start with https:// or file://"
  check "has a hint" contains "$err" $'\nhint: '
}

all=$(declare -F | sed -n 's/^declare -f \(test_.*\)$/\1/p')
if [ $# -gt 0 ]; then
  all=""
  for n in "$@"; do all="$all test_${n#test_}"; done
fi
for t in $all; do
  home=$work/home-$t
  rm -rf "$work/d"
  mkrelease 0.1.0
  fail_msgs=""
  "$t"
  if [ -z "$fail_msgs" ]; then
    echo "ok   ${t#test_}"
    passed=$((passed + 1))
  else
    echo "FAIL ${t#test_}"
    printf '%s' "$fail_msgs"
    printf '     stdout: %s\n     stderr: %s\n     exit: %s\n' "${out:-}" "${err:-}" "${code:-}"
    failed=$((failed + 1))
  fi
done
echo "install-test: $passed passed, $failed failed"
[ "$failed" = 0 ]
