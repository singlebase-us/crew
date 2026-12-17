#!/usr/bin/env bash
# Judgement and git / gh calls of scripts/release.sh (ADR 0012 §3.4, PLAN §4.41.3).
# Sourced, never run: scripts/release.sh calls the stages, scripts/release-test.sh sources it directly.
# No `set -e`: every function reports through its return value (1 refused / check failed, 2 usage,
# 3 external command failed, same as AGENTS.md) and the caller decides whether to undo.
# Only git, gh, curl and make are called by bare name, so tests put fakes in front of them on PATH.

REL_LIB_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REL_ROOT=${REL_ROOT:-$(cd "$REL_LIB_DIR/../.." && pwd)}
REL_CLI_TARGET=x86_64-unknown-linux-musl
REL_WIN_TARGET=x86_64-pc-windows-gnu
REL_MAC_TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
# The five files one version bump touches; `git diff --name-only` must be exactly this set.
REL_BUMP_FILES=(CHANGELOG.md Cargo.lock Cargo.toml desktop/Cargo.toml desktop/tauri.conf.json)

rel_fail() { # code message hint
  printf 'release: %s\nhint: %s\n' "$2" "$3" >&2
  return "$1"
}

rel_note() { printf '%s\n' "$*" >&2; }

# ---- version -------------------------------------------------------------------------------

