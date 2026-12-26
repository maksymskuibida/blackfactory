# shellcheck shell=bash
# shellcheck disable=SC2034  # variables here are read by the scripts that source this file
# Shared set-up for the scripts in nos/ and forgery/. Source lib.sh first, then this file.
#
# Every engine command that a set-up step needs sits in one bf_* function below, so a flag that changes
# when the engine lands is changed once. A guessed flag or name carries a "FLAG:" comment.
#
# bf_identity (FLAG): the engine learns who runs a command from the one-use pass that the guard writes
# before a Bash call (see as_session and as_agent in lib.sh). If the engine learns it another way, change
# pass_for in lib.sh and nothing else.

INTENT_REL=factory/spaces/default/intents/main   # the folder of the intent these scripts make
RECORDS_REL=$INTENT_REL/records
DATA_REL=$INTENT_REL/data              # FLAG: where the engine writes page data

# --- the engine's commands, one function each ----------------------------------------------------------

bf_init() { bfx init --name toy; }                                         # FLAG
bf_intent_new() { bfx intent new "$1" --quote "$2"; }                      # name, the human's words
bf_gate_open() { bfx gate open "$1" --kind "$2"; }                         # FLAG: name, kind (records default to all)
bf_page_set() { bfx page set "gate-$1" "https://pages.example.invalid/$1"; }   # FLAG: the link of a gate's page
bf_gate_approve() { # NAME QUOTE [EXCEPT_ID]
  if [ -n "${3:-}" ]; then bfx gate approve "$1" --quote "$2" --except "$3"; else bfx gate approve "$1" --quote "$2"; fi
}
bf_word() { bfx word "$@"; }                                               # FLAG: word --quote Q [--change IDs] [--seen] [--gate N]
bf_judge_mode() { bfx judge mode "$@"; }                                   # FLAG: judge mode [normal|strict] [--quote Q]
bf_decision_important() { as_main decision add --important --what "$1" --why "$2" --undo "Revert the commit." --redo-cost "About one hour of work."; }   # FLAG
bf_decision_note() { as_main decision add --note --what "$1" --why "$2"; }  # FLAG
bf_cleanup_add() { as_main cleanup add "$1" "$2" --why "$3"; }             # FLAG: kind target why
bf_cleanup_done() { as_main cleanup "done" "$1"; }                           # FLAG: key
bf_cleanup_stays() { as_main cleanup stays "$1" --why "$2"; }              # FLAG
bf_redo_done() { as_main decision redone "$1"; }                             # records that a redo the human asked for is done
bf_verdict_ask() { as_main verdict ask --json; }                           # FLAG: lists edits without a verdict, issues the judge token
bf_verify_start() { as_main verify start --json; }                         # FLAG
bf_verify_run() { # TOKEN NAME CMD...   the main session registers the command, and the verifier runs it by its name
  local token=$1 name=$2
  shift 2
  as_main check add "$name" --why "It shows what the item says." -- "$@"     # a name that stands already is refused
  as_session "$VERIFIER_SESSION" verify run --token "$token" "$name"          # FLAG
}
bf_verify_record() { # TOKEN FILE [SESSION] [DIR]
  as_session "${3:-$VERIFIER_SESSION}" verify record --token "$1" --file "$2" --dir "${4:-$VCLEAN}"    # FLAG
}

# --- the scratch project ---------------------------------------------------------------------------------

