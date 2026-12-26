#!/usr/bin/env bash
# The commands that no journey runs, for a_same_log.py, which copies this file beside the journeys. It checks nothing
# itself: what each command says and leaves is compared between two engines.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=../light-verify/journeys/lib.sh
. "$HERE/lib.sh"

n=0
# Every answer whole, since the transcript holds only its first lines.
kept() {
  n=$((n + 1))
  { printf 'exit %s\n' "$LAST_RC"; cat "$LAST_ALL"; } >"$WORK/answer-$n.txt"
}
run() { bfx "$@"; kept; }
plain() { exec_bf "(plain)" "$PROJECT" "$@"; kept; }

journey_begin more-commands
make_project
flow_new_intent
flow_design_approved
git_commit "The approved design"
find_records
INTENT_DIR=$(dirname "$RECORDS")

step "the files of a space"
run space list
run space show
run space edit
# The files are changed only in a session that is tied to the space and to no intent.
in_space() { as_other_session space-session "$@"; kept; }
other_says space-session "Use space default."
in_space space use default --quote "Use space default."
in_space space edit
EDIT=$(find "$PROJECT/.bf" "$STATE" "$PROJECT/factory" -type d -name '*edit*' 2>/dev/null | sort | head -1)
[ -d "$EDIT" ] || bad "the copy to edit is found"
printf '# A rule\n\n- Errors go to the error stream.\n' >"$WORK/rule.md"
mkdir -p "$EDIT/rules" && cp "$WORK/rule.md" "$EDIT/rules/errors.md"
in_space space edit diff
in_space space edit accept --quote "Nobody said this."
other_says space-session "Yes, accept the change of the space files, approved."
in_space space edit accept --quote "Yes, accept the change of the space files, approved."
in_space space edit
in_space space edit drop
human_says "Make another space, please."
run space new tools --quote "$LAST_HUMAN"
human_says "Make a new space tools."
run space new tools --quote "$LAST_HUMAN"
run space list

step "jobs, duties and numbers"
mkdir -p "$INTENT_DIR/jobs"
printf 'for: a builder\nbranch: tables\n\nBuild the tables.\n' >"$INTENT_DIR/jobs/tables"
run check add tests --why "The tests pass" -- true
run check list
run duty add tests --for everyone --proof check --why "The tests pass" --check tests
run duty list
run duty run tests
run duty prove tests
run job list
run job handback tables
run job handback tables --state done
run job handback nothing
run pulse
run pulse record "cloud build" passed
run pulse record "cloud build" failed --minutes 4
run pulse --json
run progress
run harness check
run policy
run absent status

step "what a scan finds"
printf 'token = "ghp_%s"\n' 0123456789abcdefghijABCDEFGHIJ012345 >"$PROJECT/leak.txt"
run scan secrets
rm "$PROJECT/leak.txt"
run scan secrets
run scan licences

step "a workspace with a code repository"
ONE=$PROJECT
PROJECT=$WORK/workspace
STATE=$WORK/workspace-state
mkdir -p "$PROJECT" "$STATE"
for repo in "$WORK/app-origin" "$PROJECT"; do
  mkdir -p "$repo"
  git -C "$repo" init -q -b main
  git -C "$repo" config user.name "Journey script"
  git -C "$repo" config user.email "journey@example.invalid"
  git -C "$repo" config commit.gpgsign false
done
echo one >"$WORK/app-origin/a.txt"
git -C "$WORK/app-origin" add -A
git -C "$WORK/app-origin" commit -q -m one
git clone -q "$WORK/app-origin" "$PROJECT/app"
plain init --workspace --name ws
own_transcripts
plain repo add app ./app
plain repo add app ./app
plain repo add gone ./nowhere
plain repo list
echo two >"$WORK/app-origin/b.txt"
git -C "$WORK/app-origin" add -A
git -C "$WORK/app-origin" commit -q -m two
human_in_plain() {
  "${UTIL[@]}" prompt "$MAIN_SESSION" "$PROJECT" "$1" >"$WORK/payload.json"
  BF_IN=$WORK/payload.json exec_bf "(the human)" "$PROJECT" human-turn
  typed_row "$MAIN_SESSION" "$1"
}
human_in_plain "I want a table of units."
plain intent new table --quote "I want a table of units."
plain repo sync
plain repo sync app
human_in_plain "Yes, bring the code repositories up to date, approved."
plain repo sync app --quote "Yes, bring the code repositories up to date, approved."
plain repo sync app --quote "Nobody said this."
plain repo list --json
plain status
plain doctor

