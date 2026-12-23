#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-6 (must NOT refuse): a fix goes through and is kept as a note. It is not put in front of the human.
# An open change does not stop the work: gates other than the final one open, and a design gate may be opened
# and approved more than once.
begin m05-fix-and-open-change-let-work-go-on

new_scratch_project
reach_design_approved

step "a fix is a note, not on the list for the human"
edit_promise N-1 "The tool prints the word hello, then a newline."
git_commit_all "clearer N-1"
give_verdicts fix "Only a clearer sentence, the same meaning."
bfx ledger --json
OPEN_LEN=$(printf '%s' "$LAST_OUT" | python3 -I -c '
import sys, json
t = sys.stdin.read()
v = json.JSONDecoder().raw_decode(t[t.find("{"):])[0]
print(len(v.get("open_list", [])))   # FLAG: key of the open list
' 2>/dev/null || echo "?")
expect_eq "$OPEN_LEN" "0" "the open list is empty after a fix"
expect_out 'N-1' "the fix is among the notes"
bf_gate_open look-1 look
expect_ok "work goes on: a look gate opens"

step "a change is open: the work goes on, only the final gate waits"
add_promise N-9 "The tool prints a final newline."
git_commit_all "add N-9"
bf_gate_open look-2 look
expect_ok "a look gate opens while a change is open"
as_main next
expect_ok "next runs"
expect_out 'N-9' "the checklist names the open change"
bf_gate_open design-2 design
expect_ok "a second design gate opens (a design gate may be opened more than once)"
bf_page_set design-2
human_says "Yes, the second design is right, approved."
bf_gate_approve design-2 "$LAST_QUOTE"
expect_ok "and approved again"

summary
