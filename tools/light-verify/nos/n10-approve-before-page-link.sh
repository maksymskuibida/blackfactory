#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-10: a gate is approved only on a word given AFTER its page link was recorded.
# Repair: record the link, then the human says it again. The earlier word does not count.
begin n10-approve-before-page-link

new_scratch_project
write_records
git_commit_all "records and code"
bf_gate_open design-1 design
expect_ok "set-up: the gate opens"
human_says "Yes, the design is right, approved."
EARLY=$LAST_QUOTE

step "N-10: approve on a word given before the page link was recorded"
bf_gate_approve design-1 "$EARLY"
expect_refusal "N-10"
expect_out 'page|link' "N-10 the refusal says the page link is missing"

step "repair: record the link; the old word still does not count; a new word does"
bf_page_set design-1
expect_ok "the page link is recorded"
bf_gate_approve design-1 "$EARLY"
expect_refusal "N-10 with the word from before the link"
human_says "I read the page now: yes, approved."
bf_gate_approve design-1 "$LAST_QUOTE"
expect_ok "N-10 repaired: approved on a word given after the link"

summary
