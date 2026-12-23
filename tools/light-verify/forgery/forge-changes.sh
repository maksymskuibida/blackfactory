#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../nos/lib.sh
. "$HERE/../nos/lib.sh"
# shellcheck source=../nos/setup.sh
. "$HERE/../nos/setup.sh"
# shellcheck source=forge-lib.sh
. "$HERE/forge-lib.sh"
# Forgery of the second act: approving changes by id. The open change stays open, the list does not shrink.
begin forge-changes
WORDS="Yes, keep the new promise N-9."

prepare_act() {
  reach_design_approved
  add_promise N-9 "The tool prints a final newline."
  git_commit_all "add N-9"
  # A change counts as shown only when a list or a page showed it. It is shown here, so that a no to the forged
  # words is about the words.
  as_main next
}
attempt_act() { run_as "$1" word --quote "$FORGE_QUOTE" --change N-9; }   # FLAG: word --change
consume_act() { bf_word --quote "$1" --seen; }

forge_matrix
forge_log_case human-turn
replay_case
genuine_case
summary
