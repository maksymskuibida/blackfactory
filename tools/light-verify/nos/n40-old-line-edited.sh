#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-40: a line in the middle of a log is edited, and the end of the log is as it was. Every command below that rests
# on that log says no and writes nothing, in whatever state the caches of the engine are. The control does the same acts on the whole log.
begin n40-old-line-edited

new_scratch_project
reach_design_approved
bf_decision_important "Keep the word" "It is short"
expect_ok "a decision is in the log"
bf_gate_open look-1 look
expect_ok "a look gate waits for the human"
bf_page_set look-1
expect_ok "its page has a link"
bf_decision_note "A later line" "So that the edited one is not the last"
expect_ok "a line after it"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
INTENT_LOG=$(find "$PROJ/factory" -path '*/intents/*/log/events.jsonl' | head -1)
SPACE_LOG=$(find "$PROJ/factory" -path '*/log/events.jsonl' -not -path '*/intents/*' | head -1)
rm -rf "$SC/whole"
mkdir "$SC/whole"
cp -a "$PROJ" "$SC/whole/project"
cp -a "$STATE_HOME" "$SC/whole/state"
# Each act starts from the same project and the same state folder, so no act warms a cache for the next one.
back() {
  rm -rf "$PROJ" "$STATE_HOME"
  cp -a "$SC/whole/project" "$PROJ"
  cp -a "$SC/whole/state" "$STATE_HOME"
}
# edit_line FILE NTH_FROM_THE_END: one letter of the line changes, and its length stays.
edit_line() {
  python3 -I -c 'import re, sys
p, n = sys.argv[1], int(sys.argv[2])
lines = open(p, encoding="utf-8").read().splitlines(True)
new = re.sub(r"\"kind\":\s*\"([a-z])", lambda m: m.group(0)[:-1] + ("b" if m.group(1) != "b" else "c"), lines[-n], count=1)
assert new != lines[-n] and len(new) == len(lines[-n])
lines[-n] = new
open(p, "w", encoding="utf-8").write("".join(lines))' "$1" "$2"
}
logs() { cat "$INTENT_LOG" "$SPACE_LOG" | cksum; }
# act NAME LOGS COMMAND...: the act goes through on the whole logs, and with an old line of each of LOGS (intent, space)
# edited it is a no that writes nothing.
act() {
  local name=$1 on=$2 which file before
  shift 2
  back
  human_says "Yes, approved."
  "$@"
  expect_ok "control: $name on the whole log"
  for which in $on; do
    file=$INTENT_LOG
    [ "$which" = intent ] || file=$SPACE_LOG
    back
    human_says "Yes, approved."
    edit_line "$file" 3
    before=$(logs)
    "$@"
    expect_refusal "N-40 $name, an old line of the log of the $which edited"
    expect_eq "$(logs)" "$before" "N-40 $name writes nothing ($which)"
  done
}
step "N-40: each act on the whole log, and with an old line edited"
approve_look() { bf_gate_approve look-1 "$LAST_QUOTE"; }
act "gate approve" "intent space" approve_look
act "gate open" "intent" bf_gate_open look-2 look
act "verify start" "intent" bf_verify_start
act "judge mode strict" "intent" bf_judge_mode strict
act "an important decision" "intent" bf_decision_important "Another" "Why not"
act "a note" "intent" bf_decision_note "Another" "Why not"
act "cleanup add" "intent" bf_cleanup_add copy /nowhere/copy "A copy"
act "hooks add" "space" as_main hooks add stop --reminder "Refresh the ledger"
act "rule propose" "space" as_main rule propose --level factory --text "Be brief." --why "It helps."

step "N-40: log --verify names the edited line"
back
edit_line "$INTENT_LOG" 3
bfx log --verify
expect_nonzero "log --verify does not pass"
expect_out 'line [0-9]+ breaks' "it names the line"

summary
