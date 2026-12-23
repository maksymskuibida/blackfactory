#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# C-1 (not a no): a record that cannot be parsed, or an id used twice, is an input error. The command that
# needs the records stops and names the file and the line. It is no rule: it has no four parts to check, and
# nothing else is affected (commands that need no records still run).
begin c01-input-errors

new_scratch_project
reach_design_approved
LOOK=0

input_error_case() { # LABEL FILE LINE
  LOOK=$((LOOK + 1))
  bf_gate_open "look-$LOOK" look
  expect_nonzero "$1: the command that reads the records stops"
  expect_out "$(basename "$2")" "$1: it names the file"
  expect_out "(:|line |ln )$3([^0-9]|$)" "$1: it names the line"
  bfx log --verify
  expect_ok "$1: a command that reads no records still runs"
  bfx absent status
  expect_ok "$1: so does the flag's status"
}

step "a line that looks like an item but has no sentence"
printf '# Bad\n\n## Section\n\n- N-7 | promise\n' >"$RECORDS/bad.md"
input_error_case "C-1a" "$RECORDS/bad.md" 5
rm -f "$RECORDS/bad.md"

step "a tab in the indentation"
printf '# Bad\n\n## Section\n\n- N-8 | note | A note.\n\tmore: tabbed\n' >"$RECORDS/bad.md"
input_error_case "C-1b" "$RECORDS/bad.md" 6
rm -f "$RECORDS/bad.md"

step "a promise id used twice, across two files"
printf '# More\n\n## Added\n\n- N-1 | promise | Again.\n' >"$RECORDS/bad.md"
input_error_case "C-1c" "$RECORDS/bad.md" 5
LOOK=$((LOOK + 1))
bf_gate_open "look-$LOOK" look
expect_out 'design\.md' "C-1c it names the other place too"
rm -f "$RECORDS/bad.md"

step "once the records parse again the command runs"
bf_gate_open look-ok look
expect_ok "the gate opens"

summary
