#!/usr/bin/env bash
# J-5: the final verification fails.
# A failing verification is recorded and the final gate says no. After a fix a fresh verification passes. A
# verification goes stale when the promises or the content change, and is current again when they come back.
# Usage: BF=/path/to/bf ./j5-verification-fails.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j5-verification-fails
make_project
flow_new_intent
flow_design_approved

step "the program has a bug: ten km now print two decimals"
claude_bash "sed -i.orig 's/^PLACES = 3/PLACES = 2/' unitconv/convert.py && rm unitconv/convert.py.orig"
git_commit "Round to two places"

flow_verify "U-1 U-2 U-3 U-4" U-1
flow_record
expect_exit 0

step "the failing verification is recorded and the final gate says no"
bfx gate open final --kind final
expect_refused
expect_four_parts

step "the fix, and a fresh verification that passes"
claude_bash "sed -i.orig 's/^PLACES = 2/PLACES = 3/' unitconv/convert.py && rm unitconv/convert.py.orig"
git_commit "Round to three places again"
flow_verify "U-1 U-2 U-3 U-4"
flow_record
expect_exit 0
VERIFIED_COMMIT=$(git -C "$PROJECT" rev-parse HEAD)

step "other content makes the verification stale"
claude_bash "printf 'One more line.\n' >> README.md && git add README.md && git commit -q -m 'Another change'"
bfx gate open final --kind final
expect_refused
# Taken back with a new commit: the factory's own files, its log among them, are in this repository and stay.
claude_bash "git revert --no-edit HEAD >/dev/null"
expect_that "it is another commit with the same files" test "$(git -C "$PROJECT" rev-parse HEAD)" != "$VERIFIED_COMMIT"

step "a commit of the factory's own files alone leaves the verification current"
claude_bash "git add -A factory && git commit -q -m 'The records of the factory'"
bfx verify show --json
expect_out '"current": *true'

step "an edited promise makes it stale too, and taking the edit back makes it current again"
U3_ORIGINAL=$(promise_text U-3)
edit_promise U-3 "Units of different kinds, for example km and kg, are refused with exit code 2."
bfx gate open final --kind final
expect_refused
expect_out 'U-3'
edit_promise U-3 "$U3_ORIGINAL"

step "the same content and the same promises: the final gate opens"
bfx gate open final --kind final
expect_exit 0

finish
