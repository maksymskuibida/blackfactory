#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# R-1 to R-5 (result rules, not refusals): the result is `pass` only when every promise has exactly one item,
# every item passed, and every receipt it names is sealed, ran on this content and ended well. A failing
# verification is always recorded (exit 0), its result is `fail`, and the final gate says no to it.
# Repair: a verification that follows the rules.
begin r01-result-pass-rules

new_scratch_project
reach_design_approved

case_fails() { # LABEL : the record was accepted, the result is fail, the final gate says no
  expect_ok "$1: the verification is recorded (a failing one always is)"
  r=$(verify_result)
  expect_eq "$r" "fail" "$1: the stored result is fail"
  bf_gate_open final-x final
  expect_refusal "$1: the final gate says no"
}

step "R-1: one promise has no item"
RES_OMIT=N-3 do_verification
case_fails "R-1"

step "R-2: one promise has two items"
RES_DUP=N-2 do_verification
case_fails "R-2"

step "R-3: a pass item names a receipt that does not exist"
RES_NO_RECEIPT=1 do_verification
case_fails "R-3"

step "R-4: a receipt that was edited after it was sealed"
RES_FORGE=1 do_verification
case_fails "R-4"

step "R-5: a receipt of a run on other content than the verification names"
change_content
OLD_COMMIT=$(git -C "$PROJ" rev-parse HEAD~1)
change_content
start_verification
OLD_DIR=$SC/clean-old
git -C "$PROJ" worktree add -q --detach "$OLD_DIR" "$OLD_COMMIT"
VCLEAN=$OLD_DIR
bf_verify_run "$VTOKEN" check-hello sh hello.sh
OLD_RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
[ -z "$OLD_RECEIPT" ] && OLD_RECEIPT=$(printf '%s\n' "$LAST_OUT" | grep -oE 'rc-[A-Za-z0-9-]+' | head -1 || true)
VCLEAN=$SC/clean-new
git -C "$PROJ" worktree add -q --detach "$VCLEAN" HEAD
write_results "$SC/results-r5.md" "${OLD_RECEIPT:-rc-missing}"
bf_verify_record "$VTOKEN" "$SC/results-r5.md"
case_fails "R-5"

step "repair: a verification that follows the rules"
do_verification
expect_ok "recorded"
r=$(verify_result)
expect_eq "$r" "pass" "the stored result is pass"
bf_gate_open final-x final
expect_ok "the final gate opens"

summary
