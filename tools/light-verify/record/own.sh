#!/usr/bin/env bash
# The pages that the engine writes itself for a design gate and for a final gate, read in a browser by somebody in another time zone (own.js): what stands
# in the open, what in a fold, what to know before the answer, and the times. Needs node with Playwright; without it the browser part is left out and said so.
# Usage: BF=/path/to/bf record/own.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=../journeys/lib.sh
. "$HERE/../journeys/lib.sh"
journey_begin record-own
make_project
flow_new_intent
write_design_records
bfx decision add --important --what "The table is one file" --why "It is short" --undo "Split it" --redo-cost "An hour" --who "agent builder-7"
expect_exit 0
bfx gate open design --kind design
expect_exit 0
expect_page_builds design
DESIGN=$(find "$WORK/pages" -name preview.html | head -1)
flow_approve_gate design "Yes, this is what I mean. Approved, build it."
flow_verify "U-1 U-2 U-3 U-4"
flow_record
expect_exit 0
bfx check security open --saw "A long input stops the program."
expect_exit 0
FINDING=$("${UTIL[@]}" extract "$LAST_ALL" '\b(S-[0-9a-f]{6})\b') || FINDING=missing
bfx check security aside "$FINDING" --why "Only the owner runs it"
expect_exit 0
bfx check security clean --saw "the parsing of the input"
expect_exit 0
cleanup_register worktree "$VERIFIER_DIR" "the verifier's clean checkout"
bfx gate open final --kind final
expect_exit 0
expect_page_builds final
FINAL=$(find "$WORK/pages" -name preview.html -path '*final*' | head -1)
if node -e 'require("playwright")' 2>/dev/null; then
  node "$HERE/own.js" "$DESIGN" "$FINAL" "$FINDING" "$WORK" >"$WORK/browser.txt" 2>&1
  code=$?
  sed '/^PASS /d' "$WORK/browser.txt"
  PASS_N=$((PASS_N + $(grep -c '^  ok' "$WORK/browser.txt")))
  FAIL_N=$((FAIL_N + $(grep -c '^  FAIL' "$WORK/browser.txt")))
  if [ "$code" -ne 0 ] && ! grep -q '^  FAIL' "$WORK/browser.txt"; then bad "the browser check ran to its end"; fi
else
  say "  note  no Playwright here: the pages were built and not opened"
fi
finish