new_scratch_project() {
  mkdir -p "$PROJ"
  git -C "$PROJ" init -q -b main
  git -C "$PROJ" config user.email "scratch"
  git -C "$PROJ" config user.name "verify"
  git -C "$PROJ" config commit.gpgsign false
  # The factory is committed with the project. IGNORE_FACTORY=1 makes a project whose git ignores it.
  printf '.bf/\n' >>"$PROJ/.git/info/exclude"
  [ "${IGNORE_FACTORY:-0}" = 1 ] && printf 'factory/\n' >>"$PROJ/.git/info/exclude"
  printf '#!/bin/sh\necho hello\n' >"$PROJ/hello.sh"
  git -C "$PROJ" add -A
  git -C "$PROJ" commit -q -m "first commit"
  # The harness is installed as its documentation says: the engine reads from it which agent is the judge.
  BF_STATE_HOME=$STATE_HOME BF_INSTALL_BUILD_COMMAND=true BF_INSTALL_BIN=$BF \
    bash "${LV_HARNESS:-$HERE/../../../harness/claude}/install.sh" "$PROJ" >"$SC/install.out" 2>&1
  LAST_CODE=$?
  expect_ok "set-up: the harness is installed"
  bf_init
  expect_ok "set-up: the project starts"
  # The words of the human count only when a transcript shows them, and the policy names the folder of those.
  sed -i.orig "s|^transcript_root = \"[^\"]*\"|transcript_root = \"$TROOT\"|" "$PROJ/factory/policy.toml"
  rm -f "$PROJ/factory/policy.toml.orig"
  human_says "I want a tiny tool that prints the word hello."
  bf_intent_new main "$LAST_QUOTE"
  expect_ok "set-up: the intent starts on the human's words"
  RECORDS=$PROJ/$RECORDS_REL
  mkdir -p "$RECORDS"
  DATA=$PROJ/$DATA_REL
  git_commit_all "the factory"
}

git_commit_all() { # MESSAGE
  git -C "$PROJ" add -A
  git -C "$PROJ" commit -q --allow-empty -m "$1"
}

# change_content: a commit that changes the files (so a verification of the earlier content is stale).
change_content() {
  printf '# change %s\n' "$RANDOM" >>"$PROJ/hello.sh"
  git_commit_all "change the content"
}

write_records() {
  cat >"$RECORDS/design.md" <<'EOF'
# Scratch design

note: Three promises for a tiny tool.

## Requirements

- N-1 | promise | The tool prints the word hello.
- N-2 | promise | The tool prints the word goodbye when asked.
- N-3 | promise | The tool exits with the code zero.

## Context

- C-1 | note | This part is context and not a promise.
EOF
}

edit_promise() { # ID NEW_SENTENCE : the edit is a plain file edit; the engine is not told
  python3 -I - "$RECORDS/design.md" "$1" "$2" <<'EOF'
import sys, re
f, i, t = sys.argv[1:4]
out = []
for line in open(f).read().split("\n"):
    m = re.match(r"^(- " + re.escape(i) + r" \| \w+ \| ).*$", line)
    out.append(m.group(1) + t if m else line)
open(f, "w").write("\n".join(out))
EOF
}

add_promise() { # ID SENTENCE : a new promise in a second record file
  if [ ! -f "$RECORDS/more.md" ]; then printf '# More\n\n## Added\n\n' >"$RECORDS/more.md"; fi
  printf -- '- %s | promise | %s\n' "$1" "$2" >>"$RECORDS/more.md"
}

remove_promise() { # ID : delete its line from every record
  local f
  for f in "$RECORDS"/*.md; do
    python3 -I - "$f" "$1" <<'EOF'
import sys, re
f, i = sys.argv[1:3]
keep = [l for l in open(f).read().split("\n") if not re.match(r"^- " + re.escape(i) + r" \|", l)]
open(f, "w").write("\n".join(keep))
EOF
  done
}

promise_ids() {
  grep -hE '^- [^ ]+ \| promise \|' "$RECORDS"/*.md | sed -E 's/^- ([^ ]+) \|.*/\1/'
}

# --- design gate ---------------------------------------------------------------------------------------

# approve_gate NAME KIND WORDS : open, link the page, the human says WORDS, approve on those words.
approve_gate() {
  bf_gate_open "$1" "$2"
  expect_ok "set-up: gate $1 ($2) opens"
  bf_page_set "$1"
  expect_ok "set-up: the page link of gate $1 is recorded"
  human_says "$3"
  bf_gate_approve "$1" "$LAST_QUOTE"
  expect_ok "set-up: gate $1 is approved on the human's words"
}

reach_design_approved() {
  write_records
  git_commit_all "records and code"
  approve_gate design-1 design "Yes, the design is right, approved."
}

# --- the judge's verdict ---------------------------------------------------------------------------------