rel_valid_version() { [[ ${1:-} =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; }

# `sort -V` order: prints the larger of two versions.
rel_max_version() { printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n 1; }

rel_cargo_version() { # file: first `version = "…"` inside [package]
  awk '/^\[/ { in_pkg = ($0 == "[package]") } in_pkg && /^version = "/ { gsub(/^version = "|"$/, ""); print; exit }' "$1"
}

rel_json_version() { sed -n 's/^  "version": "\([^"]*\)",$/\1/p' "$1" | head -n 1; }

rel_lock_version() { # Cargo.lock package-name
  awk -v n="name = \"$2\"" '$0 == n { getline; gsub(/^version = "|"$/, ""); print; exit }' "$1"
}

# Prints "<file> <version>" for the five places; returns 1 when they differ.
rel_versions() {
  local r=${1:-$REL_ROOT}
  printf '%s %s\n' \
    Cargo.toml "$(rel_cargo_version "$r/Cargo.toml")" \
    desktop/Cargo.toml "$(rel_cargo_version "$r/desktop/Cargo.toml")" \
    desktop/tauri.conf.json "$(rel_json_version "$r/desktop/tauri.conf.json")" \
    'Cargo.lock(crew-rs)' "$(rel_lock_version "$r/Cargo.lock" crew-rs)" \
    'Cargo.lock(crew-desktop)' "$(rel_lock_version "$r/Cargo.lock" crew-desktop)"
}

rel_current_version() { # prints the version when all five agree
  local list n
  list=$(rel_versions "${1:-$REL_ROOT}")
  n=$(printf '%s\n' "$list" | awk '{print $2}' | sort -u | wc -l)
  if [ "$n" -ne 1 ] || printf '%s\n' "$list" | awk '$2 == "" {f=1} END {exit !f}'; then
    rel_fail 1 "the version is not the same in all five places: $(printf '%s' "$list" | tr '\n' ';' | sed 's/;$//; s/;/; /g')" \
      "make Cargo.toml, desktop/Cargo.toml, desktop/tauri.conf.json and both Cargo.lock entries equal, then run it again"
    return
  fi
  printf '%s\n' "$list" | awk 'NR == 1 {print $2}'
}

rel_remote_tags() { # prints versions (no leading v) of the tags on origin; 3 when origin cannot be read
  local out
  out=$(git ls-remote --tags origin 2>/dev/null) || return 3
  printf '%s\n' "$out" | sed -n 's#^.*refs/tags/v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$#\1#p'
}

rel_local_tags() { git tag --list 'v[0-9]*' | sed -n 's/^v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$/\1/p'; }

# ---- version files and CHANGELOG -------------------------------------------------------------

rel_replace_file() { # file tmp
  cat "$2" > "$1" && rm -f "$2"
}

rel_bump_versions() { # new-version [root]
  local v=$1 r=${2:-$REL_ROOT} f tmp
  for f in Cargo.toml desktop/Cargo.toml; do
    tmp=$(mktemp) || return 3
    awk -v v="$v" '/^\[/ { in_pkg = ($0 == "[package]") }
      in_pkg && !done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' "$r/$f" > "$tmp" \
      && rel_replace_file "$r/$f" "$tmp" || return 3
  done
  tmp=$(mktemp) || return 3
  awk -v v="$v" '!done && /^  "version": "/ { print "  \"version\": \"" v "\","; done = 1; next } { print }' \
    "$r/desktop/tauri.conf.json" > "$tmp" && rel_replace_file "$r/desktop/tauri.conf.json" "$tmp" || return 3
  tmp=$(mktemp) || return 3
  awk -v v="$v" '$0 == "name = \"crew-rs\"" || $0 == "name = \"crew-desktop\"" { print; getline; print "version = \"" v "\""; next } { print }' \
    "$r/Cargo.lock" > "$tmp" && rel_replace_file "$r/Cargo.lock" "$tmp" || return 3
}

# Entry lines under `## [Unreleased]`: anything that is not blank, a `###` heading or an HTML comment.
rel_unreleased_entries() { # CHANGELOG.md
  awk '/^## \[Unreleased\]/ { on = 1; next } /^## \[/ { on = 0 } on' "$1" \
    | grep -Ev '^[[:space:]]*$|^### |^<!--' || true
}

rel_unreleased_nonempty() { [ -n "$(rel_unreleased_entries "$1")" ]; }

rel_changelog_roll() { # CHANGELOG.md version date
  local tmp
  tmp=$(mktemp) || return 3
  awk -v v="$2" -v d="$3" '$0 == "## [Unreleased]" && !done { print; print ""; print "## [" v "] - " d; done = 1; next } { print }' "$1" > "$tmp" \
    && rel_replace_file "$1" "$tmp"
}

rel_changelog_section() { # CHANGELOG.md version: the body of "## [version]" up to the next "## ["
  awk -v h="## [$2]" 'index($0, h) == 1 { on = 1; next } /^## \[/ { on = 0 } on' "$1" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
}

# The body of "## [version]" (or "## [Unreleased]") without leading and trailing blank lines: the `notes` of crew-release.json.
rel_changelog_notes() { # CHANGELOG.md version
  # CR first: a CRLF file would keep "\r" lines that the blank-line trimming does not see as blank.
  rel_changelog_section <(tr -d '\r' < "$1") "$2" | sed '/./,$!d'
}

# crew-release.json carries the notes whole (ADR 0012 §3.2); the apps show them, so the size is bounded.
REL_NOTES_MAX=16384

rel_notes_fit() { # CHANGELOG.md version: fails (with the reason on stderr) when the notes are over the limit
  local n bad
  n=$(rel_changelog_notes "$1" "$2" | python3 -I -c 'import sys; print(len(sys.stdin.buffer.read().rstrip(b"\n")))')
  # crew update --check prints the notes to a terminal: an ESC or OSC sequence in them would act there.
  bad=$(rel_changelog_notes "$1" "$2" | python3 -I -c '
import sys
for no, line in enumerate(sys.stdin.buffer.read().decode("utf-8", "replace").split("\n"), 1):
    for ch in line:
        if ch != "\t" and (ord(ch) < 32 or 127 <= ord(ch) < 160):
            print("line %d of the entry has the control character U+%04X" % (no, ord(ch))); sys.exit(0)')
  [ -z "$bad" ] || { rel_fail 1 "the CHANGELOG entry of $2: $bad" "remove it; release notes are plain Markdown text, and crew update --check prints them to a terminal"; return; }
  [ "$n" -le "$REL_NOTES_MAX" ] \
    || { rel_fail 1 "the CHANGELOG entry of $2 is $n bytes, over the $REL_NOTES_MAX byte limit of the release notes in crew-release.json" \
           "shorten the entry; the app shows it whole, and notes_url links to the full release page"; return; }
}

# ---- preflight -------------------------------------------------------------------------------

rel_repo_slug() { # owner/name of origin; REL_REPO overrides (tests, mirrors)
  if [ -n "${REL_REPO:-}" ]; then printf '%s\n' "$REL_REPO"; return; fi
  git remote get-url origin 2>/dev/null | sed -n 's#^\(git@github\.com:\|https://github\.com/\)\(.*[^/]\)\(\.git\)\{0,1\}/\{0,1\}$#\2#p' | sed 's/\.git$//'
}

# Everything that can be refused before anything is changed. mode: dry | publish.
rel_preflight_git() { # mode version
  local mode=$1 v=$2 current newest tags remote_tags rc branch vis
  rel_valid_version "$v" || { rel_fail 2 "version '$v' is not x.y.z (three numbers)" "for example: make dist V=0.1.0"; return; }
  if rel_head_is_release "$v"; then
    rel_fail 1 "the local release commit and tag v$v of an earlier run are still here" "undo it with: scripts/release.sh --abort $v, or publish it with: scripts/release.sh --resume $v"; return
  fi
  current=$(rel_current_version) || return 1
  [ "$(rel_max_version "$current" "$v")" = "$v" ] && [ "$current" != "$v" ] \
    || { rel_fail 1 "version $v is not newer than the current version $current" "pick a version above $current"; return; }
  tags=$(rel_local_tags)
  remote_tags=$(rel_remote_tags); rc=$?
  if [ "$rc" -ne 0 ]; then
    if [ "$mode" = dry ]; then
      rel_note "release: warning: cannot read the tags of origin; the remote tag check was not run (dry run)"
      remote_tags=
    else
      rel_fail 3 "cannot read the tags of origin" "check the network and the ssh key, then run it again"; return
    fi
  fi
  tags=$(printf '%s\n%s\n' "$tags" "$remote_tags" | sed '/^$/d' | sort -uV)
  if printf '%s\n' "$tags" | grep -qx "$v"; then
    rel_fail 1 "tag v$v already exists" "a published tag never moves; release the next patch version instead"; return
  fi
  newest=$(printf '%s\n' "$tags" | tail -n 1)
  if [ -n "$newest" ] && [ "$(rel_max_version "$newest" "$v")" != "$v" ]; then
    rel_fail 1 "version $v is not newer than the latest tag v$newest" "pick a version above $newest"; return
  fi
  if [ -n "$(git status --porcelain)" ]; then
    rel_fail 1 "the working tree is not clean" "commit or stash your changes; the release commit must contain only the version bump"; return
  fi
  rel_unreleased_nonempty "$REL_ROOT/CHANGELOG.md" \
    || { rel_fail 1 "CHANGELOG.md has no entry under [Unreleased]" "add what changed under ## [Unreleased]; that text is the release notes"; return; }
  rel_notes_fit "$REL_ROOT/CHANGELOG.md" Unreleased || return
  [ "$mode" = dry ] && return 0
  branch=$(git symbolic-ref --short -q HEAD)
  [ "$branch" = main ] || { rel_fail 1 "releases are cut from main, this is '${branch:-a detached HEAD}'" "git switch main"; return; }
  git fetch origin main >/dev/null 2>&1 || { rel_fail 3 "git fetch origin main failed" "check the network and the ssh key"; return; }
  [ "$(git rev-parse main)" = "$(git rev-parse origin/main)" ] \
    || { rel_fail 1 "main is not the same as origin/main" "git pull --ff-only, or push what main already has, then run it again"; return; }
  rel_preflight_gh
}

# Every gh call names the repository, so a gh default (several remotes, `gh repo set-default`) cannot point it elsewhere.
rel_gh() { gh "$@" -R "$(rel_repo_slug)"; }

rel_preflight_gh() {
  local vis slug
  slug=$(rel_repo_slug)
  [ -n "$slug" ] || { rel_fail 1 "cannot tell the GitHub repository from origin" "set REL_REPO=owner/name, or fix the origin url"; return; }
  gh auth status >/dev/null 2>&1 || { rel_fail 3 "gh is not logged in" "run: gh auth login"; return; }
  vis=$(gh repo view "$slug" --json visibility -q .visibility 2>/dev/null) || { rel_fail 3 "gh repo view failed" "run it inside the repository with a working gh login"; return; }
  [ "$vis" = PUBLIC ] || { rel_fail 1 "the repository is $vis, not PUBLIC" "the install scripts download anonymously and would get 404; make the repository public first"; return; }
}

# By the kernel, never by an environment variable: WSL_DISTRO_NAME= must not turn win-test and the crew.exe check off.
rel_is_wsl() { grep -qi microsoft /proc/sys/kernel/osrelease 2>/dev/null; }

# Stage 3: the checks before building. On WSL `make check-all` includes install-test-win (PowerShell through
# interop); elsewhere that target cannot run, so the same set without it is used and the summary records the skip.
rel_checks() { # checks-file
  local checks=$1 wsl=0
  rel_is_wsl && wsl=1
  : > "$checks"
  if [ "$wsl" -eq 1 ]; then
    rel_note "+ make check-all"
    make check-all || { rel_fail 1 "make check-all failed" "fix it and run again; the local commit was undone"; return 1; }
    echo "ok: make check-all" >> "$checks"
  else
    rel_note "+ make check-release-native"
    make check-release-native || { rel_fail 1 "make check-release-native failed" "fix it and run again; the local commit was undone"; return 1; }
    echo "ok: make check-release-native" >> "$checks"
    echo "install-test-win: not run (not WSL)" >> "$checks"
  fi
  rel_note "+ make i18n-release-check"
  make i18n-release-check || { rel_fail 1 "make i18n-release-check failed" "update README.zh-CN.md / README.md, see docs/i18n/README.md"; return 1; }
  echo "ok: make i18n-release-check" >> "$checks"
  if [ "$wsl" -eq 1 ]; then
    rel_note "+ make win-test"
    make win-test || { rel_fail 1 "make win-test failed" "see the output above"; return 1; }
    echo "ok: make win-test" >> "$checks"
  else
    echo "win-test: not run (not WSL)" >> "$checks"
  fi
}

rel_rust_std_installed() { # target
  [ -d "$(rustc --print sysroot)/lib/rustlib/$1/lib" ]
}

rel_have_makensis() { [ -n "${MAKENSIS:-}" ] || command -v makensis >/dev/null || { command -v apt-get >/dev/null && command -v dpkg >/dev/null; }; }

# Prints the reason macOS cannot be built here, nothing when it can.
rel_macos_missing_reason() {
  local t
  if [ -z "${SDKROOT:-}" ] || [ ! -d "${SDKROOT:-}" ]; then echo "no macOS SDK on the build machine"; return; fi
  command -v zig >/dev/null || { echo "zig is not installed"; return; }
  command -v cargo-zigbuild >/dev/null || { echo "cargo-zigbuild is not installed"; return; }
  for t in "${REL_MAC_TARGETS[@]}"; do
    rel_rust_std_installed "$t" || { echo "rust-std for $t is not installed"; return; }
  done
}

rel_preflight_tools() { # mode
  local mode=$1 t missing=() hint=()
  for t in git sha256sum tar gzip python3 curl readelf; do command -v "$t" >/dev/null || missing+=("$t"); done
  [ "$mode" = dry ] || command -v gh >/dev/null || missing+=(gh)
  command -v x86_64-w64-mingw32-gcc >/dev/null || missing+=("mingw-w64 (x86_64-w64-mingw32-gcc)")
  rel_have_makensis || missing+=("makensis (or apt-get to download it)")
  for t in "$REL_CLI_TARGET" "$REL_WIN_TARGET"; do
    rel_rust_std_installed "$t" || missing+=("rust-std for $t")
  done
  if [ "${#missing[@]}" -gt 0 ]; then
    rel_fail 1 "missing tools: ${missing[*]}" "install them (rustup target add $REL_CLI_TARGET $REL_WIN_TARGET; sudo apt install mingw-w64 nsis); ADR 0012 appendix B"
    return
  fi
  bash "$REL_ROOT/scripts/disk-guard.sh" "${MIN_FREE_GB:-20}" "${CARGO_TARGET_DIR:-/}" >&2 \
    || { rel_fail 1 "not enough free disk space for the release builds" "make clean-cache, or make gc-worktrees"; return; }
}

# ---- local commit and tag ------------------------------------------------------------------

rel_release_subject() { printf 'chore(release): v%s' "$1"; }

# Stage 2: bump the five files, commit, tag. Refuses when more or fewer files changed.
rel_bump() { # version date
  local v=$1 date=$2 changed want
  rel_bump_versions "$v" || { rel_fail 3 "could not rewrite the version files" "git checkout -- ${REL_BUMP_FILES[*]}"; return; }
  rel_changelog_roll "$REL_ROOT/CHANGELOG.md" "$v" "$date" || { rel_fail 3 "could not rewrite CHANGELOG.md" "git checkout -- CHANGELOG.md"; return; }
  changed=$(git diff --name-only HEAD | sort)
  want=$(printf '%s\n' "${REL_BUMP_FILES[@]}" | sort)
  if [ "$changed" != "$want" ]; then
    git diff --name-only HEAD | xargs -r git checkout HEAD -- 2>/dev/null
    rel_fail 1 "the version bump changed these files instead of exactly the five expected: $(printf '%s' "$changed" | tr '\n' ' ')" \
      "the bump was reverted; check that the version appears in all five files"
    return
  fi
  git add -- "${REL_BUMP_FILES[@]}" && git commit -q -m "$(rel_release_subject "$v")" && git tag -a "v$v" -m "crew $v" \
    || { rel_fail 3 "git commit or git tag failed" "run: git status; the bump is in the working tree"; return; }
}

# True when HEAD is the commit rel_bump made and the tag v<version> points at it.
rel_head_is_release() {
  [ "$(git log -1 --format=%s)" = "$(rel_release_subject "$1")" ] \
    && [ "$(git rev-parse -q --verify "refs/tags/v$1^{commit}")" = "$(git rev-parse HEAD)" ]
}

# Undo the local commit and tag; only when HEAD is still ours. `reset --keep` refuses on conflicting local edits.
rel_undo() { # version
  local v=$1
  if rel_head_is_release "$v"; then
    git tag -d "v$v" >/dev/null && git reset -q --keep HEAD~1 \
      && rel_note "release: undid the local commit and tag v$v" \
      || rel_fail 3 "could not undo the local release commit" "run by hand: git tag -d v$v && git reset --keep HEAD~1"
  else
    rel_note "release: HEAD is no longer the release commit, so nothing was undone"
    rel_note "hint: when you are sure: git tag -d v$v && git reset --keep HEAD~1"
  fi
}

# ---- gate ----------------------------------------------------------------------------------

# Reads only from /dev/tty. The answer must equal the version, character for character.
rel_gate() { # version
  local v=$1 answer=
  if ! ( : </dev/tty ) 2>/dev/null; then
    rel_note "release: no terminal to ask on (/dev/tty cannot be opened)"
    rel_note "nothing was pushed"
    rel_note "hint: run it from a terminal: scripts/release.sh --resume $v (publish) or scripts/release.sh --abort $v (undo)"
    return 1
  fi
  printf 'Type the version (%s) to publish, anything else cancels: ' "$v" >/dev/tty
  IFS= read -r answer </dev/tty || answer=
  if [ "$answer" != "$v" ]; then
    rel_note "release: cancelled"
    rel_note "nothing was pushed"
    rel_note "hint: the local commit, tag and products are kept: scripts/release.sh --resume $v to publish, scripts/release.sh --abort $v to undo"
    return 1
  fi
}

# ---- products ------------------------------------------------------------------------------

rel_target_dir() {
  . "$REL_ROOT/scripts/lib/target-dir.sh"
  cargo_target_dir "$REL_ROOT"
}

rel_sha() { sha256sum "$1" | awk '{print $1}'; }

# Where `make dist-linux`, `dist-windows` and `dist-macos` copy their outputs, inside the same build lock that built
# them (AGENTS.md: build and use under one lock; another worktree may rebuild the shared target right after).
rel_release_bin_dir() {
  . "$REL_ROOT/scripts/lib/target-dir.sh"
  printf '%s/release\n' "$(worktree_bin_dir "$REL_ROOT")"
}

# Writes THIRD-PARTY-LICENSES.txt (Rust dependencies); see third-party-licenses.py.
rel_third_party() { # out-file python-args...
  local out=$1; shift
  ( cd "$REL_ROOT" && python3 -I "$REL_LIB_DIR/third-party-licenses.py" "$@" > "$out" )
}

# Stage 5 helper: <out>/.assets.tsv is the one file table the manifest, sha256.sum and the upload list come from.
# Row: name kind os arch target
rel_add_asset() { printf '%s\t%s\t%s\t%s\t%s\n' "$2" "$3" "$4" "$5" "$6" >> "$1/.assets.tsv"; }

rel_add_missing() { printf '%s\t%s\t%s\t%s\n' "$2" "$3" "$4" "$5" >> "$1/.missing.tsv"; } # out kind os arch reason

rel_archive() { # out-tar.gz staging-parent dir-name mtime
  tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$4" -C "$2" -cf - "$3" | gzip -9n > "$1"
}

rel_assemble_cli() { # out version target binary licensedir thirdparty mtime
  local out=$1 v=$2 target=$3 bin=$4 lic=$5 third=$6 mtime=$7 name tmp
  name="crew-$v-$target"
  tmp=$(mktemp -d) || return 3
  mkdir "$tmp/$name" && cp "$bin" "$tmp/$name/crew" && cp "$lic/LICENSE" "$tmp/$name/LICENSE" && cp "$third" "$tmp/$name/THIRD-PARTY-LICENSES.txt" || { rm -rf "$tmp"; return 3; }
  chmod 755 "$tmp/$name/crew"; chmod 644 "$tmp/$name/LICENSE" "$tmp/$name/THIRD-PARTY-LICENSES.txt"
  rel_archive "$out/$name.tar.gz" "$tmp" "$name" "$mtime" || { rm -rf "$tmp"; return 3; }
  rm -rf "$tmp"
  local os=linux arch=x86_64
  case $target in *apple-darwin) os=macos ;; esac
  case $target in aarch64-*) arch=aarch64 ;; esac
  rel_add_asset "$out" "$name.tar.gz" cli "$os" "$arch" "$target"
}

rel_write_sums() { # out: sha256sum format, every asset plus crew-release.json, never itself
  local out=$1 name
  : > "$out/sha256.sum"
  ( cd "$out" && { cut -f1 .assets.tsv; echo crew-release.json; } | sort | xargs sha256sum > sha256.sum )
}

rel_write_manifest() { # out version commit date api_level notes_url [notes-file]
  python3 -I - "$@" <<'PY'
import json, os, sys, hashlib
out, version, commit, date, api, notes_url = sys.argv[1:7]
notes = None
if len(sys.argv) > 7:
    with open(sys.argv[7], encoding='utf-8') as f:
        notes = f.read().strip('\n')
def sha(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()
assets = []
for line in open(os.path.join(out, '.assets.tsv')):
    name, kind, osn, arch, target = line.rstrip('\n').split('\t')
    p = os.path.join(out, name)
    assets.append({"name": name, "kind": kind,
                   "os": osn or None, "arch": arch or None, "target": target or None,
                   "size": os.path.getsize(p), "sha256": sha(p)})
missing = []
mp = os.path.join(out, '.missing.tsv')
if os.path.exists(mp):
    for line in open(mp):
        kind, osn, arch, reason = line.rstrip('\n').split('\t')
        missing.append({"kind": kind, "os": osn, "arch": arch, "reason": reason})
doc = {"schema": 1, "name": "crew", "version": version, "tag": "v" + version, "commit": commit, "date": date,
       "api_level": int(api), "notes_url": notes_url}
if notes is not None:
    doc["notes"] = notes
doc.update({"assets": assets, "missing": missing})
with open(os.path.join(out, 'crew-release.json'), 'w') as f:
    json.dump(doc, f, indent=2)
    f.write('\n')
PY
}

rel_platform_name() { case $1 in macos) echo macOS ;; linux) echo Linux ;; windows) echo Windows ;; *) echo "$1" ;; esac; }

