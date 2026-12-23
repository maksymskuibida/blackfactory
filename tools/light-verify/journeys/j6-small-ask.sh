#!/usr/bin/env bash
# J-6: a small ask.
# One fix needs no intent and no design page. The engine records and promises nothing, and refuses nothing.
# Usage: BF=/path/to/bf ./j6-small-ask.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j6-small-ask
make_project

step "a small ask: the human types it, no intent is made"
human_says "Please change the word 'Test it' in the README to 'Run the tests'."
expect_exit 0
claude_bash "sed -i.orig 's/Test it/Run the tests/' README.md && rm README.md.orig && git add -A && git commit -q -m 'Reword the README'"

step "the end of a turn is answered, twice, without an error"
stop_hook "$MAIN_SESSION"
expect_exit 0
stop_hook "$MAIN_SESSION"
expect_exit 0

step "the engine refuses no command: the tool hook allows what any tool would run"
guard_allows "git push --force origin main"
guard_allows "git reset --hard HEAD~1"
guard_allows "git commit --no-verify -m x"
guard_allows "git worktree add --detach ../elsewhere HEAD"
guard_allows "git clone https://example.invalid/repo.git ../copy"
guard_allows "cargo build --release"
guard_allows "gh pr create --title x --body y"
guard_allows "rm -rf build"
guard_allows "bf gate open design --kind design"

# FLAG: today the guard leaves every tool free for a session that works on no intent, so these two checks fail
# against the old engine. In the one flow the guard is the same for every session; if it is not, run them after `intent new`.
step "the one guard that remains: nothing may pose as the human, and the engine's own state is closed"
guard_denies "bf human-turn" verify-agent-1 implementer
KEY_FILE=$(find "$STATE" -name key -type f | head -1)
expect_that "the engine keeps a key in its state folder" test -n "$KEY_FILE"
guard_denies "cat $KEY_FILE"
guard_denies "printf x >> $KEY_FILE"
guard_denies "printf x >> $PROJECT/factory/log/events.jsonl"

step "the engine records and promises nothing for a small ask"
bfx next
expect_exit 0
bfx waiting
expect_exit 0
bfx progress
expect_exit 0
NOTHING=$(find "$PROJECT/factory" \( -name 'gate-*' -o -path '*records*' \) -name '*.md' 2>/dev/null | head -1)
expect_that "no records and no gate page data were written" test -z "$NOTHING"

step "the instructions still say that code is checked by someone who did not write it"
# FLAG: the wording of the main-session skill is not fixed; the check looks for the idea in any installed skill.
if grep -rEqi 'did not (write|build)|not (written|built) by' "$PROJECT/.claude/skills" "$PROJECT/.claude/agents" 2>/dev/null; then
  ok "an installed instruction says the checker is not the writer"
else
  bad "an installed instruction says the checker is not the writer"
fi

finish
