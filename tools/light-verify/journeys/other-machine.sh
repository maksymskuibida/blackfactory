#!/usr/bin/env bash
# Another machine: two clones and a bare remote.
# The machine with the key makes an intent, writes a job as a file and syncs. A clone without the key reads,
# records a decision and a cleanup entry in a file of its own, hands back and syncs. Back on the key machine
# everything arrives, marked as not sealed, and the log verifies as before.
# Usage: BF=/path/to/bf ./other-machine.sh
#
# Each machine has a clone and an empty state folder of its own. The remote is a bare repository in the run's
# folder. Nothing here uses a network.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin other-machine
make_project

REMOTE=$WORK/remote.git
KEY_PROJECT=$PROJECT KEY_STATE=$STATE
READER_PROJECT=$WORK/reader/project READER_STATE=$WORK/reader/state
TWIN_PROJECT=$WORK/twin/project TWIN_STATE=$WORK/twin/state

on_machine() { # on_machine key|reader|twin: which clone and which state folder the next commands use
  case $1 in
    key) PROJECT=$KEY_PROJECT STATE=$KEY_STATE ;;
    reader) PROJECT=$READER_PROJECT STATE=$READER_STATE ;;
    twin) PROJECT=$TWIN_PROJECT STATE=$TWIN_STATE ;;
  esac
  find_records
  INTENT_DIR=$(dirname "$RECORDS")
  say "  ---- on the $1 machine"
}
# A session of a fresh clone is tied to no intent, and tying it is a sealed act. So the commands that act on an
# intent name it, as the session's job says.
bfx() {
  if [ "$PROJECT" = "$READER_PROJECT" ]; then
    case $1 in
      status | next | waiting | gate | cleanup | ledger | decision | progress)
        call_as "$MAIN_SESSION" "" "" "$PROJECT" "$@" --intent unitconv
        return
        ;;
    esac
  fi
  call_as "$MAIN_SESSION" "" "" "$PROJECT" "$@"
}
clone_to() { # clone_to PROJECT_DIR STATE_DIR
  mkdir -p "$(dirname "$1")" "$2"
  git clone -q "$REMOTE" "$1"
  git -C "$1" config user.name "Journey script"
  git -C "$1" config user.email "journey@example.invalid"
  git -C "$1" config commit.gpgsign false
}
head_of() { git -C "$PROJECT" rev-parse HEAD; }
remote_head() { git -C "$REMOTE" rev-parse main 2>/dev/null; }
# What the working tree looks like: the commit, the staged and the unstaged changes with their content.
tree_state() {
  { head_of; git -C "$PROJECT" status --porcelain=v1; git -C "$PROJECT" diff; git -C "$PROJECT" diff --cached; } | shasum
}
log_sum() { shasum <"$INTENT_DIR/log/events.jsonl"; }
same() { [ "$1" = "$2" ]; }
differs() { [ "$1" != "$2" ]; }
# How often the last command said that this machine does not hold the key.
key_lines() { grep -Eci 'not hold.*key|without the key' "$LAST_ALL" || true; }
no_key_file() { [ -z "$(find "$1" -name 'key*' -type f 2>/dev/null)" ]; }
# The words of a refusal that must be the same for every sealed act: everything after the first line.
fixed_no() { sed 1d "$LAST_ALL"; }

# ---------------------------------------------------------------------------------------------------
flow_new_intent
flow_design_approved
git_commit "The approved design"

step "a remote that holds nothing yet: sync says no, asks for one yes to the branch and the address, and changes nothing"
git init -q --bare -b main "$REMOTE"
claude_bash "git remote add origin '$REMOTE'"
BEFORE=$(tree_state)
bfx sync
expect_refused
expect_four_parts
expect_out 'yes or no, whether the records may go to the branch main of origin'
expect_that "the question names the address" grep -Fq "The address is $REMOTE." "$LAST_ALL"
expect_out "bf sync --send yes --quote"
expect_that "nothing went to the remote" same "" "$(git -C "$REMOTE" for-each-ref)"
expect_that "nothing changed in the working tree" same "$BEFORE" "$(tree_state)"
claude_bash "git push -q -u origin main"

step "the job is a file that Claude writes; the engine lists it and shows it"
on_machine key
mkdir -p "$INTENT_DIR/jobs"
cat >"$INTENT_DIR/jobs/masses" <<'TXT'
for: builder on another machine
repositories: this one
records: design.md
branch: masses

