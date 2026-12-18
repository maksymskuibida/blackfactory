#!/usr/bin/env bash
# Cold-build measurement (D-233, D-225): clones the engine repository locally under a temporary
# folder at the commit in hand, measures the clone, cold debug and release test builds and a no-op
# rebuild, with the size of the copy and of its build folder, the free disk and the load average
# before and after each step, prints one table and removes the clone. The archives are written
# outside the clone, so they do not count in its size.
#
# Usage: tools/cold-build/run.sh [--dry-run] [--work-dir <.bf/work folder whose volume df reports>]
#   --dry-run  prints the steps and paths without cloning or building.
# Without --work-dir the nearest `.bf/work` folder above the repository is used; the tool stops
# with a message before any build when there is none.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
dry=0
workdir=""
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry=1 ;;
    --work-dir) shift; workdir="${1:?--work-dir needs a folder}" ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

if [ -z "$workdir" ]; then
  d="$root"
  while [ "$d" != "/" ]; do
    if [ -d "$d/.bf/work" ]; then workdir="$d/.bf/work"; break; fi
    d="$(dirname "$d")"
  done
fi
if [ -z "$workdir" ] || [ ! -d "$workdir" ]; then
  echo "cold-build: no work folder found (searched from $root upward, or the --work-dir given is not a folder); pass --work-dir <folder>" >&2
  exit 2
fi

commit="$(git -C "$root" rev-parse HEAD)"
tmp_base="${TMPDIR:-/tmp}"
tmp_base="${tmp_base%/}"
out="$tmp_base/cold-build.$$"
clone="$out/clone"
pinned="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$root/rust-toolchain.toml" | head -1)"

load() { uptime | sed 's/.*load averages*: *//'; }

if [ "$dry" = 1 ]; then
  echo "cold-build dry run"
  echo "commit: $commit"
  echo "source: $root"
  echo "clone: $clone"
  echo "archives: $out (outside the clone)"
  echo "work-dir volume: $workdir"
  echo "pinned toolchain: ${pinned:-unknown}"
  echo "toolchain in use: $(cd "$root" && rustc --version 2>/dev/null || echo unknown)"
  echo "load now: $(load)"
  echo "step clone: git clone --local $root $clone"
  echo "step debug-build: cargo nextest archive --archive-file $out/debug.tar.zst (cold)"
  echo "step release-build: cargo nextest archive --release --archive-file $out/release.tar.zst (cold)"
  echo "step noop-rebuild: cargo nextest archive --archive-file $out/debug.tar.zst"
  echo "measure: /usr/bin/time -l per step (clone included); du -sk of $clone and of its target/debug or target/release; df -k $workdir; load before and after each step"
  echo "cleanup: rm -rf $out"
  exit 0
fi

mkdir -p "$out"
trap 'rm -rf "$out"' EXIT
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

rows=()
# measure <name> <build folder under the clone or -> <command...>
measure() {
  local name="$1" folder="$2"; shift 2
  local before after log real build
  before="$(load)"
  log="$out/$name.time"
  /usr/bin/time -l "$@" >"$log.out" 2>"$log" || { cat "$log" >&2; echo "step $name failed" >&2; exit 1; }
  after="$(load)"
  real="$(awk '/ real /{print $1}' "$log" | head -1)"
  build="-"
  if [ "$folder" != "-" ] && [ -d "$clone/$folder" ]; then build="$(du -sk "$clone/$folder" | cut -f1) KB"; fi
  rows+=("$name|${real:-?}s|$(du -sk "$clone" | cut -f1) KB|$build|$(df -k "$workdir" | awk 'NR==2{print $4}') KB|$before|$after")
}

start_load="$(load)"
measure clone - git clone --local --quiet "$root" "$clone"
git -C "$clone" checkout --quiet "$commit"
toolchain="$(cd "$clone" && rustc --version)"
cargo_v="$(cd "$clone" && cargo --version)"
cd "$clone"
measure debug-build target/debug cargo nextest archive --archive-file "$out/debug.tar.zst"
measure release-build target/release cargo nextest archive --release --archive-file "$out/release.tar.zst"
measure noop-rebuild target/debug cargo nextest archive --archive-file "$out/debug.tar.zst"

echo "commit: $commit"
echo "toolchain: $toolchain ($cargo_v), pinned: ${pinned:-unknown}"
echo "load at start: $start_load"
{
  echo "step|real|copy size|build folder|free disk|load before|load after"
  printf '%s\n' "${rows[@]}"
} | column -t -s '|'
