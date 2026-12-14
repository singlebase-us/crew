#!/bin/sh
# Installs the crew CLI on Linux and macOS (ADR 0012 section 3.5):
#
#   curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
#
# Options: --version <x.y.z> (default: latest), --dir <dir>, --quiet.
# Environment: CREW_INSTALL_DIR, CREW_RELEASES_URL (replaces
# https://github.com/singlebase-us/crew/releases; only https:// and file://).
# Where crew goes: --dir, then CREW_INSTALL_DIR, then the directory of the
# crew already on PATH (when writable), then ~/.local/bin.
# Changes no shell configuration, installs no hc, stops no process.
# Exit: 0 installed, 1 refused (checksum, unsupported platform), 2 usage,
# 3 download or the new program failed.

set -u

REPO_RELEASES="https://github.com/singlebase-us/crew/releases"
HC_INSTALL="curl -fsSL https://releases.herdr.dev/core/install.sh | sh"

quiet=0
version=""
dir=""
tmp=""
staged=""

say() { [ "$quiet" = 1 ] || printf '%s\n' "$*"; }
warn() { printf 'crew-install: warning: %s\n' "$*" >&2; }
fail() {
  code=$1
  printf 'crew-install: %s\nhint: %s\n' "$2" "$3" >&2
  exit "$code"
}
cleanup() {
  [ -z "$tmp" ] || rm -rf "$tmp"
  [ -z "$staged" ] || rm -f "$staged"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

while [ $# -gt 0 ]; do
  case $1 in
    --version)
      [ $# -ge 2 ] || fail 2 "--version needs a value" "use --version 0.1.0"
      version=$2
      shift 2
      ;;
    --dir)
      [ $# -ge 2 ] || fail 2 "--dir needs a value" "use --dir \"\$HOME/.local/bin\""
      dir=$2
      shift 2
      ;;
    --quiet)
      quiet=1
      shift
      ;;
    -h | --help)
      cat <<'HELP'
Usage: install.sh [--version <x.y.z>] [--dir <dir>] [--quiet]
Environment: CREW_INSTALL_DIR, CREW_RELEASES_URL (https:// or file://)
Where crew goes: --dir, CREW_INSTALL_DIR, the directory of the writable crew already on PATH, then ~/.local/bin.
HELP
      exit 0
      ;;
    *) fail 2 "unknown option: $1" "supported options: --version <x.y.z>, --dir <dir>, --quiet" ;;
  esac
done

if [ -n "$version" ]; then
  case $version in
    *[!0-9.]* | .* | *. | *..* | "")
      fail 2 "not a version number: $version" "use three numbers, for example --version 0.1.0"
      ;;
  esac
  [ "$(printf '%s' "$version" | tr -cd . | wc -c | tr -d ' ')" = 2 ] ||
    fail 2 "not a version number: $version" "use three numbers, for example --version 0.1.0"
fi

# --- platform -----------------------------------------------------------
supported="linux x86_64, macos aarch64, macos x86_64"
os_raw=$(uname -s 2>/dev/null || echo unknown)
arch_raw=$(uname -m 2>/dev/null || echo unknown)
case $os_raw in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) fail 1 "unsupported system: $os_raw $arch_raw (supported: $supported)" \
    "on Windows run install.ps1 from the same release; otherwise build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs" ;;
esac
case $arch_raw in
  x86_64 | amd64) arch=x86_64 ;;
  arm64 | aarch64) arch=aarch64 ;;
  *) arch=$arch_raw ;;
esac
case "$os $arch" in
  "linux x86_64") target=x86_64-unknown-linux-musl ;;
  "macos aarch64") target=aarch64-apple-darwin ;;
  "macos x86_64") target=x86_64-apple-darwin ;;
  *) fail 1 "unsupported platform: $os $arch (supported: $supported)" \
    "build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs" ;;
esac

# --- where the downloads come from ----------------------------------------
prefix=${CREW_RELEASES_URL:-$REPO_RELEASES}
prefix=${prefix%/}
proto="=https"
case $prefix in
  https://*) ;;
  file://*) proto="=file" ;;
  *) fail 1 "CREW_RELEASES_URL must start with https:// or file:// (got $prefix)" \
    "unset CREW_RELEASES_URL to use the official releases" ;;
esac
command -v curl >/dev/null 2>&1 ||
  fail 3 "curl is not installed" "install curl with your package manager, then run this script again"
command -v tar >/dev/null 2>&1 ||
  fail 3 "tar is not installed" "install tar with your package manager, then run this script again"

if command -v sha256sum >/dev/null 2>&1; then
  sha_of() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sha_of() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  fail 3 "neither sha256sum nor shasum is installed" "install coreutils (or perl's shasum), then run this script again"
fi