Build the masses. Hand back when the tests pass.
TXT
bfx job list
expect_ran
expect_out 'masses'
expect_out 'builder on another machine'
bfx job show masses
expect_ran
expect_out 'Hand back when the tests pass'
expect_out "$(basename "$(dirname "$RECORDS")")/records"
expect_out 'records/design\.md'

step "sync --check reads only and needs no remote"
BEFORE=$(tree_state)
FAR=$(remote_head)
mv "$REMOTE" "$REMOTE.away"
bfx sync --check
expect_ran
expect_out 'jobs/masses'
mv "$REMOTE.away" "$REMOTE"
expect_that "sync --check changed nothing here" same "$BEFORE" "$(tree_state)"
expect_that "sync --check changed nothing on the remote" same "$FAR" "$(remote_head)"
# No state branch is named before the first sync, so the checklist says nothing about the remote yet.
bfx next
expect_ran
expect_no_out 'bf sync'

step "sync takes only the factory's own files: a changed and a staged product file stay as they are"
printf '\nA line that is not for the factory.\n' >>"$PROJECT/README.md"
printf 'staged\n' >"$PROJECT/staged-product.txt"
git -C "$PROJECT" add staged-product.txt
PRODUCT=$(git -C "$PROJECT" status --porcelain=v1 README.md staged-product.txt)
bfx sync
expect_exit 0
expect_out_i 'job'
expect_out_i 'private'
expect_that "the job is on the remote" git -C "$REMOTE" cat-file -e "main:${INTENT_DIR#"$PROJECT"/}/jobs/masses"
expect_that "the product files are changed and staged exactly as before" \
  same "$PRODUCT" "$(git -C "$PROJECT" status --porcelain=v1 README.md staged-product.txt)"
if git -C "$REMOTE" cat-file -e main:staged-product.txt 2>/dev/null; then bad "the staged product file is not on the remote"; else ok "the staged product file is not on the remote"; fi
if git -C "$REMOTE" show main:README.md | grep -q 'not for the factory'; then bad "the changed product file is not on the remote"; else ok "the changed product file is not on the remote"; fi

step "once a state branch is named, the checklist has a line about what the remote lacks"
printf 'for: nobody\n\nA job to be synced.\n' >"$INTENT_DIR/jobs/later"
bfx next
expect_out 'bf sync'
rm "$INTENT_DIR/jobs/later"

step "with nothing to say, sync makes no commit, and the notice about a private repository came only once"
BEFORE=$(head_of)
bfx sync
expect_exit 0
expect_no_out '[Pp]rivate'
expect_that "no commit was made" same "$BEFORE" "$(head_of)"
bfx sync --check
expect_exit 0
git -C "$PROJECT" rm -q --cached staged-product.txt
rm "$PROJECT/staged-product.txt"
git -C "$PROJECT" checkout -q -- README.md

