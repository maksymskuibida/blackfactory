#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-18: making the judge less strict needs the human's word. Making it stricter does not.
# Repair: the human says it, the command quotes the words.
begin n18-loosen-judge-mode

new_scratch_project
reach_design_approved

step "stricter needs no word"
bf_judge_mode strict
expect_ok "strict is set with no quote"

step "N-18a: loosen with no words"
bf_judge_mode normal
expect_refusal "N-18a"
expect_out 'human|word|quote' "N-18a the refusal asks for the human's word"

step "N-18b: loosen on words the human never typed"
bf_judge_mode normal --quote "Please make the judge normal again."
expect_refusal "N-18b"

step "repair: the human says it"
human_says "Make the judge normal again, I trust it."
bf_judge_mode normal --quote "$LAST_QUOTE"
expect_ok "N-18 repaired: the mode is normal"
bf_judge_mode --json
expect_out 'normal' "the mode reads back as normal"

summary
