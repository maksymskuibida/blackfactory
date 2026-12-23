#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-5 (must NOT refuse): making the judge stricter needs no word. In the strict mode an edit of a promise is a
# change at once: it needs no verdict, work goes on, and only the final gate waits for the human's word.
begin m04-strict-mode

new_scratch_project
reach_design_approved
bf_judge_mode strict
expect_ok "strict is set with no quote"
edit_promise N-1 "The tool prints the word hello, then a newline."
git_commit_all "edit N-1"

bf_gate_open look-1 look
expect_ok "a look gate opens: no verdict is needed in the strict mode"
bf_verify_start
expect_ok "a verification starts"
bf_gate_open final-1 final
expect_refusal "the final gate says no"
expect_out 'N-1' "it names the edited promise as an open change"

as_main next   # shows the change, so the words can be about it
human_says "Yes, keep the new wording of N-1."
bf_word --quote "$LAST_QUOTE" --change N-1
expect_ok "the human's word covers it"

summary