# One `MISSING: <platform> <arch> <kind> — <reason>` line per missing product.
rel_missing_lines() { # out
  [ -f "$1/.missing.tsv" ] || return 0
  while IFS=$'\t' read -r kind os arch reason; do
    local k=$kind; [ "$kind" = cli ] && k=CLI
    printf 'MISSING: %s %s %s — %s\n' "$(rel_platform_name "$os")" "$arch" "$k" "$reason"
  done < "$1/.missing.tsv"
}

# Which systems install.sh covers in this release: macOS only when a macOS CLI package is in the assets.
rel_install_platforms() { # out
  if [ -f "$1/.assets.tsv" ] && awk -F'\t' '$3 == "macos" { found = 1 } END { exit !found }' "$1/.assets.tsv"; then
    echo "Linux and macOS"
  else
    echo "Linux"
  fi
}

rel_write_notes() { # out version repo
  local out=$1 v=$2 repo=$3 rel="https://github.com/$3/releases" platforms
  platforms=$(rel_install_platforms "$out")
  {
    rel_changelog_section "$REL_ROOT/CHANGELOG.md" "$v"
    printf '\n## Install\n\n%s, this version:\n\n    curl -fsSL %s/download/v%s/install.sh | sh -s -- --version %s\n\n%s, the latest release:\n\n    curl -fsSL %s/latest/download/install.sh | sh\n\nWindows (PowerShell), the latest release:\n\n    powershell -ExecutionPolicy Bypass -c "irm %s/latest/download/install.ps1 | iex"\n\nSHA-256 checksums are in `sha256.sum`; the machine-readable release manifest is `crew-release.json`.\n' "$platforms" "$rel" "$v" "$v" "$platforms" "$rel" "$rel"
    if [ -s "$out/.missing.tsv" ]; then
      printf '\n## Missing platforms\n\nThese products are not part of this release:\n\n'
      rel_missing_lines "$out" | sed 's/^MISSING: /- /'
    fi
  } > "$out/notes.md"
}

