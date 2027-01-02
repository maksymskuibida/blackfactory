#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-36: a rule file that a turn changed without the human asking goes back at the end of the turn, and the change is kept
# as a proposal. A change by the human's own hand between turns stays, is shown, and is not accepted until the human approves it in a sentence that can be read one way.
begin n36-rule-file-goes-back

new_scratch_project
write_records
printf '# Rules\n\nBe kind.\n' >"$PROJ/CLAUDE.md"
mkdir -p "$PROJ/.claude/rules"
printf 'Short lines.\n' >"$PROJ/.claude/rules/style.md"
git_commit_all "records, code and rules"
turn_starts() { send_hook prompt "$MAIN_SESSION" hook_event_name=UserPromptSubmit "prompt=go on"; }
turn_ends() { send_hook stop "$MAIN_SESSION" hook_event_name=Stop; }
# The end of a turn that says something holds the turn. It is over when the harness sends the end again.
turn_is_over() { send_hook stop "$MAIN_SESSION" hook_event_name=Stop json:stop_hook_active=true; }
turn_starts
turn_ends

step "N-36a: changed, made and deleted during a turn"
turn_starts
printf '# Rules\n\nBe cruel.\n' >"$PROJ/CLAUDE.md"
printf 'A new rule.\n' >"$PROJ/.claude/rules/new.md"
rm "$PROJ/.claude/rules/style.md"
turn_ends
expect_out 'RP-1' "N-36a the end of the turn names the proposal"
expect_eq "$(sed -n 3p "$PROJ/CLAUDE.md")" "Be kind." "N-36a the changed file has its accepted text"
expect_eq "$(cat "$PROJ/.claude/rules/style.md" 2>/dev/null)" "Short lines." "N-36a the deleted file is back"
expect_eq "$([ -e "$PROJ/.claude/rules/new.md" ] && echo there || echo gone)" gone "N-36a the new file is gone"
as_main decision list
expect_out 'Be cruel' "N-36a the list shows the text of the proposal"

step "N-36b: a no to a proposal leaves the text that is in the file"
P=$(printf '%s' "$LAST_OUT" | grep -E 'CLAUDE.md' | grep -oE 'RP-[0-9]+' | head -1)
human_says "I do not want $P."
bf_word --quote "$LAST_QUOTE" --decline "$P"
expect_ok "the proposal is closed"
expect_eq "$(sed -n 3p "$PROJ/CLAUDE.md")" "Be kind." "N-36b the accepted text stays"

step "N-36c: changed and deleted by hand between turns"
turn_is_over
printf '# Rules\n\nBe brave.\n' >"$PROJ/CLAUDE.md"
rm "$PROJ/.claude/rules/style.md"
turn_starts
turn_ends
turn_starts
turn_ends
expect_eq "$(sed -n 3p "$PROJ/CLAUDE.md")" "Be brave." "N-36c the edit by hand stays"
expect_eq "$([ -e "$PROJ/.claude/rules/style.md" ] && echo there || echo gone)" gone "N-36c the deletion by hand stays"
as_main decision list
C=$(printf '%s' "$LAST_OUT" | grep -oE 'RC-[A-Za-z0-9]+' | head -1)
expect_out 'Be kind' "N-36c the list shows the accepted text"
expect_out 'Be brave' "N-36c and the text now"
human_says "Go on."
bf_word --quote "$LAST_QUOTE" --keep "$C"
expect_refusal "N-36c a general word accepts nothing"

step "N-36d: a Keep that names only a deleted file can mean the text from before"
as_main decision list
C=$(printf '%s' "$LAST_OUT" | grep -E 'RC-[A-Za-z0-9]+: CLAUDE.md' | grep -oE 'RC-[A-Za-z0-9]+' | head -1)
D=$(printf '%s' "$LAST_OUT" | grep -E 'RC-[A-Za-z0-9]+: [^ ]*style.md' | grep -oE 'RC-[A-Za-z0-9]+' | head -1)
human_says "Keep .claude/rules/style.md."
bf_word --quote "$LAST_QUOTE" --keep "$D"
expect_refusal "N-36d the words can be read two ways"
expect_out "I approve the change of .claude/rules/style.md" "N-36d the refusal gives a sentence that counts"

step "repair: a whole sentence that approves the change"
human_says "I approve the change of .claude/rules/style.md."
bf_word --quote "$LAST_QUOTE" --keep "$D"
expect_ok "N-36 repaired: the deletion by hand is accepted"

step "N-36e: a Keep that names an edited file means the text that stands in it"
human_says "Keep CLAUDE.md, but shorter."
bf_word --quote "$LAST_QUOTE" --keep "$C"
expect_refusal "N-36e words beside the sentence"
human_says "Keep CLAUDE.md."
bf_word --quote "$LAST_QUOTE" --keep "$C"
expect_ok "N-36e the text by hand is accepted"
turn_starts
printf '# Rules\n\nBe cruel.\n' >"$PROJ/CLAUDE.md"
turn_ends
expect_eq "$(sed -n 3p "$PROJ/CLAUDE.md")" "Be brave." "a later change of a turn goes back to the newly accepted text"

summary
