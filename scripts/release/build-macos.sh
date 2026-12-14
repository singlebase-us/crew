#!/usr/bin/env bash
# make dist-macos: build the macOS CLI for both architectures with zig + cargo-zigbuild (ADR 0012 §2.4, appendix B).
# Needs a macOS SDK (SDKROOT), which the user did not provide for this round: without it this prints MISSING lines
# and exits 0, and scripts/release.sh records the same reason in the manifest and the release notes.
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$here/lib.sh"
cd "$REL_ROOT" || exit 3

reason=$(rel_macos_missing_reason)
if [ -n "$reason" ]; then
  for t in "${REL_MAC_TARGETS[@]}"; do
    printf 'MISSING: macOS %s CLI — %s\n' "${t%%-*}" "$reason"
  done
  exit 0
fi
# Runs inside make's build lock: copy the outputs out before the lock is released (rel_release_bin_dir).
target=$(rel_target_dir) && rb=$(rel_release_bin_dir) && mkdir -p "$rb" || exit 3
for t in "${REL_MAC_TARGETS[@]}"; do
  CREW_BUILD_CHANNEL=release ${CARGO:-cargo} zigbuild --release --locked --target "$t" -p crew-rs --bin crew || exit 3
  cp "$target/$t/release/crew" "$rb/.crew-$t.tmp" && mv -f "$rb/.crew-$t.tmp" "$rb/crew-$t" || exit 3
done
