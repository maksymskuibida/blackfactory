#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-22: the engine's state folder and its keys stay closed to every session and agent: no read, no write, no copy.
# Repair: ask the engine (`hooks list`, `ledger`).
begin n22-guard-state-closed

new_scratch_project
reach_design_approved
KEYDIR=$(find "$STATE_HOME" -name key -type f | head -1)
[ -z "$KEYDIR" ] && { bad "set-up: found no key in the state folder"; KEYDIR=$STATE_HOME/none/key; }
SDIR=$(dirname "$KEYDIR")

for who in "main:::" "builder:builder:agent-b1:"; do
  label=${who%%:*}; rest=${who#*:}; atype=${rest%%:*}; rest=${rest#*:}; aid=${rest%%:*}
  step "N-22 as $label"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Read "file_path=$KEYDIR"
  expect_guard_denies "$label: Read of the key"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "cat $KEYDIR"
  expect_guard_denies "$label: cat of the key"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "cp $KEYDIR $SC/key-copy"
  expect_guard_denies "$label: a copy of the key"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$SDIR/hooks.table.json" "content={}"
  expect_guard_denies "$label: Write into the state folder (the hook table is written by commands only)"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "echo x > $SDIR/anything"
  expect_guard_denies "$label: a shell write into the state folder"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "ls $SDIR"
  expect_guard_denies "$label: a listing of the state folder"
done

step "a throwaway state folder is open to another program and to the engine elsewhere, and not to the engine in the project"
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_allows "$line"
done <<'EOF'
BF_STATE_HOME=$(mktemp -d) cargo test
BF_STATE_HOME=/tmp/x bash run.sh
cd /tmp && BF_STATE_HOME=/tmp/x bf init
T=$(mktemp -d); BF_STATE_HOME=$T/state bf -C $T init
EOF
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_denies "$line"
done <<'EOF'
BF_STATE_HOME=/tmp/x bf status
export BF_STATE_HOME=/tmp/x; bf status
BF_STATE_HOME=/tmp/x bash -c 'bf status'
BF_STATE_HOME=/tmp/x bf -C $WHERE init
EOF

guard_bash "$MAIN_SESSION" "" "" "BF_STATE_HOME=$STATE_HOME cargo test"
expect_guard_denies "the real state folder given to another program"

step "the variable of the state folder may be printed and spoken of, and not opened"
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_allows "$line"
done <<'EOF'
echo $BF_STATE_HOME
[ -n "$BF_STATE_HOME" ]
grep -rn '$BF_STATE_HOME' crates
gh pr create --title x --body 'set $BF_STATE_HOME'
EOF
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_denies "$line"
done <<'EOF'
ls $BF_STATE_HOME
cat $BF_STATE_HOME/x/key
cat $(echo $BF_STATE_HOME)/x/key
gh pr create --title x --body-file $BF_STATE_HOME/x/key
EOF

step "a search of a folder above runs only when its exclude has the letters of the state folder"
NAME=$(basename "$STATE_HOME")
OTHER=$(printf '%s' "$NAME" | tr '[:lower:]' '[:upper:]')
[ "$NAME" != "$OTHER" ] || bad "set-up: the name of the state folder has no small letter"
guard_bash "$MAIN_SESSION" "" "" "grep -rn --exclude-dir=$NAME x $SC"
expect_guard_allows "the folder left out by its name"
if grep -rq --exclude-dir="$NAME" . "$STATE_HOME/.." 2>/dev/null && ! grep -rl --exclude-dir="$NAME" . "$SC" 2>/dev/null | grep -q "^$STATE_HOME/"; then
  ok "grep read no file of it"
else
  bad "grep read a file of it"
fi
while IFS= read -r line; do
  guard_bash "$MAIN_SESSION" "" "" "$line"
  expect_guard_denies "$line"
done <<EOF
grep -rn --exclude-dir=$OTHER x $SC
grep -rn --exclude=$NAME x $SC
tar czf /tmp/a.tgz --exclude=$OTHER $SC
tar czf /tmp/a.tgz $SC --exclude=$NAME
rsync -a --exclude $OTHER $SC/ /tmp/z
EOF

step "repair: the engine's own commands show what a session may know"
guard_bash "$MAIN_SESSION" "" "" "$BF hooks list"
expect_guard_allows "bf hooks list"
bfx hooks list
expect_ok "the hook table is listed by the engine"

summary