# fetch <url> <file> <max seconds>
fetch() {
  rc=0
  code=$(curl -sSL --proto "$proto" --proto-redir "$proto" --max-time "$3" -o "$2" -w '%{http_code}' "$1") || rc=$?
  [ "$rc" = 0 ] ||
    fail 3 "cannot download $1 (curl exit $rc)" "check the network or proxy, then run this script again"
  case $code in
    4* | 5*)
      fail 3 "cannot download $1 (HTTP $code)" \
        "the release is not public yet, or the version does not exist"
      ;;
  esac
}

tmp=$(mktemp -d 2>/dev/null || mktemp -d -t crew-install) ||
  fail 3 "cannot create a temporary directory" "check that \$TMPDIR is writable"

# --- which release --------------------------------------------------------
if [ -n "$version" ]; then
  base="$prefix/download/v$version"
else
  base="$prefix/latest/download"
fi
say "Reading $base/sha256.sum"
fetch "$base/sha256.sum" "$tmp/sha256.sum" 20

# The sum file lists every asset of the release: the version of the latest one
# comes from the file names, so no JSON is parsed here.
if [ -z "$version" ]; then
  version=$(sed -n 's/^[0-9a-fA-F]*[ *]*crew-\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)-.*/\1/p' "$tmp/sha256.sum" | head -n 1)
  [ -n "$version" ] ||
    fail 3 "the release at $base lists no crew build" "run this script again later, or report it at https://github.com/singlebase-us/crew/issues"
  base="$prefix/download/v$version"
fi
asset="crew-$version-$target.tar.gz"
want=$(awk -v n="$asset" '{ f = $2; sub(/^\*/, "", f) } f == n { print $1; exit }' "$tmp/sha256.sum")
[ -n "$want" ] ||
  fail 1 "crew $version has no build for $os $arch ($asset is not in its sha256.sum)" \
    "build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs"

# --- download and verify ---------------------------------------------------
say "Downloading $asset"
fetch "$base/$asset" "$tmp/$asset" 600
got=$(sha_of "$tmp/$asset")
[ "$got" = "$want" ] ||
  fail 1 "checksum mismatch for $asset (expected $want, got $got); nothing was installed" \
    "run this script again; if it keeps failing the download is damaged or was tampered with"

mkdir "$tmp/x"
tar -xzf "$tmp/$asset" -C "$tmp/x" 2>/dev/null ||
  fail 3 "cannot unpack $asset" "run this script again"
new="$tmp/x/crew-$version-$target/crew"
[ -f "$new" ] ||
  fail 3 "$asset holds no crew-$version-$target/crew" "run this script again, or report it at https://github.com/singlebase-us/crew/issues"

# --- where to put it ------------------------------------------------------
on_path=$(command -v crew 2>/dev/null || true)
if [ -z "$dir" ]; then
  if [ -n "${CREW_INSTALL_DIR:-}" ]; then
    dir=$CREW_INSTALL_DIR
  elif [ -n "$on_path" ] && [ -f "$on_path" ] && [ -w "$(dirname "$on_path")" ] &&
    case $("$on_path" --version 2>/dev/null) in "crew "*) true ;; *) false ;; esac; then
    dir=$(dirname "$on_path")
  else
    [ -n "${HOME:-}" ] || fail 1 "HOME is not set, so there is no default install directory" "pass --dir <dir>"
    dir="$HOME/.local/bin"
  fi
fi
mkdir -p "$dir" 2>/dev/null || fail 1 "cannot create $dir" "pass --dir with a directory you can write to"
[ -w "$dir" ] || fail 1 "$dir is not writable" "pass --dir with a directory you can write to"
dir=$(cd "$dir" && pwd)

# Same directory, so the final mv is an atomic rename; a running crew keeps its old inode.
staged="$dir/.crew.new.$$"
cp "$new" "$staged" && chmod 755 "$staged" ||
  fail 3 "cannot write $staged" "check the free space and permissions of $dir"
out=$("$staged" --version 2>/dev/null || true)
case $out in
  "crew $version"*) ;;
  *) fail 3 "the downloaded crew does not run here (--version printed: ${out:-nothing})" \
    "nothing was replaced; on macOS this build is best-effort, build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs" ;;
esac
mv -f "$staged" "$dir/crew" ||
  fail 3 "cannot replace $dir/crew" "close whatever holds it, then run this script again"
staged=""
say "Installed $out to $dir/crew"

# --- what the script will not do for you ------------------------------------
case ":${PATH:-}:" in
  *":$dir:"*) ;;
  *) say "$dir is not on your PATH. Add it in your shell profile, for example: export PATH=\"$dir:\$PATH\"" ;;
esac
first=$(command -v crew 2>/dev/null || true)
if [ -n "$first" ] && [ "$first" != "$dir/crew" ]; then
  case ":${PATH:-}:" in
    *":$dir:"*) warn "another crew comes first on your PATH: $first (the new one is $dir/crew)" ;;
  esac
fi
if ! command -v hc >/dev/null 2>&1 && [ ! -x "${HOME:-/nonexistent}/.local/bin/hc" ]; then
  say "hc (the terminal manager crew runs agents in) was not found. Install it with: $HC_INSTALL"
fi
exit 0
