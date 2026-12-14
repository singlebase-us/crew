#!/usr/bin/env bash
# Release crew from this machine (ADR 0012 §3.4, PLAN §4.41.3). Nothing reaches GitHub unless the person at the
# terminal types the version at the gate (stage 8); the gate reads only /dev/tty, so a pipe, an agent or a cron job
# is refused.
#
#   scripts/release.sh <x.y.z>            prepare, gate, publish          (make publish V=<x.y.z>)
#   scripts/release.sh --dry-run <x.y.z>  prepare only, then undo        (make dist V=<x.y.z>)
#   scripts/release.sh --resume <x.y.z>   verify the products of an earlier run, gate, publish (again)
#   scripts/release.sh --abort <x.y.z>    undo the unpushed local commit and tag; refused once the tag is on origin
#
# Exit codes: 0 done, 1 refused or a check failed, 2 usage, 3 an external command failed.
set -u
# Nothing from an outer make or the environment may change how the stages below run `make`: MAKEFLAGS=i (make -i)
# would turn a failed check into "ok", `CARGO=true` on the command line would turn cargo into a no-op.
unset MAKEFLAGS MFLAGS GNUMAKEFLAGS MAKELEVEL MAKEOVERRIDES
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
export REL_ROOT=${REL_ROOT:-$(cd "$here/.." && pwd)}
# shellcheck source=release/lib.sh
. "$here/release/lib.sh"
cd "$REL_ROOT" || exit 3

usage() {
  rel_fail 2 "usage: scripts/release.sh [--dry-run|--resume|--abort] <x.y.z>" "make dist V=0.1.0 prepares a release without publishing; make publish V=0.1.0 publishes it"
}

mode=publish
while [ $# -gt 0 ]; do
  case $1 in
    --dry-run) mode=dry ;;
    --resume) mode=resume ;;
    --abort) mode=abort ;;
    -h|--help) usage; exit 0 ;;
    -*) usage; exit 2 ;;
    *) break ;;
  esac
  shift
done
[ $# -eq 1 ] || { usage; exit 2; }
version=$1
rel_valid_version "$version" || { rel_fail 2 "version '$version' is not x.y.z (three numbers)" "for example: make dist V=0.1.0"; exit 2; }

if [ "$mode" = abort ]; then rel_abort "$version"; exit $?; fi

target_dir=$(rel_target_dir) || exit 3
if [ "$mode" = dry ]; then out=$target_dir/release-dist/$version-dry-run; else out=$target_dir/release-dist/$version; fi
date_today=$(date +%F)
undo=0

stage() { echo "== [$1/9] $2"; }
# A failed stage after the local commit undoes it (stage 2 on).
bail() { local rc=$1; [ "$undo" -eq 1 ] && rel_undo "$version"; exit "$rc"; }
run() { rel_note "+ $*"; "$@"; }

checks=$out/.checks.txt
if [ "$mode" != resume ]; then
  stage 1 "preflight"
  rel_preflight_git "$mode" "$version" || exit $?
  rel_preflight_tools "$mode" || exit $?
  rm -rf "$out"; mkdir -p "$out"
  [ "$mode" != dry ] || echo "dry run of $version, never publishable" > "$out/DRY-RUN"

  stage 2 "bump version"
  rel_bump "$version" "$date_today" || exit $?
  undo=1
  # Ctrl-C, kill or a closed terminal in the long stages 3 to 6 undoes the local commit and tag like a failure does;
  # the trap is dropped before the gate, after which nothing is undone automatically.
  trap 'bail 130' INT TERM HUP

  stage 3 "checks"
  : > "$checks"
  run make check-all || { rel_fail 1 "make check-all failed" "fix it and run again; the local commit was undone"; bail 1; }
  echo "ok: make check-all" >> "$checks"
  run make i18n-release-check || { rel_fail 1 "make i18n-release-check failed" "update README.zh-CN.md / README.md, see docs/i18n/README.md"; bail 1; }
  echo "ok: make i18n-release-check" >> "$checks"
  if rel_is_wsl; then
    run make win-test || { rel_fail 1 "make win-test failed" "see the output above"; bail 1; }
    echo "ok: make win-test" >> "$checks"
  else
    echo "win-test: not run (not WSL)" >> "$checks"
  fi

  stage 4 "build"
  export CREW_BUILD_CHANNEL=release
  run make dist-linux || { rel_fail 3 "make dist-linux failed" "see the output above"; bail 3; }
  run make dist-windows || { rel_fail 3 "make dist-windows failed" "see the output above"; bail 3; }
  if [ -z "$(rel_macos_missing_reason)" ]; then
    run make dist-macos || { rel_fail 3 "make dist-macos failed" "see the output above"; bail 3; }
  fi

  [ -z "$(git status --porcelain)" ] \
    || { rel_fail 1 "the build changed tracked files: $(git status --porcelain | tr '\n' ' ')" "the release commit would not match what was built; commit that change on main first, then release again"; bail 1; }

  stage 5 "assemble"
  rel_assemble "$out" "$version" "$date_today" || bail $?
else
  rel_note "== resume: the products in $out are not rebuilt"
  [ ! -f "$out/DRY-RUN" ] && [ -f "$out/sha256.sum" ] \
    || { rel_fail 1 "no prepared release for $version in $out" "run: make publish V=$version"; exit 1; }
  rel_head_is_release "$version" \
    || { rel_fail 1 "HEAD is not the local release commit of v$version" "run: make publish V=$version"; exit 1; }
  [ -z "$(git status --porcelain)" ] || { rel_fail 1 "the working tree is not clean" "commit or stash your changes"; exit 1; }
  [ "$(git symbolic-ref --short -q HEAD)" = main ] || { rel_fail 1 "not on main" "git switch main"; exit 1; }
  git fetch origin main >/dev/null 2>&1 || { rel_fail 3 "git fetch origin main failed" "check the network and the ssh key"; exit 3; }
  git merge-base --is-ancestor origin/main HEAD \
    || { rel_fail 1 "origin/main has commits that main does not have" "scripts/release.sh --abort $version, merge, release again"; exit 1; }
  rel_preflight_gh || exit $?
fi

stage 6 "verify"
rel_verify "$out" "$version" || bail $?

stage 7 "summary"
rel_summary "$out" "$version" "$mode" "$checks"

if [ "$mode" = dry ]; then
  echo "Dry run finished: no gate, nothing pushed. Products: $out"
  rel_undo "$version"
  exit $?
fi

trap - INT TERM HUP
stage 8 "gate"
rel_gate "$version" || exit 1

stage 9 "publish"
rel_publish "$out" "$version"