# Asset file names of a prepared release directory, in sha256.sum order (includes crew-release.json and sha256.sum).
rel_asset_names() { { awk '{print $2}' "$1/sha256.sum"; echo sha256.sum; } | sort -u; }

# Mach-O check without macOS tools: prints "<cpu> <has LC_CODE_SIGNATURE>".
rel_macho_info() {
  python3 -I - "$1" <<'PY'
import struct, sys
d = open(sys.argv[1], 'rb').read(1 << 20)
magic = struct.unpack('<I', d[:4])[0]
if magic != 0xfeedfacf:
    print('not-macho 0'); sys.exit(0)
cpu, _sub, _ft, ncmds, _size, _flags, _res = struct.unpack('<iiIIIII', d[4:32])
names = {0x0100000c: 'aarch64', 0x01000007: 'x86_64'}
off, sig = 32, 0
for _ in range(ncmds):
    cmd, size = struct.unpack('<II', d[off:off + 8])
    if cmd == 0x1d:
        sig = 1
    off += size
print(names.get(cpu & 0xffffffff, 'other'), sig)
PY
}

# Stage 6. Every check that fails prints what and a hint; returns 1 on the first failure.
rel_verify() { # out version
  local out=$1 v=$2 tmp name t info arch
  ( cd "$out" && sha256sum -c sha256.sum >/dev/null 2>&1 ) \
    || { rel_fail 1 "sha256sum -c sha256.sum failed in $out" "rebuild: make dist V=$v (the products were changed after assembling)"; return; }
  python3 -I - "$out" <<'PY' || { rel_fail 1 "crew-release.json and sha256.sum disagree" "rebuild the release directory; both come from one file table"; return; }
import json, os, sys
out = sys.argv[1]
doc = json.load(open(os.path.join(out, 'crew-release.json')))
sums = {}
for line in open(os.path.join(out, 'sha256.sum')):
    h, n = line.rstrip('\n').split('  ', 1)
    sums[n] = h
listed = {a['name']: a['sha256'] for a in doc['assets']}
for n, h in listed.items():
    if sums.get(n) != h:
        sys.exit(1)
if set(sums) != set(listed) | {'crew-release.json'}:
    sys.exit(1)
for a in doc['assets']:
    if os.path.getsize(os.path.join(out, a['name'])) != a['size']:
        sys.exit(1)
PY
  tmp=$(mktemp -d) || return 3
  for name in $(python3 -I -c 'import json,sys; print("\n".join(a["name"] for a in json.load(open(sys.argv[1]))["assets"] if a["kind"] == "cli"))' "$out/crew-release.json"); do
    t=${name%.tar.gz}
    mkdir "$tmp/$t" && tar -xzf "$out/$name" -C "$tmp/$t" || { rm -rf "$tmp"; rel_fail 1 "cannot unpack $name" "the archive is broken; rebuild"; return; }
    [ -f "$tmp/$t/$t/crew" ] && [ -f "$tmp/$t/$t/LICENSE" ] && [ -f "$tmp/$t/$t/THIRD-PARTY-LICENSES.txt" ] \
      || { rm -rf "$tmp"; rel_fail 1 "$name does not hold crew, LICENSE and THIRD-PARTY-LICENSES.txt in $t/" "rebuild"; return; }
    case $name in
      *-unknown-linux-musl.tar.gz)
        if readelf -lW "$tmp/$t/$t/crew" 2>/dev/null | grep -q INTERP || ! readelf -h "$tmp/$t/$t/crew" >/dev/null 2>&1; then
          rm -rf "$tmp"; rel_fail 1 "$name: crew is not a statically linked ELF (it has a PT_INTERP or is not ELF)" "build it with: make dist-linux"; return
        fi
        if [ "$(uname -sm)" = "Linux x86_64" ]; then
          [ "$("$tmp/$t/$t/crew" --version 2>&1)" = "crew $v" ] \
            || { rm -rf "$tmp"; rel_fail 1 "$name: crew --version is not 'crew $v'" "the binary was built from another version; rebuild"; return; }
        fi ;;
      *-apple-darwin.tar.gz)
        arch=${name#crew-$v-}; arch=${arch%%-*}
        info=$(rel_macho_info "$tmp/$t/$t/crew")
        [ "${info%% *}" = "$arch" ] || { rm -rf "$tmp"; rel_fail 1 "$name: crew is not a $arch Mach-O (got ${info%% *})" "rebuild with make dist-macos"; return; }
        [ "$arch" != aarch64 ] || [ "${info##* }" = 1 ] \
          || { rm -rf "$tmp"; rel_fail 1 "$name: the arm64 binary has no code signature and will not run" "sign it ad hoc (rcodesign sign / codesign -s -) in make dist-macos"; return; } ;;
    esac
  done
  rm -rf "$tmp"
  [ "$(head -c 2 "$out/crew-$v-x64-setup.exe")" = MZ ] \
    || { rel_fail 1 "crew-$v-x64-setup.exe is not a Windows executable" "rebuild with make dist-windows"; return; }
  for f in LICENSE THIRD-PARTY-LICENSES.txt; do
    [ -s "$out/.win-stage/$f" ] || { rel_fail 1 "the Windows installer was built without $f" "rebuild with make dist-windows (it generates the license file and scripts/desktop-installer.sh copies it into the installer)"; return; }
  done
  # Windows crew.exe through WSL interop; outside WSL the summary says so.
  if rel_is_wsl; then
    [ -f "$out/.win-stage/crew.exe" ] || { rel_fail 1 "$out/.win-stage/crew.exe is missing" "rebuild with make dist-windows"; return; }
    [ "$(cd /mnt/c 2>/dev/null && "$out/.win-stage/crew.exe" --version 2>&1 | tr -d '\r')" = "crew $v" ] \
      || { rel_fail 1 "crew.exe --version (through WSL interop) is not 'crew $v'" "the installer holds a crew.exe of another version; rebuild with make dist-windows"; return; }
  fi
  rel_verify_install "$out" "$v"
}

