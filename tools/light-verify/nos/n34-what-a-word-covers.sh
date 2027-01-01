#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-34: what a word of the human covers. Ids in the message limit the approval to those ids. A yes to a gate with an
# exception approves nothing. The word "keep" and words about one entry close that entry and nothing beside it.
begin n34-what-a-word-covers

new_scratch_project
write_records
git_commit_all "records and code"
n=0
gate() { # opens the next design gate and records its page
  n=$((n + 1))
  bf_gate_open "design-$n" design
  bf_page_set "design-$n"
}
says() { # yes|no MESSAGE [ARGS OF gate approve...]
  local want=$1 text=$2
  shift 2
  gate
  human_says "$text"
  bfx gate approve "design-$n" --quote "$text" "$@"
  if [ "$want" = yes ]; then expect_ok "\"$text\" $* approves"; else expect_refusal "N-34 \"$text\" $*"; fi
}
step "keep and redo in one message while no gate is open"
bf_decision_important "The colour." "It is simple."
bf_decision_important "The size." "It is simple."
as_main next
human_says "Keep D-1, redo D-2."
bf_word --quote "$LAST_QUOTE" --keep D-1 --redo D-2
expect_ok "with no gate open, keep is the yes for what --keep names"
bf_redo_done D-2
step "N-34a: ids in the message limit the approval"
says no "N-2 is fine."
says no "Approved: N-1."
says yes "Approved."
step "N-34b: an exception approves nothing, with a word of approval for the rest or without one"
says no "Redo N-2." --except N-2
says no "N-2 is too long." --except N-2
says no "Keep N-1, redo N-2." --except N-2
says no "Fine, but redo N-2." --except N-2
expect_out 'read as that: "but redo N-2"' "N-34b the refusal names the words that it read as a change"
human_says "Approve it as it is."
bf_gate_approve "design-$n" "$LAST_QUOTE"
expect_ok "N-34b repaired: a later plain yes to the same page approves"
step "N-34c: words of doubt put off"
says no "The plan is unclear."
says no "I have a question."
says no "Approved, but I am unsure."
says yes "No problems, approved."
says no "Do not wait, approved."
step "N-34d: keep closes the entry it names and approves no gate"
bf_decision_important "The third choice." "It is simple."
bf_decision_important "The fourth choice." "It is simple."
as_main next
gate
human_says "Keep D-3."
bf_word --quote "$LAST_QUOTE" --gate "design-$n" --keep D-3
expect_refusal "N-34d a gate beside a keep"
human_says "Keep D-3."
bf_word --quote "$LAST_QUOTE" --seen
expect_refusal "N-34d words about one entry do not say that the list was seen"
bf_word --quote "$LAST_QUOTE" --keep D-3,D-4
expect_refusal "N-34d words about one entry keep no other"
bf_word --quote "$LAST_QUOTE" --keep D-3
expect_ok "N-34 repaired: the entry it names is kept"
as_main next
expect_no_out 'D-3:' "D-3 is closed"
expect_out 'D-4' "D-4 stays open"

summary
