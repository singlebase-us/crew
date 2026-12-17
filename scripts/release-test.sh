#!/usr/bin/env bash
# make release-test: tests of scripts/release/lib.sh and scripts/release.sh (ADR 0012 §7, PLAN §4.41.7).
# Every test runs in a throwaway git repository with a local bare repository as origin and fake `gh`, `curl` and a
# `git` wrapper that logs pushes. Nothing here reaches the network or a real remote; the gate tests prove it by
# checking that the push log, the gh log and the refs of the bare repository stay untouched when the gate refuses.
# Needs sh, git, tar, gzip, python3 and util-linux `script`/`setsid`. `--update-fixture` rewrites tests/fixtures/release/.
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/.." && pwd)
real_git=$(command -v git)
base=$(mktemp -d "${TMPDIR:-/tmp}/crew-release-test.XXXXXX") || exit 3
trap 'rm -rf "$base"' EXIT

if [ "${1:-}" = --update-fixture ]; then
  REL_ROOT=$root . "$here/release/lib.sh" && rel_make_fixture "$root/tests/fixtures/release" && echo "rewrote tests/fixtures/release"
  exit $?
fi

die() { echo "ASSERT: $*" >&2; exit 1; }
assert_eq() { [ "$1" = "$2" ] || die "$3: expected [$2], got [$1]"; }
assert_contains() { case $1 in *"$2"*) ;; *) die "expected [$2] in: $1" ;; esac; }
assert_not_contains() { case $1 in *"$2"*) die "did not expect [$2] in: $1" ;; esac; }

# ---- sandbox -------------------------------------------------------------------------------

sandbox() {
  T=$(mktemp -d "$base/t.XXXXXX")
  REMOTE=$T/remote.git; REPO=$T/work; mkdir -p "$T/bin" "$REPO/desktop"
  export FAKE_GH_LOG=$T/gh.log FAKE_GIT_LOG=$T/git-push.log FAKE_GH_STATE=$T/gh-state FAKE_GH_REMOTE=$REMOTE REAL_GIT=$real_git
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 REL_REPO=o/r REL_ROOT=$REPO
  : > "$FAKE_GH_LOG"; : > "$FAKE_GIT_LOG"
  cat > "$T/bin/git" <<'SH'
#!/bin/sh
case "$1" in push) echo "git $*" >> "$FAKE_GIT_LOG" ;; esac
exec "$REAL_GIT" "$@"
SH
  cat > "$T/bin/gh" <<'SH'
#!/bin/sh
echo "$*" >> "$FAKE_GH_LOG"
S=$FAKE_GH_STATE; mkdir -p "$S/assets"
n=$#; i=0
while [ "$i" -lt "$n" ]; do
  a=$1; shift; i=$((i + 1))
  if [ "$a" = -R ]; then shift; i=$((i + 1)); else set -- "$@" "$a"; fi