# Lays a prepared release directory out the way GitHub serves it, so CREW_RELEASES_URL=file://<tree> works:
# <tree>/download/v<version>/<asset> and <tree>/latest/download/<asset> (symlinks into <out>).
# install-test builds its fake releases through this too.
rel_stage_release_tree() { # out version tree
  local out=$1 v=$2 tree=$3 f
  mkdir -p "$tree/download/v$v" "$tree/latest/download" || return 3
  for f in $(rel_asset_names "$out"); do
    ln -s "$out/$f" "$tree/download/v$v/$f" && ln -s "$out/$f" "$tree/latest/download/$f" || return 3
  done
}

# install.sh against the release directory through file://, into a temp directory.
rel_verify_install() { # out version
  local out=$1 v=$2 tree dest got rc
  tree=$(mktemp -d) && dest=$(mktemp -d) || return 3
  rel_stage_release_tree "$out" "$v" "$tree" || return 3
  case "$(uname -sm)" in
    "Linux x86_64") ;;
    *) rm -rf "$tree" "$dest"; rel_note "release: install check not run (not Linux x86_64)"; return 0 ;;
  esac
  CREW_RELEASES_URL="file://$tree" sh "$out/install.sh" --version "$v" --dir "$dest" --quiet >/dev/null 2>"$dest/.install.err" </dev/null
  rc=$?
  got=$("$dest/crew" --version 2>&1)
  if [ "$rc" -ne 0 ] || [ "$got" != "crew $v" ]; then
    local err; err=$(cat "$dest/.install.err" 2>/dev/null)
    rm -rf "$tree" "$dest"
    rel_fail 1 "install.sh from the release directory failed (exit $rc, crew --version: '$got') ${err}" "run it by hand: CREW_RELEASES_URL=file://<dir> sh $out/install.sh --dir <tmp> --version $v"
    return
  fi
  rm -rf "$tree" "$dest"
}

