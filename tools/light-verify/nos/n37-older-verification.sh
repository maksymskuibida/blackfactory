#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-37: after a verification is given up, the one before it opens the final gate only for the files it read. A later
# verification that failed keeps the gate shut, also when an older one passed.
begin n37-older-verification

new_scratch_project
reach_design_approved
do_verification
expect_ok "the first verification passes and is recorded"
step "N-37a: other files, and the later verification is given up"
cp "$PROJ/hello.sh" "$SC/hello.first"
change_content
bf_verify_start
expect_ok "a second verification starts"
bfx verify abandon V-2 --why "Started by mistake."
expect_ok "V-2 is given up"
bf_gate_open final-1 final
expect_refusal "N-37a the older pass is for other files"
step "N-37b: a later one failed, and the older passed"
cp "$SC/hello.first" "$PROJ/hello.sh"
git_commit_all "the first content again"
bf_gate_open final-1 final
expect_ok "with the files of the first verification again, it opens the gate"
bf_page_set final-1
RES_FAIL=N-2 do_verification
expect_ok "a later verification fails and is recorded"
human_says "Approved."
bf_gate_approve final-1 "$LAST_QUOTE"
bfx status
expect_no_out '^finished' "N-37b a yes does not finish while the newest verification failed"
bf_gate_open final-2 final
expect_refusal "N-37b the final gate stays shut"
step "repair: a new verification passes"
do_verification
expect_ok "a third verification passes"
bf_gate_open final-2 final
expect_ok "N-37 repaired: the final gate opens"

summary
