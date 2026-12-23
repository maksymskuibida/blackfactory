#!/usr/bin/env bash
# Builds one engine for the comparisons: `bf` and the helper `compare_probe` of a test build, and `bf-release`.
# Usage: build.sh COMMIT FOLDER     the engine of a commit; `.` stands for the working copy as it is
# The programs are put into FOLDER. The commit is checked out into a folder that is removed at the end.
set -euo pipefail
[ $# -eq 2 ] || { sed -n '2,4p' "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
source=$here
if [ "$1" != . ]; then
  source=$(mktemp -d "${TMPDIR:-/tmp}/bf-compare-source.XXXXXX")/tree
  git -C "$here" worktree add -q --detach "$source" "$1"
  trap 'git -C "$here" worktree remove --force "$source"; rmdir "$(dirname "$source")"' EXIT
fi
# An engine from before these scripts lacks the helper, which needs nothing but what the engine shows to its tests.
probe=crates/bf/examples/compare_probe.rs
[ -f "$source/$probe" ] || { mkdir -p "$source/$(dirname "$probe")"; cp "$here/$probe" "$source/$probe"; }
target=${CARGO_TARGET_DIR:-$here/target/compare}
cd "$source"
# Two builds at once, each with half of the jobs. Each has its own folder, or one would wait for the other.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
# The same code as a release, compiled quicker: what is compared is what it does, not how fast.
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
CARGO_TARGET_DIR=$target/plain cargo build --release --locked -p bf --bin bf &
plain=$!
CARGO_TARGET_DIR=$target cargo build --release --locked -p bf --features test_seam --bin bf --example compare_probe
wait "$plain"
put() {
  # Copied under a new name and then moved, because a program that runs cannot be written over.
  cp "$1" "$out/$2.new"
  mv "$out/$2.new" "$out/$2"
}
put "$target/plain/release/bf" bf-release
put "$target/release/bf" bf
put "$target/release/examples/compare_probe" compare_probe
"$out/bf" --version
