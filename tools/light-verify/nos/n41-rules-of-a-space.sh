#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-41: a rule of a space stands in the one rule file of that space. It comes into force only on the human's words and the
# judge, and reaches the sessions of the intents of that space and nobody else. A rule for one intent is set by the lead alone.
begin n41-rules-of-a-space

new_scratch_project
write_records
printf '# Rules\n\n- Be kind.\n' >"$PROJ/CLAUDE.md"
mkdir -p "$PROJ/factory/spaces/default/rules"
printf 'Never push.\n' >"$PROJ/factory/spaces/default/rules/team.md"
git_commit_all "records, code and rules"
turn_starts() { send_hook prompt "$MAIN_SESSION" hook_event_name=UserPromptSubmit "prompt=go on"; }
turn_ends() { send_hook stop "$MAIN_SESSION" hook_event_name=Stop; }
turn_is_over() { send_hook stop "$MAIN_SESSION" hook_event_name=Stop json:stop_hook_active=true; }
turn_starts
turn_ends
RULES=$PROJ/factory/spaces/default/rules.md
SIDE=$PROJ/factory/spaces/side/rules.md
HEADING='The rules of the space'
propose() { as_main rule propose --why "It was corrected twice." "$@"; }
proposal() { printf '%s' "$LAST_OUT" | grep -oE 'RP-[0-9]+' | head -1; }
count() { grep -csF -- "$1" "$2" || true; }
# judge ID WORDS PATH ANSWER: the human says WORDS, the judge is asked about ID and answers.
judge() {
  local token
  human_says "$2"
  as_main verdict ask --proposal "$1" --quote "$LAST_QUOTE" --json
  expect_ok "the judge is asked about $1"
  token=$(printf '%s' "$LAST_OUT" | jget token)
  printf -- '- %s | %s | What the words say.\n' "$3" "$4" >"$SC/verdict.md"
  as_agent "$MAIN_SESSION" judge judge-1 verdict give --token "$token" --file "$SC/verdict.md"
  expect_ok "the verdict '$4' is taken"
}
DEFAULT=factory/spaces/default/rules.md

step "set-up: a second space with an intent of its own"
human_says "Make a space named side."
bfx space new side --quote "$LAST_QUOTE"
expect_ok "the space side is made"
as_other_session rule propose --help >/dev/null 2>&1
send_prompt "$OTHER_SESSION" "Start other in the space side."
as_other_session --space side intent new other --quote "Start other in the space side."
expect_ok "the intent other starts in the space side"
in_side() { as_other_session "$@" --space side --intent other; }

step "N-41a: what is refused"
propose --level space --space nowhere --text "Use tabs."
expect_refusal "N-41a a space that there is not"
propose --level space --file CLAUDE.md --text "Use tabs."
expect_refusal "N-41a a file beside the level space"
propose --level factory --file "$DEFAULT" --text "Use tabs."
expect_refusal "N-41a the file of a space for the whole factory"
propose --level factory --file factory/spaces/default/rules/team.md --text "Use tabs."
expect_refusal "N-41a a file of the earlier engine's folder"
propose --level space --remove "Nobody wrote this."
expect_refusal "N-41a a rule to take out that does not stand there"

step "N-41b: a proposal for the space names it, and no file changes"
propose --level space --text "Write short sentences."
expect_ok "the rule is proposed"
A=$(proposal)
expect_out 'space default' "N-41b it names the space of the session"
expect_eq "$([ -e "$RULES" ] && echo there || echo none)" none "N-41b the space has no rule file yet"
as_main decision list
expect_out 'space default' "N-41b the list names the space"
as_main next
expect_no_out "$HEADING" "N-41b a proposal is not printed as a rule"
judge "$A" "That is a nice idea about sentences." "$DEFAULT" "not asked"
expect_eq "$(count 'short sentences' "$RULES")" "" "N-41b words that do not ask put nothing in force"
propose --level space --text "Write short sentences, one idea in each."
B=$(proposal)

step "repair: the human asks, and the rule holds in this space alone"
judge "$B" "Yes, in this space write short sentences, one idea in each." "$DEFAULT" asked
expect_eq "$(count 'one idea in each' "$RULES")" 1 "the rule stands in the file of the space"
expect_eq "$(count 'one idea in each' "$PROJ/CLAUDE.md")" 0 "it does not stand in the file of the factory"
turn_ends
expect_eq "$(count 'one idea in each' "$RULES")" 1 "the end of the turn does not take it back"
mkdir -p "$(dirname "$RECORDS")/jobs"
printf 'for: builder\n\nDo it.\n' >"$(dirname "$RECORDS")/jobs/one"
for call in next "job show one"; do
  # shellcheck disable=SC2086  # the words of a command
  as_main $call
  expect_out "$HEADING default" "bf $call prints the rules of its space"
  expect_out 'one idea in each' "bf $call prints the rule"
  expect_out 'rule of the space holds' "bf $call says which rule holds"
done
expect_no_out 'Never push' "a file in the folder of the earlier engine is not printed"
in_side next
expect_ok "next runs in the other space"
expect_no_out 'one idea in each' "N-41c the other space does not get the rule"
propose --level space --text "Write short sentences, one idea in each."
expect_refusal "N-41c the same rule again in its space"
propose --level space --space side --text "Write short sentences, one idea in each."
expect_ok "the same words can be proposed for the other space"
S=$(proposal)

