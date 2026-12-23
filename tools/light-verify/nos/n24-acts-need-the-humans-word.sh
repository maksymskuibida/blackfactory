#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-24 to N-27: four acts count only from the human's word, quoted: approve a gate, approve changes by id,
# say that the list was seen, set or clear the absent flag. (The fifth, loosening the judge, is n18.)
# With no words, or words the human never typed, the engine says no. Repair: the human says it.
begin n24-acts-need-the-humans-word

new_scratch_project
reach_design_approved
bf_gate_open look-1 look
bf_page_set look-1
add_promise N-9 "The tool prints a final newline."
git_commit_all "add N-9"
bf_decision_important "Chose a blue banner" "A matter of taste."

step "N-24: approve a gate"
bfx gate approve look-1
expect_refusal "N-24a with no words at all"
bf_gate_approve look-1 "Yes, approved, I said so."
expect_refusal "N-24b on words the human never typed"
human_says "Yes, the working piece looks right."
bf_gate_approve look-1 "$LAST_QUOTE"
expect_ok "N-24 repaired: approved on the human's words"

step "N-25: approve changes by id"
as_main next   # shows the change, so the words can be about it
bf_word --change N-9
expect_refusal "N-25a with no words at all"
bf_word --quote "Yes, keep N-9, I said so." --change N-9
expect_refusal "N-25b on words the human never typed"
human_says "Yes, keep the new promise N-9."
bf_word --quote "$LAST_QUOTE" --change N-9
expect_ok "N-25 repaired: approved on the human's words"

step "N-26: say that the list was seen"
bf_word --seen
expect_refusal "N-26a with no words at all"
bf_word --quote "I have seen the list, I said so." --seen
expect_refusal "N-26b on words the human never typed"
human_says "I have seen the list."
bf_word --quote "$LAST_QUOTE" --seen
expect_ok "N-26 repaired: seen on the human's words"

step "N-27: set or clear the absent flag by a command"
for c in "absent set" "absent on" "absent clear" "absent release" "absent off"; do
  # shellcheck disable=SC2086
  bfx $c
  expect_refusal "N-27 '$c'"
done
bfx absent status --json
expect_out '"on": *false' "the flag is still off"
human_says "/factory:human-absent"
bfx absent status --json
expect_out '"on": *true' "N-27 repaired: the human's own message sets it"
human_says "I'm here"
bfx absent status --json
expect_out '"on": *false' "the human's own message clears it"

summary
