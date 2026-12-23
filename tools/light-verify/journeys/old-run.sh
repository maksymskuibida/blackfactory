#!/usr/bin/env bash
# A run made by an engine of the old flow, with a question, two rules and two approved gates, meets the rebuilt
# engine: the detector speaks once, the facts hold what the human said and picked, the check finds every gap, the
# migration takes the main session along, and not one byte of the old run changes.
# Usage: BF=/path/to/bf LV_OLD_BF=/path/to/old/bf LV_OLD_HARNESS=/path/to/old/harness/claude ./old-run.sh
# Without the two LV_OLD variables it does nothing and says so.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
if [ -z "${LV_OLD_BF:-}" ] || [ -z "${LV_OLD_HARNESS:-}" ]; then
  echo "not run: name an engine of the old flow in LV_OLD_BF and its harness folder in LV_OLD_HARNESS"
  echo "PASS 0 / FAIL 0 / NOT BUILT 0"
  exit 0
fi
# shellcheck source=lib.sh
. "$HERE/lib.sh"
NEW_BF=$BF
NEW_HARNESS=$HARNESS_DIR
BF=$LV_OLD_BF
HARNESS_DIR=$LV_OLD_HARNESS

journey_begin old-run
make_project
DRAFTS=$WORK/drafts
mkdir -p "$DRAFTS"
WISH="I want a small command line unit converter in Python."
human_says "$WISH"
bfx intent new unitconv --quote "$WISH"
expect_exit 0

# decides WORDS COMMAND...: the human types WORDS, and the old engine's command takes them as its quote.
decides() {
  human_says "$1"
  bfx "${@:2}" --quote "$1"
  expect_exit 0
}
old_put() { # KIND FILE
  bfx record put "$1" --file "$2"
  expect_exit 0
}
old_gate() { # KIND WORDS
  bfx gate open "$1"
  expect_exit 0
  bfx page set "gate-$1-r1" "https://example.invalid/$1"
  decides "$2" gate approve "$1-r1"
}

step "the old engine: a question answered on a page, a rule accepted and one declined"
cat >"$DRAFTS/q.json" <<'J'
{"title": "How many decimals?", "kind": "single", "options": [
  {"key": "A", "text": "Two decimals", "proposed": false, "why": "short"},
  {"key": "B", "text": "Three decimals", "proposed": true, "why": "precise"}]}
J
bfx ask --file "$DRAFTS/q.json" --stage idea
expect_exit 0
human_says "done"
printf '{"choice": "B", "note": "enough for a kitchen scale"}' >"$DRAFTS/a.json"
bfx answer Q-1 --file "$DRAFTS/a.json"
expect_exit 0
printf '{"proposals": [{"text": "Errors go to the error stream.", "touches": "none"}]}' >"$DRAFTS/r1.json"
printf '{"proposals": [{"text": "Every number is a float.", "touches": "none"}]}' >"$DRAFTS/r2.json"
decides "Please write errors where errors belong." rules propose --human --file "$DRAFTS/r1.json"
decides "Maybe use floats everywhere." rules propose --human --file "$DRAFTS/r2.json"
decides "Accept rule P-1." rules accept P-1
decides "No, decline P-2." rules decline P-2

step "the old engine: the idea and the requirements are approved"
decides "I lift the designer for the idea stage." roles lift idea
decides "I lift the designer for the requirements stage." roles lift requirements
bfx checks propose idea-review=off:small requirements-review=off:small --scope default
expect_exit 0
decides "Switch both reviews off." checks set
printf 'title = "A small unit converter"\ntext = "Lengths and masses."\n' >"$DRAFTS/i.toml"
printf 'title = "A result has three decimals"\n' >"$DRAFTS/r1.toml"
printf 'title = "An unknown unit is refused"\n' >"$DRAFTS/r2.toml"
old_put idea "$DRAFTS/i.toml"
old_put requirement "$DRAFTS/r1.toml"
old_put requirement "$DRAFTS/r2.toml"
old_gate idea "Approved, that is the idea."
old_gate requirements "Yes, these requirements are right."
# A text that somebody wrote by hand into the old rule file: no log knows it.
OLD_RULES=$PROJECT/factory/spaces/default/rules/project.md
printf '\n- Names of units are lower case.\n' >>"$OLD_RULES"
git -C "$PROJECT" add -A
git -C "$PROJECT" commit -q -m "A run of the old flow"

# The old run's own folder: records, log, spool, data.
old_sum() { (cd "$PROJECT/factory/spaces/default/intents/unitconv" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 cksum); }
BEFORE=$(old_sum)

step "the engine is swapped: the detector speaks once, in the main session only"
BF=$NEW_BF
HARNESS_DIR=$NEW_HARNESS
stop_hook "some-other-session"
expect_no_out 'default/unitconv'
stop_hook "$MAIN_SESSION"
expect_exit 0
expect_out 'default/unitconv'
expect_out 'migrator'
expect_out 'harness check'
BF_STATE_HOME=$STATE BF_INSTALL_BUILD_COMMAND=true BF_INSTALL_BIN=$BF \
  exec_plain "(setup)" "$PROJECT" bash "$HARNESS_DIR/install.sh" "$PROJECT"
expect_exit 0
bfx harness check
expect_exit 0
bfx next
expect_out 'unitconv'

step "the facts: what was approved, what was picked, which rules were accepted and declined"
bfx oldrun facts default/unitconv --json
expect_exit 0
for want in 'A result has three decimals' 'Yes, these requirements are right' 'Three decimals' 'enough for a kitchen scale' \
  'Errors go to the error stream' 'Every number is a float' 'Accept rule P-1' 'No, decline P-2'; do
  expect_out "$want"
done

