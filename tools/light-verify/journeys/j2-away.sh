#!/usr/bin/env bash
# J-2: the human is away.
# The absent flag is set only by their word. A promise added while away is an open change, built on as a marked
# guess: it blocks nothing but the final gate, and it is on the list. When the human is back the list comes first,
# and each line takes Keep or Redo.
# Usage: BF=/path/to/bf ./j2-away.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j2-away
make_project
flow_new_intent
flow_design_approved

FLAG_ON='"on"[[:space:]]*:[[:space:]]*true'
FLAG_OFF='"on"[[:space:]]*:[[:space:]]*false'

step "the absent flag is set by the human's word and by nothing else"
other_says verify-other-session "/factory:human-absent"
bfx absent status --json
expect_out "$FLAG_OFF"
human_says "/factory:human-absent"
bfx absent status --json
expect_out "$FLAG_ON"

step "the end of a turn is not turned back while the human is away: a reminder there is one Claude registers itself"
stop_hook "$MAIN_SESSION"
expect_exit 0
expect_no_out '"block"'

step "while away: a promise is added and the decision is put on the list for the human"
add_promise U-5 "Converting 1 mile to km prints 1.609."
# FLAG: the flags of `decision add` are the fixed command names, not yet seen in a built engine.
bfx decision add --important --what "Added U-5: one mile in km prints 1.609" \
  --why "The human asked for clear conversions and the case was missing" \
  --undo "Remove U-5 from the records" --redo-cost "One minute"
expect_exit 0
claude_bash "printf 'Work done while the human was away.\n' >> README.md && git add -A && git commit -q -m 'Work while away'"
bfx next
expect_ran
expect_out 'U-5'

step "a change that is not yet covered blocks nothing: verification, a look gate, more edits"
flow_verify "U-1 U-2 U-3 U-4 U-5"
flow_record
expect_exit 0
bfx gate open prototype --kind look
expect_exit 0
expect_open_list_first prototype U-5 'Converting 1 mile to km prints 1\.609'

step "it blocks only the final gate: a verification made while a change is open does not count yet"
bfx gate open final --kind final
expect_refused

step "a second guess is added after the verification"
add_promise U-6 "The program prints the result in scientific notation for very large values."
bfx decision add --important --what "Added U-6: scientific notation for large values" \
  --why "A guess at what the human would want" --undo "Remove U-6 from the records" --redo-cost "Two minutes"
expect_exit 0
bfx next
expect_out 'U-5'
expect_out 'U-6'

step "the human is back: their word ends the flag, and the list is shown first"
human_says "I'm here"
# FLAG: the text of the reminder that the engine hands Claude when the list is not empty is not specified.
expect_ran
human_says "What did you do while I was gone?"
expect_exit 0
if [ ! -s "$LAST_ALL" ]; then ok "the reminder came once, not again with the next message"; else bad "the reminder came once, not again with the next message"; show_last; fi
bfx absent status --json
expect_out "$FLAG_OFF"
bfx next
expect_out 'U-5'
expect_out 'U-6'

step "Keep U-5 and the rest of the list, Redo U-6: one message, several acts, recorded once"
human_says "Keep U-5, redo U-6, and I have seen the rest of the list."
# "Redo" is a word of refusal, so the command has to name the id beside it.
bfx word --quote "$LAST_HUMAN" --change U-5 --seen
expect_refused
expect_out 'redo'
# "Keep" is the yes only for what `--keep` names: `--change` takes a word of approval beside a "redo".
bfx word --quote "$LAST_HUMAN" --change U-5 --redo U-6 --seen
expect_refused
expect_out 'no word of approval'
# A gate is open here, so "keep" alone could be about the gate, and a word of approval is asked for.
bfx word --quote "$LAST_HUMAN" --keep U-5 --redo U-6 --seen
expect_refused
expect_out 'only while no gate is open'
human_says "Yes, keep U-5, redo U-6, and I have seen the rest of the list."
# FLAG: `word --quote WORDS --keep IDS --redo IDS --seen` records one turn with all its acts.
bfx word --quote "$LAST_HUMAN" --keep U-5 --redo U-6 --seen
expect_exit 0
remove_promise U-6
bfx word --quote "$LAST_HUMAN" --seen
expect_refused
bfx next
expect_no_out 'U-5'
expect_no_out 'U-6'

step "the covered change changes no fingerprint: the earlier verification counts and the final gate opens"
bfx gate open final --kind final
expect_exit 0

step "a Redo on an entry that is no change stays on the checklist as asked"
bfx decision add --important --what "Chose the table of units by hand" --why "No library was allowed" \
  --undo "Replace it with a library" --redo-cost "An hour"
expect_exit 0
ENTRY=$(decision_id)
human_says "Redo the table of units."
# FLAG: the spelling of a Redo on an entry (`word --redo ID`); the checklist word "redo" and the final gate's
# refusal while a redo is asked come from the design, not from a spelled-out rule.
bfx word --quote "$LAST_HUMAN" --redo "$ENTRY"
expect_exit 0
bfx next
expect_out_i 'redo'
bfx gate open final-again --kind final
expect_refused
bfx decision redone "$ENTRY"
expect_exit 0
# What was redone goes in front of the human again, until their word or an approved gate covers it.
bfx next
expect_out "$ENTRY"
expect_no_out 'asked to redo'
human_says "The new table is fine, I have seen the list."
bfx word --quote "$LAST_HUMAN" --seen
expect_exit 0
bfx next
expect_no_out "$ENTRY"

finish
