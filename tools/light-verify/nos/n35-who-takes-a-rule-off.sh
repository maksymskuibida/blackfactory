#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-35: who takes a firm rule off. The one that set it, with a reason, or the human's word that names the rule. Never
# a caller under the rule, and never words that ask, refuse, speak of another rule or came before a newer no.
begin n35-who-takes-a-rule-off

new_scratch_project
write_records
git_commit_all "records and code"
rule() { # NAME_OF_FILE : a refusing entry of the main session. Sets RULE.
  as_main hooks add pre-tool --refuse "The file $1 is frozen until the release." --tool Bash --match "touch $1*"
  expect_ok "a firm rule is set on $1"
  RULE=$(printf '%s' "$LAST_OUT" | grep -oE 'H-[0-9]+' | head -1)
}
stops() { guard_bash "$MAIN_SESSION" implementer worker-1 "touch $1"; }
removes() { bfx_in "$MAIN_SESSION" hooks remove "$RULE" --why "The human asked." --quote "$1"; }

rule frozen-a.txt
A=$RULE
stops frozen-a.txt
expect_guard_denies "the rule stops an agent under the main session"
step "N-35a: a caller under the rule"
as_agent "$MAIN_SESSION" implementer worker-1 hooks remove "$A" --why "I need it."
expect_refusal "N-35a an agent under it"
as_main hooks remove "$A"
expect_refusal "N-35a the lead without a reason"
step "N-35b: words that do not take it off"
rule frozen-b.txt
B=$RULE
RULE=$A
for text in "Should I take $A off?" "Do not take $A off." "Ask me before you remove $A." "Yes." "Take $B off and look at $A." "$A is in the way."; do
  human_says "$text"
  removes "$text"
  expect_refusal "N-35b \"$text\""
done
human_says "Take $A off."
human_says "Wait, $A stays."
removes "Take $A off."
expect_refusal "N-35b a newer message leaves it on"
stops frozen-a.txt
expect_guard_denies "the rule still stands"
step "repair: the human's word that names it, and the lead with a reason"
human_says "Take $A off."
removes "Take $A off."
expect_ok "N-35 repaired: the human's word takes it off"
stops frozen-a.txt
expect_guard_allows "the call passes now"
as_main hooks remove "$B" --why "The release is out."
expect_ok "N-35 repaired: the lead takes its own rule off with a reason"
stops frozen-b.txt
expect_guard_allows "the call passes now"
step "a rule with an end"
as_main hooks add pre-tool --refuse "Frozen until the gate." --tool Bash --match "touch frozen-c.txt*" --end gate:design-1
expect_ok "a rule that ends with a gate is set"
stops frozen-c.txt
expect_guard_denies "it stops the call before the gate"
bf_gate_open design-1 design
bf_page_set design-1
human_says "Approved, build it."
bf_gate_approve design-1 "$LAST_QUOTE"
expect_ok "the gate is approved"
stops frozen-c.txt
expect_guard_allows "it ended with the gate"
bfx log --verify --all
expect_ok "the logs that hold these lines verify"

summary