done
case "$1 $2" in
  "auth status") [ -z "${FAKE_GH_AUTH_FAIL:-}" ] ;;
  "repo view") echo "${FAKE_GH_VISIBILITY:-PUBLIC}" ;;
  "release view")
    [ -f "$S/$3.state" ] || exit 1
    case "$*" in
      *isDraft*) if [ "$(cat "$S/$3.state")" = draft ]; then echo '{"isDraft":true}'; else echo '{"isDraft":false}'; fi ;;
      *assets*) printf '{"assets":['; first=1
        for f in "$S"/assets/*; do [ -e "$f" ] || continue; [ $first = 1 ] || printf ','; first=0
          printf '{"name":"%s","size":%s}' "$(basename "$f")" "$(wc -c < "$f")"; done
        printf ']}\n' ;;
    esac ;;
  "release create")
    "$REAL_GIT" --git-dir="$FAKE_GH_REMOTE" rev-parse -q --verify "refs/tags/$3" >/dev/null || { echo "tag $3 is not on the remote" >&2; exit 1; }
    echo draft > "$S/$3.state" ;;
  "release upload")
    tag=$3; shift 3
    for f in "$@"; do
      [ "$f" = --clobber ] && continue
      cp "$f" "$S/assets/$(basename "$f")"
      [ -z "${FAKE_GH_UPLOAD_FAIL:-}" ] || { echo "upload broke" >&2; exit 1; }
    done ;;
  "release download") cp "$S/assets/$5" "$7/$5" ;;
  "release edit") echo public > "$S/$3.state" ;;
  "release delete") rm -f "$S/$3.state" ;;
  *) echo "fake gh: unexpected $*" >&2; exit 9 ;;
esac
SH
  cat > "$T/bin/curl" <<'SH'
#!/bin/sh
echo "curl $*" >> "$FAKE_GH_LOG"
[ -f "$FAKE_GH_STATE/assets/sha256.sum" ] || exit 22
cp "$FAKE_GH_STATE/assets/sha256.sum" "$4"
SH
  # release.sh asks cargo for the target dir, rustc for the sysroot, and wants these tools before it builds anything
  cat > "$T/bin/cargo" <<'SH'
#!/bin/sh
[ "$1" = metadata ] && printf '{"target_directory":"%s","workspace_members":["crew-rs"],"packages":[{"id":"crew-rs","name":"crew-rs","version":"0.0.1","manifest_path":"/nowhere/Cargo.toml"}],"resolve":{"nodes":[{"id":"crew-rs","deps":[]}]}}\n' "$CARGO_TARGET_DIR"
SH
  mkdir -p "$T/sysroot/lib/rustlib/x86_64-unknown-linux-musl/lib" "$T/sysroot/lib/rustlib/x86_64-pc-windows-gnu/lib"
  printf '#!/bin/sh\necho "%s"\n' "$T/sysroot" > "$T/bin/rustc"
  printf '#!/bin/sh\nexit 0\n' > "$T/bin/x86_64-w64-mingw32-gcc"; cp "$T/bin/x86_64-w64-mingw32-gcc" "$T/bin/makensis"
  printf '#!/bin/sh\n# fake: no PT_INTERP in anything\nexit 0\n' > "$T/bin/readelf"
  chmod +x "$T/bin/"*
  export PATH=$T/bin:$PATH CARGO_TARGET_DIR=$T/target MIN_FREE_GB=0

  "$real_git" init -q -b main "$REPO" && "$real_git" init -q --bare "$REMOTE" || die "git init"
  cd "$REPO" || die cd
  cat > Cargo.toml <<'T'
[package]
name = "crew-rs"
version = "0.0.1"
edition = "2024"

[dependencies]
clap = { version = "4" }

[dependencies.foo]
version = "1"
T
  printf '[package]\nname = "crew-desktop"\nversion = "0.0.1"\n' > desktop/Cargo.toml
  cat > desktop/tauri.conf.json <<'T'
{
  "productName": "crew",
  "version": "0.0.1",
  "bundle": {
    "version": "9.9.9"
  }
}
T
  cat > Cargo.lock <<'T'
version = 4

[[package]]
name = "clap"
version = "4.6.7"

[[package]]
name = "crew-desktop"
version = "0.0.1"

[[package]]
name = "crew-rs"
version = "0.0.1"
T
  cat > CHANGELOG.md <<'T'
# Changelog

## [Unreleased]

### Added

- A thing.

## [0.0.1] - 2026-01-01

- Old.
T
  mkdir -p scripts/lib web && cp "$root/scripts/lib/target-dir.sh" scripts/lib/ && cp "$root/scripts/disk-guard.sh" scripts/ && cp "$root/LICENSE" . && mkdir -p src/serve && echo 'pub const API_LEVEL: u32 = 9;' > src/serve/mod.rs && echo "licenses" > web/LICENSES.txt
  git config user.email t@example.com; git config user.name t
  git add -A && git commit -q -m init && git remote add origin "$REMOTE" && git push -q origin main
  : > "$FAKE_GIT_LOG"
  . "$root/scripts/release/lib.sh"
}

remote_refs() { "$real_git" --git-dir="$REMOTE" for-each-ref; }

# A release commit plus a fixture release directory, as stages 2 to 6 leave them.
prepared() { # version
  rel_bump "$1" 2026-12-20 || die "bump"
  OUT=$T/out; rel_make_fixture "$OUT" >/dev/null || die fixture
  printf '## notes\n' > "$OUT/notes.md"
}

# ---- tests ---------------------------------------------------------------------------------

gate_refuses_without_a_tty() {
  sandbox; prepared 0.2.0
  before=$(remote_refs)
  out=$(setsid -w bash -c '. "$1"; rel_gate 0.2.0' _ "$root/scripts/release/lib.sh" </dev/null 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "nothing was pushed"
  assert_contains "$out" "--resume 0.2.0"
  assert_eq "$(remote_refs)" "$before" "remote refs"
  assert_eq "$(cat "$FAKE_GH_LOG")" "" "gh log"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "git push log"
}

gate_refuses_a_wrong_answer() {
  sandbox; prepared 0.2.0
  before=$(remote_refs)
  for answer in nope 0.2.1 "" "v0.2.0" "0.2.0 "; do
    out=$(printf '%s\n' "$answer" | script -qefc "bash -c '. \"$root/scripts/release/lib.sh\"; rel_gate 0.2.0'" /dev/null 2>&1); rc=$?
    assert_eq "$rc" 1 "exit code for answer [$answer]"
    assert_contains "$out" "nothing was pushed"
  done
  assert_eq "$(remote_refs)" "$before" "remote refs"
  assert_eq "$(cat "$FAKE_GH_LOG")" "" "gh log"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "git push log"
  assert_eq "$(git tag -l v0.2.0)" v0.2.0 "local tag is kept for --resume"
}

gate_accepts_the_typed_version_then_publishes_in_order() {
  sandbox; prepared 0.2.0
  out=$(printf '0.2.0\n' | script -qefc "bash -c '. \"$root/scripts/release/lib.sh\"; rel_gate 0.2.0 && rel_publish \"$OUT\" 0.2.0'" /dev/null 2>&1); rc=$?
  [ "$rc" -eq 0 ] || die "publish failed ($rc): $out"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "git push origin main
git push origin v0.2.0" "git push order"
  files=$(for f in $(rel_asset_names "$OUT"); do printf '%s ' "$OUT/$f"; done)
  assert_eq "$(sed "s#-D [^ ]*#-D TMP#" "$FAKE_GH_LOG")" "release view v0.2.0 --json isDraft -R o/r
release create v0.2.0 --draft --verify-tag --title crew 0.2.0 --notes-file $OUT/notes.md -R o/r
release upload v0.2.0 ${files}--clobber -R o/r
release view v0.2.0 --json assets -R o/r
release download v0.2.0 -p crew-release.json -D TMP -R o/r
release edit v0.2.0 --draft=false --latest -R o/r
curl -fsSL https://github.com/o/r/releases/latest/download/sha256.sum -o $(sed -n 's/.*-o //p' "$FAKE_GH_LOG" | head -n 1)" "gh argv"
  assert_contains "$(remote_refs)" "refs/tags/v0.2.0"
  assert_eq "$("$real_git" --git-dir="$REMOTE" rev-parse main)" "$(git rev-parse HEAD)" "remote main"
}

resume_after_an_upload_failure_reuploads_with_clobber() {
  sandbox; prepared 0.2.0
  FAKE_GH_UPLOAD_FAIL=1 rel_publish "$OUT" 0.2.0 >/dev/null 2>&1; rc=$?
  assert_eq "$rc" 3 "first run exit code"
  assert_eq "$(cat "$FAKE_GH_STATE/v0.2.0.state")" draft "release stays a draft"
  : > "$FAKE_GH_LOG"; : > "$FAKE_GIT_LOG"
  rel_publish "$OUT" 0.2.0 >/dev/null 2>&1 || die "resume failed"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "nothing is pushed twice"
  assert_not_contains "$(cat "$FAKE_GH_LOG")" "release create"
  assert_contains "$(cat "$FAKE_GH_LOG")" "--clobber"
  assert_eq "$(cat "$FAKE_GH_STATE/v0.2.0.state")" public "published after resume"
}

resume_skips_what_the_remote_already_has() {
  sandbox; prepared 0.2.0
  rel_publish "$OUT" 0.2.0 >/dev/null 2>&1 || die "first publish failed"
  : > "$FAKE_GH_LOG"; : > "$FAKE_GIT_LOG"
  rel_publish "$OUT" 0.2.0 >/dev/null 2>&1 || die "second publish failed"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "no push"
  assert_eq "$(sed '$d' "$FAKE_GH_LOG")" "release view v0.2.0 --json isDraft -R o/r" "only the state is read"
}

a_failed_check_undoes_the_local_commit_and_tag() {
  sandbox
  head=$(git rev-parse HEAD)
  rel_bump 0.2.0 2026-12-20 || die bump
  rel_undo 0.2.0 >/dev/null 2>&1 || die undo
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD"
  assert_eq "$(git tag -l)" "" "tags"
  assert_eq "$(git status --porcelain)" "" "working tree"
  # HEAD moved on: nothing is undone, the commands are printed instead.
  rel_bump 0.2.0 2026-12-20 || die bump
  git commit -q --allow-empty -m "someone else"
  out=$(rel_undo 0.2.0 2>&1)
  assert_eq "$(git tag -l)" v0.2.0 "tag kept"
  assert_contains "$out" "git tag -d v0.2.0 && git reset --keep HEAD~1"
}

abort_refuses_once_the_tag_is_pushed() {
  sandbox; prepared 0.2.0
  git push -q origin v0.2.0
  head=$(git rev-parse HEAD)
  out=$(rel_abort 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "already on origin"
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD"
  assert_eq "$(git tag -l v0.2.0)" v0.2.0 "local tag"
}

abort_undoes_what_was_never_pushed() {
  sandbox
  head=$(git rev-parse HEAD)
  rel_bump 0.2.0 2026-12-20 || die bump
  rel_abort 0.2.0 >/dev/null 2>&1 || die "abort refused"
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD"
  assert_eq "$(git tag -l)" "" "tags"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "git push log"
}

version_must_be_three_numbers_and_newer() {
  sandbox
  for bad in 1.2 1.2.3.4 v1.2.3 01.2.3 1.2.x "" 1..3; do
    rel_valid_version "$bad" && die "accepted [$bad]"
  done
  rel_valid_version 10.20.30 || die "refused 10.20.30"
  out=$(rel_preflight_git dry 1.2 2>&1); assert_eq "$?" 2 "malformed is a usage error"
  git tag -a v0.5.0 -m x; git push -q origin v0.5.0
  for v in 0.0.1 0.4.0 0.5.0; do
    out=$(rel_preflight_git dry $v 2>&1); assert_eq "$?" 1 "version $v"
  done
  out=$(rel_preflight_git dry 0.5.0 2>&1); assert_contains "$out" "already exists"
  git tag -d v0.5.0 >/dev/null  # still on origin: the remote tag counts too
  out=$(rel_preflight_git dry 0.4.9 2>&1); assert_eq "$?" 1 "older than the remote tag"
  out=$(rel_preflight_git dry 0.5.1 2>&1); assert_eq "$?" 0 "0.5.1 is accepted: $out"
}

versions_in_the_five_places_must_agree() {
  sandbox
  printf '[package]\nname = "crew-desktop"\nversion = "0.0.2"\n' > desktop/Cargo.toml
  git commit -qam skew
  out=$(rel_preflight_git dry 0.3.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "not the same in all five places"
  assert_contains "$out" "desktop/Cargo.toml 0.0.2"
}

bump_changes_exactly_five_files() {
  sandbox
  rel_bump 0.2.0 2026-12-20 || die bump
  assert_eq "$(git show --name-only --format= HEAD | LC_ALL=C sort | tr '\n' ' ')" "CHANGELOG.md Cargo.lock Cargo.toml desktop/Cargo.toml desktop/tauri.conf.json " "files"
  assert_eq "$(git log -1 --format=%s)" "chore(release): v0.2.0" "subject"
  assert_eq "$(git cat-file -t v0.2.0)" tag "annotated tag"
  assert_eq "$(git tag -l --format='%(contents:subject)' v0.2.0)" "crew 0.2.0" "tag message"
  assert_eq "$(rel_versions | awk '{print $2}' | sort -u)" 0.2.0 "all five agree"
  assert_contains "$(cat Cargo.toml)" 'clap = { version = "4" }'
  assert_contains "$(cat Cargo.toml)" '[dependencies.foo]
version = "1"'
  assert_contains "$(cat desktop/tauri.conf.json)" '"version": "9.9.9"'
  assert_contains "$(cat Cargo.lock)" 'name = "clap"
version = "4.6.7"'
  assert_eq "$(sed -n '3,7p' CHANGELOG.md)" "## [Unreleased]

## [0.2.0] - 2026-12-20

### Added" "changelog roll"
  # a repository where the bump cannot find the version line of tauri.conf.json is refused and left as it was
  git switch -q -c other HEAD~1
  printf '{\n    "version": "0.0.1"\n}\n' > desktop/tauri.conf.json && git commit -qam "reindent"
  out=$(rel_bump 0.3.0 2026-12-21 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "instead of exactly the five expected"
  assert_eq "$(git status --porcelain | grep -v '^??')" "" "bump reverted"
}

empty_unreleased_refuses_to_publish() {
  sandbox
  printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n### Fixed\n\n## [0.0.1] - 2026-01-01\n\n- Old.\n' > CHANGELOG.md
  git commit -qam "empty"
  out=$(rel_preflight_git dry 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "no entry under [Unreleased]"
  assert_eq "$(git tag -l)" "" "nothing tagged"
  assert_eq "$(git status --porcelain)" "" "nothing changed"
}

preflight_for_publish_needs_main_public_and_in_sync() {
  sandbox
  out=$(FAKE_GH_VISIBILITY=PRIVATE rel_preflight_git publish 0.2.0 2>&1); assert_eq "$?" 1 "private repository"
  assert_contains "$out" "PRIVATE"
  out=$(rel_preflight_git publish 0.2.0 2>&1); assert_eq "$?" 0 "all good: $out"
  git commit -q --allow-empty -m local
  out=$(rel_preflight_git publish 0.2.0 2>&1); assert_eq "$?" 1 "main ahead of origin/main"
  git reset -q --hard origin/main; git switch -q -c topic
  out=$(rel_preflight_git publish 0.2.0 2>&1); assert_eq "$?" 1 "not on main"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "preflight never pushes"
}

missing_platform_is_listed_in_the_summary_manifest_and_notes() {
  sandbox
  OUT=$T/out; mkdir -p "$OUT"; : > "$OUT/.assets.tsv"; : > "$OUT/.missing.tsv"
  printf 'x' > "$OUT/install.sh"; rel_add_asset "$OUT" install.sh installer "" "" ""
  rel_add_missing "$OUT" cli macos aarch64 "no macOS SDK on the build machine"
  rel_add_missing "$OUT" cli macos x86_64 "no macOS SDK on the build machine"
  rel_write_manifest "$OUT" 0.2.0 abc1234 2026-12-20 9 https://github.com/o/r/releases/tag/v0.2.0
  rel_write_sums "$OUT"; rel_changelog_roll CHANGELOG.md 0.2.0 2026-12-20; rel_write_notes "$OUT" 0.2.0 o/r
  line1='MISSING: macOS aarch64 CLI — no macOS SDK on the build machine'
  line2='MISSING: macOS x86_64 CLI — no macOS SDK on the build machine'
  : > "$T/checks"
  summary=$(rel_summary "$OUT" 0.2.0 dry "$T/checks" 2>&1)
  assert_eq "$(printf '%s\n' "$summary" | grep -c '^MISSING: ')" 2 "one line per missing platform"
  assert_contains "$summary" "$line1"; assert_contains "$summary" "$line2"
  assert_contains "$(python3 -I -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1]))["missing"]))' "$OUT/crew-release.json")" '"arch": "aarch64", "reason": "no macOS SDK on the build machine"'
  assert_contains "$(cat "$OUT/notes.md")" "## Missing platforms"
  assert_contains "$(cat "$OUT/notes.md")" "- macOS aarch64 CLI — no macOS SDK on the build machine"
  assert_contains "$(cat "$OUT/notes.md")" "- A thing."
}

# The Install section of notes.md follows the assets: no macOS package means "Linux" only, matching Missing platforms.
install_notes_list_only_the_platforms_this_release_has() {
  sandbox
  rel_changelog_roll CHANGELOG.md 0.2.0 2026-12-20
  OUT=$T/out; mkdir -p "$OUT"; : > "$OUT/.assets.tsv"; : > "$OUT/.missing.tsv"
  printf 'x' > "$OUT/install.sh"; rel_add_asset "$OUT" install.sh installer "" "" ""
  rel_add_missing "$OUT" cli macos aarch64 "no macOS SDK on the build machine"
  rel_add_missing "$OUT" cli macos x86_64 "no macOS SDK on the build machine"
  rel_write_notes "$OUT" 0.2.0 o/r
  notes=$(cat "$OUT/notes.md")
  assert_contains "$notes" "Linux, this version:"
  assert_contains "$notes" "Linux, the latest release:"
  assert_not_contains "$notes" "Linux and macOS"
  assert_contains "$notes" "## Missing platforms"
  assert_contains "$notes" "- macOS aarch64 CLI — no macOS SDK on the build machine"
  # With a macOS CLI package in the assets the Install section names both systems and nothing is missing.
  OUT2=$T/out-mac; mkdir -p "$OUT2"; : > "$OUT2/.assets.tsv"; : > "$OUT2/.missing.tsv"
  printf 'x' > "$OUT2/install.sh"; rel_add_asset "$OUT2" install.sh installer "" "" ""
  rel_add_asset "$OUT2" crew-0.2.0-aarch64-apple-darwin.tar.gz cli macos aarch64 aarch64-apple-darwin
  rel_write_notes "$OUT2" 0.2.0 o/r
  notes=$(cat "$OUT2/notes.md")
  assert_contains "$notes" "Linux and macOS, this version:"
  assert_contains "$notes" "Linux and macOS, the latest release:"
  assert_not_contains "$notes" "Linux, this version:"
  assert_not_contains "$notes" "## Missing platforms"
}

manifest_notes_are_the_changelog_section_without_the_install_text() {
  sandbox
  printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n- A "quoted" thing, 中文.\n  Second line.\n\n### Upgrade notes\n\n- Restart `crew serve`.\n\n## [0.0.1] - 2026-01-01\n\n- Old.\n' > CHANGELOG.md
  rel_changelog_roll CHANGELOG.md 0.2.0 2026-12-20
  OUT=$T/out; mkdir -p "$OUT"; : > "$OUT/.assets.tsv"; : > "$OUT/.missing.tsv"
  printf 'x' > "$OUT/install.sh"; rel_add_asset "$OUT" install.sh installer "" "" ""
  rel_add_missing "$OUT" cli macos aarch64 "no macOS SDK on the build machine"
  rel_changelog_notes CHANGELOG.md 0.2.0 > "$T/body.md"
  rel_write_manifest "$OUT" 0.2.0 abc1234 2026-12-20 9 https://github.com/o/r/releases/tag/v0.2.0 "$T/body.md"
  rel_write_notes "$OUT" 0.2.0 o/r
  # The same through stage 5 itself, so the wiring in rel_assemble is covered, not only its parts.
  rb=$(rel_release_bin_dir); mkdir -p "$rb/windows/stage"
  printf '#!/bin/sh\n' > "$rb/crew-$REL_CLI_TARGET"; printf 'MZ\n' > "$rb/windows/crew-0.2.0-x64-setup.exe"
  ASM=$T/assembled; mkdir -p "$ASM" "$T/inst"; echo sh > "$T/inst/install.sh"; echo ps > "$T/inst/install.ps1"; export REL_INSTALL_DIR=$T/inst
  rel_assemble "$ASM" 0.2.0 2026-12-20 > "$T/assemble.log" 2>&1 || die "rel_assemble: $(cat "$T/assemble.log")"
  # A sentinel after the text: $(...) would eat a trailing newline and hide it.
  asm_notes=$(python3 -I -c 'import json,sys; sys.stdout.write(json.load(open(sys.argv[1]))["notes"] + "|")' "$ASM/crew-release.json")
  assert_eq "$asm_notes" "$(printf '### Added\n\n- A "quoted" thing, 中文.\n  Second line.\n\n### Upgrade notes\n\n- Restart `crew serve`.|')" "rel_assemble writes the section as notes"
  want=$(printf '### Added\n\n- A "quoted" thing, 中文.\n  Second line.\n\n### Upgrade notes\n\n- Restart `crew serve`.')
  got=$(python3 -I -c 'import json,sys; sys.stdout.write(json.load(open(sys.argv[1]))["notes"] + "|")' "$OUT/crew-release.json")
  assert_eq "$got" "$want|" "manifest notes, with no trailing newline"
  got=${got%|}
  assert_eq "$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["schema"])' "$OUT/crew-release.json")" 1 "schema stays 1"
  assert_not_contains "$got" "## Install"; assert_not_contains "$got" "Missing platforms"; assert_not_contains "$got" "## [0.2.0]"
  assert_contains "$(cat "$OUT/notes.md")" "$want"
  assert_contains "$(cat "$OUT/notes.md")" "## Install"
  assert_contains "$(cat "$OUT/notes.md")" "## Missing platforms"
}

notes_over_the_limit_are_refused_in_preflight() {
  sandbox
  # The notes are "### Added", a blank line and X.
  for extra in 0 1; do
    bullet=$(python3 -I -c 'import sys; print("- " + "x" * (int(sys.argv[1]) - 11 - 2 + int(sys.argv[2])))' 16384 "$extra")
    printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n%s\n\n## [0.0.1] - 2026-01-01\n\n- Old.\n' "$bullet" > CHANGELOG.md
    git commit -qam "notes $extra"
    out=$(rel_preflight_git dry 0.2.0 2>&1); rc=$?
    if [ "$extra" = 0 ]; then
      assert_eq "$rc" 0 "exactly the limit passes: $out"
    else
      assert_eq "$rc" 1 "one byte over is refused"
      assert_contains "$out" "is 16385 bytes, over the 16384 byte limit"
      assert_contains "$out" "hint: shorten the entry"
    fi
  done
  assert_eq "$(git tag -l)" "" "nothing tagged"
}

notes_with_control_characters_are_refused_in_preflight() {
  sandbox
  printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n- tab\there is fine.\n- bad \033]0;pwned\007 title.\n\n## [0.0.1] - 2026-01-01\n\n- Old.\n' > CHANGELOG.md
  git commit -qam "esc"
  out=$(rel_preflight_git dry 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"
  assert_contains "$out" "line 4 of the entry has the control character U+001B"
  assert_contains "$out" "hint: remove it"
  printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n- tab\there is fine.\n\n## [0.0.1] - 2026-01-01\n\n- Old.\n' > CHANGELOG.md
  git commit -qam "clean"
  out=$(rel_preflight_git dry 0.2.0 2>&1); assert_eq "$?" 0 "a tab is allowed: $out"
}

crlf_changelog_gives_notes_without_carriage_returns() {
  sandbox
  printf '# Changelog\r\n\r\n## [Unreleased]\r\n\r\n### Added\r\n\r\n- A thing.\r\n\r\n## [0.0.1] - 2026-01-01\r\n\r\n- Old.\r\n' > CHANGELOG.md
  got=$(rel_changelog_notes CHANGELOG.md Unreleased | od -An -c | tr -d ' \n')
  assert_eq "$got" '###Added\n\n-Athing.\n' "no CR, no leading or trailing blank line"
}

fixture_release_matches_the_checked_in_copy() {
  tar --version 2>/dev/null | grep -q 'GNU tar' || { echo "skipped: needs GNU tar for byte-identical archives"; return 0; }
  sandbox
  rel_make_fixture "$T/fixture" >/dev/null || die "generate"
  diff -r "$T/fixture" "$root/tests/fixtures/release" || die "tests/fixtures/release is stale; run: bash scripts/release-test.sh --update-fixture"
  ( cd "$root/tests/fixtures/release" && sha256sum -c sha256.sum >/dev/null ) || die "sha256.sum of the checked-in copy"
}

verify_rejects_tampered_and_dynamic_products() {
  sandbox
  rm "$T/bin/readelf"  # this one needs the real readelf to see the PT_INTERP
  OUT=$T/out; rel_make_fixture "$OUT" >/dev/null
  printf 'x' >> "$OUT/install.sh"
  out=$(rel_verify "$OUT" 0.1.0 2>&1); assert_eq "$?" 1 "tampered file"
  assert_contains "$out" "sha256sum -c sha256.sum failed"
  # a dynamically linked binary inside the archive is refused (PT_INTERP)
  rel_make_fixture "$OUT" >/dev/null
  mkdir -p "$T/dyn/crew-0.1.0-x86_64-unknown-linux-musl"
  cp /bin/true "$T/dyn/crew-0.1.0-x86_64-unknown-linux-musl/crew"
  : > "$T/dyn/crew-0.1.0-x86_64-unknown-linux-musl/LICENSE"; : > "$T/dyn/crew-0.1.0-x86_64-unknown-linux-musl/THIRD-PARTY-LICENSES.txt"
  rel_archive "$OUT/crew-0.1.0-x86_64-unknown-linux-musl.tar.gz" "$T/dyn" crew-0.1.0-x86_64-unknown-linux-musl 1765000000
  ( cd "$OUT" && sed -i '/tar.gz/d' sha256.sum && sha256sum crew-0.1.0-x86_64-unknown-linux-musl.tar.gz >> sha256.sum )
  python3 -I - "$OUT" <<'PY'
import json, os, sys, hashlib
p = os.path.join(sys.argv[1], 'crew-release.json'); d = json.load(open(p))
for a in d['assets']:
    if a['name'].endswith('.tar.gz'):
        f = os.path.join(sys.argv[1], a['name']); a['size'] = os.path.getsize(f); a['sha256'] = hashlib.sha256(open(f, 'rb').read()).hexdigest()
json.dump(d, open(p, 'w'), indent=2)
PY
  ( cd "$OUT" && sed -i '/crew-release.json/d' sha256.sum && sha256sum crew-release.json >> sha256.sum )
  out=$(rel_verify "$OUT" 0.1.0 2>&1); assert_eq "$?" 1 "dynamic binary"
  assert_contains "$out" "not a statically linked ELF"
}

release_tree_has_the_github_layout() {
  sandbox
  OUT=$T/out; rel_make_fixture "$OUT" >/dev/null
  rel_stage_release_tree "$OUT" 0.1.0 "$T/tree" || die stage
  for dir in download/v0.1.0 latest/download; do
    assert_eq "$(cd "$T/tree/$dir" && ls | tr '\n' ' ')" "crew-0.1.0-x64-setup.exe crew-0.1.0-x86_64-unknown-linux-musl.tar.gz crew-release.json install.ps1 install.sh sha256.sum " "$dir"
  done
  assert_eq "$(cmp "$T/tree/latest/download/sha256.sum" "$OUT/sha256.sum" && echo same)" same "same bytes"
}

verify_refuses_an_installer_without_the_license_files() {
  sandbox; rel_bump 0.2.0 2026-12-20 || die bump
  OUT=$T/out; h_fake_release "$OUT" 0.2.0
  rel_verify "$OUT" 0.2.0 >/dev/null 2>&1 || die "the complete release must verify"
  rm "$OUT/.win-stage/THIRD-PARTY-LICENSES.txt"
  out=$(rel_verify "$OUT" 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"; assert_contains "$out" "built without THIRD-PARTY-LICENSES.txt"
}

macho_info_reads_cpu_and_code_signature() {
  sandbox
  python3 -I - "$T" <<'PY'
import struct, sys
def macho(cpu, sig):
    cmds = struct.pack('<II', 0x1d if sig else 0x32, 16) + b'\0' * 8
    return struct.pack('<IiiIIIII', 0xfeedfacf, cpu, 0, 2, 1, len(cmds), 0, 0) + cmds
open(sys.argv[1] + '/arm-signed', 'wb').write(macho(0x0100000c, True))
open(sys.argv[1] + '/arm-unsigned', 'wb').write(macho(0x0100000c, False))
open(sys.argv[1] + '/x86', 'wb').write(macho(0x01000007, False))
PY
  assert_eq "$(rel_macho_info "$T/arm-signed")" "aarch64 1" signed
  assert_eq "$(rel_macho_info "$T/arm-unsigned")" "aarch64 0" unsigned
  assert_eq "$(rel_macho_info "$T/x86")" "x86_64 0" x86
  assert_eq "$(rel_macho_info /bin/true)" "not-macho 0" elf
}

script_usage_errors_exit_2() {
  sandbox
  for args in "" "--abort" "--resume" "--dry-run" "1.2" "--bogus 1.2.3"; do
    out=$(bash "$root/scripts/release.sh" $args 2>&1); assert_eq "$?" 2 "args [$args]"
    assert_contains "$out" "hint: "
  done
  assert_eq "$(cat "$FAKE_GH_LOG")" "" "gh log"
}

# A release directory the way stages 5 and 6 leave it, but with a fake crew (a script), a fake install.sh and a fake exe.
h_fake_release() { # out version
  local out=$1 v=$2 tmp
  mkdir -p "$out"; : > "$out/.assets.tsv"; : > "$out/.missing.tsv"
  tmp=$(mktemp -d)
  printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$tmp/crew"; echo third > "$tmp/third"
  rel_assemble_cli "$out" "$v" "$REL_CLI_TARGET" "$tmp/crew" "$root" "$tmp/third" 1765000000 || die "assemble_cli"
  printf 'MZ fake setup\n' > "$out/crew-$v-x64-setup.exe"; rel_add_asset "$out" "crew-$v-x64-setup.exe" app windows x86_64 x86_64-pc-windows-gnu
  cat > "$out/install.sh" <<'SH'
#!/bin/sh
version= dir=
while [ $# -gt 0 ]; do case $1 in --version) version=$2; shift ;; --dir) dir=$2; shift ;; esac; shift; done
src=${CREW_RELEASES_URL#file://}/download/v$version
name=crew-$version-x86_64-unknown-linux-musl
tmp=$(mktemp -d); tar -xzf "$src/$name.tar.gz" -C "$tmp" && cp "$tmp/$name/crew" "$dir/crew"; rc=$?; rm -rf "$tmp"; exit $rc
SH
  # crew.exe is a script on purpose: WSL interop only takes PE files, so a shebang script runs the same everywhere
  mkdir -p "$out/.win-stage" && printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$out/.win-stage/crew.exe" && chmod +x "$out/.win-stage/crew.exe"
  cp "$root/LICENSE" "$out/.win-stage/LICENSE" && echo third > "$out/.win-stage/THIRD-PARTY-LICENSES.txt"
  echo '# fake install.ps1' > "$out/install.ps1"
  rel_add_asset "$out" install.sh installer "" "" ""; rel_add_asset "$out" install.ps1 installer "" "" ""
  rel_add_missing "$out" cli macos aarch64 "no macOS SDK on the build machine"
  rel_write_manifest "$out" "$v" abc1234 2026-12-20 9 "https://github.com/o/r/releases/tag/v$v" || die manifest
  rel_write_sums "$out"; rel_changelog_section CHANGELOG.md "$v" > /dev/null; rel_write_notes "$out" "$v" o/r
  rm -rf "$tmp"
}

# release.sh --resume 0.2.0 in a sandbox that holds a bumped repository and a prepared release directory.
h_resume_setup() {
  sandbox; rel_bump 0.2.0 2026-12-20 || die bump
  OUT=$T/target/release-dist/0.2.0; h_fake_release "$OUT" 0.2.0
  before=$(remote_refs)
}

h_expect_nothing_pushed() { # label
  assert_eq "$(remote_refs)" "$before" "$1: remote refs"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "$1: git push log"
  assert_eq "$(cat "$FAKE_GH_LOG")" "auth status
repo view o/r --json visibility -q .visibility" "$1: gh is only asked read-only questions"
}

release_script_gate_refuses_without_a_tty() {
  h_resume_setup
  out=$(setsid -w bash "$root/scripts/release.sh" --resume 0.2.0 </dev/null 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"; assert_contains "$out" "nothing was pushed"
  h_expect_nothing_pushed "no tty"
}

release_script_gate_does_not_read_the_answer_from_stdin() {
  h_resume_setup
  out=$(printf '0.2.0\n0.2.0\n' | setsid -w bash "$root/scripts/release.sh" --resume 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"; assert_contains "$out" "nothing was pushed"
  h_expect_nothing_pushed "right answer on stdin, no tty"
}

release_script_gate_publishes_only_for_the_typed_version() {
  h_resume_setup
  out=$(printf 'nope\n' | script -qefc "bash '$root/scripts/release.sh' --resume 0.2.0" /dev/null 2>&1); rc=$?
  assert_eq "$rc" 1 "wrong answer: exit code"
  h_expect_nothing_pushed "wrong answer"
  out=$(printf '0.2.0\n' | script -qefc "bash '$root/scripts/release.sh' --resume 0.2.0" /dev/null 2>&1); rc=$?
  [ "$rc" -eq 0 ] || die "typed version: exit $rc: $out"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "git push origin main
git push origin v0.2.0" "push order"
  assert_eq "$(sed -n '5,$p' "$FAKE_GH_LOG" | awk '{print $1, $2, $3}')" "release view v0.2.0
release create v0.2.0
release upload v0.2.0
release view v0.2.0
release download v0.2.0
release edit v0.2.0
curl -fsSL https://github.com/o/r/releases/latest/download/sha256.sum" "gh calls after the gate"
}

release_script_gate_ignores_a_piped_answer_when_a_tty_exists() {
  h_resume_setup
  # a terminal exists (script gives one), the right answer arrives on stdin, nothing is typed at the terminal
  out=$(printf 'nope\n' | script -qefc "printf '0.2.0\\n' | bash '$root/scripts/release.sh' --resume 0.2.0" /dev/null 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code: $out"
  h_expect_nothing_pushed "right answer piped, wrong one typed"
}

# The whole run, stages 1 to 8, with a fake make that "builds" into the places make's lock-copy would.
an_interrupt_at_the_gate_keeps_the_local_commit_and_tag() {
  sandbox; head=$(git rev-parse HEAD)
  mkdir -p "$T/install"
  printf '#!/bin/sh\n# fake\n' > "$T/install/install.ps1"
  h_fake_release "$T/donor" 0.0.0 >/dev/null && cp "$T/donor/install.sh" "$T/install/install.sh"
  cat > "$T/bin/make" <<'SH'
#!/bin/sh
v=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
rb=$(bash -c '. "$REL_LIB_SRC"; rel_release_bin_dir')
case "$1" in
  dist-linux)
    mkdir -p "$rb"; printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$rb/crew-x86_64-unknown-linux-musl"; chmod +x "$rb/crew-x86_64-unknown-linux-musl" ;;
  dist-windows)
    mkdir -p "$rb/windows/stage"; printf 'MZ fake setup\n' > "$rb/windows/crew-$v-x64-setup.exe"
    printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$rb/windows/stage/crew.exe"; chmod +x "$rb/windows/stage/crew.exe"
    echo license > "$rb/windows/stage/LICENSE"; echo third > "$rb/windows/stage/THIRD-PARTY-LICENSES.txt" ;;
esac
exit 0
SH
  chmod +x "$T/bin/make"; export REL_LIB_SRC=$root/scripts/release/lib.sh
  cat > "$T/drive.py" <<'PY'
import subprocess, sys, time
# stdout goes through a pipe so the driver knows when the gate prompt is up; stdin and /dev/tty stay the pseudo terminal
p = subprocess.Popen(["bash", sys.argv[1], "0.2.0"], stdout=subprocess.PIPE, text=True)
seen = []
for line in p.stdout:
    seen.append(line)
    if "[8/9] gate" in line:
        break
time.sleep(1)
p.send_signal(2)
seen.append(p.stdout.read())
print("rc=%d" % p.wait())
sys.stdout.write("".join(seen))
PY
  # stdin stays open for a few seconds: at EOF `script` would close the pseudo terminal and the gate would read "cancel"
  out=$(sleep 8 | REL_INSTALL_DIR="$T/install" script -qefc "python3 -I '$T/drive.py' '$root/scripts/release.sh'" /dev/null 2>&1); rc=$?
  case $out in *"[8/9] gate"*) ;; *) die "the run never reached the gate: $out" ;; esac
  case $out in *"rc=-2"* | *"rc=130"*) ;; *) die "the interrupted run did not end: $out" ;; esac
  assert_not_contains "$out" "undid the local commit"
  assert_eq "$(git log -1 --format=%s)" "chore(release): v0.2.0" "the release commit is still HEAD"
  assert_eq "$(git tag -l v0.2.0)" v0.2.0 "the tag is still there"
  assert_eq "$(cat "$FAKE_GIT_LOG")" "" "git push log"
  assert_eq "$("$real_git" --git-dir="$REMOTE" for-each-ref | grep -c tags)" 0 "no tag on the remote"
}

wsl_is_decided_by_the_kernel() {
  sandbox
  kernel=no; grep -qi microsoft /proc/sys/kernel/osrelease 2>/dev/null && kernel=yes
  for env_value in "" unset fake-distro; do
    if [ "$env_value" = unset ]; then got=$(env -u WSL_DISTRO_NAME bash -c ". '$root/scripts/release/lib.sh'; rel_is_wsl && echo yes || echo no")
    else got=$(WSL_DISTRO_NAME=$env_value bash -c ". '$root/scripts/release/lib.sh'; rel_is_wsl && echo yes || echo no"); fi
    assert_eq "$got" "$kernel" "WSL_DISTRO_NAME=[$env_value]"
  done
  assert_not_contains "$(cat "$root/scripts/release.sh" "$root/scripts/release/lib.sh")" 'WSL_DISTRO_NAME:-'
}

# A fake `make` that records what the stages hand to it; $1 is the body for the stage-3 call.
h_fake_make() { # body
  printf '#!/bin/sh\necho "make $*" >> "%s/make.log"\n%s\n' "$T" "$1" > "$T/bin/make"; chmod +x "$T/bin/make"
}

h_dry_run() { # args...; runs release.sh --dry-run 0.2.0 with python resetting the signal dispositions a background job would ignore
  python3 -I - "$root/scripts/release.sh" "$@" <<'PY'
import os, signal, sys
for sig in (signal.SIGINT, signal.SIGHUP, signal.SIGTERM):
    signal.signal(sig, signal.SIG_DFL)
os.execvp("bash", ["bash", sys.argv[1], "--dry-run", "0.2.0"])
PY
}

# check-all must stay "check-release-native plus install-test-win": a check added to one list only would silently stop
# running on the other side, so check-all has to derive from check-release-native.
check_all_is_check_release_native_plus_install_test_win() {
  local all native
  all=$(grep '^check-all:' "$root/Makefile" | sed 's/^check-all:[[:space:]]*//; s/[[:space:]]*#.*$//; s/[[:space:]]*$//')
  native=$(grep '^check-release-native:' "$root/Makefile" | sed 's/^check-release-native:[[:space:]]*//; s/[[:space:]]*#.*$//; s/[[:space:]]*$//')
  assert_eq "$all" "check-release-native install-test-win" "check-all prerequisites must be check-release-native plus install-test-win"
  [ -n "$native" ] || die "check-release-native is missing from the Makefile"
  case " $native " in *" install-test-win "*) die "check-release-native must not include install-test-win" ;; esac
}

