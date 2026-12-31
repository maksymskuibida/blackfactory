#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-19: a command of the old flow answers in one plain sentence: the engine was rebuilt, the command is gone,
# and which version is the last that can move a run of the old flow. One place decides, so every old command says the same, and
# nothing is written. This is not a four-part refusal: it is one sentence.
begin n19-old-flow-command

new_scratch_project
reach_design_approved
BEFORE=$SC/tree-before
AFTER=$SC/tree-after
tree_digest >"$BEFORE"

# FLAG: the commands of the old flow. Edit this list when the engine's list of retired commands is known.
OLD_COMMANDS=(
  "unit start U-1"
  "unit land U-1"
  "checkpoint close K-1"
  "amend open"
  "review token design"
  "evidence run check-1"
  "test-mode grant --quote yes"
  "plan check"
  "run start"
  "brief U-1"
  "report U-1 --result built"
  "gate skip design-1"
  "gate reject design-1"
  "hand-in idea"
)
REFERENCE=""
step "N-19: every command of the old flow"
for c in "${OLD_COMMANDS[@]}"; do
  # shellcheck disable=SC2086
  bfx $c
  expect_nonzero "old command '$c' does not run"
  expect_out 'rebuilt' "'$c' says the engine was rebuilt"
  expect_out 'last version' "'$c' names the last version that can move a run"
  lines=$(printf '%s\n' "$LAST_OUT" | grep -c . || true)
  if [ "$lines" -le 3 ]; then ok "'$c' answers in a sentence ($lines lines)"; else bad "'$c' answers with $lines lines, not one sentence"; fi
  # The sentence is the same for every command once the command's own name is masked.
  masked=$(printf '%s\n' "$LAST_OUT" | sed -E "s/\`?bf ${c%% *}[^\`]*\`?/<cmd>/g")
  if [ -z "$REFERENCE" ]; then REFERENCE=$masked; fi
  expect_eq "$masked" "$REFERENCE" "'$c' says what every other old command says (one place decides)"
done

step "nothing was written by any of them"
tree_digest >"$AFTER"
if diff -q "$BEFORE" "$AFTER" >/dev/null; then ok "the engine's folders are byte for byte as before"; else bad "an old command wrote into the engine's folders"; fi

summary
