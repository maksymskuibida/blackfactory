#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-38: a rule worth keeping is proposed at a named level and changes nothing. It comes into force only when the human
# asks for it and the judge finds that the words do. A plain no and the list as seen close it without effect, and a yes to a gate leaves it open.
begin n38-rules-worth-keeping

new_scratch_project
write_records
printf '# Rules\n\n- Be kind.\n' >"$PROJ/CLAUDE.md"
git_commit_all "records, code and rules"
send_hook prompt "$MAIN_SESSION" hook_event_name=UserPromptSubmit "prompt=go on"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
propose() { as_main rule propose --level "$1" --text "$2" --why "It was corrected twice."; }
proposal() { printf '%s' "$LAST_OUT" | grep -oE 'RP-[0-9]+' | head -1; }
in_force() { grep -cF -- "$1" "$PROJ/CLAUDE.md"; }

step "N-38a: a proposal without its parts"
as_main rule propose --text "Use tabs." --why "x"
expect_refusal "N-38a no level"
expect_out 'level space' "N-38a the refusal names the levels"
for old in project team workspace; do
  as_main rule propose --level "$old" --text "Use tabs." --why "x"
  expect_refusal "N-38a the level $old of an earlier engine"
  expect_out 'factory.*space.*intent' "N-38a the refusal names the three levels ($old)"
done
as_main rule propose --level galaxy --text "Use tabs." --why "x"
expect_refusal "N-38a a level that there is not"
as_main rule propose --level factory --text "Use tabs."
expect_refusal "N-38a no reason"
as_main rule propose --level factory --text "Be kind." --why "x"
expect_refusal "N-38a a rule that is in force already"

step "N-38b: a proposal goes on the list and leaves the file alone"
propose factory "Errors go to the error stream."
expect_ok "a rule for the factory is proposed"
A=$(proposal)
propose factory "Every script says how to call it."
expect_ok "a second one is proposed"
B=$(proposal)
propose factory "Money is counted in cents."
expect_ok "a third one is proposed"
C=$(proposal)
propose factory "Errors go to the error stream."
expect_out "$A" "the same rule again is the same proposal"
expect_eq "$(sed -n '3,$p' "$PROJ/CLAUDE.md")" "- Be kind." "N-38b the rule file is unchanged"
as_main next
expect_out 'Errors go to the error stream' "the list shows the rule"
expect_out 'for the whole factory' "the list shows the level"
expect_out 'closes it without effect' "the list says how it is closed without effect"

step "N-38c: words that put no rule in force"
human_says "Keep $A."
bf_word --quote "$LAST_QUOTE" --keep "$A"
expect_refusal "N-38c Keep asks for the rule, so it does not close the proposal"
human_says "I do not want $A."
bf_word --quote "$LAST_QUOTE" --decline "$A"
expect_ok "a no closes the proposal"
expect_eq "$(in_force 'error stream')" 0 "N-38c a no puts nothing in force"
bf_gate_open design-1 design
bf_page_set design-1
human_says "Approved, build it."
bf_gate_approve design-1 "$LAST_QUOTE"
expect_ok "the gate is approved"
expect_eq "$(in_force 'how to call it')" 0 "N-38c a yes to a gate puts nothing in force"
as_main decision list
expect_out "$B" "N-38c a yes to a gate leaves the proposal on the list"
as_main verdict ask --proposal "$C" --quote "Words that nobody said."
expect_refusal "N-38c a judge asked with words that the human never typed"

step "repair: the human asks, and the judge agrees"
propose factory "Dates are written as year, month, day."
D=$(proposal)
propose factory "A test never sleeps."
E=$(proposal)
human_says "Yes, make it a rule that dates are written as year, month, day."
as_main verdict ask --proposal "$D" --quote "$LAST_QUOTE" --json
expect_ok "the judge is asked"
JTOKEN=$(printf '%s' "$LAST_OUT" | jget token)
printf -- '- CLAUDE.md | asked | The words ask for this rule.\n' >"$SC/asked.md"
as_agent "$MAIN_SESSION" judge judge-1 verdict give --token "$JTOKEN" --file "$SC/asked.md"
expect_ok "N-38 repaired: the verdict is taken"
expect_eq "$(in_force 'year, month, day')" 1 "the rule stands in the file"
expect_eq "$(in_force 'Be kind')" 1 "the rule from before stands too"
expect_eq "$(in_force 'never sleeps')" 0 "the other proposal is not in force"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
expect_eq "$(in_force 'year, month, day')" 1 "the end of the turn does not take it back"
as_main decision list
expect_out "$E" "the other proposal still waits"

step "a rule for one intent holds at once and shows on the list"
printf '# Rules of this intent\n\n## Rules\n\n- W-1 | rule | One change for each pull request.\n  why: Reviews were slow.\n' >"$RECORDS/lead.md"
as_main decision list
expect_out 'One change for each pull request' "the list shows the rule of the intent"
expect_out 'holds already' "it says that it holds"

step "a final gate asks for rules worth keeping, whatever the number"
bf_cleanup_done none >/dev/null 2>&1
git_commit_all "the rule of the intent"
do_verification
as_main next
expect_no_out 'rules worth keeping: look' "no final gate waits, so the line is not there"
bf_gate_open final-1 final
expect_ok "the final gate opens"
expect_out 'rules worth keeping' "the opening asks for rules worth keeping"
PAGE="$(dirname "$RECORDS")/data/gate-final-1.json"
for rule in 'Every script says how to call it' 'Money is counted in cents' 'A test never sleeps'; do
  expect_eq "$(grep 'It was corrected twice' "$PAGE" | grep -c "$rule")" 1 "the page of the gate has the reason of the proposal that waits: $rule"
done
expect_eq "$(grep -c 'It was corrected twice' "$PAGE")" 3 "and of no other"
as_main next
expect_out 'rules worth keeping: look.*: [1-9]' "the checklist asks too, with a number"
bf_page_set final-1
human_says "Approved."
bf_gate_approve final-1 "$LAST_QUOTE"
expect_ok "nothing is refused because of the line"
as_main next
expect_no_out 'rules worth keeping: look' "the line goes with the gate"

summary