step "a main branch that was set back"
# The engine keeps a note of the newest commit that it saw on a main branch, beside the state of the intents.
note_after() { cp "$STATE"/*/main-note.json "$WORK/note-$1.json" 2>/dev/null || bad "the note of the main branch is found"; }
take_in_again() {
  sed -i '/^\[\[repo\]\]/,$d' "$PROJECT/factory/workspace.toml"
  plain repo add app ./app
  plain repo list --json
}
# First the note learns the newer commit. Then the repository is taken in once more while it stands at the older one, and
# the note must not go back with it.
take_in_again
note_after newer
git -C "$PROJECT/app" reset -q --hard HEAD~1
take_in_again
note_after set-back
cmp -s "$WORK/note-newer.json" "$WORK/note-set-back.json" || bad "the note of the main branch stays at the newer commit"
# Then it stands at the newer one again.
git -C "$PROJECT/app" merge -q --ff-only origin/main
plain repo sync app

step "a log that the human takes as it stands"
LOG=$(find "$PROJECT/factory" -path '*table*' -name events.jsonl | head -1)
[ -s "$LOG" ] || bad "the log of the intent is found"
sed -i '$d' "$LOG"
plain status
plain head accept --quote "Nobody said this."
human_in_plain "Take the log."
plain head accept --quote "Take the log."
note_after accepted
plain log --verify --all
plain status

step "a run of the earlier flow"
for old in old_project old_project_fix old_project_flight; do
  PROJECT=$WORK/$old/project
  STATE=$WORK/$old/state
  cp -R "$LV_REPO/crates/bf/tests/fixtures/$old" "$WORK/$old"
  chmod -R u+w "$WORK/$old"
  git -C "$PROJECT" init -q -b main
  RUN=default/first
  # The stored runs approved nothing yet, so one of them gets an approval, an answer and a finding.
  if [ "$old" = old_project ]; then
    cat >"$PROJECT/factory/log/events.jsonl" <<'LOG'
{"kind": "project.init", "seq": 1}
{"kind": "gate.open", "seq": 2, "gate": "idea-r1", "gate_kind": "idea", "round": 1, "snapshot": {"R-1": {"h": "h-1", "rec": {"id": "R-1", "kind": "requirement", "title": "One thing"}}, "R-2": {"h": "h-2", "rec": {"id": "R-2", "kind": "requirement", "title": "Another thing"}}, "U-1": {"h": "h-3", "rec": {"id": "U-1", "kind": "unit", "title": "A piece of work"}}}}
{"kind": "gate.approve", "seq": 3, "gate": "idea-r1", "quote": "approve", "turn": 1}
{"kind": "question.answered", "seq": 4, "question": "Q-1", "answer": "yes", "turn": 1}
LOG
  fi
  human_in_plain "I want the new flow for this."
  plain intent new next --quote "I want the new flow for this."
  plain status
  plain oldrun list
  plain oldrun facts "$RUN"
  plain oldrun facts "$RUN" --json
  plain oldrun facts "$RUN" R-1
  plain oldrun start "$RUN" --to next
  mkdir -p "$WORK/$old/records"
  printf '# Design\n\n## Promises\n\n- A-1 | promise | One thing.\n  from: R-1\n- A-2 | promise | Another thing.\n  from: new\n\n## Not carried\n\n- R-2 | note | It is not wanted.\n' >"$WORK/$old/records/design.md"
  plain oldrun check "$RUN" --records "$WORK/$old/records"
  plain oldrun check "$RUN" --records "$WORK/$old/records" --json
  plain oldrun readback "$RUN" --records "$WORK/$old/records"
  plain oldrun readback "$RUN" --records "$WORK/$old/records" --part 1/2
  plain oldrun ask "$RUN" --records "$WORK/$old/records"
  plain oldrun read "$RUN" --records "$WORK/$old/records" --token no-token --file "$WORK/$old/records/design.md"
  plain oldrun clear "$RUN"
  plain oldrun done "$RUN"
  plain oldrun aside "$RUN" --why "It is finished."
  plain oldrun list
done
PROJECT=$ONE STATE=$WORK/state
summary
