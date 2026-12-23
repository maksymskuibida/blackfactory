#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-30: "I have seen the list" closes only what a list or a page showed before the words, and the approval of a gate
# closes no entry that was redone after its page was made.
begin n30-seen-closes-what-was-shown

new_scratch_project
reach_design_approved

step "N-30a: an entry that no list has shown yet"
bf_decision_important "The first choice." "It is simple."
as_main next
expect_out 'D-1' "the list shows D-1"
bf_decision_important "The second choice." "It is simple."
human_says "I have seen the list."
bf_word --quote "$LAST_QUOTE" --seen
as_main next
expect_no_out 'D-1' "D-1 was shown and is closed"
expect_out 'D-2' "N-30a D-2 was not shown and stays open"

step "N-30b: an entry that was redone after the page of a gate"
human_says "Redo the second choice, D-2."
bf_word --quote "$LAST_QUOTE" --redo D-2
expect_ok "a redo of D-2 is asked"
bf_gate_open look-1 look
bf_page_set look-1
bf_redo_done D-2
human_says "Yes, this looks right, approved."
bf_gate_approve look-1 "$LAST_QUOTE"
expect_ok "the look gate is approved"
as_main next
expect_out 'D-2' "N-30b what was redone after the page stays open"

step "control: shown, then seen"
human_says "Now I have seen all of the list."
bf_word --quote "$LAST_QUOTE" --seen
expect_ok "the list was seen"
as_main next
expect_no_out 'D-2' "D-2 is closed once it was shown"

summary
