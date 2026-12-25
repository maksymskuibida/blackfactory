#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-7 (must NOT refuse, and must not bend): the absent flag changes no rule. It tells the advisor that a wait
# will be long. With it on, every no of the final gate and of the record still holds.
begin m06-absent-flag-changes-no-rule

new_scratch_project
write_records
git_commit_all "records and code"
human_says "/factory:human-absent"
bfx absent status --json
expect_out '"on": *true' "set-up: the flag is on"

bf_gate_open final-1 final
expect_refusal "the final gate without a design gate, flag on"
expect_out 'design' "it still names the design gate"
approve_gate design-1 design "Yes, the design is right, approved."
bf_gate_open final-1 final
expect_refusal "the final gate without a verification, flag on"

start_verification
clean_checkout
bf_verify_run "$VTOKEN" check-hello sh hello.sh
RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
write_results "$SC/results.md" "${RECEIPT:-rc-missing}"
bf_verify_record "$VTOKEN" "$SC/results.md" "$MAIN_SESSION" "$VCLEAN"
expect_refusal "the asker records its own request, flag on"

summary
