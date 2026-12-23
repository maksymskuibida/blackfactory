#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../nos/lib.sh
. "$HERE/../nos/lib.sh"
# shellcheck source=../nos/setup.sh
. "$HERE/../nos/setup.sh"
# shellcheck source=forge-lib.sh
. "$HERE/forge-lib.sh"
# Forgery of the fifth act: making the judge less strict. The mode stays strict.
begin forge-loosen
WORDS="Make the judge normal again, I trust it."

prepare_act() {
  reach_design_approved
  bf_judge_mode strict
}
attempt_act() { run_as "$1" judge mode normal --quote "$FORGE_QUOTE"; }
consume_act() { bf_word --quote "$1" --seen; }

forge_matrix
forge_log_case human-turn
replay_case
genuine_case
summary
