#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-6: a verification is current only while the content and the promise set are what it recorded.
# A promise edit (with a fix verdict) and a commit with other files each make it stale. Repair: verify again.
begin n06-final-stale-verification

new_scratch_project
reach_verified

step "N-6a: a promise is edited (fix verdict given) after the verification"
edit_promise N-2 "The tool prints the word goodbye when it is asked to."
git_commit_all "edit N-2"
give_verdicts fix "Only a clearer sentence, the same meaning."
bf_gate_open final-1 final
expect_refusal "N-6a"
expect_out 'verif|stale|current' "N-6a the refusal says the verification no longer counts"
do_verification
expect_ok "repair: a fresh verification is recorded"
bf_gate_open final-1 final
expect_ok "N-6a repaired: the final gate opens"

step "N-6b: a commit with other files after the verification"
change_content
bf_gate_open final-2 final
expect_refusal "N-6b"
expect_out 'verif|stale|current|content|clean' "N-6b the refusal says the content changed"
do_verification
expect_ok "repair: a fresh verification of the new content"
bf_gate_open final-2 final
expect_ok "N-6b repaired: the final gate opens"

summary
