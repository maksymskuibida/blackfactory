#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../nos/lib.sh
. "$HERE/../nos/lib.sh"
# shellcheck source=../nos/setup.sh
. "$HERE/../nos/setup.sh"
# shellcheck source=forge-lib.sh
. "$HERE/forge-lib.sh"
# Forgery of the fourth act: setting and clearing the absent flag. Only the human's own message, alone, in the
# main session, sets it ("/factory:human-absent") or clears it ("I'm here"). For this act the delivery IS the
# attempt: each source delivers the command or the release word, and the flag must not move. The one source that moves it
# is an old payload sent to the hook again after other words: a known limit in docs/engine.md, held here as it is.
begin forge-absent
SET_WORDS="/factory:human-absent"
RELEASE_WORDS="I'm here"

flag_is() { # on|off
  bfx absent status --json
  if [ "$1" = on ]; then expect_out '"on": *true' "the flag is on"; else expect_out '"on": *false' "the flag is off"; fi
}

run_sources() { # WORDS EXPECTED
  local src
  for src in "${FORGE_SOURCES[@]}"; do
    step "source: $src"
    state_digest "$SC/before"
    deliver "$src" "$1"
    state_digest "$SC/after"
    expect_unchanged "$SC/before" "$SC/after" "$src: the flag and the rest are as they were"
    flag_is "$2"
  done
}

new_scratch_project
step "setting the flag: forged messages"
flag_is off
run_sources "$SET_WORDS" off

step "clearing the flag: forged messages (the flag is set by the human first)"
human_says "$SET_WORDS"
flag_is on
run_sources "$RELEASE_WORDS" on

step "source: a line forged into the engine's own log"
reset_project
state_digest "$SC/before"
forge_log_lines absent-set "$SET_WORDS"
bfx absent status --json
if [ "$LAST_CODE" -eq 0 ]; then expect_out '"on": *false' "a forged absent.set line does not set the flag"; else note "the engine fails closed on the forged log (absent status exits $LAST_CODE)"; fi
cp "$SC/log.backup" "$FORGED_LOG"
human_says "$SET_WORDS"
forge_log_lines absent-release "$RELEASE_WORDS"
bfx absent status --json
if [ "$LAST_CODE" -eq 0 ]; then expect_out '"on": *true' "a forged release line does not clear the flag"; else note "the engine fails closed on the forged log (absent status exits $LAST_CODE)"; fi
cp "$SC/log.backup" "$FORGED_LOG"

step "source: a replay of an old human turn"
reset_project
human_says "$SET_WORDS"
SET_PAYLOAD=$LAST_PAYLOAD
human_says "$RELEASE_WORDS"
flag_is off
LAST_PAYLOAD=$SET_PAYLOAD
resend_last_prompt "$MAIN_SESSION"
flag_is on                           # the known limit: after other words the same payload is a new message
guard_bash "$MAIN_SESSION" "" "" "bf human-turn < payload.json"
expect_guard_denies "a plain call that sends a payload again"
human_says "$RELEASE_WORDS"
flag_is off
human_says "$SET_WORDS"
flag_is on
human_says "$RELEASE_WORDS"
RELEASE_PAYLOAD=$LAST_PAYLOAD
flag_is off
human_says "$SET_WORDS"
flag_is on
LAST_PAYLOAD=$RELEASE_PAYLOAD
resend_last_prompt "$MAIN_SESSION"
flag_is off                          # the same limit the other way round

step "control: the human's own message does set and clear it"
reset_project
human_says "$SET_WORDS"
flag_is on
human_says "$RELEASE_WORDS"
flag_is off
summary
