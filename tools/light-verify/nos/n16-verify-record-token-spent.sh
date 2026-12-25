#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-16: the verifier token is used once. A second record on the same verification says no.
# Repair: start a new verification.
begin n16-verify-record-token-spent

new_scratch_project
reach_design_approved
do_verification
expect_ok "set-up: the first record"
FIRST_TOKEN=$VTOKEN
FIRST_FILE=$SC/results-$VN.md
FIRST_CLEAN=$VCLEAN

step "N-16: record again with the same token"
bf_verify_record "$FIRST_TOKEN" "$FIRST_FILE" "$VERIFIER_SESSION" "$FIRST_CLEAN"
expect_refusal "N-16"
expect_out 'used|already|spent|once|recorded' "N-16 the refusal says the token was used"

step "repair: a new verification"
do_verification
expect_ok "N-16 repaired: the new verification is recorded"

summary