step "no key, no token and no path of this machine is in what was pushed"
KEY_FILE=$(find "$KEY_STATE" -name key -type f | head -1)
expect_that "the key machine has a key" test -s "$KEY_FILE"
if git -C "$PROJECT" ls-files -z | (cd "$PROJECT" && xargs -0 python3 -I -c 'import sys
key = open(sys.argv[1], "rb").read().strip()
hit = [f for f in sys.argv[2:] if key in open(f, "rb").read() or key.hex().encode() in open(f, "rb").read()]
print("\n".join(hit)); sys.exit(1 if hit else 0)' "$KEY_FILE"); then ok "no tracked file holds the key"; else bad "no tracked file holds the key"; fi
if git -C "$PROJECT" grep -lF -e "$HOME/" -- .claude >"$WORK/paths.txt"; then
  bad "the installed instructions name no path of this machine"
  sed 's/^/        | /' "$WORK/paths.txt"
else
  ok "the installed instructions name no path of this machine"
fi

# ---------------------------------------------------------------------------------------------------
step "a fresh clone is a machine without the key, and everything that only reads works there"
clone_to "$READER_PROJECT" "$READER_STATE"
on_machine reader
LOG_BEFORE=$(log_sum)
# FLAG: how a session on a fresh clone says which intent it works on. Not counted: the reads below are the check.
exec_bf "(setup)" "$PROJECT" intent use unitconv
for c in status next waiting "gate list" "gate show design" "cleanup list" "hooks list" ledger; do
  # shellcheck disable=SC2086  # the words of a command
  bfx $c
  expect_exit 0
  not_built || expect_that "bf $c says once that this machine does not hold the key" same 1 "$(key_lines)"
done
for c in progress "job list" "job show masses" "sync --check"; do
  # shellcheck disable=SC2086
  bfx $c
  expect_exit 0
done
bfx job show masses
expect_out "$PROJECT/.*records/design\.md"
bfx gate list
expect_out 'design'
bfx doctor
expect_out_i 'without the key|reader|does not hold'

step "the hooks end well there, print nothing and record nothing, and no tool call is denied"
human_says "Go on with the masses, approved."
expect_exit 0
expect_no_out '[^[:space:]{}]'
stop_hook "$MAIN_SESSION"
expect_exit 0
expect_no_out '[^[:space:]{}]'
guard_allows "git push --force origin main"
guard_allows "rm -rf build"
guard_allows "printf x >> $INTENT_DIR/log/events.jsonl"
guard_check "$MAIN_SESSION" verify-agent-1 implementer "bf human-turn"
expect_that "the guard denies an agent nothing either" same 0 "$CALL_DENIED"
expect_that "the log is as it was" same "$LOG_BEFORE" "$(log_sum)"
if grep -rqs 'Go on with the masses' "$STATE" "$PROJECT/factory"; then bad "the human's words were recorded nowhere"; else ok "the human's words were recorded nowhere"; fi

step "every act that needs a seal gets the one fixed no"
printf '# Verification results\n\n- U-1 | pass | It passed.\n' >"$WORK/some-results.md"
printf '# Verdicts\n\n- U-1 | fix | The same promise.\n' >"$WORK/some-verdicts.md"
FIRST_NO=$WORK/fixed-no.txt
sealed_act() {
  bfx "$@"
  not_built && return
  expect_refused
  expect_four_parts
  expect_out_i 'key'
  expect_out_i 'hand-?back'
  if [ ! -s "$FIRST_NO" ]; then
    fixed_no >"$FIRST_NO"
  elif fixed_no | cmp -s - "$FIRST_NO"; then
    ok "$LAST_CMD: the same no as for the other sealed acts"
  else
    bad "$LAST_CMD: the same no as for the other sealed acts"
    show_last
  fi
}
sealed_act word --quote "$LAST_HUMAN" --seen
sealed_act word --quote "$LAST_HUMAN" --gate design
sealed_act gate open prototype --kind look
sealed_act gate approve design --quote "$LAST_HUMAN"
sealed_act verify start
sealed_act verify record --token some-token --file "$WORK/some-results.md" --dir "$PROJECT"
sealed_act verdict give --token some-token --file "$WORK/some-verdicts.md"
sealed_act hooks add stop --reminder "Refresh the ledger"
sealed_act hooks remove H-1
sealed_act judge mode strict
expect_that "the log is as it was" same "$LOG_BEFORE" "$(log_sum)"

step "init makes no second key: the project exists and this machine is a reader"
BEFORE=$(tree_state)
bfx init --name unitconv
expect_out_i 'exists|already'
expect_out_i 'reader|without the key|not hold'
expect_that "no key was made" no_key_file "$READER_STATE"
expect_that "no tracked file changed" same "$BEFORE" "$(tree_state)"

step "a decision and a cleanup entry work there, in a file of the session's own, without a seal"
bfx decision add --important --what "Masses are held in grams" --why "One base unit for each kind" \
  --undo "Change the base unit in the table" --redo-cost "Ten minutes"
expect_exit 0
bfx cleanup add copy "$WORK/reader-copy" --why "A copy made for the masses"
expect_exit 0
OWN=$(find "$INTENT_DIR/from" -name '*.jsonl' 2>/dev/null | head -1)
expect_that "the lines are in from/<who>.jsonl of the intent" test -s "$OWN"
if [ -s "$OWN" ] && python3 -I -c 'import json, sys
rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
text = json.dumps(rows)
bad = [k for r in rows for k in r if k.lower() in ("seal", "mac", "hmac", "sig", "signature")]
sys.exit(0 if len(rows) == 2 and "Masses are held in grams" in text and "reader-copy" in text and not bad
         and all(len(r) >= 4 for r in rows) else 1)' "$OWN"; then
  ok "two lines of JSON with version, act, time and who, and no seal"
else
  bad "two lines of JSON with version, act, time and who, and no seal"
fi
expect_that "the sealed log is as it was" same "$LOG_BEFORE" "$(log_sum)"
bfx cleanup list
expect_out 'reader-copy'
expect_out_i 'not sealed'

step "a check runs there, and its receipt says that it carries no seal"
bfx verify run --intent unitconv masses -- env PYTHONDONTWRITEBYTECODE=1 python3 -m unitconv 10 km mi
expect_exit 0
expect_out_i 'no seal|not sealed'
expect_that "the sealed log is as it was" same "$LOG_BEFORE" "$(log_sum)"

step "the hand-back is a file too, and sync works without the key"
mkdir -p "$INTENT_DIR/handbacks"
printf 'state: done\nbranch: masses\n\nMasses are built. The tests pass.\n' >"$INTENT_DIR/handbacks/masses"
bfx job list
expect_out 'done'
bfx sync
expect_exit 0
expect_that "the hand-back is on the remote" git -C "$REMOTE" cat-file -e "main:${INTENT_DIR#"$PROJECT"/}/handbacks/masses"

# ---------------------------------------------------------------------------------------------------
step "back on the key machine: the hand-back, the decision and the cleanup entry arrive, marked as not sealed"
on_machine key
bfx cleanup add copy "$WORK/key-copy" --why "A copy made on the key machine"
expect_exit 0
bfx sync
expect_exit 0
expect_out_i 'hand-?back'
expect_that "the hand-back is here" test -s "$INTENT_DIR/handbacks/masses"
bfx next
expect_out 'masses'
bfx cleanup list
expect_out 'reader-copy'
expect_out_i 'reader-copy.*not sealed|not sealed'
expect_out 'key-copy'
bfx gate open design --kind design
expect_exit 0
GATE_FILE=$(gate_data design) || GATE_FILE=""
expect_file_has "$GATE_FILE" 'Masses are held in grams' "the design gate shows the decision made on the other machine"
expect_file_has "$GATE_FILE" 'not sealed' "the design gate says that it is not sealed"
bfx log --verify
expect_exit 0
bfx doctor
expect_no_out 'without the key'

step "a rule file: a change nobody asked for stays here, an accepted one goes with the next sync and arrives"
stop_hook "$MAIN_SESSION" # the first end of a turn takes the rule files as they stand
printf '# Rules of the project\n\n- Errors go to the error stream.\n' >"$PROJECT/CLAUDE.md"
bfx sync
expect_exit 0
expect_out 'Left out: CLAUDE\.md'
if git -C "$REMOTE" cat-file -e main:CLAUDE.md 2>/dev/null; then bad "the change nobody asked for is not on the remote"; else ok "the change nobody asked for is not on the remote"; fi
human_says "Write into the rules that errors go to the error stream."
bfx verdict ask --rule CLAUDE.md --quote "$LAST_HUMAN"
expect_exit 0
VERDICT_TOKEN=$("${UTIL[@]}" token "$LAST_OUT" "$LAST_ALL") || VERDICT_TOKEN=missing-token
printf -- '- CLAUDE.md | asked | The words ask for this line and nothing else.\n' >"$WORK/rule-verdict.md"
as_agent judge-agent-2 judge verdict give --token "$VERDICT_TOKEN" --file "$WORK/rule-verdict.md"
expect_exit 0
bfx sync
expect_exit 0
expect_out_i 'rule files'
expect_that "the rule file is on the remote" git -C "$REMOTE" cat-file -e main:CLAUDE.md
on_machine reader
bfx sync
expect_exit 0
expect_out_i 'rule files'
expect_that "the rule file is here" grep -q 'error stream' "$PROJECT/CLAUDE.md"
on_machine key

step "a line in an own file can never act as the human, and a version nobody knows is skipped with one line"
OWN=$(find "$INTENT_DIR/from" -name '*.jsonl' 2>/dev/null | head -1)
bfx gate show design
cp "$LAST_ALL" "$WORK/gate-before.txt"
if [ -s "$OWN" ]; then
  python3 -I -c 'import json, sys
p = sys.argv[1]
row = json.loads(open(p).readline())
act = next((k for k, v in row.items() if isinstance(v, str) and "decision" in v and " " not in v), "act")
ver = next((k for k in row if k.lower() in ("v", "version", "format")), "v")
with open(p, "a") as f:
    f.write(json.dumps({**row, act: "gate.approved", "gate": "design", "name": "design", "quote": "Approved."}) + "\n")
    f.write(json.dumps({**row, ver: 999}) + "\n")' "$OWN"
  bfx gate show design
  expect_that "a planted approval in an own file changes nothing" cmp -s "$LAST_ALL" "$WORK/gate-before.txt"
  bfx cleanup list
  expect_exit 0
  expect_out_i 'version'
  git -C "$PROJECT" checkout -q -- "$OWN"
else
  bad "an own file arrived on the key machine"
fi

# ---------------------------------------------------------------------------------------------------
step "both machines changed one record: sync takes its step back, names the file, and Claude resolves it with git"
edit_promise U-4 "The option --list prints every supported unit in alphabetical order."
on_machine reader
edit_promise U-4 "The option --list prints every supported unit, grouped by kind."
bfx sync
expect_exit 0
on_machine key
FAR=$(remote_head)
bfx sync
expect_refused
expect_out 'design\.md'
expect_that "nothing was pushed" same "$FAR" "$(remote_head)"
if [ -e "$PROJECT/.git/MERGE_HEAD" ] || [ -d "$PROJECT/.git/rebase-merge" ] || grep -q '^<<<<<<<' "$RECORDS/design.md"; then
  bad "no half merge is left behind"
else
  ok "no half merge is left behind"
fi
expect_file_has "$RECORDS/design.md" 'alphabetical order' "this machine's text is still here"
claude_bash "git add -A factory && { git diff --cached --quiet || git commit -q -m 'The list in order'; }; git merge -q -X ours --no-edit origin/main"
bfx sync
expect_exit 0
expect_that "the remote has both now" same "$(head_of)" "$(remote_head)"

step "a push that the remote refuses is reported with git's own reason, and the local commit stays"
printf '#!/bin/sh\necho "the remote is closed today" >&2\nexit 1\n' >"$REMOTE/hooks/pre-receive"
chmod +x "$REMOTE/hooks/pre-receive"
printf 'for: nobody\n\nA second job.\n' >"$INTENT_DIR/jobs/second"
BEFORE=$(head_of)
bfx sync
expect_refused
expect_out 'the remote is closed today'
not_built || expect_that "the local commit stays" differs "$BEFORE" "$(head_of)"
rm "$REMOTE/hooks/pre-receive"
bfx sync
expect_exit 0

step "two machines with the key wrote the log: sync joins both, says what got a new number, and the log verifies"
# FLAG: a copy of the state folder stands for a second machine with the same key.
clone_to "$TWIN_PROJECT" "$TWIN_STATE"
cp -R "$KEY_STATE/." "$TWIN_STATE/"
on_machine twin
exec_bf "(setup)" "$PROJECT" intent use unitconv
bfx cleanup add copy "$WORK/twin-copy" --why "Made on the second key machine"
expect_exit 0
bfx sync
expect_exit 0
on_machine key
bfx cleanup add copy "$WORK/key-copy-2" --why "Made on the first key machine"
expect_exit 0
FAR=$(remote_head)
bfx sync
expect_exit 0
expect_out_i 'log lines'
expect_out_i 'new number|is C-[0-9]+ now'
expect_that "the join was pushed" differs "$FAR" "$(remote_head)"
bfx log --verify
expect_exit 0
bfx cleanup list
expect_out 'twin-copy'
expect_out 'key-copy-2'
on_machine twin
bfx sync
expect_exit 0
bfx log --verify
expect_exit 0
bfx cleanup list
expect_out 'twin-copy'
expect_out 'key-copy-2'

# ---------------------------------------------------------------------------------------------------
step "the installer writes the same bytes in two different home folders"
for h in one two; do
  mkdir -p "$WORK/home-$h/work/project"
  git -C "$WORK/home-$h/work/project" init -q
  HOME=$WORK/home-$h BF_INSTALL_BUILD_COMMAND=true BF_INSTALL_BIN=$BF \
    exec_plain "(home $h)" "$WORK/home-$h/work/project" bash "$HARNESS_DIR/install.sh" "$WORK/home-$h/work/project"
  expect_exit 0
done
exec_plain "(compare)" "$WORK" diff -r home-one/work/project/.claude home-two/work/project/.claude
expect_exit 0

step "cloud setup prints a script and does nothing else"
BEFORE=$(tree_state)
bfx cloud setup
expect_ran
cp "$LAST_OUT" "$WORK/cloud-setup.sh"
expect_that "nothing changed" same "$BEFORE" "$(tree_state)"
if ! not_built; then
  expect_that "what it prints is a shell script" bash -n "$WORK/cloud-setup.sh"
  # Either the release build with its hash, or, while no release exists, a build from source at a named commit.
  expect_file_has "$WORK/cloud-setup.sh" 'sha256|[0-9a-f]{40}' "it checks a hash or names one commit"
  expect_file_has "$WORK/cloud-setup.sh" 'bf --version' "it ends by running the engine"
fi

finish
