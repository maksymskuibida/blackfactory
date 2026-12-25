#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-13: the identity that asked for the verification cannot record it, though it holds the token.
# There is no setting for this. Repair: another identity, made for the verification, records it.
begin n13-verify-record-by-asker

new_scratch_project
reach_design_approved
start_verification
clean_checkout
bf_verify_run "$VTOKEN" check-hello sh hello.sh
RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
[ -z "$RECEIPT" ] && RECEIPT=$(printf '%s\n' "$LAST_OUT" | grep -oE 'rc-[A-Za-z0-9-]+' | head -1 || true)
write_results "$SC/results.md" "${RECEIPT:-rc-missing}"

step "N-13: the asker (the main session) records its own request"
bf_verify_record "$VTOKEN" "$SC/results.md" "$MAIN_SESSION" "$VCLEAN"
expect_refusal "N-13"
expect_out 'asked|asker|yourself|same|another|independent' "N-13 the refusal says the asker may not verify"

step "repair: another session records it"
bf_verify_record "$VTOKEN" "$SC/results.md" "$VERIFIER_SESSION" "$VCLEAN"
expect_ok "N-13 repaired: recorded by the verifier"
bfx verify show --json
expect_out "\"holder\": *\"$VERIFIER_SESSION\"" "the record names who verified"

summary
