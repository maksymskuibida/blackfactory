#!/usr/bin/env bash
# J-3: the human changes their mind during the build.
# The main session edits the promise their words change; the engine asks a judge, shows the changed line with
# both texts first, and the new word covers it.
# Usage: BF=/path/to/bf ./j3-change-of-mind.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin j3-change-of-mind
make_project
flow_new_intent
flow_design_approved

step "the human says it in chat; there is no amendment, the main session edits the promise"
human_says "Make it two decimals instead of three: 10 km is 6.21 miles."
expect_exit 0
edit_promise U-1 "Converting 10 km to miles prints 6.21, rounded to two decimals."

step "an edited promise needs a verdict before a gate opens, and the refusal names it"
bfx gate open design --kind design
expect_refused
expect_out 'U-1'
bfx gate open final --kind final
expect_refused

flow_verdict "U-1:change"
expect_out '6\.214'
expect_out 'prints 6\.21,'
step "the asker cannot be the judge; a separate judge agent can"
flow_verdict_give_by_asker
expect_refused
expect_out 'verdict ask'
# A refused try uses up the token, so the judge that did not ask gets a new one.
flow_verdict "U-1:change"
flow_verdict_give
expect_exit 0

step "the change is open, and the reopened gate shows it first, with both texts"
bfx next
expect_ran
expect_out 'U-1'
bfx gate open design --kind design
expect_exit 0
expect_open_list_first design U-1 '6\.214' 'prints 6\.21,'
bfx gate open final --kind final
expect_refused

step "the page is updated, the gate is opened again and the human's new word covers the change"
flow_approve_gate design "Yes, two decimals is right. Approved."
bfx next
expect_no_out 'U-1'

finish
