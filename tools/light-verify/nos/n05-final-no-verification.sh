#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-5: the final gate needs a current, passing verification. With none: no. Repair: verify.
begin n05-final-no-verification

new_scratch_project
reach_design_approved

step "N-5: open the final gate with no verification at all"
bf_gate_open final-1 final
expect_refusal "N-5"
expect_out 'verif' "N-5 the refusal says a verification is missing"

step "repair: a passing verification by someone else"
do_verification
expect_ok "the verification is recorded"
bf_gate_open final-1 final
expect_ok "N-5 repaired: the final gate opens"

summary