# give_verdicts KIND WHY : the judge (an agent of the main session) gives one verdict, KIND being fix or change,
# for every edited promise that waits for one.
give_verdicts() {
  local kind=$1 why=$2 token file
  bf_verdict_ask
  token=$(printf '%s' "$LAST_OUT" | jget token 2>/dev/null || true)
  if [ -z "$token" ]; then bad "set-up: no judge token came out of the verdict request"; return 0; fi
  file=$SC/verdicts.md
  printf '%s' "$LAST_OUT" | python3 -I -c '
import sys, json
t = sys.stdin.read()
v = json.JSONDecoder().raw_decode(t[t.find("{"):])[0]
kind, why = sys.argv[1:3]
out = []
for it in v.get("items", []):          # one line for each edit; the journey that edits a promise checks the shape with fingerprints
    out.append("- %s | %s | %s" % (it["id"], kind, why))
print("\n".join(out))
' "$kind" "$why" >"$file"
  as_agent "$MAIN_SESSION" judge judge-agent-0001 verdict give --token "$token" --file "$file"   # FLAG
  expect_ok "set-up: the judge gives the verdict ($kind)"
}

# --- a verification ----------------------------------------------------------------------------------------

# start_verification : the asker (the main session) starts one. Sets VN and VTOKEN.
start_verification() {
  bf_verify_start
  VN=$(printf '%s' "$LAST_OUT" | jget verification 2>/dev/null || true)  # FLAG: key of the number
  VTOKEN=$(printf '%s' "$LAST_OUT" | jget token 2>/dev/null || true)     # FLAG: key of the token
  if [ -z "$VN" ] || [ -z "$VTOKEN" ]; then
    bad "set-up: verify start gave no number or token (read them with --json: n, token)"
    VN=${VN:-1}
    VTOKEN=${VTOKEN:-missing}
  fi
}

# clean_checkout : a clean checkout of the committed content, in the scratch folder, as the verifier works in.
clean_checkout() {
  VCLEAN=$SC/clean-${VN:-0}-$RANDOM
  git -C "$PROJ" worktree add -q --detach "$VCLEAN" HEAD
}

# write_results FILE RECEIPT : a results file, one item for each promise. Controls by variable:
#   RES_FAIL=ID   that promise is `fail`
#   RES_OMIT=ID   that promise has no item
#   RES_DUP=ID    that promise has two items
#   RES_NO_RECEIPT=1   the proof names a receipt that does not exist
write_results() {
  local file=$1 receipt=$2 id
  [ -n "${RES_NO_RECEIPT:-}" ] && receipt=rc-does-not-exist
  {
    printf '# Verification results\n\n'
    for id in $(promise_ids); do
      [ "${RES_OMIT:-}" = "$id" ] && continue
      if [ "${RES_FAIL:-}" = "$id" ]; then
        printf -- '- %s | fail | I ran it in the clean checkout and it did not hold.\n  receipts: %s\n' "$id" "$receipt"
      else
        printf -- '- %s | pass | I ran it in the clean checkout and saw it hold.\n  receipts: %s\n' "$id" "$receipt"
      fi
      if [ "${RES_DUP:-}" = "$id" ]; then
        printf -- '- %s | pass | A second look.\n  receipts: %s\n' "$id" "$receipt"
      fi
    done
  } >"$file"
}

# tamper_receipt RECEIPT : change the sealed receipt on disk so that it claims the check passed.
tamper_receipt() {
  local f
  f=$(find "$PROJ/factory" "$STATE_HOME" -type f -name "*$1*" 2>/dev/null | head -1)
  if [ -z "$f" ]; then bad "set-up: found no receipt file for $1 to tamper with"; return 0; fi
  python3 -I - "$f" <<'EOF2'
import sys, re
p = sys.argv[1]
t = open(p).read()
t2 = re.sub(r'(exit[^0-9\n]{0,6})1\b', r'\g<1>0', t, count=1)   # FLAG: how the receipt names the exit code
open(p, "w").write(t2 if t2 != t else t + "\n# edited\n")
EOF2
}

