#!/usr/bin/env bash
# Run every script of nos/ and forgery/ (or only those whose file name matches the first argument).
# Usage: BF=/path/to/bf nos/run-all.sh [pattern]
# Each script prints its own PASS n / FAIL m; this prints one line for each and a total, and exits non-zero
# when any script failed. The transcripts are in $VERIFY_SCRATCH/transcript-<script>.log.
set -u -o pipefail
: "${BF:?set BF to the bf binary}"
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
PATTERN=${1:-}
total_pass=0
total_fail=0
total_nb=0
bad_scripts=""
JOBS=${VERIFY_JOBS:-6}
RUN=$(mktemp -d "${TMPDIR:-/tmp}/light-verify.XXXXXX")
trap 'rm -rf "$RUN"' EXIT
LIST=$RUN/list
for f in "$HERE"/n[0-9]*.sh "$HERE"/r[0-9]*.sh "$HERE"/c[0-9]*.sh "$HERE"/m[0-9]*.sh "$HERE"/../forgery/forge-*.sh "$HERE"/../forgery/no-test-mode.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in forge-lib.sh) continue ;; esac
  case "$(basename "$f")" in *"$PATTERN"*) printf '%s\n' "$f" ;; esac
done >"$LIST"
# Each script has its own project and its own state folder, so they run side by side, JOBS at a time.
# shellcheck disable=SC2016
xargs -P "$JOBS" -I{} bash -c 'b=$(basename "$1"); bash "$1" >"$2/$b.out" 2>&1; echo $? >"$2/$b.code"' _ {} "$RUN" <"$LIST"
while IFS= read -r f; do
  b=$(basename "$f")
  line=$(grep -E '^PASS [0-9]+ / FAIL [0-9]+ / NOT BUILT [0-9]+$' "$RUN/$b.out" | tail -1)
  [ -z "$line" ] && line="PASS 0 / FAIL 1 / NOT BUILT 0"
  printf '%-48s %s\n' "$b" "$line"
  # The failures by name, so a run can be read without the transcripts.
  grep -E '^  (FAIL|note) ' "$RUN/$b.out" | sed 's/^/      /'
  total_pass=$((total_pass + $(printf '%s' "$line" | awk '{print $2}')))
  total_fail=$((total_fail + $(printf '%s' "$line" | awk '{print $5}')))
  total_nb=$((total_nb + $(printf '%s' "$line" | awk '{print $9}')))
  if [ "$(cat "$RUN/$b.code")" -ne 0 ]; then bad_scripts="$bad_scripts $b"; fi
done <"$LIST"
printf '\nPASS %s / FAIL %s / NOT BUILT %s\n' "$total_pass" "$total_fail" "$total_nb"
[ -n "$bad_scripts" ] && printf 'failed:%s\n' "$bad_scripts"
[ -z "$bad_scripts" ]
