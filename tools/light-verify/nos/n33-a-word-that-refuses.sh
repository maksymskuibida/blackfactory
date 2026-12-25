#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-33: a message approves a whole gate only when all of it holds no word of refusal and none of putting off. With
# such a word it approves only through a command that names what is left out. The whole message is read, also when
# the command quotes a part of it. The same holds for "the list was seen" and for a Keep.
begin n33-a-word-that-refuses

new_scratch_project
write_records
git_commit_all "records and code"

n=0
says() { # yes|no MESSAGE [ARGS OF gate approve...]
  local want=$1 text=$2
  shift 2
  n=$((n + 1))
  bf_gate_open "design-$n" design
  bf_page_set "design-$n"
  human_says "$text"
  bfx gate approve "design-$n" --quote "${QUOTE:-$text}" "$@"
  if [ "$want" = yes ]; then expect_ok "\"$text\" $* approves"; else expect_refusal "N-33 \"$text\" $*"; fi
}
step "plain approvals"
says yes "Approved, build it."
says yes "Looks good, go ahead."
step "N-33a: words of refusal and of putting off"
says no "Later."
says no "Approve it later."
says no "Not now, approved maybe tomorrow."
says no "Yes, but not yet."
says no "Wait, approved."
says no "No."
step "N-33b: only a part of the message is quoted"
QUOTE="Approved." says no "Approved. But do not build N-3."
step "N-33c: the command names what is left out"
says no "Approved, but change N-2."
says yes "Approved, but change N-2." --except N-2
says no "Approved, but change N-2 and N-3." --except N-2
says yes "Approved, but change N-2 and N-3." --except N-2,N-3

step "N-33d: the same rule for the list"
bf_decision_important "The first choice." "It is simple."
as_main next
human_says "I have not seen the list yet."
bf_word --quote "$LAST_QUOTE" --seen
expect_refusal "N-33d a message that says the list was not seen"
bf_decision_important "The second choice, never shown." "It is simple."
human_says "Fine."
bf_word --quote "$LAST_QUOTE" --keep D-2
expect_refusal "N-33e a general word keeps nothing that was never shown"

summary