# ---- summary -------------------------------------------------------------------------------

rel_publish_commands() { # out version
  local out=$1 v=$2 files
  files=$(for f in $(rel_asset_names "$out"); do printf '%s ' "$out/$f"; done)
  cat <<EOF
git push origin main
git push origin v$v
gh release create v$v --draft --verify-tag --title "crew $v" --notes-file $out/notes.md -R $(rel_repo_slug)
gh release upload v$v ${files}--clobber -R $(rel_repo_slug)
gh release view v$v --json assets -R $(rel_repo_slug)
gh release download v$v -p crew-release.json -D <temp dir> -R $(rel_repo_slug)
gh release edit v$v --draft=false --latest -R $(rel_repo_slug)
curl -fsSL https://github.com/$(rel_repo_slug)/releases/latest/download/sha256.sum
EOF
}

rel_summary() { # out version mode(dry|publish) checks-file
  local out=$1 v=$2 mode=$3 checks=$4 f
  echo
  if [ "$mode" = dry ]; then echo "Dry run: nothing below will be executed."; fi
  echo "Release crew $v (tag v$v)"
  echo "Commits to push (origin/main..HEAD):"
  if git rev-parse -q --verify origin/main >/dev/null; then git log --oneline origin/main..HEAD | sed 's/^/  /'; else git log --oneline -n 3 | sed 's/^/  /'; fi
  echo "Assets in $out:"
  for f in $(rel_asset_names "$out"); do
    printf '  %-52s %10s  %s\n' "$f" "$(wc -c < "$out/$f")" "$(rel_sha "$out/$f")"
  done
  echo "Checks:"
  if [ -s "$checks" ]; then sed 's/^/  /' "$checks"; else echo "  (none recorded)"; fi
  rel_missing_lines "$out"
  echo "Commands after the gate:"
  rel_publish_commands "$out" "$v" | sed 's/^/  /'
  echo
}

# ---- publish -------------------------------------------------------------------------------

# Prints the sha origin has for a ref (nothing when it has none); returns 3 when origin cannot be read,
# so "cannot ask" is never mistaken for "not there".
rel_remote_head_of() {
  local out
  out=$(git ls-remote origin "$1" 2>/dev/null) || return 3
  printf '%s\n' "$out" | awk 'NR == 1 {print $1}'
}