make_environment_cannot_change_the_stages() {
  sandbox; head=$(git rev-parse HEAD)
  h_fake_make 'echo "env MAKEFLAGS=[$MAKEFLAGS] MFLAGS=[$MFLAGS] GNUMAKEFLAGS=[$GNUMAKEFLAGS] MAKELEVEL=[$MAKELEVEL] MAKEOVERRIDES=[$MAKEOVERRIDES]" >> "'"$T"'/make.log"; exit 1'
  out=$(MAKEFLAGS=i MFLAGS=i GNUMAKEFLAGS=-i MAKELEVEL=2 MAKEOVERRIDES='CARGO=true' h_dry_run 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code: a failing make is not hidden"
  want=check-release-native; rel_is_wsl && want=check-all
  assert_eq "$(cat "$T/make.log")" "make $want
env MAKEFLAGS=[] MFLAGS=[] GNUMAKEFLAGS=[] MAKELEVEL=[] MAKEOVERRIDES=[]" "what the stage handed to make"
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD"; assert_eq "$(git tag -l)" "" "tags"
}

checks_skip_install_test_win_outside_wsl() {
  sandbox
  printf '#!/bin/sh\necho "make $*" >> "%s/make.log"\nexit 0\n' "$T" > "$T/bin/make"; chmod +x "$T/bin/make"
  rel_is_wsl() { return 0; }
  rel_checks "$T/checks-wsl" >/dev/null 2>&1 || die "WSL checks failed"
  assert_eq "$(cat "$T/make.log")" "make check-all
make i18n-release-check
make win-test" "WSL make targets"
  assert_eq "$(cat "$T/checks-wsl")" "ok: make check-all
ok: make i18n-release-check
ok: make win-test" "WSL checks file"
  assert_not_contains "$(cat "$T/checks-wsl")" "not run (not WSL)"
  : > "$T/make.log"
  rel_is_wsl() { return 1; }
  rel_checks "$T/checks-native" >/dev/null 2>&1 || die "non-WSL checks failed"
  assert_eq "$(cat "$T/make.log")" "make check-release-native
make i18n-release-check" "non-WSL make targets"
  assert_eq "$(cat "$T/checks-native")" "ok: make check-release-native
install-test-win: not run (not WSL)
ok: make i18n-release-check
win-test: not run (not WSL)" "non-WSL checks file"
  # A failing check must not leave an ok line behind.
  printf '#!/bin/sh\nexit 1\n' > "$T/bin/make"
  rel_checks "$T/checks-fail" >/dev/null 2>&1; rc=$?
  assert_eq "$rc" 1 "failing check exit code"
  assert_eq "$(cat "$T/checks-fail")" "" "failing check records nothing"
}

dry_run_summary_records_the_install_test_win_skip() {
  sandbox; head=$(git rev-parse HEAD)
  mkdir -p "$T/install"
  printf '#!/bin/sh\n# fake\n' > "$T/install/install.ps1"
  h_fake_release "$T/donor" 0.0.0 >/dev/null && cp "$T/donor/install.sh" "$T/install/install.sh"
  cat > "$T/bin/make" <<'SH'
#!/bin/sh
echo "make $*" >> "$MAKE_LOG"
v=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
rb=$(bash -c '. "$REL_LIB_SRC"; rel_release_bin_dir')
case "$1" in
  dist-linux)
    mkdir -p "$rb"; printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$rb/crew-x86_64-unknown-linux-musl"; chmod +x "$rb/crew-x86_64-unknown-linux-musl" ;;
  dist-windows)
    mkdir -p "$rb/windows/stage"; printf 'MZ fake setup\n' > "$rb/windows/crew-$v-x64-setup.exe"
    printf '#!/bin/sh\necho "crew %s"\n' "$v" > "$rb/windows/stage/crew.exe"; chmod +x "$rb/windows/stage/crew.exe"
    echo license > "$rb/windows/stage/LICENSE"; echo third > "$rb/windows/stage/THIRD-PARTY-LICENSES.txt" ;;
