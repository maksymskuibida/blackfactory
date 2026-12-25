#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-39: a watch says what ends it. One that was stopped from outside, or ended with no new one, is named in one line while
# a job is open. A scheduled task that did not come is named too, and is put on the cleanup list when the last job closes.
# The script moves the times in the notes of the watch back, because nobody waits a quarter of an hour here.
begin n39-watch-and-wake

new_scratch_project
write_records
mkdir -p "$(dirname "$RECORDS")/jobs"
JOB=$(dirname "$RECORDS")/jobs/greet
printf 'for: worker\n\nDo it.\n' >"$JOB"
git_commit_all "records, code and a job"
back() { # FILE_END MINUTES KEY... : move these times in the notes back
  python3 -I - "$STATE_HOME" "$@" <<'PY'
import json, pathlib, sys
root, end, minutes, keys = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4:]
for f in pathlib.Path(root).rglob("*" + end):
    d = json.loads(f.read_text())
    for k in keys:
        if isinstance(d.get(k), int):
            d[k] -= 60 * minutes
        elif isinstance(d.get(k), list):
            d[k][1] -= 60 * minutes
    f.write_text(json.dumps(d))
PY
}
prompt() { send_hook prompt "$MAIN_SESSION" hook_event_name=UserPromptSubmit "prompt=go on"; }
killed_watch() { # ARGS : start a watch in the background and kill it as a harness does
  pass_for "$MAIN_SESSION" "" "" watch "$@"
  (cd "$PROJ" && exec env ${MAIN_ENV:+-u CLAUDE_CODE_SESSION_ID} BF_STATE_HOME="$STATE_HOME" ${MAIN_ENV:+"$MAIN_ENV"} "$BF" watch "$@") >"$SC/watch.out" 2>&1 &
  local pid=$! i
  for i in 1 2 3 4 5 6 7 8 9 10; do
    [ -n "$(find "$STATE_HOME" -name '*.last.json' -newer "$JOB")" ] && break
    sleep 0.3
  done
  sleep 0.5
  kill -9 "$pid"
  wait "$pid" 2>/dev/null
}

step "N-39a: a watch that does not say what ends it"
as_main watch
expect_nonzero "N-39a no --wake"
expect_out 'wake slow --every' "N-39a it says how to choose"
expect_out 'wake time' "N-39a it names the other way"
as_main watch --wake slow
expect_nonzero "N-39a slow without the interval"
as_main watch --wake time --every 60
expect_nonzero "N-39a an interval beside the time"
as_main next
expect_no_out 'No watch runs' "a session that never had a watch gets no line"

step "each wake text"
as_main watch --wake time --minutes 0
expect_ok "a watch by the time ends by itself"
expect_out 'time is up' "it says why"
expect_out 'worth keeping as a rule' "it asks for rules worth keeping"
as_main watch --wake slow --every 60 --minutes 0
expect_ok "a watch for slow places alone reaches the end of its life"
expect_out 'scheduled wake is the one to act on' "it says so"
expect_out 'worth keeping as a rule' "it asks for rules worth keeping"
back .last.json 20 ended seen
prompt
expect_no_out 'No watch runs' "beside a scheduled task its end is not told"
as_main watch --wake slow --every 60 --minutes 5 --slow-after 0
expect_ok "it ends for a slow place"
expect_out 'Slow in the build' "it names the slow place"

step "a watch that was killed"
as_main watch --wake time --minutes 0
killed_watch --wake time --minutes 9
prompt
expect_out 'stopped from outside' "the next prompt says that no watch runs"
expect_out '1 open job' "with the number of open jobs"
expect_out 'bf watch --wake time' "with the command"
prompt
expect_no_out 'No watch runs' "it is said once"
as_main next
expect_no_out 'No watch runs: ' "also in the checklist"
back .wake.json 16 told
as_main next
expect_out 'No watch runs' "after a quarter of an hour it is said again"

step "a watch that ended and was not started again"
as_main watch --wake time --minutes 0
prompt
expect_no_out 'No watch runs' "at once nothing is said"
back .last.json 6 ended seen
prompt
expect_out 'yours ended at' "after five minutes it is"

step "a scheduled wake that did not come"
as_main watch --wake slow --every 60 --minutes 0
prompt
expect_no_out 'scheduled wake did not come' "in time nothing is said"
back .wake.json 76 prompted
prompt
expect_out 'scheduled wake did not come' "past the interval and a quarter of an hour it is said"
prompt
expect_no_out 'scheduled wake did not come' "once"

step "the last job closes"
printf 'for: worker\nstate: closed\n\nDo it.\n' >"$JOB"   # FLAG: how a job is closed
as_main next
as_main cleanup list
expect_out 'scheduled task that wakes' "the cleanup list has the scheduled task"
KEY=$(printf '%s\n' "$LAST_OUT" | grep 'scheduled task that wakes' | grep -oE 'C-[0-9]+' | head -1)
as_main next
as_main cleanup list
expect_eq "$(printf '%s\n' "$LAST_OUT" | grep -c 'scheduled task that wakes')" 1 "once"
bf_cleanup_done "$KEY"
expect_ok "the entry is closed"
back .wake.json 200 prompted
prompt
expect_no_out 'scheduled wake|No watch runs' "after that nothing is said"

summary