# do_verification : start, check out, run one check as the verifier, write the results, record.
# Controls: the RES_* variables above, and RES_FORGE=1 (the check fails, then the receipt is edited to claim
# it passed). Leaves LAST_* of the record command. Sets VN, VTOKEN, VCLEAN, RECEIPT.
do_verification() {
  start_verification
  clean_checkout
  if [ -n "${RES_FORGE:-}" ]; then bf_verify_run "$VTOKEN" check-fails false; else bf_verify_run "$VTOKEN" check-hello sh hello.sh; fi
  RECEIPT=$(printf '%s' "$LAST_OUT" | jget receipt 2>/dev/null || printf '%s' "$LAST_OUT" | jget id 2>/dev/null || true)   # FLAG
  [ -z "$RECEIPT" ] && RECEIPT=$(printf '%s\n' "$LAST_OUT" | grep -oE 'rc-[A-Za-z0-9-]+' | head -1 || true)
  if [ -z "$RECEIPT" ]; then bad "set-up: the verifier's check gave no receipt id"; RECEIPT=rc-missing; fi
  [ -n "${RES_FORGE:-}" ] && tamper_receipt "$RECEIPT"
  write_results "$SC/results-$VN.md" "$RECEIPT"
  bf_verify_record "$VTOKEN" "$SC/results-$VN.md"
}

# verify_result : the result the engine stored for the newest verification (pass or fail). FLAG: key `result`.
verify_result() {
  as_main verify show --json
  case "$(printf '%s' "$LAST_OUT" | jget passing 2>/dev/null || true)" in
    [Tt]rue) echo pass ;;
    [Ff]alse) echo fail ;;
  esac
}

# reach_verified : design approved, one passing verification on the content as it stands.
reach_verified() {
  reach_design_approved
  do_verification
  expect_ok "set-up: a passing verification is recorded"
}

# --- an old run ----------------------------------------------------------------------------------------------

# tree_digest : a text that changes when any file of the engine's folders in the project, or any spool file, changes.
tree_digest() {
  {
    (cd "$PROJ" && find factory -type f 2>/dev/null | LC_ALL=C sort | while IFS= read -r f; do shasum "$f"; done)
    (cd "$STATE_HOME" 2>/dev/null && find . -type f -path '*turns*' 2>/dev/null | LC_ALL=C sort | while IFS= read -r f; do shasum "$f"; done)
  }
}

# make_old_run : the intent's log becomes one that the engine of the old flow began: its first line is not
# `intent.begun`, the first line of every new log. LV_OLD_BF names an engine of the old flow, which then makes
# a real old run; without it the log is a forged one that does not verify.
make_old_run() {
  local log new=$BF
  if [ -n "${LV_OLD_BF:-}" ]; then
    # The real thing: an engine of the old flow makes the factory and the run, sealed with its own key.
    rm -rf "$PROJ/factory" "${STATE_HOME:?}"/*
    BF=$LV_OLD_BF
    bf_init
    human_says "I want a tiny tool that prints the word hello."
    bf_intent_new main "$LAST_QUOTE"
    expect_ok "set-up: an engine of the old flow makes a run"
    BF=$new
    OLD_LOG=$(find "$PROJ/factory" -name events.jsonl -path '*/intents/main/log/*' | head -1)
    [ -n "$OLD_LOG" ] || bad "set-up: the old engine left no log"
    git_commit_all "a run of the old flow"
    return 0
  fi
  log=$(find "$PROJ/factory" -name events.jsonl -path '*/intents/main/log/*' | head -1)
  [ -z "$log" ] && log=$(find "$PROJ/factory" -name events.jsonl -path '*/intents/*' | head -1)
  if [ -z "$log" ]; then bad "set-up: found no intent log to make old"; return 0; fi
  OLD_LOG=$log
  # The head of the log that stood here would say that this one was changed.
  rm -f "$STATE_HOME"/*/intents/default/main/head.json
  cat >"$log" <<'EOF'
{"kind": "project.init", "seq": 1}
{"kind": "gate.open", "seq": 2, "gate": "idea-r1", "gate_kind": "idea", "round": 1, "snapshot": {"R-1": {"h": "h-R-1", "rec": {"id": "R-1", "kind": "requirement", "title": "A rule of the old run"}}}}
{"kind": "gate.approve", "seq": 3, "gate": "idea-r1", "quote": "approve", "turn": 1}
EOF
}
