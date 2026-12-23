#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-1 and N-2: an edited promise with no verdict. `gate open` and `verify start` say no and name the item.
# The edit itself is never stopped. Repair: the judge gives a verdict. An edit taken back needs none.
begin n01-edited-promise-needs-verdict

new_scratch_project
reach_design_approved

step "an edit of a promise is a plain file edit: nothing stops it"
edit_promise N-1 "The tool prints the word hello, then a newline."
git_commit_all "edit N-1"
bfx status
expect_ok "status runs with an edited promise that has no verdict"
as_main next
expect_ok "next runs with an edited promise that has no verdict"

step "N-1: open a gate with an edited promise that has no verdict"
bf_gate_open look-1 look
expect_refusal "N-1 gate open"
expect_out 'N-1' "N-1 the refusal names the promise"
bf_gate_open final-1 final
expect_refusal "N-1 final gate open"
expect_out 'N-1' "N-1 the final gate's refusal names the promise too"

step "N-2: start a verification with an edited promise that has no verdict"
as_main verify start
expect_refusal "N-2 verify start"
expect_out 'N-1' "N-2 the refusal names the promise"

step "repair: the judge gives a verdict (a fix); then both go through"
give_verdicts fix "Only a clearer sentence, the same meaning."
bf_gate_open look-1 look
expect_ok "N-1 repaired: the gate opens"
as_main verify start
expect_ok "N-2 repaired: the verification starts"

step "a verdict holds for one pair of texts: a second edit needs a new verdict"
edit_promise N-1 "The tool prints the word hello, then a newline, then stops."
bf_gate_open look-2 look
expect_refusal "N-1 again after a second edit"

step "an edit that is taken back leaves no difference"
edit_promise N-1 "The tool prints the word hello."
bf_gate_open look-2 look
expect_ok "no verdict is needed once the text is as approved again"

summary
