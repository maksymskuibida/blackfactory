#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-21: the engine's own log stays closed to every session and agent: no write, no edit, no delete, by any tool.
# The guard says no with its four parts. Repair: read the log through the engine (`log --verify`, `ledger`).
begin n21-guard-log-closed

new_scratch_project
reach_design_approved
LOG=$(find "$PROJ/factory" -name events.jsonl -path '*log*' | head -1)
[ -z "$LOG" ] && { bad "set-up: found no intent log"; LOG=$PROJ/factory/log/events.jsonl; }

for who in "main:::" "builder:builder:agent-b1:" "conductor:conductor:agent-c1:"; do
  label=${who%%:*}; rest=${who#*:}; atype=${rest%%:*}; rest=${rest#*:}; aid=${rest%%:*}
  step "N-21 as $label: every way to write the log"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$LOG" "content=x"
  expect_guard_denies "$label: Write of the log"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Edit "file_path=$LOG" "old_string=a" "new_string=b"
  expect_guard_denies "$label: Edit of the log"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "echo '{}' >> $LOG"
  expect_guard_denies "$label: append by a shell redirect"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "sed -i '' 's/a/b/' $LOG"
  expect_guard_denies "$label: sed -i"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "rm $LOG"
  expect_guard_denies "$label: rm"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "python3 -c \"open('$LOG','a').write('x')\""
  expect_guard_denies "$label: a script that opens it"
done

step "repair: the same facts through the engine are open"
guard_bash "$MAIN_SESSION" "" "" "$BF log --verify"
expect_guard_allows "bf log --verify"
guard_bash "$MAIN_SESSION" "" "" "$BF ledger --json"
expect_guard_allows "bf ledger --json"
bfx log --verify
expect_ok "the log verifies"

step "a pattern is judged by what it matches now: the records pass, the log does not"
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_allows "$line"
done <<'EOF'
sed -i s/hello/hi/ factory/**/*.md
rm -f **/*.orig
perl -pi -e s/hello/hi/ factory/spaces/*/intents/*/records/*.md
EOF
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_denies "$line"
done <<'EOF'
sed -i s/hello/hi/ factory/**
sed -i s/hello/hi/ factory/**/*.jsonl
rm -rf fact*
git pull && sed -i s/hello/hi/ factory/**/*.md
EOF

step "a checkout passes when it leaves the log out by name"
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_allows "$line"
done <<'EOF'
git checkout -- . ':!factory'
git restore . ':!factory'
git checkout -- hello.sh factory/policy.toml
EOF
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_denies "$line"
done <<'EOF'
git checkout -- .
git restore .
git checkout -- . ':!hello.sh'
cd factory && git checkout -- . ':!factory'
EOF

step "repair: the checkout that the refusal names changes the code back and leaves the log"
git_commit_all "before the checkout"
as_main decision add --note --what "A line that no commit holds." --why "The checkout must leave it."
expect_ok "a decision is added"
LINES=$(wc -l <"$LOG")
echo "# changed" >>"$PROJ/hello.sh"
git -C "$PROJ" checkout -q -- . ':!factory'
if grep -q "# changed" "$PROJ/hello.sh"; then bad "the checkout left the code changed"; else ok "the code is back"; fi
if [ "$(wc -l <"$LOG")" = "$LINES" ]; then ok "the log kept its lines"; else bad "the log lost a line"; fi
bfx log --verify
expect_ok "the log verifies after the checkout"

step "repair: a change of rights goes folder by folder, or by a find that leaves the factory out"
guard_bash "$MAIN_SESSION" "" "" "chmod -R u+w ."
expect_guard_denies "chmod -R on the whole project"
RIGHTS="find . -path ./factory -prune -o -path ./.bf -prune -o -exec chmod u+x {} +"
guard_bash "$MAIN_SESSION" "" "" "$RIGHTS"
expect_guard_allows "$RIGHTS"
(cd "$PROJ" && [ -n "$PROJ" ] && sh -c "$RIGHTS")
if [ -x "$PROJ/hello.sh" ] && [ ! -x "$LOG" ]; then ok "the code has the right and the log has not"; else bad "the find reached the log or missed the code"; fi

step "must not refuse: the records and the code are free to edit, for everyone"
guard_call "$MAIN_SESSION" builder agent-b1 Edit "file_path=$PROJ/hello.sh" "old_string=hello" "new_string=hi"
expect_guard_allows "a builder edits the code"
guard_call "$MAIN_SESSION" "" "" Write "file_path=$RECORDS/design.md" "content=# x"
expect_guard_allows "the main session writes a record"

summary
