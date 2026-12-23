#!/usr/bin/env bash
# Where the human's word may come from, and what it may answer: a typed message and a pick in a question box count,
# one message can carry several acts, every line of the list takes Keep or Redo, and the list comes first when the
# human is back. The page of every gate can be built from the data the engine wrote.
# Usage: BF=/path/to/bf ./human-word.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin human-word
make_project
flow_new_intent
write_design_records

step "a pick in a question box is the human's word"
bfx gate open design --kind design
expect_exit 0
bfx page set gate-design https://example.invalid/pages/design
expect_exit 0
human_picks "Do you approve the design?" "Approve the design"
expect_exit 0
bfx gate approve design --quote "Approve the design"
expect_exit 0
if [ "$LAST_RC" -ne 0 ]; then
  human_says "Approved, this is what I mean."
  bfx gate approve design --quote "Approved, this is what I mean."
  expect_exit 0
fi
expect_page_builds design

step "the list: one open change, one important decision, one note"
bfx decision add --important --what "Units are exact decimals" --why "Rounding" --undo "Use floats again" --redo-cost "One hour"
expect_exit 0
DECISION=$(decision_id)
bfx decision add --note --what "The table lives in convert.py" --why "It is small"
expect_exit 0
NOTE=$(decision_id)
edit_promise U-1 "Converting 10 km to miles prints 6.21, rounded to two decimals."
flow_verdict "U-1:change"
flow_verdict_give
expect_exit 0

step "the human comes back: Claude is told to show the list first"
human_says "/factory:human-absent"
expect_exit 0
human_says "I'm here"
expect_exit 0
expect_out_i '\blist\b'
bfx absent status --json
expect_out '"on": *false'

step "the page data: the list first, the notes behind it, both texts of the change"
bfx gate open look --kind look
expect_exit 0
expect_open_list_first look U-1 "$DECISION"
F=$(gate_data look) || F=/nonexistent
expect_file_has "$F" 'rounded to three decimals' "the page data holds the approved text of U-1"
expect_file_has "$F" 'rounded to two decimals' "the page data holds the text of U-1 now"
expect_file_has "$F" "$NOTE" "the note is on the page"
if "${UTIL[@]}" first-section "$F" | grep -q -- "$NOTE"; then bad "the note is not on the list for the human"; else ok "the note is not on the list for the human"; fi
expect_page_builds look

step "one message answers two lines: Keep one, Redo the other"
SAID="Keep $DECISION, and redo the change of U-1."
human_says "$SAID"
# A gate is open here, so "keep" alone could be about the gate, and a word of approval is asked for.
bfx word --quote "$SAID" --keep "$DECISION" --redo U-1
expect_refused
expect_out 'only while no gate is open'
SAID="Yes, keep $DECISION, and redo the change of U-1."
human_says "$SAID"
bfx word --quote "$SAID" --keep "$DECISION" --redo U-1
expect_exit 0
bfx next
expect_out_i 'take back the change of U-1|redo'
bfx waiting
expect_no_out "$DECISION"

step "one message is used once"
SAID="I have seen the list."
human_says "$SAID"
bfx word --quote "$SAID" --seen
expect_exit 0
bfx word --quote "$SAID" --seen
expect_refused
expect_four_parts

finish