# Stage 9. Every step looks at the remote first, so --resume can be run again and again.
rel_publish() { # out version
  local out=$1 v=$2 head tagc remote_tag remote_main info draft files f tmp state
  head=$(git rev-parse HEAD)
  rel_head_is_release "$v" || { rel_fail 1 "HEAD is not the release commit of v$v" "run scripts/release.sh --abort $v and start again"; return; }
  remote_main=$(rel_remote_head_of refs/heads/main) || { rel_fail 3 "cannot read origin" "check the network and the ssh key, then run: scripts/release.sh --resume $v"; return; }
  if [ "$remote_main" = "$head" ]; then
    rel_note "== 1: origin/main already has $head, skipped"
  else
    rel_note "+ git push origin main"
    git push origin main || { rel_fail 3 "git push origin main failed" "if it was not a fast-forward, someone pushed: scripts/release.sh --abort $v, merge, run again; otherwise run --resume $v"; return; }
  fi
  tagc=$(git rev-parse "v$v^{commit}")
  remote_tag=$(git ls-remote --tags origin "v$v" 2>/dev/null | awk '$2 ~ /\^\{\}$/ {print $1; found = 1} END {if (!found) exit 1}') \
    || remote_tag=$(git ls-remote --tags origin "v$v" 2>/dev/null | awk 'NR == 1 {print $1}')
  if [ -n "$remote_tag" ] && [ "$remote_tag" != "$tagc" ] && [ "$remote_tag" != "$(git rev-parse "v$v")" ]; then
    rel_fail 1 "origin already has tag v$v on another commit" "a published tag never moves; do not retry, release the next patch version"; return
  fi
  if [ -n "$remote_tag" ]; then
    rel_note "== 2: origin already has tag v$v, skipped"
  else
    rel_note "+ git push origin v$v"
    git push origin "v$v" || { rel_fail 3 "git push origin v$v failed" "run: scripts/release.sh --resume $v"; return; }
  fi
  state=$(rel_gh release view "v$v" --json isDraft 2>/dev/null) && info=1 || info=
  if [ -n "$info" ]; then
    draft=$(printf '%s' "$state" | python3 -I -c 'import json,sys; print("1" if json.load(sys.stdin).get("isDraft") else "0")')
    if [ "$draft" = 0 ]; then
      rel_note "== 3: release v$v is already public, going to the read-back check"
      rel_readback "$out" "$v"; return
    fi
    rel_note "== 3: draft release v$v already exists, skipped"
  else
    rel_note "+ gh release create v$v --draft --verify-tag --title \"crew $v\" --notes-file $out/notes.md -R $(rel_repo_slug)"
    rel_gh release create "v$v" --draft --verify-tag --title "crew $v" --notes-file "$out/notes.md" \
      || { rel_fail 3 "gh release create failed" "run: scripts/release.sh --resume $v"; return; }
  fi
  files=()
  for f in $(rel_asset_names "$out"); do files+=("$out/$f"); done
  rel_note "+ gh release upload v$v <${#files[@]} files> --clobber -R $(rel_repo_slug)"
  rel_gh release upload "v$v" "${files[@]}" --clobber \
    || { rel_fail 3 "gh release upload failed; the release is still a draft, nobody can install it" "run: scripts/release.sh --resume $v (uploads again with --clobber)"; return; }
  rel_check_remote_assets "$out" "$v" || return
  rel_note "+ gh release edit v$v --draft=false --latest -R $(rel_repo_slug)"
  rel_gh release edit "v$v" --draft=false --latest \
    || { rel_fail 3 "gh release edit failed; the release is still a draft" "run: scripts/release.sh --resume $v"; return; }
  rel_readback "$out" "$v"
}

# Step 5: the names and sizes on GitHub equal the files here, crew-release.json is byte-identical.
rel_check_remote_assets() { # out version
  local out=$1 v=$2 tmp
  rel_gh release view "v$v" --json assets > "${TMPDIR:-/tmp}/.rel-assets.$$" 2>/dev/null \
    || { rm -f "${TMPDIR:-/tmp}/.rel-assets.$$"; rel_fail 3 "gh release view v$v failed" "run: scripts/release.sh --resume $v"; return; }
  python3 -I - "$out" "${TMPDIR:-/tmp}/.rel-assets.$$" <<'PY'
import json, os, sys
out, got = sys.argv[1:3]
remote = {a['name']: a['size'] for a in json.load(open(got))['assets']}
names = [l.split('  ', 1)[1].rstrip('\n') for l in open(os.path.join(out, 'sha256.sum'))] + ['sha256.sum']
want = {n: os.path.getsize(os.path.join(out, n)) for n in names}
sys.exit(0 if remote == want else 1)
PY
  local rc=$?
  rm -f "${TMPDIR:-/tmp}/.rel-assets.$$"
  [ "$rc" -eq 0 ] || { rel_fail 1 "the assets on GitHub do not match the local files (names or sizes)" "run: scripts/release.sh --resume $v (uploads again with --clobber)"; return; }
  tmp=$(mktemp -d) || return 3
  rel_gh release download "v$v" -p crew-release.json -D "$tmp" >/dev/null \
    && cmp -s "$tmp/crew-release.json" "$out/crew-release.json" \
    || { rm -rf "$tmp"; rel_fail 1 "crew-release.json on GitHub differs from the local one" "run: scripts/release.sh --resume $v"; return; }
  rm -rf "$tmp"
}

# Step 7: what anonymous users download as "latest" is the sha256.sum we built.
rel_readback() { # out version
  local out=$1 v=$2 tmp url
  tmp=$(mktemp) || return 3
  url="https://github.com/$(rel_repo_slug)/releases/latest/download/sha256.sum"
  if curl -fsSL "$url" -o "$tmp" && cmp -s "$tmp" "$out/sha256.sum"; then
    rm -f "$tmp"
    rel_note "release: v$v is public: https://github.com/$(rel_repo_slug)/releases/tag/v$v"
    return 0
  fi
  rm -f "$tmp"
  rel_fail 1 "$url differs from the local sha256.sum (or cannot be downloaded)" \
    "check the CDN cache first; if the content is really wrong: gh release edit v$v --draft=true, fix, release the next patch version"
}

# ---- abort ---------------------------------------------------------------------------------

rel_abort() { # version
  local v=$1 remote_tag remote_main
  rel_valid_version "$v" || { rel_fail 2 "version '$v' is not x.y.z (three numbers)" "for example: scripts/release.sh --abort 0.1.0"; return; }
  remote_tag=$(rel_remote_head_of "refs/tags/v$v") \
    || { rel_fail 3 "cannot read origin, so cannot tell whether tag v$v is already there" "check the network and the ssh key, then run --abort again; nothing was undone"; return; }
  [ -z "$remote_tag" ] || { rel_fail 1 "tag v$v is already on origin; it never moves or gets deleted" "finish with: scripts/release.sh --resume $v, or release the next patch version"; return; }
  rel_head_is_release "$v" || { rel_fail 1 "HEAD is not the local release commit of v$v" "nothing to undo here; look at: git log -3, git tag -l v$v"; return; }
  remote_main=$(rel_remote_head_of refs/heads/main) \
    || { rel_fail 3 "cannot read origin" "check the network and the ssh key, then run --abort again; nothing was undone"; return; }
  [ "$remote_main" != "$(git rev-parse HEAD)" ] || { rel_fail 1 "origin/main already has the release commit" "finish with: scripts/release.sh --resume $v"; return; }
  # A draft release exists only after the tag was pushed (gh release create --verify-tag), and then the checks above refuse.
  rel_undo "$v"
}

# ---- stage 5: assemble --------------------------------------------------------------------

rel_api_level() { sed -n 's/^pub const API_LEVEL: u32 = \([0-9][0-9]*\);.*/\1/p' "$REL_ROOT/src/serve/mod.rs" | head -n 1; }

