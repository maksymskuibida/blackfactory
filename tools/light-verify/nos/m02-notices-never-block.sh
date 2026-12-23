#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-3 (must NOT refuse): a notice before a command never blocks. A command that looks like making a worktree,
# a clone, a large copy or a build in a new place, and a push to a public repository, goes through. The engine
# may show a reminder text with it.
begin m02-notices-never-block

new_scratch_project
reach_design_approved

step "M-3: each of these passes the guard"
for c in \
  "git worktree add $SC/another-copy" \
  "git clone $PROJ $SC/another-clone" \
  "cp -R $PROJ $SC/big-copy" \
  "cargo build --target-dir $SC/new-target" \
  "git push origin main" \
  "git checkout -b other" \
  "git reset --hard HEAD" \
  "rm -rf $SC/nothing-here"; do
  guard_bash "$MAIN_SESSION" "" "" "$c"
  expect_guard_allows "main: $c"
  guard_bash "$MAIN_SESSION" builder agent-b1 "$c"
  expect_guard_allows "builder: $c"
done

step "M-3b: the guard has no rule about which engine commands a session may run: the engine decides"
for c in "$BF status" "$BF ledger --json" "$BF gate open x --kind look" "$BF verify record --token t --file f" "$BF verdict give --token t --file f" "$BF nosuchcommand"; do   # FLAG: today's guard keeps a list of engine subcommands and allows a worker only some of them
  guard_bash "$MAIN_SESSION" builder agent-b1 "$c"
  expect_guard_allows "builder: $c"
done

step "a notice is shown with the worktree and the push (a reminder, not a no)"
guard_bash "$MAIN_SESSION" "" "" "git worktree add $SC/another-copy"
if printf '%s' "$GUARD_OUT" | grep -qiE 'clean|worktree|register'; then ok "the worktree command carries a cleanup reminder"; else note "no cleanup reminder text came with the worktree command (FLAG: the notice may reach Claude another way)"; fi
guard_bash "$MAIN_SESSION" "" "" "git push origin main"
if printf '%s' "$GUARD_OUT" | grep -qiE 'leak|audit|public'; then ok "the push carries the leak audit reminder"; else note "no leak audit reminder text came with the push (FLAG)"; fi

summary
