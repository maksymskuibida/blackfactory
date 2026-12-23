#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-9: the final gate says no while a Redo the human asked for is not recorded as done.
# FLAG: the commands that ask for and record a redo are guesses; see bf_word and bf_redo_done.
begin n09-final-redo-asked

new_scratch_project
reach_verified
bf_decision_important "Chose a blue banner" "A matter of taste."
ENTRY=$(printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)     # FLAG: key of the entry's id
[ -z "$ENTRY" ] && ENTRY=$(printf '%s\n' "$LAST_OUT" | grep -oE 'D-[0-9]+' | head -1 || true)
[ -z "$ENTRY" ] && { bad "set-up: no entry id came out of the decision"; ENTRY=D-1; }
human_says "Redo the banner decision, I do not like blue."
bf_word --quote "$LAST_QUOTE" --redo "$ENTRY"                        # FLAG: the Redo act
expect_ok "the human's Redo is recorded"
as_main next
expect_out 'redo' "the checklist says a redo was asked"

step "N-9: open the final gate while a redo is asked"
bf_gate_open final-1 final
expect_refusal "N-9"
expect_out "$ENTRY|redo" "N-9 the refusal names the entry"

step "repair: Claude records that the redo is done"
bf_redo_done "$ENTRY"
expect_ok "the redo is recorded as done"
bf_gate_open final-1 final
expect_ok "N-9 repaired: the final gate opens"

summary