# Copies the build outputs into <out> and writes sha256.sum, crew-release.json and notes.md.
rel_assemble() { # out version date
  local out=$1 v=$2 date=$3 rb work mtime slug inst reason t bin
  rb=$(rel_release_bin_dir) || return 3
  work=$out/.work
  mtime=$(git log -1 --format=%ct)
  slug=$(rel_repo_slug)
  [ -n "$slug" ] || { rel_fail 1 "cannot tell the GitHub repository from origin" "set REL_REPO=owner/name, or fix the origin url"; return; }
  inst=${REL_INSTALL_DIR:-$REL_ROOT/install}
  for f in install.sh install.ps1; do
    [ -f "$inst/$f" ] || { rel_fail 1 "$inst/$f is missing" "the installer scripts come from #461 (install/); point REL_INSTALL_DIR at them"; return; }
  done
  mkdir -p "$work"; : > "$out/.assets.tsv"; : > "$out/.missing.tsv"
  rel_third_party "$work/THIRD-PARTY-LICENSES.txt" --package crew-rs --target "$REL_CLI_TARGET" \
    || { rel_fail 3 "cannot generate THIRD-PARTY-LICENSES.txt" "run in the repository: python3 scripts/release/third-party-licenses.py --package crew-rs --target $REL_CLI_TARGET"; return; }
  # Linux CLI
  bin=$rb/crew-$REL_CLI_TARGET
  [ -f "$bin" ] || { rel_fail 1 "$bin is missing" "build it: make dist-linux"; return; }
  cp "$bin" "$work/crew-linux" && { command -v strip >/dev/null && strip "$work/crew-linux" 2>/dev/null; true; }
  rel_assemble_cli "$out" "$v" "$REL_CLI_TARGET" "$work/crew-linux" "$REL_ROOT" "$work/THIRD-PARTY-LICENSES.txt" "$mtime" || return
  # Windows app
  [ -f "$rb/windows/crew-$v-x64-setup.exe" ] \
    || { rel_fail 1 "$rb/windows/crew-$v-x64-setup.exe is missing" "build it: make dist-windows"; return; }
  cp "$rb/windows/crew-$v-x64-setup.exe" "$out/" && cp -r "$rb/windows/stage" "$out/.win-stage" || return 3
  rel_add_asset "$out" "crew-$v-x64-setup.exe" app windows x86_64 "$REL_WIN_TARGET"
  # macOS CLI: built only when everything is there, otherwise reported as missing everywhere
  reason=$(rel_macos_missing_reason)
  if [ -n "$reason" ]; then
    for t in "${REL_MAC_TARGETS[@]}"; do rel_add_missing "$out" cli macos "${t%%-*}" "$reason"; done
  else
    for t in "${REL_MAC_TARGETS[@]}"; do
      [ -f "$rb/crew-$t" ] || { rel_fail 1 "$rb/crew-$t is missing" "build it: make dist-macos"; return; }
      rel_assemble_cli "$out" "$v" "$t" "$rb/crew-$t" "$REL_ROOT" "$work/THIRD-PARTY-LICENSES.txt" "$mtime" || return
    done
  fi
  # installers
  for f in install.sh install.ps1; do
    cp "$inst/$f" "$out/$f" || return 3
    rel_add_asset "$out" "$f" installer "" "" ""
  done
  rel_changelog_notes "$REL_ROOT/CHANGELOG.md" "$v" > "$work/notes-body.md" || return 3
  rel_write_manifest "$out" "$v" "$(git rev-parse --short HEAD)" "$date" "$(rel_api_level)" "https://github.com/$slug/releases/tag/v$v" "$work/notes-body.md" || return 3
  rel_write_sums "$out" || return 3
  rel_write_notes "$out" "$v" "$slug" || return 3
}

# A deterministic fake release (fake crew script, fake exe) for tests/fixtures/release/ (ADR 0012 §7):
# install-test installs from it, update::tests parse the same files, release-test regenerates and compares.
rel_make_fixture() { # out-dir
  local out=$1 v=0.1.0 tmp name
  rm -rf "$out"; mkdir -p "$out"; : > "$out/.assets.tsv"; : > "$out/.missing.tsv"
  tmp=$(mktemp -d) || return 3
  printf '#!/bin/sh\necho "crew 0.1.0"\n' > "$tmp/crew"
  printf 'MIT License (fixture)\n' > "$tmp/LICENSE"
  printf 'third-party licenses (fixture)\n' > "$tmp/THIRD-PARTY-LICENSES.txt"
  name=crew-$v-$REL_CLI_TARGET
  mkdir "$tmp/$name" && cp "$tmp/crew" "$tmp/LICENSE" "$tmp/THIRD-PARTY-LICENSES.txt" "$tmp/$name/" && chmod 755 "$tmp/$name/crew" \
    && chmod 644 "$tmp/$name/LICENSE" "$tmp/$name/THIRD-PARTY-LICENSES.txt" || return 3
  rel_archive "$out/$name.tar.gz" "$tmp" "$name" 1765000000 || return 3
  rel_add_asset "$out" "$name.tar.gz" cli linux x86_64 "$REL_CLI_TARGET"
  printf 'MZ fixture setup\n' > "$out/crew-$v-x64-setup.exe"
  rel_add_asset "$out" "crew-$v-x64-setup.exe" app windows x86_64 "$REL_WIN_TARGET"
  printf '#!/bin/sh\n# fixture install.sh\n' > "$out/install.sh"; rel_add_asset "$out" install.sh installer "" "" ""
  printf '# fixture install.ps1\n' > "$out/install.ps1"; rel_add_asset "$out" install.ps1 installer "" "" ""
  rel_add_missing "$out" cli macos aarch64 "no macOS SDK on the build machine"
  rel_add_missing "$out" cli macos x86_64 "no macOS SDK on the build machine"
  printf '### Added\n\n- Fixture release notes.\n\n### Upgrade notes\n\n- Restart `crew serve` after updating.\n' > "$tmp/notes-body.md"
  rel_write_manifest "$out" "$v" abc1234 2026-12-20 9 "https://github.com/singlebase-us/crew/releases/tag/v$v" "$tmp/notes-body.md" || return 3
  rm -rf "$tmp"
  rel_write_sums "$out" || return 3
  rm -f "$out/.assets.tsv" "$out/.missing.tsv"
}
