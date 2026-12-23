#!/usr/bin/env bash
# Run the fixture's own tests, then all six journeys, and print the totals.
# Usage: BF=/path/to/bf ./run-all.sh        run everything
#        ./run-all.sh --flags               list every guessed spelling, with its file and line
# Exit code: 0 only when every journey ran and no check failed.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)

if [ "${1:-}" = "--flags" ]; then
  grep -n '# FLAG:' "$HERE"/*.sh "$HERE"/*.py | sed "s|$HERE/||"
  exit 0
fi

: "${BF:?set BF to the bf binary}"
VERIFY_SCRATCH=${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}
export BF VERIFY_SCRATCH
mkdir -p "$VERIFY_SCRATCH"

echo "== the fixture program's own tests"
if (cd "$HERE/fixture" && PYTHONDONTWRITEBYTECODE=1 python3 -I -m unittest discover -s tests -t .); then
  echo "fixture tests: ok"
else
  echo "fixture tests: FAILED"
  exit 1
fi

total_pass=0
total_fail=0
total_nb=0
broken=0
summary_lines=""
JOURNEYS="j1-new-intent j2-away j3-change-of-mind j4-edit-a-promise j5-verification-fails j6-small-ask tool-hooks human-word ordinary-commands old-run other-machine"
# Each journey has its own project and its own state folder, so they run side by side.
RUN=$(mktemp -d "$VERIFY_SCRATCH/console.XXXXXX")
for j in $JOURNEYS; do
  bash "$HERE/$j.sh" >"$RUN/$j.log" 2>&1 &
done
wait
for j in $JOURNEYS; do
  echo ""
  echo "######## $j"
  cat "$RUN/$j.log"
  line=$(grep -E '^PASS [0-9]+ / FAIL [0-9]+ / NOT BUILT [0-9]+$' "$RUN/$j.log" | tail -1)
  if [ -z "$line" ]; then
    broken=$((broken + 1))
    summary_lines="$summary_lines$j: no result line (the script stopped early)
"
    continue
  fi
  p=$(printf '%s' "$line" | awk '{print $2}')
  f=$(printf '%s' "$line" | awk '{print $5}')
  n=$(printf '%s' "$line" | awk '{print $9}')
  total_pass=$((total_pass + p))
  total_fail=$((total_fail + f))
  total_nb=$((total_nb + n))
  summary_lines="$summary_lines$j: $line
"
done

echo ""
echo "======== totals"
printf '%s' "$summary_lines"
echo "PASS $total_pass / FAIL $total_fail / NOT BUILT $total_nb / DID NOT FINISH $broken"
if [ "$total_fail" -eq 0 ] && [ "$total_nb" -eq 0 ] && [ "$broken" -eq 0 ]; then exit 0; else exit 1; fi
