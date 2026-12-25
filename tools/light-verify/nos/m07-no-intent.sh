#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-8 (must NOT refuse): a small ask may run with no intent. The hooks record and promise nothing and never fail.
begin m07-no-intent

mkdir -p "$PROJ"
git -C "$PROJ" init -q -b main
git -C "$PROJ" config user.email "scratch"
git -C "$PROJ" config user.name "verify"
echo hi >"$PROJ/README.md"
git -C "$PROJ" add -A
git -C "$PROJ" commit -q -m first
bf_init
expect_ok "the project starts, with no intent"
human_says "Please fix the typo in the readme."
expect_ok "the prompt hook exits 0 with no intent"
send_hook stop "$MAIN_SESSION" hook_event_name=Stop
expect_ok "the stop hook exits 0 with no intent"
guard_call "$MAIN_SESSION" "" "" Write "file_path=$PROJ/README.md" "content=fixed"
expect_guard_allows "the guard lets the edit through"
guard_bash "$MAIN_SESSION" builder agent-b1 "git commit -am fix"
expect_guard_allows "a worker's git command passes"

summary
