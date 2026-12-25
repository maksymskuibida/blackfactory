#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-20: a run of the old flow (its log does not begin as a new log does): the checklist names it, and the
# engine writes nothing to it, whichever command or hook runs: not its log, not its spool, not its records.
# Hooks still exit 0.
begin n20-old-run

new_scratch_project
reach_design_approved
make_old_run
# The old run's own folder and the turns. Not the old run's: the space's log beside it, and the note in the state
# folder of what each session was told about the rules.
old_digest() { tree_digest | grep -v -e ' factory/spaces/log/' -e '/rule-turns/'; }
BEFORE=$SC/tree-before
AFTER=$SC/tree-after
old_digest >"$BEFORE"

step "N-20: the checklist names the old run"
for c in "status" "next"; do
  bfx "$c"
  expect_out 'old|migrat|rebuilt' "'$c' names the run of the old flow that is not migrated"
done

step "N-20: no command writes into an old run, whether it answers or refuses"
while read -r c; do
  # shellcheck disable=SC2086
  bfx $c
  old_digest >"$AFTER"
  if diff -q "$BEFORE" "$AFTER" >/dev/null; then ok "'$c' wrote nothing into the old run"; else
    bad "'$c' wrote into the old run (exit $LAST_CODE)"
    cp "$AFTER" "$BEFORE"
  fi
done <<'EOF'
waiting
progress
ledger --json
gate list
gate open look-1 --kind look
verify start
verdict ask
decision add --note --what x --why y
cleanup add copy /nowhere --why y
hooks add stop --reminder x
judge mode strict
page set gate-x https://page.invalid
EOF

step "the hooks never fail and never write into the old run"
human_says "A message in a chat whose run is of the old flow."
expect_ok "the prompt hook exits 0"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
expect_ok "the stop hook exits 0 (the detector may speak; it never errors)"
guard_bash "$MAIN_SESSION" "" "" "ls"
expect_guard_allows "the guard has an answer"

old_digest >"$AFTER"
if diff -q "$BEFORE" "$AFTER" >/dev/null; then ok "the old run is byte for byte as before"; else bad "something was written into the old run"; diff "$BEFORE" "$AFTER" | head -10; fi

step "the main session of the old run starts the migration in its own chat"
OLD_SUM=$(shasum <"$OLD_LOG")
human_says "Yes, move this run to the rebuilt engine and call the new one moved."
as_main intent new moved --quote "move this run to the rebuilt engine and call the new one moved"
expect_ok "the new intent is made on the words typed in the old run's chat"
as_main oldrun start default/main --to moved
expect_ok "the migration is started"
human_says "Go on."
bfx status
expect_out 'moved' "the session works on the new intent now"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
expect_no_out 'migrat' "the detector is silent once the migration started"
if [ "$(shasum <"$OLD_LOG")" = "$OLD_SUM" ]; then ok "the old log is byte for byte as before"; else bad "the old log changed"; fi

summary