step "the migration starts in the same chat"
SAID="Yes, migrate it and call the new one converter."
human_says "$SAID"
bfx intent new converter --quote "$SAID"
expect_exit 0
bfx oldrun start default/unitconv --to converter
expect_exit 0
bfx status
expect_out 'intent: converter'
stop_hook "$MAIN_SESSION"
expect_no_out 'migrator'
bfx next
expect_no_out 'neither migrated nor set aside'

step "the check names each gap and passes only when there is none"
NEW_DIR=$PROJECT/factory/spaces/default/intents/converter
mkdir -p "$NEW_DIR/records"
printf '# Converter\n\n## 1. Promises\n\n- A-1 | promise | A result has three decimals.\n  from: I-1, R-1\n' >"$NEW_DIR/records/design.md"
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_refused
expect_out 'R-2'
expect_out 'Q-1'
expect_out 'P-1'
expect_out 'P-2'
cat >>"$NEW_DIR/records/design.md" <<'R'
- A-2 | promise | An unknown unit is refused.
  from: R-2

## 2. What was said

- W-1 | answer | Q-1: three decimals, enough for a kitchen scale.
- W-2 | rule | P-1, accepted: errors go to the error stream.
- W-3 | rule | P-2, declined: every number is a float.
R
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_refused
expect_out 'P-1'
expect_out_i 'written by hand, in no log'
expect_out 'Names of units are lower case'

step "a rule the human accepted then is proposed now, and none comes into force by the move"
HAND=$(grep -oE 'by-hand-[A-Za-z0-9-]+' "$LAST_ALL" | head -1)
expect_that "the text by hand has an id" test -n "$HAND"
carry() { bfx rule propose --level space --space default --text "$1" --why "It held in the earlier run." --from-run default/unitconv --old-id "$2"; }
carry "Errors go to the error stream." P-1
expect_exit 0
RULE_ONE=$(grep -oE 'RP-[0-9]+' "$LAST_ALL" | head -1)
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_refused
carry "Names of units are lower case." "$HAND"
expect_exit 0
RULE_TWO=$(grep -oE 'RP-[0-9]+' "$LAST_ALL" | head -1)
# Nothing but the reading is left. A reader that wrote nothing passes the items; the asker and the migrator cannot.
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_refused
expect_out 'leave no other gap'
expect_out '5 are unread'
bfx oldrun "done" default/unitconv
expect_refused
as_agent migrator-1 migrator oldrun ask default/unitconv --records "$NEW_DIR/records"
expect_refused
bfx oldrun ask default/unitconv --records "$NEW_DIR/records"
expect_exit 0
READ_TOKEN=$(sed -n 's/^Token: //p' "$LAST_ALL" | head -1)
bfx oldrun readback default/unitconv --records "$NEW_DIR/records" --json
expect_exit 0
python3 -I -c '
import sys, json
t = open(sys.argv[1]).read()
for i in json.JSONDecoder().raw_decode(t[t.find("{"):])[0]["items"]:
    print("- %s | pass | Compared with its sources.\n  mark: %s" % (i["id"], i["mark"]))' "$LAST_ALL" >"$WORK/readings.md"
as_agent migrator-1 migrator oldrun read default/unitconv --records "$NEW_DIR/records" --token "$READ_TOKEN" --file "$WORK/readings.md"
expect_refused
bfx oldrun read default/unitconv --records "$NEW_DIR/records" --token "$READ_TOKEN" --file "$WORK/readings.md"
expect_refused
as_agent reader-1 reviewer oldrun read default/unitconv --records "$NEW_DIR/records" --token "$READ_TOKEN" --file "$WORK/readings.md"
expect_exit 0
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_exit 0
expect_out_i 'proposed'
bfx next
expect_out 'You accepted it in the earlier run default/unitconv, where it was P-1'
expect_out 'no log says that you accepted it'
if grep -qs 'error stream' "$PROJECT/CLAUDE.md" "$PROJECT/factory/spaces/default/rules.md"; then bad "the move put no rule in force"; else ok "the move put no rule in force"; fi
human_says "Keep $RULE_TWO."
bfx word --quote "$LAST_HUMAN" --keep "$RULE_TWO"
expect_exit 0
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_exit 0
expect_out 'declined after the move'
human_says "Yes, make it a rule that errors go to the error stream."
bfx verdict ask --proposal "$RULE_ONE" --quote "$LAST_HUMAN"
expect_exit 0
VERDICT_TOKEN=$("${UTIL[@]}" token "$LAST_OUT" "$LAST_ALL") || VERDICT_TOKEN=missing-token
printf -- '- factory/spaces/default/rules.md | asked | The words ask for this rule.\n' >"$WORK/rule-verdict.md"
as_agent judge-agent-9 judge verdict give --token "$VERDICT_TOKEN" --file "$WORK/rule-verdict.md"
expect_exit 0
expect_that "the rule stands in the rule file of the space" grep -q 'error stream' "$PROJECT/factory/spaces/default/rules.md"
if grep -qs 'error stream' "$PROJECT/CLAUDE.md"; then bad "no rule of the old run is one of the whole factory"; else ok "no rule of the old run is one of the whole factory"; fi
bfx oldrun check default/unitconv --records "$NEW_DIR/records"
expect_exit 0
expect_out_i 'in force'

step "one design gate covers the migrated design, and the run is marked as moved"
bfx gate open design --kind design
expect_exit 0
flow_approve_gate design "Yes, this is what I approved before."
bfx oldrun "done" default/unitconv
expect_exit 0
bfx oldrun list
expect_out 'unitconv +moved'
bfx next
expect_no_out 'neither migrated nor set aside'

step "nothing of the old run changed"
expect_that "the old run's folder is byte for byte as before" test "$BEFORE" = "$(old_sum)"

finish
