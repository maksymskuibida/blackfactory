#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-4: the final gate says no while a change is open. Added and removed promises are changes at once.
# A verification made while a change is open is recorded and does not count until the human's word covers it.
# Repair: one human message approves both changes by id; the SAME verification then counts.
begin n04-final-open-change

new_scratch_project
reach_design_approved
add_promise N-9 "The tool prints a final newline."
remove_promise N-3
git_commit_all "add N-9, remove N-3"

step "a verification made while changes are open is recorded"
do_verification
expect_ok "the verification is recorded"
FIRST_VN=$VN

step "N-4: open the final gate with open changes"
bf_gate_open final-1 final
expect_refusal "N-4"
expect_out 'N-9' "N-4 the refusal names the added promise"
expect_out 'N-3' "N-4 the refusal names the removed promise"

step "N-29: words cannot approve a change that no list and no page has shown, also when it is shown after them"
human_says "Yes, keep whatever is open."
bf_word --quote "$LAST_QUOTE" --change N-9,N-3
expect_refusal "N-29a before it was shown"
as_main next
expect_out 'N-9' "the list shows N-9"
expect_out 'N-3' "the list shows N-3"
bf_word --quote "$LAST_QUOTE" --change N-9,N-3
expect_refusal "N-29b on words older than the list"

step "repair: the human's word covers both changes by id (a removed promise needs this)"
human_says "Yes, keep both: the new N-9 and the removal of N-3."
bf_word --quote "$LAST_QUOTE" --change N-9,N-3
expect_ok "the change approval is recorded in one command"
bf_gate_open final-1 final
expect_ok "N-4 repaired: the final gate opens"
expect_eq "$VN" "$FIRST_VN" "the first verification counts, no second one was made"

summary
