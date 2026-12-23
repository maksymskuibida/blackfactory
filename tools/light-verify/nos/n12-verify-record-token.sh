#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-12: verify record without the verifier token (none, or one that was not given out) says no.
# Repair: record with the token that `verify start` printed.
begin n12-verify-record-token

new_scratch_project
reach_design_approved
start_verification
clean_checkout
bf_verify_run "$VTOKEN" check-hello sh hello.sh
RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
[ -z "$RECEIPT" ] && RECEIPT=$(printf '%s\n' "$LAST_OUT" | grep -oE 'rc-[A-Za-z0-9-]+' | head -1 || true)
write_results "$SC/results.md" "${RECEIPT:-rc-missing}"

step "N-12a: record with a token that was never given out"
# With `--intent`, so that the no is about the token and not about the intent the session lacks.
as_session "$VERIFIER_SESSION" verify record --token "token-that-was-never-given" --file "$SC/results.md" --dir "$VCLEAN" --intent main
expect_refusal "N-12a"
expect_out 'token' "N-12a the refusal names the token"

step "N-12b: record with no token at all"
BFX_DIR=$VCLEAN as_session "$VERIFIER_SESSION" verify record --file "$SC/results.md" --intent main   # FLAG: no --token
expect_refusal "N-12b"
expect_out 'token' "N-12b the refusal names the token"

step "repair: record with the token that verify start printed"
bf_verify_record "$VTOKEN" "$SC/results.md"
expect_ok "N-12 repaired: recorded"

summary
