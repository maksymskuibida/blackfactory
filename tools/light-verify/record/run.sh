#!/usr/bin/env bash
# The verification of record: every script, one after the other, with one line for each and everything kept in one folder.
# Usage: BF=/path/to/bf record/run.sh DIR
# BF is a plain engine named `bf`, built with `cargo build -p bf --bin bf`. DIR must not exist yet. It takes a few minutes, and two to five more
# the first time, for the released engines that versions-meet.py builds.
# VERIFY_BROWSER=/path/to/chrome opens the pages in that browser, where the one of Playwright is not installed.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
DIR=${1:?name a folder that does not exist yet}
: "${BF:?set BF to the bf binary}"
[ ! -e "$DIR" ] || { echo "$DIR is there already" >&2; exit 2; }
mkdir -p "$DIR"
DIR=$(cd "$DIR" && pwd)
bad=0
seam=$("$BF" --version --json | tr -d ' \n' | grep -c '"test_seam":false' || true)
{
  echo "commit of these scripts: $(git -C "$HERE" rev-parse HEAD)"
  echo "engine: $("$BF" --version --json | tr -d '\n')"
  echo "sha256 of the engine: $(sha256sum "$BF" 2>/dev/null || shasum -a 256 "$BF")"
  echo "machine: $(uname -sm), started $(date -u '+%Y-%m-%d %H:%M UTC')"
} | sed "s|$BF|bf|" | tee "$DIR/summary.txt"
if [ "$seam" -ne 1 ]; then echo "this is not a plain engine: it has the test seam" | tee -a "$DIR/summary.txt"; exit 2; fi
# Without a browser the scripts of the pages check nothing, and each of them alone ends well. The record does not.
if ! node -e 'require("playwright")' 2>/dev/null; then
  echo "no Playwright here: no page was opened, so this run cannot pass" | tee -a "$DIR/summary.txt"
  bad=1
fi
if [ -n "${VERIFY_BROWSER:-}" ]; then export NODE_OPTIONS="--require=\"$HERE/record/browser.js\""; fi
part() { # NAME COMMAND...
  local name=$1 line
  shift
  mkdir -p "$DIR/$name"
  VERIFY_SCRATCH=$DIR/$name "$@" >"$DIR/$name.txt" 2>&1
  local code=$?
  line=$(grep -E '^PASS [0-9]+ / FAIL [0-9]+' "$DIR/$name.txt" | tail -1)
  printf '%-14s exit %s  %s\n' "$name" "$code" "${line:-(no result line)}" | tee -a "$DIR/summary.txt"
  if [ "$code" -ne 0 ]; then
    bad=1
    grep -E '^ *(FAIL|n/b) ' "$DIR/$name.txt" | head -20 | sed 's/^/    /' | tee -a "$DIR/summary.txt"
  fi
}
part journeys "$HERE/journeys/run-all.sh"
part noes "$HERE/nos/run-all.sh"
part page "$HERE/record/page.sh"
part own "$HERE/record/own.sh"
part article "$HERE/record/article.sh"
part unread "$HERE/record/unread.sh"
part compare "$HERE/record/compare.sh"
part versions "$HERE/record/versions.sh"
part versions-engine "$HERE/record/versions-engine.sh"
part answers "$HERE/record/answers.sh"
part example "$HERE/record/example.sh"
part lines "$HERE/record/lines.sh"
part press "$HERE/record/press.sh"
part versions-meet "$HERE/record/versions-meet.py"
part old-hooks "$HERE/harness/old-hooks-check.sh"
part coverage-tool python3 -I "$HERE/rehearsal/selftest.py"
P=$(find "$DIR/journeys" -maxdepth 1 -name 'j1-new-intent.*' -type d | head -1)
if [ -n "$P" ]; then
  echo "speed, on the project of j1:" | tee -a "$DIR/summary.txt"
  (cd "$P/project" && BF_STATE_HOME=$P/state "$BF" doctor --perf 2>&1 | grep ' ms' | sed 's/^/    /') | tee -a "$DIR/summary.txt"
fi
grep -E '^(j[0-9]|tool|human|ordinary|other)[a-z0-9-]*: PASS' "$DIR/journeys.txt" | sed 's/^/    /' >>"$DIR/summary.txt"
echo "ended $(date -u '+%H:%M UTC'), $([ "$bad" -eq 0 ] && echo 'nothing failed' || echo 'something FAILED')" | tee -a "$DIR/summary.txt"
exit "$bad"
