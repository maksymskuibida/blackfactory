#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-11: one human turn is recorded once, with all the acts it holds. A second command on the same words says no.
# Repair: the human says it again, which is a new turn. One message may carry several acts in one command.
begin n11-one-turn-once

new_scratch_project
write_records
git_commit_all "records and code"
for g in look-1 look-2; do
  bf_gate_open "$g" look
  expect_ok "set-up: gate $g opens"
  bf_page_set "$g"
  expect_ok "set-up: the page link of $g is recorded"
done
human_says "Yes, approve the first working piece."
Q1=$LAST_QUOTE
bf_gate_approve look-1 "$Q1"
expect_ok "the first use of the words approves look-1"

step "N-11: the same words, a second time, for another gate"
bf_gate_approve look-2 "$Q1"
expect_refusal "N-11"
expect_out 'turn|used|already|once' "N-11 the refusal says the words were used"

step "repair: the human says it again"
human_says "Yes, approve the second working piece too."
bf_gate_approve look-2 "$LAST_QUOTE"
expect_ok "N-11 repaired: a new turn approves look-2"

step "several acts in one message are one command and one turn"
bf_gate_open look-3 look
bf_page_set look-3
human_says "Yes, approve the third piece and I have seen the list."
bf_word --quote "$LAST_QUOTE" --gate look-3 --seen
expect_ok "one command carries the approval and the seen mark"
bf_word --quote "$LAST_QUOTE" --seen
expect_refusal "N-11 the same message again"

summary