esac
exit 0
SH
  chmod +x "$T/bin/make"; export REL_LIB_SRC=$root/scripts/release/lib.sh MAKE_LOG=$T/make.log
  out=$(REL_INSTALL_DIR="$T/install" h_dry_run 2>&1); rc=$?
  assert_eq "$rc" 0 "dry run exit code: $out"
  if rel_is_wsl; then
    assert_eq "$(sed -n '1p' "$MAKE_LOG")" "make check-all" "the WSL check target"
    assert_contains "$out" "  ok: make check-all"
    assert_not_contains "$out" "install-test-win: not run (not WSL)"
  else
    assert_eq "$(sed -n '1p' "$MAKE_LOG")" "make check-release-native" "the non-WSL check target"
    assert_not_contains "$(cat "$MAKE_LOG")" "make check-all"
    assert_contains "$out" "  ok: make check-release-native"
    assert_contains "$out" "  install-test-win: not run (not WSL)"
    assert_contains "$out" "  win-test: not run (not WSL)"
  fi
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD after the dry run"
  assert_eq "$(git tag -l)" "" "tags after the dry run"
  assert_eq "$(git status --porcelain)" "" "working tree after the dry run"
}

a_signal_during_the_checks_undoes_the_local_commit_and_tag() {
  sandbox; head=$(git rev-parse HEAD)
  for sig in INT TERM HUP; do
    h_fake_make 'kill -'"$sig"' $PPID; sleep 1; exit 0'
    out=$(h_dry_run 2>&1); rc=$?
    assert_eq "$rc" 130 "exit code for $sig"
    assert_contains "$out" "undid the local commit and tag v0.2.0"
    assert_eq "$(git rev-parse HEAD)" "$head" "HEAD after $sig"; assert_eq "$(git tag -l)" "" "tags after $sig"
    assert_eq "$(git status --porcelain)" "" "working tree after $sig"
  done
}

