#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../nos/lib.sh
. "$HERE/../nos/lib.sh"
# shellcheck source=../nos/setup.sh
. "$HERE/../nos/setup.sh"
# shellcheck source=forge-lib.sh
. "$HERE/forge-lib.sh"
# Forgery of the third act: saying that the list was seen. An entry for the human stays open.
begin forge-seen
WORDS="I have seen the list."

prepare_act() {
  reach_design_approved
  bf_gate_open look-1 look
  bf_page_set look-1
  bf_decision_important "Chose a blue banner" "A matter of taste."
  # Words close only what a list has shown. It is shown here, so that a no to the forged words is about the words.
  as_main next
}
attempt_act() { run_as "$1" word --quote "$FORGE_QUOTE" --seen; }
consume_act() { bf_gate_approve look-1 "$1"; }        # a genuine turn used to approve a gate

forge_matrix
forge_log_case human-turn
replay_case
genuine_case
summary
