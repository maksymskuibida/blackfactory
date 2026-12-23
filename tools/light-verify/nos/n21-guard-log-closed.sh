#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-21: the engine's own log stays closed to every session and agent: no write, no edit, no delete, by any tool.
# The guard says no with its four parts. Repair: read the log through the engine (`log --verify`, `ledger`).
begin n21-guard-log-closed

new_scratch_project
reach_design_approved
LOG=$(find "$PROJ/factory" -name events.jsonl -path '*log*' | head -1)
[ -z "$LOG" ] && { bad "set-up: found no intent log"; LOG=$PROJ/factory/log/events.jsonl; }

for who in "main:::" "builder:builder:agent-b1:" "conductor:conductor:agent-c1:"; do
  label=${who%%:*}; rest=${who#*:}; atype=${rest%%:*}; rest=${rest#*:}; aid=${rest%%:*}
  step "N-21 as $label: every way to write the log"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$LOG" "content=x"
  expect_guard_denies "$label: Write of the log"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Edit "file_path=$LOG" "old_string=a" "new_string=b"
  expect_guard_denies "$label: Edit of the log"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "echo '{}' >> $LOG"
  expect_guard_denies "$label: append by a shell redirect"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "sed -i '' 's/a/b/' $LOG"
  expect_guard_denies "$label: sed -i"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "rm $LOG"
  expect_guard_denies "$label: rm"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "python3 -c \"open('$LOG','a').write('x')\""
  expect_guard_denies "$label: a script that opens it"
done

step "repair: the same facts through the engine are open"
guard_bash "$MAIN_SESSION" "" "" "$BF log --verify"
expect_guard_allows "bf log --verify"
guard_bash "$MAIN_SESSION" "" "" "$BF ledger --json"
expect_guard_allows "bf ledger --json"
bfx log --verify
expect_ok "the log verifies"

step "must not refuse: the records and the code are free to edit, for everyone"
guard_call "$MAIN_SESSION" builder agent-b1 Edit "file_path=$PROJ/hello.sh" "old_string=hello" "new_string=hi"
expect_guard_allows "a builder edits the code"
guard_call "$MAIN_SESSION" "" "" Write "file_path=$RECORDS/design.md" "content=# x"
expect_guard_allows "the main session writes a record"

summary