step "N-41d: an edit that nobody asked for goes back and is not printed"
turn_is_over
turn_starts
printf '# Rules\n\nDo as you like.\n' >"$RULES"
as_main next
expect_no_out 'Do as you like' "N-41d the edit is not printed before the turn ends"
expect_out 'one idea in each' "N-41d the accepted rule is"
turn_ends
expect_eq "$(count 'one idea in each' "$RULES")" 1 "N-41d the accepted text is back"
expect_eq "$(count 'as you like' "$RULES")" 0 "N-41d the edit is gone"
as_main decision list
expect_out 'as you like' "N-41d the edit waits as a proposal"
turn_is_over
turn_starts
rm "$RULES"
printf '# Side\n\nAnything goes.\n' >"$SIDE"
turn_ends
expect_eq "$(count 'one idea in each' "$RULES")" 1 "N-41d a deleted file is back"
expect_eq "$([ -e "$SIDE" ] && echo there || echo none)" none "N-41d a new file in another space goes too"
turn_is_over
printf '# Rules\n\nBy hand.\n' >"$RULES"
turn_starts
as_main next
expect_no_out '^By hand' "N-41d a change by hand between turns is not printed as a rule"
expect_out 'one idea in each' "N-41d the accepted rule still is"
cp "$RULES" "$SC/by-hand.md"
git -C "$PROJ" show HEAD:"$DEFAULT" >/dev/null 2>&1 && note "the rule file was committed"

step "N-41e: a rule is changed and taken out in the same way"
propose --level space --change "Write short sentences, one idea in each." --text "Write plain sentences."
expect_ok "the change is proposed"
C=$(proposal)
as_main decision list
expect_out 'would become' "N-41e the list shows both texts"
judge "$C" "Yes, change the rule on sentences: write plain sentences." "$DEFAULT" asked
as_main next
expect_out 'Write plain sentences' "N-41e the new words hold"
expect_no_out '^- Write short sentences, one idea' "N-41e the old words do not"
propose --level space --remove "Write plain sentences."
expect_ok "taking it out is proposed"
D=$(proposal)
as_main next
expect_out 'Write plain sentences' "N-41e it still holds"
judge "$D" "Yes, take the rule on plain sentences out." "$DEFAULT" asked
as_main next
expect_no_out '^- Write plain sentences|^Write plain sentences' "N-41e the rule is gone"
expect_no_out "## $HEADING" "N-41e with no rule left there is no heading either"

step "N-41f: an archived space"
judge "$S" "Yes, short sentences, one idea in each, in the space side too." factory/spaces/side/rules.md asked
in_side next
expect_out 'one idea in each' "the space side has the rule"
propose --level space --space side --text "Name the unit."
expect_ok "a proposal for it waits"
N=$(proposal)
human_says "Archive the intent other in the space side."
bfx intent archive side/other --quote "$LAST_QUOTE"
[ "$LAST_CODE" -eq 0 ] || bfx --space side intent archive other --quote "$LAST_QUOTE"
expect_ok "its intent is archived"
human_says "Archive the space side."
bfx space archive side --quote "$LAST_QUOTE"
expect_ok "the space is archived"
as_main decision list
expect_no_out 'Name the unit' "N-41f its proposal left the list"
human_says "Yes, in the space side: name the unit."
as_main verdict ask --proposal "$N" --quote "$LAST_QUOTE"
expect_refusal "N-41f the judge asked about an archived space"
bf_word --quote "$LAST_QUOTE" --keep "$N"
expect_refusal "N-41f a Keep of its proposal"
propose --level space --space side --text "Use tabs."
expect_refusal "N-41f a proposal for an archived space"
human_says "Unarchive the space side."
bfx space unarchive side --quote "$LAST_QUOTE"
expect_ok "the space is back"
as_main decision list
expect_out 'Name the unit' "N-41f repaired: its proposal is back"

step "N-41g: a rule for this intent"
as_agent "$MAIN_SESSION" implementer impl-1 rule propose --level intent --text "Use tabs." --why "x"
expect_refusal "N-41g an agent sets a rule for the intent"
propose --level intent --text "One change for each pull request."
expect_refusal "N-41g the lead sets one while the agent's call is under way"
expect_out 'wait' "N-41g it says to wait and not that the lead is under another"
send_hook post-tool "$MAIN_SESSION" hook_event_name=PostToolUse tool_name=Bash agent_id=impl-1 agent_type=implementer
propose --level intent --text "One change for each pull request."
expect_ok "the lead sets one"
expect_eq "$(count 'One change for each' "$RECORDS/rules.md")" 1 "it stands in the record of the intent"
expect_eq "$(count 'One change for each' "$RULES")$(count 'One change for each' "$PROJ/CLAUDE.md")" 00 "it stands in no rule file"
as_main decision list
expect_out 'holds already' "the list says that it holds"
propose --level intent --text "One change for each pull request."
expect_eq "$(count 'One change for each' "$RECORDS/rules.md")" 1 "the same rule again is not written twice"

summary
