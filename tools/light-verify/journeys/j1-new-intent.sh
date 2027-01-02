#!/usr/bin/env bash
# A new intent, the human is present.
# The wish, a design gate with the open list first, the human's word and the words that are not theirs, a
# verification by another identity, the final gate, and the cleanup list.
# Usage: BF=/path/to/bf ./j1-new-intent.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j1-new-intent
make_project

step "the harness is current and the hook table is readable"
bfx harness check
expect_ran
bfx hooks list
expect_exit 0

flow_new_intent

step "the design: records, one important decision made without the human, the design gate opens"
write_design_records
# FLAG: the flags of `decision add` (--what --why --undo --redo-cost) are the fixed command names, not yet seen in a built engine.
bfx decision add --important --what "Units are held as exact decimals, not floats" \
  --why "Three decimals must round the same on every machine" \
  --undo "Switch the table to floats and update the tests" --redo-cost "About an hour of work"
expect_exit 0
bfx gate open design --kind design
expect_exit 0
GATE_FILE=$(gate_data design) || GATE_FILE=""
expect_that "the engine wrote page data for the design gate" test -f "$GATE_FILE"
for id in U-1 U-2 U-3 U-4; do
  expect_file_has "$GATE_FILE" "$id" "the page data of the design gate holds $id"
done
expect_open_list_first design "Units are held as exact decimals"

step "approval: a word before the page link, then words that are not the human's, then the human's word"
human_says "Yes, go ahead."
bfx gate approve design --quote "$LAST_HUMAN"
expect_refused
bfx page set gate-design https://example.invalid/pages/design
expect_exit 0
other_says verify-other-session "Looks good to me. Approved."
expect_exit 0
bfx gate approve design --quote "Looks good to me. Approved."
expect_refused
agent_says verify-agent-1 implementer "Approved, build it."
expect_exit 0
bfx gate approve design --quote "Approved, build it."
expect_refused
# Another session cannot approve by calling the command either.
as_other_session verify-other-session gate approve design --quote "Looks good to me. Approved."
expect_refused
human_says "Yes, this is what I mean. Approved, build it."
bfx gate approve design --quote "$LAST_HUMAN"
expect_exit 0
bfx gate list
expect_ran

step "a working piece on the way: a look gate"
bfx gate open prototype --kind look
expect_exit 0
expect_that "the engine wrote page data for the look gate" test -n "$(gate_data prototype)"

step "the final gate is refused while nothing has been verified"
bfx gate open final --kind final
expect_refused
expect_four_parts

flow_verify "U-1 U-2 U-3 U-4"
expect_file_has "$WORK/brief.txt" 'U-1' "the verifier's brief holds U-1"
expect_file_has "$WORK/brief.txt" 'U-4' "the verifier's brief holds U-4"
if grep -Eqi 'trust' "$WORK/brief.txt"; then ok "the brief says to trust nothing unchecked"; else bad "the brief says to trust nothing unchecked"; fi

step "who may record the verification: not the asker, not a session without the token"
bfx verify record --token "$VTOKEN" --file "$LAST_RESULTS" --dir "$VERIFIER_DIR"
expect_refused
as_other_session verify-intruder verify record --token not-the-token --file "$LAST_RESULTS" --dir "$VERIFIER_DIR"
expect_refused
flow_record
expect_exit 0

step "cleanup: the verifier's checkout is registered; a worktree nobody registered shows up"
cleanup_register worktree "$VERIFIER_DIR" "the verifier's clean checkout"
claude_bash "git worktree add --detach '$WORK/stray-checkout' HEAD"
# FLAG: the wording of the notice. The design says a notice reminds Claude before a command that makes a
# worktree and never blocks; the check is that the word cleanup is in it.
expect_file_has "$GUARD_OUT" '[Cc]leanup' "a notice about the cleanup list came with the worktree command"
bfx cleanup list
expect_ran
expect_out 'stray-checkout'
expect_out 'verifier-checkout'
claude_bash "git worktree remove --force '$WORK/stray-checkout'"
bfx cleanup list
expect_no_out 'stray-checkout'

step "the final gate opens: design approved, nothing open, a current passing verification, a clean checkout"
bfx gate open final --kind final
expect_exit 0
expect_out 'cannot say what was built'
FINAL_FILE=$(gate_data final) || FINAL_FILE=""
expect_that "the engine wrote page data for the final gate" test -f "$FINAL_FILE"
for id in U-1 U-2 U-3 U-4; do
  expect_file_has "$FINAL_FILE" "$id" "the final page data holds $id"
done
expect_file_has "$FINAL_FILE" 'Do you accept the finished work' "the final page data asks for the finished work"
expect_page_builds final
if grep -Eqi 'pass' "$FINAL_FILE"; then ok "the final page data shows the results"; else bad "the final page data shows the results"; fi
expect_file_has "$FINAL_FILE" 'Units are held as exact decimals' "the final page data lists what was decided without the human"
expect_file_has "$FINAL_FILE" 'verifier-checkout' "the final page data lists what is on the cleanup list"

step "the human's final word"
flow_approve_gate final "Approved. Ship it."

step "the intent is not finished while the cleanup list holds something"
bfx next
expect_ran
expect_out 'verifier-checkout'
claude_bash "git worktree remove --force '$VERIFIER_DIR'"
bfx cleanup "done" "$CLEANUP_KEY"
expect_exit 0
bfx next
expect_no_out 'verifier-checkout'
bfx status
expect_ran
step "the ledger holds what Claude wrote and what the engine knows"
printf '# Where the work stands\n\n## Now\n\n- L-1 | item | The table of units is written.\n' >"$(dirname "$RECORDS")/ledger.md"
bfx ledger --json
expect_ran
expect_out 'The table of units is written'

finish
