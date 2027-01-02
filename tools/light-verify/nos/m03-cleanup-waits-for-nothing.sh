#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-4 (must NOT refuse): nothing waits for cleanup except "finished". With a cleanup entry left, no command or
# edit is stopped, the final gate still opens and is approved; the checklist says "not cleaned up" and names the
# entry; once the entry is taken off or marked "stays" with a reason, and no worktree made for the work is left that no
# list names, the intent is finished.
begin m03-cleanup-waits-for-nothing

new_scratch_project
reach_verified
bf_cleanup_add worktree "$SC/left-over" "Made for a trial."
expect_ok "the cleanup entry is added"
CKEY=$(printf '%s' "$LAST_OUT" | jget key 2>/dev/null || true)     # FLAG: key of the entry
[ -z "$CKEY" ] && CKEY=$(printf '%s\n' "$LAST_OUT" | grep -oE 'C-[0-9]+|cl-[0-9]+' | head -1 || true)
[ -z "$CKEY" ] && { bad "set-up: no entry key came out of the cleanup add"; CKEY=C-1; }

step "nothing is stopped while it is left"
as_main next
expect_ok "next runs"
expect_out 'clean' "the checklist says what is left to clean up"
expect_out 'left-over' "the checklist names the entry"
bf_gate_open final-1 final
expect_ok "the final gate opens with a cleanup entry left"
bf_page_set final-1
human_says "Yes, the result is right, approved."
bf_gate_approve final-1 "$LAST_QUOTE"
expect_ok "the final gate is approved with a cleanup entry left"

step "the intent is not finished until the entry is gone or stays"
bfx status
expect_out 'not cleaned|clean' "the status says the cleanup is not done"
expect_no_out 'finished: *true|is finished' "the status does not say finished"
bf_cleanup_stays "$CKEY" "Kept for the next trial."
expect_ok "the entry is marked as staying, with a reason"
bfx status
expect_out 'approved, 1 worktree still on the disk' "the verifier's own worktree, which no list names, holds the word back"
expect_no_out 'finished' "the status does not say finished while it is there"
LEFT=$(git -C "$PROJ" worktree list --porcelain | sed -n 's/^worktree //p' | grep '/clean-V-' | head -1)
git -C "$PROJ" worktree remove --force "$LEFT"
bfx cleanup add worktree "$LEFT" --settle --why "The verification is over."
expect_ok "the verifier's own worktree is removed and listed as gone in one step"
bfx status
expect_out 'finished' "once the entry stays with a reason and the verifier's own worktree is gone, the status says finished"

summary
