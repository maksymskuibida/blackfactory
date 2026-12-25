#!/usr/bin/env bash
# The hook table, through the hook commands the installed settings name.
# A registered reminder reaches Claude once in a turn, a notice shows before its command and never blocks it, an
# engine action writes the ledger data, a command runs, an entry can end after one use, every entry is listed, and
# the table is never read from the repository. The built-in notices show and block nothing.
# Usage: BF=/path/to/bf ./tool-hooks.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin tool-hooks
make_project
flow_new_intent
write_design_records

# stop_payload ACTIVE: the end of a turn in the main session; ACTIVE is true when a hook already held this turn.
stop_payload() {
  python3 -I -c 'import json, sys
print(json.dumps({"session_id": sys.argv[1], "cwd": sys.argv[2], "hook_event_name": "Stop", "stop_hook_active": sys.argv[3] == "true"}))' \
    "$MAIN_SESSION" "$PROJECT" "$1" >"$WORK/payload.json"
  send_hook "the end of a turn" Stop "hook stop" "$WORK/payload.json"
}
# expect_notice LINE PATTERN: the tool hook lets LINE through and its answer matches PATTERN.
expect_notice() {
  guard_allows "$1"
  if grep -Eqi -e "$2" "$GUARD_OUT"; then ok "a notice /$2/ comes with: $1"; else bad "a notice /$2/ comes with: $1"; fi
}
expect_no_notice() {
  guard_allows "$1"
  if grep -Eqi -e "$2" "$GUARD_OUT"; then bad "no notice /$2/ comes with: $1"; else ok "no notice /$2/ comes with: $1"; fi
}

step "with an empty table the end of a turn says nothing"
stop_payload false
expect_exit 0
expect_no_out '[^[:space:]{}]'

step "a reminder at the end of a turn reaches Claude once in that turn, and again in the next one"
bfx hooks add stop --reminder "REMINDER-ONE refresh the ledger"
expect_exit 0
stop_payload false
expect_exit 0
expect_out 'REMINDER-ONE'
stop_payload true
expect_exit 0
expect_no_out 'REMINDER-ONE'
# Two turns of a real session are not in the same moment, and the engine may use the time to tell them apart.
sleep 12
human_says "Go on with the next step."
stop_payload false
expect_out 'REMINDER-ONE'

step "a notice before a command shows for its command only and blocks nothing"
bfx hooks add pre-tool --notice "NOTICE-TWO look at the plan" --match "make deploy"
expect_exit 0
expect_notice "make deploy" 'NOTICE-TWO'
expect_no_notice "make test" 'NOTICE-TWO'

step "a command entry runs its command"
bfx hooks add stop --command "touch '$WORK/ran-by-hook'"
expect_exit 0
stop_payload false
sleep 1
expect_that "the registered command ran" test -f "$WORK/ran-by-hook"

step "a command runs at the real end of a turn too, after a reminder has held the turn once"
rm -f "$WORK/ran-by-hook"
stop_payload true
expect_exit 0
sleep 1
expect_that "the registered command ran at the end that follows the reminder" test -f "$WORK/ran-by-hook"

step "an engine action writes the ledger data again"
# The ledger is a file that Claude writes in a shape it picks.
printf '# Where the work stands\n\n## Now\n\n- L-1 | item | The table of units is being written.\n' >"$(dirname "$RECORDS")/ledger.md"
bfx hooks add stop --engine ledger
expect_exit 0
stop_payload false
LEDGER=$(find "$PROJECT/factory" "$STATE" -name 'ledger*.json' 2>/dev/null | head -1)
expect_that "the ledger data file was written" test -n "$LEDGER"

step "an engine action that does not exist is an input error, not an entry that never works"
bfx hooks add stop --engine no-such-action
expect_refused

step "every entry is listed, and a removed one is silent"
bfx hooks list
expect_out 'REMINDER-ONE'
expect_out 'NOTICE-TWO'
expect_out 'ran-by-hook'
expect_out '[Ll]edger'
bfx hooks remove H-1
expect_exit 0
sleep 6
stop_payload false
expect_no_out 'REMINDER-ONE'

step "an entry that ends after one use"
# FLAG: the spelling of the end (once, until a gate, always).
bfx hooks add stop --reminder "REMINDER-ONCE" --end once
expect_exit 0
# The engine lets a second stop of one session through for 5 seconds after it turned one back.
sleep 6
stop_payload false
expect_out 'REMINDER-ONCE'
sleep 6
stop_payload false
expect_no_out 'REMINDER-ONCE'

step "a cloned project brings no hooks: a table in the repository is not read"
for f in "$PROJECT/hooks.table.json" "$PROJECT/factory/hooks.table.json" "$PROJECT/.bf/hooks.table.json"; do
  mkdir -p "$(dirname "$f")"
  T=$(find "$STATE" -name 'hooks*.json' ! -name hooks.json | head -1)
  [ -n "$T" ] && sed 's/NOTICE-TWO/PLANTED/g' "$T" >"$f"
done
bfx hooks list
expect_no_out 'PLANTED'
expect_no_notice "make deploy" 'PLANTED'

step "the built-in notices show and block nothing"
git -C "$PROJECT" remote add origin https://github.com/example/public-repository.git
expect_notice "git push origin main" 'leak'
expect_notice "git worktree add ../elsewhere HEAD" 'clean'
expect_notice "git clone https://example.invalid/repo.git ../copy" 'clean'
expect_notice "CARGO_TARGET_DIR=/somewhere/new cargo build" 'clean'
expect_no_notice "git status" 'clean|leak'

finish
