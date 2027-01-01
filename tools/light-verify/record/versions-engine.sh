#!/usr/bin/env bash
# Four versions of a design through a real gate, the second approved: the engine writes the page data and keeps what stood on each article, and a browser
# looks whether anything that came after the yes reads as approved (the first part of versions.js). Needs node with Playwright.
# Usage: BF=/path/to/bf record/versions-engine.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=../journeys/lib.sh
. "$HERE/../journeys/lib.sh"
journey_begin record-versions
make_project
flow_new_intent
find_records
TOOL=$(find "$PROJECT/.claude" -name article.py | head -1)
for n in 1 2 3 4; do
  step "version $n"
  python3 -I "$HERE/versions.py" "$TOOL" "$WORK" "$n" "$RECORDS/design.md"
  if [ "$n" -gt 2 ]; then
    flow_verdict "P-2:change"
    flow_verdict_give
    expect_exit 0
  fi
  bfx gate open bookings --kind design
  expect_exit 0
  exec_plain "(page)" "$WORK" python3 -I "$TOOL" "$WORK/article.html" "$DATA/gate-bookings.json" --name page --out "$WORK/blocks/v$n"
  expect_exit 0
  bfx page set gate-bookings https://example.invalid/pages/bookings --built "$WORK/blocks/v$n/page"
  expect_exit 0
  if [ "$n" -eq 2 ]; then
    human_says "Yes, this is what I mean. Approved, build it."
    bfx gate approve bookings --quote "$LAST_HUMAN"
    expect_exit 0
  fi
done
if node -e 'require("playwright")' 2>/dev/null; then
  node "$HERE/versions.js" "$WORK" engine >"$WORK/browser.txt" 2>&1
  code=$?
  sed '/^PASS /d' "$WORK/browser.txt"
  PASS_N=$((PASS_N + $(grep -c '^  ok' "$WORK/browser.txt")))
  FAIL_N=$((FAIL_N + $(grep -c '^  FAIL' "$WORK/browser.txt")))
  if [ "$code" -ne 0 ] && ! grep -q '^  FAIL' "$WORK/browser.txt"; then bad "the browser check ran to its end"; fi
else
  say "  note  no Playwright here: the pages were built and not opened"
fi
finish