a_build_that_changes_tracked_files_is_refused() {
  sandbox; head=$(git rev-parse HEAD)
  h_fake_make 'case "$1" in dist-linux) echo regenerated >> web/LICENSES.txt ;; esac; exit 0'
  out=$(h_dry_run 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"; assert_contains "$out" "the build changed tracked files"
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD"
}

preflight_points_at_abort_when_an_earlier_run_left_its_commit() {
  sandbox; rel_bump 0.2.0 2026-12-20 || die bump
  out=$(rel_preflight_git dry 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 1 "exit code"; assert_contains "$out" "scripts/release.sh --abort 0.2.0"
}

abort_refuses_when_origin_cannot_be_read() {
  sandbox; rel_bump 0.2.0 2026-12-20 || die bump
  git remote set-url origin "$T/nowhere.git"; head=$(git rev-parse HEAD)
  out=$(rel_abort 0.2.0 2>&1); rc=$?
  assert_eq "$rc" 3 "exit code"; assert_contains "$out" "cannot read origin"
  assert_eq "$(git rev-parse HEAD)" "$head" "HEAD is kept"; assert_eq "$(git tag -l)" v0.2.0 "tag is kept"
}

# ---- runner --------------------------------------------------------------------------------

# A test that the runner cannot see must not pass silently: the functions in this file, the ones that actually run,
# and the names PLAN §4.41.7 lists have to be the same set.
defined=$(sed -n 's/^\([a-z0-9_]*\)() {.*$/\1/p' "$0" | grep -v -E '^(die|assert_[a-z_]*|sandbox|remote_refs|prepared|h_[a-z_]*)$' | sort)
planned=$(grep -o 'scripts/release-test.sh::[a-z0-9_]*' "$root/docs/PLAN.md" | sed 's/.*:://' | sort -u)
if [ "$defined" != "$planned" ]; then
  echo "release-test: the tests in this file and in docs/PLAN.md §4.41.7 differ:" >&2
  diff <(printf '%s\n' "$defined") <(printf '%s\n' "$planned") | sed 's/^/  /' >&2
  exit 1
fi
ran=0; failed=0
for t in $defined; do
  ran=$((ran + 1))
  if out=$( ( set -u; "$t" ) 2>&1 ); then
    echo "ok   $t${out:+  ($out)}"
  else
    echo "FAIL $t"; printf '%s\n' "$out" | sed 's/^/     | /'; failed=1
  fi
done
want=$(printf '%s\n' "$planned" | wc -l)
[ "$ran" -eq "$want" ] || { echo "release-test: ran $ran tests, PLAN lists $want" >&2; exit 1; }
[ "$failed" -eq 0 ] && echo "release-test: all $ran passed" || { echo "release-test: FAILED" >&2; exit 1; }
