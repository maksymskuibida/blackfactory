#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-8: the final gate must be opened from a clean checkout of the verified content.
# Repair: remove the stray file, so the folder is the verified content again.
begin n08-final-not-clean-checkout

new_scratch_project
reach_verified
echo "stray" >"$PROJ/stray.txt"

step "N-8: open the final gate from a folder with an untracked file"
bf_gate_open final-1 final
expect_refusal "N-8"
expect_out 'clean|checkout|content' "N-8 the refusal says the folder is not a clean checkout"

step "repair: remove the stray file"
rm -f "$PROJ/stray.txt"
bf_gate_open final-1 final
expect_ok "N-8 repaired: the final gate opens"

summary
