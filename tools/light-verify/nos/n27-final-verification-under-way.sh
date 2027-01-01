#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-32 and N-28: the newest verification is the one started last. While it is under way the final gate stays shut,
# and a yes to a final gate that is already open does not count. Giving it up brings the earlier one back.
begin n27-final-verification-under-way

final_approved() { # yes|no WHAT: whether `gate list` calls the final gate approved
  local got
  bfx gate list --json
  got=$(printf '%s' "$LAST_OUT" | python3 -I -c '
import sys, json
t = sys.stdin.read()
v = json.JSONDecoder().raw_decode(t[t.find("{"):])[0]
print("yes" if any(g.get("kind") == "final" and g.get("approved") for g in v["items"]) else "no")')
  expect_eq "$got" "$1" "$2"
}

new_scratch_project
reach_design_approved
do_verification
expect_ok "the first verification passes and is recorded"

step "N-32: a second verification is started and not recorded"
bf_verify_start
expect_ok "a second verification starts"
bf_gate_open final-1 final
expect_refusal "N-32"
expect_out 'V-2' "N-32 the refusal names the verification under way"
expect_out 'abandon' "N-32 the refusal names the way out"

step "it is given up with a reason, and not without one"
bfx verify abandon V-2
expect_nonzero "giving up without a reason is not taken"
bfx verify abandon V-2 --why "Started by mistake."
expect_ok "V-2 is given up"
as_main next
expect_out 'V-2' "the list shows that V-2 was given up"
bf_gate_open final-1 final
expect_ok "N-32 repaired: the final gate opens on the first verification"
bf_page_set final-1

step "N-28: a yes while a later verification is under way"
bf_verify_start
expect_ok "a third verification starts after the page"
human_says "Yes, the result is right, approved."
bf_gate_approve final-1 "$LAST_QUOTE"
final_approved no "N-28a the final gate does not count as approved"
bfx status
expect_out 'V-3|under way|running' "N-28a the status says why"
bfx verify abandon V-3 --why "The first one stands."
expect_ok "V-3 is given up"

step "N-28: a yes that leaves a promise out"
bf_gate_open final-1 final
expect_ok "the final gate is opened again"
bf_page_set final-1
human_says "Approved, except N-2."
bf_gate_approve final-1 "$LAST_QUOTE" N-2
expect_refusal "N-28b a yes with an exception is a no to the page"
final_approved no "N-28b the final gate does not count as approved"
bfx status
expect_out 'asked for a change at the gate final-1, so it is not approved' "N-28b the status says why"

step "N-28: a yes that asks for a redo in the same message"
bf_decision_important "The word is written in lower case." "The human said hello, not Hello."
bf_gate_open final-1 final
expect_ok "the final gate is opened again"
bf_page_set final-1
human_says "Approved, but redo D-1."
bf_word --quote "$LAST_QUOTE" --gate final-1 --redo D-1
expect_refusal "N-28c a yes with a redo is a no to the page"
expect_out 'recorded as a no' "N-28c the word is recorded"
final_approved no "N-28c the final gate does not count as approved"
as_main next
expect_out 'D-1.*redo' "N-28c the redo that the human asked for is recorded beside the no"
bf_redo_done D-1

step "repair: the gate is opened again and approved whole"
bf_gate_open final-1 final
expect_ok "the final gate is opened again"
bf_page_set final-1
human_says "Yes, all of it, approved."
bf_gate_approve final-1 "$LAST_QUOTE"
expect_ok "N-28 repaired: approved"
final_approved yes "N-28 repaired: the final gate counts as approved"

summary
