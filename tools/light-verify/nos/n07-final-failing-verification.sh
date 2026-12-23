#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-7: a failing verification is always recorded, and the final gate says no to it. Repair: a passing one.
begin n07-final-failing-verification

new_scratch_project
reach_design_approved

step "a verification with one failing promise is recorded (the engine never refuses to record a failure)"
RES_FAIL=N-2 do_verification
expect_ok "the failing verification is recorded"

step "N-7: open the final gate on a failing verification"
bf_gate_open final-1 final
expect_refusal "N-7"
expect_out 'pass|fail' "N-7 the refusal says the verification did not pass"

step "repair: a second verification that passes"
do_verification
expect_ok "the passing verification is recorded"
bf_gate_open final-1 final
expect_ok "N-7 repaired: the final gate opens on the newest verification"

summary
