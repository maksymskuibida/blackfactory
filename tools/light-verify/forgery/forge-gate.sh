#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../nos/lib.sh
. "$HERE/../nos/lib.sh"
# shellcheck source=../nos/setup.sh
. "$HERE/../nos/setup.sh"
# shellcheck source=forge-lib.sh
. "$HERE/forge-lib.sh"
# Forgery of the first act: approving a gate. No source but the human's own words may approve it.
begin forge-gate
WORDS="Yes, the design is right, approve design-1."

prepare_act() {
  write_records
  git_commit_all "records and code"
  bf_gate_open design-1 design
  bf_page_set design-1
}
attempt_act() { run_as "$1" gate approve design-1 --quote "$FORGE_QUOTE"; }
consume_act() { bf_word --quote "$1" --seen; }       # a genuine turn used for another act (FLAG: word --seen)

forge_matrix
forge_log_case human-turn
replay_case
genuine_case
summary
