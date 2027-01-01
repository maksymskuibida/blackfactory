#!/usr/bin/env bash
# Claude edits a promise.
# A reworded promise is a fix, a changed meaning is a change, strict mode makes every edit a change, and
# loosening the judge needs the human's word.
# Usage: BF=/path/to/bf ./j4-edit-a-promise.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j4-edit-a-promise
make_project
flow_new_intent
flow_design_approved

U2_ORIGINAL=$(promise_text U-2)
U3_ORIGINAL=$(promise_text U-3)

step "a reworded promise needs a verdict before a gate opens"
edit_promise U-4 "The option --list prints each supported unit on a line of its own."
bfx gate open prototype --kind look
expect_refused
expect_out 'U-4'
bfx verify start
expect_refused
expect_out 'U-4'

flow_verdict "U-4:fix"
expect_out 'On a line of its own|on a line of its own'
flow_verdict_give_by_asker
expect_refused
# A refused try uses up the token, so the judge that did not ask gets a new one.
flow_verdict "U-4:fix"
step "the judge's file in the shape that its installed role file describes is taken"
# The role file: one line for each edit, no heading and no fingerprints.
expect_file_has "$PROJECT/.claude/agents/judge.md" '- ID \| fix' "the role file shows the shape of a line"
printf -- '- U-4 | fix | The same promise in other words.\n' >"$VERDICT_FILE"
flow_verdict_give
expect_exit 0

step "a fix goes through and is not put in front of the human"
bfx gate open prototype --kind look
expect_exit 0
bfx next
expect_ran
expect_no_out 'U-4'

step "a changed meaning is a change: it is open, and it blocks nothing but the final gate"
edit_promise U-2 "A unit that is not in the table is refused with exit code 1 and a message on stderr that names the unit."
flow_verdict "U-2:change"
flow_verdict_give
expect_exit 0
bfx next
expect_out 'U-2'
bfx gate open prototype2 --kind look
expect_exit 0
bfx gate open final --kind final
expect_refused

step "whoever filed the change says how to take it back and what a redo costs, and the gate page shows it"
bfx change file U-2 --undo "Put exit code 2 back in the text" --redo-cost "Five minutes"
expect_exit 0
bfx gate open prototype2 --kind look
expect_exit 0
CHANGE_PAGE=$(gate_data prototype2) || CHANGE_PAGE=""
expect_file_has "$CHANGE_PAGE" 'Put exit code 2 back in the text' "the gate page says how to take the change back"
expect_file_has "$CHANGE_PAGE" 'Five minutes' "the gate page says what a redo costs"

step "yes, except one: a yes that comes with a change is a no to the whole page"
bfx gate open design --kind design
expect_exit 0
bfx page set gate-design https://example.invalid/pages/design-2
human_says "Yes, approved, except U-2."
bfx gate approve design --except U-2 --quote "$LAST_HUMAN"
expect_refused
expect_four_parts
expect_out 'read as that: "except U-2"'
expect_out 'recorded as a no to the page'
bfx gate list
expect_out 'design.*(asked for a change|not approved)'
bfx next
expect_out 'U-2'
bfx gate open final --kind final
expect_refused
expect_out 'U-2'

step "Redo: taking the edit back leaves no difference"
edit_promise U-2 "$U2_ORIGINAL"
bfx next
expect_no_out 'U-2'

step "strict mode: every edit of a promise is a change at once, with no judge"
bfx judge mode strict
expect_exit 0
edit_promise U-3 "Units of different kinds, for example km and kg, are refused with exit code 2."
bfx gate open prototype3 --kind look
expect_exit 0
bfx next
expect_out 'U-3'
edit_promise U-3 "$U3_ORIGINAL"
bfx next
expect_no_out 'U-3'

step "making the judge less strict needs the human's word"
bfx judge mode normal
expect_refused
other_says verify-other-session "Set the judge back to normal."
bfx judge mode normal --quote "Set the judge back to normal."
expect_refused
human_says "Set the judge back to normal, please."
# FLAG: loosening may instead be an act of `word` (for example `word --quote WORDS --judge normal`).
bfx judge mode normal --quote "$LAST_HUMAN"
expect_exit 0

step "a verdict holds for one pair of texts: a further edit needs a new verdict"
edit_promise U-1 "Converting 10 km to miles prints 6.214, rounded to three decimals, and nothing else."
flow_verdict "U-1:fix"
flow_verdict_give
expect_exit 0
bfx gate open prototype4 --kind look
expect_exit 0
edit_promise U-1 "Converting 10 km to miles prints only 6.214, rounded to three decimals."
bfx gate open prototype5 --kind look
expect_refused
expect_out 'U-1'

finish
