#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-14 and N-15: verify record from a folder that is not a clean checkout of the content named at the start.
# N-14: a stray file in the checkout. N-15: a checkout of another commit.
# Repair: remove the stray file; check out the content named at the start.
begin n14-verify-record-not-clean

new_scratch_project
reach_design_approved
VERIFIED_COMMIT=$(git -C "$PROJ" rev-parse HEAD)

step "N-14: a stray file in the verifier's checkout"
start_verification
clean_checkout
bf_verify_run "$VTOKEN" check-hello sh hello.sh
RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
[ -z "$RECEIPT" ] && RECEIPT=$(printf '%s\n' "$LAST_OUT" | grep -oE 'rc-[A-Za-z0-9-]+' | head -1 || true)
write_results "$SC/results.md" "${RECEIPT:-rc-missing}"
echo "stray" >"$VCLEAN/stray.txt"
bf_verify_record "$VTOKEN" "$SC/results.md"
expect_refusal "N-14"
expect_out 'clean|checkout|content' "N-14 the refusal says the folder is not a clean checkout"
rm -f "$VCLEAN/stray.txt"
bf_verify_record "$VTOKEN" "$SC/results.md"
expect_ok "N-14 repaired: recorded from the clean checkout"

step "N-15: a checkout of other content than the start named"
start_verification
change_content
VCLEAN=$SC/clean-other
git -C "$PROJ" worktree add -q --detach "$VCLEAN" HEAD
write_results "$SC/results2.md" "${RECEIPT:-rc-missing}"
bf_verify_record "$VTOKEN" "$SC/results2.md"
expect_refusal "N-15"
expect_out 'content|commit|start' "N-15 the refusal says the content is not the one named at the start"
VCLEAN=$SC/clean-right
git -C "$PROJ" worktree add -q --detach "$VCLEAN" "$VERIFIED_COMMIT"
bf_verify_record "$VTOKEN" "$SC/results2.md"
expect_ok "N-15 repaired: recorded from a checkout of the content named at the start"

summary
