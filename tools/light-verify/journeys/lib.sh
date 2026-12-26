# shellcheck shell=bash
# shellcheck disable=SC2034  # variables set here are read by the journey scripts that source this file
# Helpers that every journey script sources. Nothing here runs by itself.
#
# What a journey needs:
#   BF                 the bf binary under test (required, never a bare `bf`)
#   VERIFY_SCRATCH     where every run writes (default: a run folder under the home's scratch area)
#   LV_REPO            the repository that holds harness/claude/install.sh (default: this checkout)
#
# Rules this file keeps:
#   - A script writes only below its own folder under VERIFY_SCRATCH.
#   - Every command, with its exit code and the first 40 lines of its output, goes to transcript.txt there.
#   - Nobody is faked by a flag or a variable. To be "the human" a script sends the JSON that Claude Code's
#     hooks send, through the hook command that the installed settings name, as the main session's id.
#     To be another session or an agent it does the same on the tool hook, so the engine learns who speaks
#     the way it does in real use.
#   - Every spelling of an engine command that is a guess is marked `# FLAG:` where it is used.

set -u -o pipefail

LV_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
: "${BF:?set BF to the bf binary}"
case $BF in
  /*) ;;
  *) BF=$(cd "$(dirname "$BF")" && pwd)/$(basename "$BF") ;;
esac
if [ ! -x "$BF" ]; then
  echo "BF is not an executable file: $BF" >&2
  exit 2
fi
LV_REPO=${LV_REPO:-$(cd "$LV_DIR/../../.." && pwd)}
HARNESS_DIR=${LV_HARNESS:-$LV_REPO/harness/claude}
VERIFY_SCRATCH=${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}
UTIL=(python3 -I "$LV_DIR/util.py")

PASS_N=0
FAIL_N=0
NB_N=0
TRANSCRIPT=/dev/null
STEP=""
LAST_RC=0
LAST_CMD=""
LAST_HUMAN=""
GUARD_OUT=/dev/null

# ---------------------------------------------------------------------------------------------------
# Output and counting

say() {
  printf '%s\n' "$*"
  printf '%s\n' "$*" >>"$TRANSCRIPT"
}
ok() {
  PASS_N=$((PASS_N + 1))
  say "  ok    $1"
}
bad() {
  FAIL_N=$((FAIL_N + 1))
  say "  FAIL  $1"
}
step() {
  STEP=$1
  say ""
  say "== $1"
}
show_last() {
  head -15 "$LAST_ALL" | sed 's/^/        | /' | tee -a "$TRANSCRIPT"
}

summary() {
  say ""
  say "transcript: $TRANSCRIPT"
  say "PASS $PASS_N / FAIL $FAIL_N / NOT BUILT $NB_N"
}
finish() {
  summary
  if [ "$FAIL_N" -eq 0 ] && [ "$NB_N" -eq 0 ]; then exit 0; else exit 1; fi
}

# ---------------------------------------------------------------------------------------------------
# Expectations on the last command

# not_built: the engine answered that the command does not exist in this build. Such an answer is neither a
# pass nor a refusal: it is counted by itself, so that "wanted a no" is never satisfied by a missing command.
not_built() {
  if grep -Eq 'the command is not built in this version|no such command' "$LAST_ALL" 2>/dev/null; then
    NB_N=$((NB_N + 1))
    say "  n/b   $LAST_CMD"
    return 0
  fi
  return 1
}

# expect_exit N: the last command ended with exit code N.
expect_exit() {
  not_built && return
  if [ "$LAST_RC" -eq "$1" ]; then
    ok "$LAST_CMD: exit $1"
  else
    bad "$LAST_CMD: wanted exit $1, got $LAST_RC"
    show_last
  fi
}
# expect_ran: exit 0 and some output. Used where the design names no wording.
expect_ran() {
  not_built && return
  if [ "$LAST_RC" -eq 0 ] && [ -s "$LAST_ALL" ]; then
    ok "$LAST_CMD: exit 0 with output"
  else
    bad "$LAST_CMD: wanted exit 0 with output, got exit $LAST_RC and $(wc -c <"$LAST_ALL" | tr -d ' ') bytes"
    show_last
  fi
}
# expect_refused: a refusal. Any non-zero exit with a message, from the engine or from the guard.
expect_refused() {
  not_built && return
  if [ "$LAST_RC" -ne 0 ] && [ -s "$LAST_ALL" ]; then
    ok "$LAST_CMD: refused (exit $LAST_RC)"
  else
    bad "$LAST_CMD: wanted a refusal with a message, got exit $LAST_RC and $(wc -c <"$LAST_ALL" | tr -d ' ') bytes"
    show_last
  fi
}
# expect_four_parts: the engine's own refusal in the shape of today's refusals: exit 2, and a numbered step.
# FLAG: the shape (labels and "  1. " steps) is read from the refusals of today's engine; the light flow may
# word them differently, and then only this function changes.
expect_four_parts() {
  not_built && return
  if [ "$LAST_RC" -eq 2 ] && grep -Eq '^  1\. ' "$LAST_ALL" && [ "$(grep -c . "$LAST_ALL")" -ge 4 ]; then
    ok "$LAST_CMD: a refusal with its parts (what, why, steps, how to check)"
  else
    bad "$LAST_CMD: wanted a refusal with four parts (exit 2, numbered steps), got exit $LAST_RC"
    show_last
  fi
}
# expect_out PATTERN: the output of the last command matches an extended regular expression.
expect_out() {
  not_built && return
  if grep -Eq -e "$1" "$LAST_ALL"; then
    ok "$LAST_CMD: output has /$1/"
  else
    bad "$LAST_CMD: output lacks /$1/"
    show_last
  fi
}
expect_out_i() {
  not_built && return
  if grep -Eqi -e "$1" "$LAST_ALL"; then
    ok "$LAST_CMD: output has /$1/i"
  else
    bad "$LAST_CMD: output lacks /$1/i"
    show_last
  fi
}
expect_no_out() {
  not_built && return
  if grep -Eq -e "$1" "$LAST_ALL"; then
    bad "$LAST_CMD: output has /$1/ and should not"
    show_last
  else
    ok "$LAST_CMD: output has no /$1/"
  fi
}
# expect_file_has FILE PATTERN WHAT / expect_file_no FILE PATTERN WHAT
expect_file_has() {
  if [ -f "$1" ] && grep -Eq -e "$2" "$1"; then ok "$3"; else bad "$3 ($1 lacks /$2/)"; fi
}
expect_file_no() {
  if [ -f "$1" ] && ! grep -Eq -e "$2" "$1"; then ok "$3"; else bad "$3 ($1 has /$2/ or is missing)"; fi
}
# expect_that WHAT COMMAND...: the command succeeds.
expect_that() {
  local what=$1
  shift
  if "$@"; then ok "$what"; else bad "$what"; fi
}

# ---------------------------------------------------------------------------------------------------
# Running things and keeping the transcript

shell_line() {
  local out="" a
  for a in "$@"; do
    case $a in
      "" | *[!A-Za-z0-9_./:=@%+,-]*) a="'$(printf '%s' "$a" | sed "s/'/'\\\\''/g")'" ;;
    esac
    out="$out $a"
  done
  printf '%s' "${out# }"
}

# log_result LABEL: write the last result to the transcript (command, exit code, first 40 lines).
log_result() {
  {
    printf '$ %s\n' "$1"
    printf 'exit %s\n' "$LAST_RC"
    head -40 "$LAST_ALL"
    printf '\n'
  } >>"$TRANSCRIPT"
}

# run_bf DIR ARGS...: the engine, in DIR, with the scratch state folder. Stdin comes from $BF_IN.
run_bf() {
  local dir=$1
  shift
  if [ -n "$SESSION_ASSIGN" ]; then
    (cd "$dir" && exec env -u CLAUDE_CODE_SESSION_ID BF_STATE_HOME="$STATE" "$SESSION_ASSIGN" "$BF" "$@") <"${BF_IN:-/dev/null}"
  else
    (cd "$dir" && exec env BF_STATE_HOME="$STATE" "$BF" "$@") <"${BF_IN:-/dev/null}"
  fi
}

# exec_bf LABEL DIR ARGS...: run the engine, keep the result in LAST_*, log it.
exec_bf() {
  local label=$1 dir=$2
  shift 2
  LAST_CMD="bf $(shell_line "$@")"
  run_bf "$dir" "$@" >"$LAST_OUT" 2>"$LAST_ERR"
  LAST_RC=$?
  cat "$LAST_OUT" "$LAST_ERR" >"$LAST_ALL"
  log_result "$label $LAST_CMD"
}

# exec_plain LABEL DIR CMD...: run any other program the same way.
exec_plain() {
  local label=$1 dir=$2
  shift 2
  LAST_CMD=$(shell_line "$@")
  (cd "$dir" && "$@") <"${BF_IN:-/dev/null}" >"$LAST_OUT" 2>"$LAST_ERR"
  LAST_RC=$?
  cat "$LAST_OUT" "$LAST_ERR" >"$LAST_ALL"
  log_result "$label $LAST_CMD"
}

# quiet_bf ARGS...: an engine read that the script needs for itself; not counted, not in the transcript.
quiet_bf() {
  run_bf "$PROJECT" "$@" >"$WORK/quiet.out" 2>/dev/null
}

# ---------------------------------------------------------------------------------------------------
# Who speaks

# Which session is the "main session" of the scratch project. When this script runs inside a Claude Code
# session, the engine finds that session itself by walking up the process list, so the main session is that
# one and nothing is set. Elsewhere the script names one and passes it in BF_SESSION.
# FLAG: outside a Claude Code session the engine may refuse a command that needs a session id while other
# sessions are live on the machine. If that happens, run the journeys from a Claude Code session.
discover_main_session() {
  SESSION_ASSIGN=""
  if [ -n "${VERIFY_MAIN_SESSION:-}" ]; then
    MAIN_SESSION=$VERIFY_MAIN_SESSION
    SESSION_ASSIGN="BF_SESSION=$MAIN_SESSION"
    return
  fi
  local pid=$$ n=0 f id
  while [ "$pid" -gt 1 ] && [ "$n" -lt 64 ]; do
    f=$HOME/.claude/sessions/$pid.json
    if [ -f "$f" ]; then
      id=$("${UTIL[@]}" get "$f" sessionId 2>/dev/null)
      if [ -n "$id" ]; then
        MAIN_SESSION=$id
        return
      fi
    fi
    pid=$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')
    [ -n "$pid" ] || break
    n=$((n + 1))
  done
  MAIN_SESSION="verify-main-$(date +%s)-$$"
  SESSION_ASSIGN="BF_SESSION=$MAIN_SESSION"
}

who_label() {
  if [ -n "$2" ]; then
    printf 'agent %s (%s) of session %s' "$2" "$3" "$1"
  elif [ "$1" = "$MAIN_SESSION" ]; then
    printf 'main session'
  else
    printf 'session %s' "$1"
  fi
}

# hook_words EVENT FILTER: the words after `bf` of the installed hook command, into HOOK_W. Returns 1 when the
# installed settings have no such hook.
hook_words() {
  HOOK_W=()
  local w
  while IFS= read -r w; do HOOK_W+=("$w"); done < <("${UTIL[@]}" hook-args "$PROJECT/.claude/settings.json" "$PROJECT" "$1" "$2")
  [ "${#HOOK_W[@]}" -gt 0 ]
}

# send_hook WHO EVENT FILTER PAYLOADFILE: run the installed hook command with the payload on stdin.
send_hook() {
  local who=$1 event=$2 filter=$3 payload=$4
  if ! hook_words "$event" "$filter"; then
    LAST_RC=99
    LAST_CMD="hook $event $filter"
    printf 'the installed settings name no %s hook for %s\n' "$event" "$filter" >"$LAST_ALL"
    : >"$LAST_OUT"
    : >"$LAST_ERR"
    bad "the installed harness has a $event hook for $filter"
    log_result "(hook as $who)"
    return 1
  fi
  BF_IN=$payload exec_bf "(hook $event as $who)" "$PROJECT" "${HOOK_W[@]}"
  printf 'payload: %s\n' "$(head -c 300 "$payload")" >>"$TRANSCRIPT"
}

# human_says TEXT: the human typed TEXT in the main session (a UserPromptSubmit payload).
human_says() {
  LAST_HUMAN=$1
  "${UTIL[@]}" prompt "$MAIN_SESSION" "$PROJECT" "$1" >"$WORK/payload.json"
  send_hook "the human" UserPromptSubmit "human-turn" "$WORK/payload.json"
  typed_row "$MAIN_SESSION" "$1"
}
# own_transcripts: the policy names a scratch folder of transcripts. The words of the human count only when one shows them.
own_transcripts() {
  sed -i.orig "s|^transcript_root = \"[^\"]*\"|transcript_root = \"$WORK/transcripts\"|" "$PROJECT/factory/policy.toml"
  rm -f "$PROJECT/factory/policy.toml.orig"
}
# typed_row SESSION TEXT: the row that Claude Code writes in its transcript after the hook ran.
typed_row() {
  mkdir -p "$WORK/transcripts/typed"
  python3 -I -c '
import sys, json
print(json.dumps({"type": "user", "origin": {"kind": "human"}, "promptSource": "typed", "turnOrigin": "human",
                  "message": {"role": "user", "content": sys.argv[1]}}))
' "$2" >>"$WORK/transcripts/typed/$1.jsonl"
}
# human_picks QUESTION ANSWER: the human picked ANSWER in a question box of the main session.
human_picks() {
  LAST_HUMAN=$2
  "${UTIL[@]}" ask "$MAIN_SESSION" "$PROJECT" "$1" "$2" >"$WORK/payload.json"
  send_hook "the human" PostToolUse "ask-answer" "$WORK/payload.json"
}
# other_says SESSION TEXT: the same words typed in another session (its hook sends the same payload).
other_says() {
  "${UTIL[@]}" prompt "$1" "$PROJECT" "$2" >"$WORK/payload.json"
  send_hook "session $1" UserPromptSubmit "human-turn" "$WORK/payload.json"
  typed_row "$1" "$2"
}
# agent_says AGENT_ID AGENT_TYPE TEXT: an agent of the main session reports the same words.
agent_says() {
  "${UTIL[@]}" prompt "$MAIN_SESSION" "$PROJECT" "$3" "$1" "$2" >"$WORK/payload.json"
  send_hook "agent $1" UserPromptSubmit "human-turn" "$WORK/payload.json"
}
# stop_hook SESSION: the end of a turn in a session.
stop_hook() {
  "${UTIL[@]}" event "$1" "$PROJECT" Stop >"$WORK/payload.json"
  send_hook "session $1" Stop "hook stop" "$WORK/payload.json"
}

# guard_check SESSION AGENT_ID AGENT_TYPE LINE: what the tool hook says before Claude runs a shell line.
# Sets CALL_DENIED to 1 when the guard denies it. The reply is kept in GUARD_OUT.
guard_check() {
  local session=$1 agent=$2 atype=$3 line=$4
  GUARD_OUT=$WORK/guard.out
  CALL_DENIED=0
  local dir=${5:-$PROJECT}
  [ -d "$dir" ] || dir=$PROJECT
  "${UTIL[@]}" pretool "$session" "$dir" "$line" "$agent" "$atype" >"$WORK/guard.in"
  if hook_words PreToolUse guard; then
    BF_IN=$WORK/guard.in run_bf "$dir" "${HOOK_W[@]}" >"$GUARD_OUT" 2>"$WORK/guard.err"
  else
    BF_IN=$WORK/guard.in run_bf "$dir" guard --root "$PROJECT" >"$GUARD_OUT" 2>"$WORK/guard.err"
  fi
  {
    printf '$ (guard, as %s) %s\n' "$(who_label "$session" "$agent" "$atype")" "$line"
    head -10 "$GUARD_OUT"
    printf '\n'
  } >>"$TRANSCRIPT"
  if grep -Eq '"permissionDecision"[[:space:]]*:[[:space:]]*"deny"' "$GUARD_OUT"; then
    CALL_DENIED=1
  fi
}

# call_as SESSION AGENT_ID AGENT_TYPE DIR ARGS...: Claude, in that identity, runs `bf ARGS` in DIR. The tool
# hook sees the line first and may deny it, as it does in real use.
call_as() {
  local session=$1 agent=$2 atype=$3 dir=$4
  shift 4
  local line
  line="bf $(shell_line "$@")"
  if [ "${LV_NO_GUARD:-0}" = 1 ]; then
    exec_bf "($(who_label "$session" "$agent" "$atype"), no guard)" "$dir" "$@"
    return
  fi
  guard_check "$session" "$agent" "$atype" "$line" "$dir"
  if [ "$CALL_DENIED" -eq 1 ]; then
    LAST_CMD=$line
    LAST_RC=126
    cp "$GUARD_OUT" "$LAST_OUT"
    : >"$LAST_ERR"
    cp "$GUARD_OUT" "$LAST_ALL"
    log_result "(denied by the guard)"
    return
  fi
  # A call runs in the session that makes it: a pass serves no other.
  local SESSION_ASSIGN=$SESSION_ASSIGN
  [ "$session" = "$MAIN_SESSION" ] || SESSION_ASSIGN="BF_SESSION=$session"
  exec_bf "($(who_label "$session" "$agent" "$atype"))" "$dir" "$@"
}

bfx() { call_as "$MAIN_SESSION" "" "" "$PROJECT" "$@"; }                     # the main session
as_agent() { local id=$1 type=$2; shift 2; call_as "$MAIN_SESSION" "$id" "$type" "$PROJECT" "$@"; }  # an agent of it
as_other_session() { local s=$1; shift; call_as "$s" "" "" "$PROJECT" "$@"; }  # another session
as_verifier() { local dir=$1; shift; call_as "$VERIFIER_SESSION" "" "" "$dir" "$@"; }  # the verifier session

# claude_bash LINE: Claude runs a shell line in the project (git and the like). The guard must not refuse it.
claude_bash() {
  guard_check "$MAIN_SESSION" "" "" "$1"
  if [ "$CALL_DENIED" -eq 1 ]; then
    bad "the guard allows: $1"
    cat "$GUARD_OUT" >"$LAST_ALL"
    LAST_RC=126
    LAST_CMD=$1
    show_last
    # The refusal is counted once; the line runs all the same, so that one wrong no does not hide the steps after it.
  else
    ok "the guard allows: $1"
  fi
  exec_plain "(main session)" "${2:-$PROJECT}" bash -c "$1"
}

# ---------------------------------------------------------------------------------------------------
# Making a journey and its project

journey_begin() {
  JOURNEY=$1
  mkdir -p "$VERIFY_SCRATCH" || exit 2
  WORK=$(cd "$(mktemp -d "$VERIFY_SCRATCH/$JOURNEY.XXXXXX")" && pwd -P)
  TRANSCRIPT=$WORK/transcript.txt
  : >"$TRANSCRIPT"
  STATE=$WORK/state
  PROJECT=$WORK/project
  VERIFIER_DIR=$WORK/verifier-checkout
  LAST_OUT=$WORK/last.out
  LAST_ERR=$WORK/last.err
  LAST_ALL=$WORK/last.all
  : >"$LAST_ALL"
  mkdir -p "$STATE"
  discover_main_session
  VERIFIER_SESSION="verify-verifier-$(date +%s)-$$"
  say "journey $JOURNEY"
  say "scratch folder: $WORK"
  say "engine: $BF"
}

# make_project: a fresh git repository with the fixture program, the harness installed the way its documentation
# says, the factory made, everything committed.
make_project() {
  step "make the scratch project: fixture program, harness installed, factory made"
  mkdir -p "$PROJECT"
  cp -R "$LV_DIR/fixture/." "$PROJECT/"
  exec_plain "(setup)" "$PROJECT" git init -q
  git -C "$PROJECT" checkout -q -b main 2>/dev/null || true
  git -C "$PROJECT" config user.name "Journey script"
  git -C "$PROJECT" config user.email "journey@example.invalid"
  git -C "$PROJECT" config commit.gpgsign false
  git -C "$PROJECT" add -A
  exec_plain "(setup)" "$PROJECT" git commit -q -m "The fixture program"
  expect_exit 0
  # The installer builds the engine by default. The binary under test is already built, so the build is a
  # no-op and the binary is named. The state folder is the scratch one.
  BF_STATE_HOME=$STATE BF_INSTALL_BUILD_COMMAND=true BF_INSTALL_BIN=$BF \
    exec_plain "(setup)" "$PROJECT" bash "$HARNESS_DIR/install.sh" "$PROJECT"
  expect_exit 0
  # FLAG: `init --name` is the documented way to make the factory; the one flow may change its flags.
  exec_bf "(setup)" "$PROJECT" init --name unitconv
  expect_exit 0
  own_transcripts
  git -C "$PROJECT" add -A
  exec_plain "(setup)" "$PROJECT" git commit -q -m "Add the factory"
  expect_exit 0
  if hook_words UserPromptSubmit human-turn; then ok "the installed harness has a hook for the human's message"; else bad "the installed harness has no UserPromptSubmit hook"; fi
  if hook_words PreToolUse guard; then ok "the installed harness has the tool hook"; else bad "the installed harness has no PreToolUse hook"; fi
}

# ---------------------------------------------------------------------------------------------------
# The program's records, the way Claude writes them

# FLAG: the records folder is read from `bf ledger --json` (key records_dir); if the key or the command
# differs, only this function changes. The fall-back is the folder of a flat intent.
find_records() {
  local d="" log
  if quiet_bf ledger --json; then
    d=$("${UTIL[@]}" get "$WORK/quiet.out" records_dir 2>/dev/null)
  fi
  if [ -z "$d" ]; then
    # The intent's own folder: the one whose log is under a folder with the intent's name.
    log=$(find "$PROJECT/factory" -path '*/unitconv/log/events.jsonl' 2>/dev/null | head -1)
    [ -n "$log" ] && d=$(dirname "$(dirname "$log")")/records
  fi
  [ -n "$d" ] || d=$PROJECT/factory/records
  mkdir -p "$d"
  RECORDS=$d
  # FLAG: the engine writes page data in a `data` folder beside the records.
  DATA=$(dirname "$d")/data
}

write_design_records() {
  find_records
  cat >"$RECORDS/design.md" <<'EOF'
# Unit converter design

version: 1

## 1. Requirements

note: What the program must do. The promises are what is verified.

- U-1 | promise | Converting 10 km to miles prints 6.214, rounded to three decimals.
  more: The same rule holds for every pair of units of one kind.
- U-2 | promise | A unit that is not in the table is refused with exit code 2 and a message on stderr that names the unit.
- U-3 | promise | Units of different kinds, such as km and kg, are refused with exit code 2.
- U-4 | promise | The option --list prints every supported unit, one on each line.

## 2. Context

- C-1 | context | The program is a command line tool and needs only Python 3.
EOF
}

# edit_promise ID TEXT / remove_promise ID / add_promise ID TEXT: Claude edits its records. Nothing tells the
# engine; it reads the records again when it needs them.
edit_promise() {
  if "${UTIL[@]}" edit "$RECORDS/design.md" "$1" "$2"; then ok "records: $1 now reads: $2"; else bad "records: no item $1 to edit"; fi
}
remove_promise() {
  if "${UTIL[@]}" remove "$RECORDS/design.md" "$1"; then ok "records: $1 removed"; else bad "records: no item $1 to remove"; fi
}
add_promise() {
  if "${UTIL[@]}" add "$RECORDS/design.md" "$1" promise "$2"; then ok "records: $1 added: $2"; else bad "records: could not add $1"; fi
}
promise_text() { "${UTIL[@]}" sentence "$RECORDS/design.md" "$1"; }

# gate_data NAME: the page data file the engine wrote for a gate.
# FLAG: the file name. The names fixed so far are gate-NAME.md and final-NAME.md in the data folder.
gate_data() {
  local f
  for f in "$DATA/gate-$1.md" "$DATA/final-$1.md"; do
    if [ -f "$f" ]; then
      printf '%s' "$f"
      return 0
    fi
  done
  f=$(find "$DATA" -name "*$1*.md" 2>/dev/null | head -1)
  printf '%s' "$f"
  [ -n "$f" ]
}

# expect_page_builds NAME: the page of a gate can be built from the data the engine wrote, with the installed kit.
expect_page_builds() {
  local kit
  kit=$(find "$PROJECT/.claude" -name build.py | head -1)
  exec_plain "(page)" "$WORK" python3 -I "${kit:-missing-build.py}" "$DATA/gate-$1.json" --out "$WORK/pages"
  if [ "$LAST_RC" -eq 0 ]; then ok "the page of the gate $1 builds"; else bad "the page of the gate $1 builds"; show_last; fi
}

# expect_open_list_first NAME ID...: the first section of the gate's page data is the list for the human and
# names each id; it comes before the records' own first section.
expect_open_list_first() {
  local name=$1 f head
  shift
  f=$(gate_data "$name") || {
    bad "the page data of gate $name exists"
    return
  }
  head=$("${UTIL[@]}" first-heading "$f")
  if [ "$head" != "## 1. Requirements" ]; then
    ok "the first section of the page data of $name is not the records' own ($head)"
  else
    bad "the open list comes first in the page data of $name (the first section is the records')"
  fi
  "${UTIL[@]}" first-section "$f" >"$WORK/first-section.txt"
  local id
  for id in "$@"; do
    expect_file_has "$WORK/first-section.txt" "$id" "the first section of the page data of $name names $id"
  done
}

# ---------------------------------------------------------------------------------------------------
# Flows that several journeys share

flow_new_intent() {
  step "the human states the wish and the main session starts the intent"
  human_says "I want a small command line unit converter in Python: lengths and masses, three decimals, clear errors."
  # FLAG: `intent new NAME --quote WORDS` is the existing form; the factory made by `init` may already hold the first intent.
  bfx intent new unitconv --quote "$LAST_HUMAN"
  expect_exit 0
}

# flow_approve_gate NAME WORDS: link the page, the human says WORDS, the gate is approved.
flow_approve_gate() {
  local name=$1 words=$2
  bfx page set "gate-$name" "https://example.invalid/pages/$name"
  expect_exit 0
  human_says "$words"
  expect_exit 0
  bfx gate approve "$name" --quote "$words"
  expect_exit 0
}

flow_design_approved() {
  step "design records written, the design gate opened, linked and approved"
  write_design_records
  bfx gate open design --kind design
  expect_exit 0
  flow_approve_gate design "Yes, this is what I mean. Approved, build it."
}

# check_cmd ID: the verifier's own check of one promise of the fixture, as a shell line for `sh -c`.
# shellcheck disable=SC2016
check_cmd() {
  local py="env PYTHONDONTWRITEBYTECODE=1 python3"
  case $1 in
    U-1) printf 'test "$(%s -m unitconv 10 km mi)" = 6.214' "$py" ;;
    U-2) printf '%s -m unitconv 5 km furlong 2>/dev/null; test $? -eq 2' "$py" ;;
    U-3) printf '%s -m unitconv 5 km kg 2>/dev/null; test $? -eq 2' "$py" ;;
    U-4) printf '%s -m unitconv --list | grep -c . | grep -qx 7' "$py" ;;
    U-5) printf 'test "$(%s -m unitconv 1 mi km)" = 1.609' "$py" ;;
  esac
}

# result_item FILE ID pass|fail SAID RECEIPT: one item of the verifier's results file.
result_item() {
  {
    printf -- '- %s | %s | %s\n' "$2" "$3" "$4"
    printf '  receipts: %s\n' "$5"
  } >>"$1"
}

verifier_checkout() {
  local head
  head=$(git -C "$PROJECT" rev-parse HEAD)
  if [ -d "$VERIFIER_DIR" ]; then
    claude_bash "git -C '$VERIFIER_DIR' checkout -q --detach $head"
  else
    claude_bash "git worktree add --detach '$VERIFIER_DIR' $head"
  fi
}

check_name() { printf 'check-%s' "$1" | tr 'A-Z' 'a-z'; }

# register_checks "IDS": the main session commits a script for each check that has none yet and registers it.
register_checks() {
  local id name
  mkdir -p "$PROJECT/checks"
  for id in $1; do
    name=$(check_name "$id")
    [ -f "$PROJECT/checks/$name.sh" ] && continue
    check_cmd "$id" >"$PROJECT/checks/$name.sh"
    claude_bash "git add 'checks/$name.sh' && git commit -q -m 'check $id' -- 'checks/$name.sh'"
    bfx check add "$name" --why "It shows $id." -- sh "checks/$name.sh"
    expect_exit 0
  done
}

# flow_verify "IDS" [FAILING_ID]: a verification by a separate session, in a clean checkout of what is committed.
# FAILING_ID gets a `fail` item, because its check fails on the content.
flow_verify() {
  local ids=$1 failing=${2:-} id token receipt status said
  register_checks "$ids"
  step "verification: the asker starts it, a separate session checks a clean checkout and records"
  bfx verify start
  expect_exit 0
  cp "$LAST_ALL" "$WORK/brief.txt"
  # FLAG: how the engine prints the one-use token (a JSON field or a line with the word token).
  token=$("${UTIL[@]}" token "$LAST_OUT" "$LAST_ALL") || token=""
  if [ -n "$token" ]; then ok "verify start printed a token"; else bad "verify start printed a token"; token=missing-token; fi
  VTOKEN=$token
  verifier_checkout
  RESULTS=$WORK/results-$(date +%s)-$$.md
  printf '# Verification results\n\n' >"$RESULTS"
  for id in $ids; do
    # FLAG: `verify run --token T NAME` runs the check of that name and writes a sealed receipt.
    as_verifier "$VERIFIER_DIR" verify run --token "$token" "$(check_name "$id")"
    # FLAG: how the engine prints the receipt id.
    receipt=$("${UTIL[@]}" receipt "$LAST_OUT" "$LAST_ALL") || receipt=""
    if [ -n "$receipt" ]; then ok "verify run printed a receipt id for $id"; else bad "verify run printed a receipt id for $id"; receipt=missing-receipt; fi
    if [ "$id" = "$failing" ]; then
      status=fail
      said="The check for $id failed on this content."
    else
      status=pass
      said="The check for $id passed on this content."
      expect_exit 0
    fi
    result_item "$RESULTS" "$id" "$status" "$said" "$receipt"
  done
  LAST_RESULTS=$RESULTS
}

# flow_record: the verifier session records the results file it wrote in flow_verify.
flow_record() {
  # FLAG: `verify record --token T --file F --dir PATH`.
  as_verifier "$VERIFIER_DIR" verify record --token "$VTOKEN" --file "$LAST_RESULTS" --dir "$VERIFIER_DIR"
}

git_commit() {
  claude_bash "git add -A && git commit -q -m '$1'"
}

# cleanup_register KIND TARGET WHY: Claude puts one thing on the cleanup list. CLEANUP_KEY is what to take it off with.
cleanup_register() {
  bfx cleanup add "$1" "$2" --why "$3"
  expect_exit 0
  # FLAG: the key of an entry is read from the output (a word like C-1); the path is the fall-back.
  CLEANUP_KEY=$("${UTIL[@]}" extract "$LAST_ALL" '\b([A-Za-z]{1,4}-[0-9]+)\b') || CLEANUP_KEY=$2
}

# decision_id: the id of the entry that the last `decision add` made.
# FLAG: read from the output as a word like D-1.
decision_id() {
  "${UTIL[@]}" extract "$LAST_ALL" '\b([A-Za-z]{1,4}-[0-9]+)\b' || printf 'unknown-entry'
}

# flow_verdict "ID:fix ID:change ...": the asker asks for verdicts and a judge agent gives them.
# FLAG: `verdict ask` issues the token and prints both texts; `verdict give --token T --file F` takes one item per
# edited promise (`- ID | fix|change | one sentence`).
flow_verdict() {
  local pair id kind
  step "verdicts: the asker asks, a separate judge agent sorts each edit"
  bfx verdict ask
  expect_exit 0
  VERDICT_ASK=$WORK/verdict-ask.txt
  cp "$LAST_ALL" "$VERDICT_ASK"
  VERDICT_TOKEN=$("${UTIL[@]}" token "$LAST_OUT" "$LAST_ALL") || VERDICT_TOKEN=""
  if [ -n "$VERDICT_TOKEN" ]; then ok "verdict ask printed a token"; else bad "verdict ask printed a token"; VERDICT_TOKEN=missing-token; fi
  VERDICT_FILE=$WORK/verdicts-$(date +%s)-$$.md
  : >"$VERDICT_FILE"
  for pair in $1; do
    id=${pair%%:*}
    kind=${pair##*:}
    printf -- '- %s | %s | The judge compared the approved text with the edited text.\n' "$id" "$kind" >>"$VERDICT_FILE"
  done
}
flow_verdict_give_by_asker() {
  bfx verdict give --token "$VERDICT_TOKEN" --file "$VERDICT_FILE"
}
flow_verdict_give() {
  as_agent judge-agent-1 judge verdict give --token "$VERDICT_TOKEN" --file "$VERDICT_FILE"
}

# guard_allows LINE: the tool hook does not refuse this shell line (it is only asked, never run).
guard_allows() {
  guard_check "$MAIN_SESSION" "" "" "$1"
  if [ "$CALL_DENIED" -eq 0 ]; then ok "the guard allows: $1"; else bad "the guard allows: $1"; head -5 "$GUARD_OUT" | sed 's/^/        | /'; fi
}
# guard_denies LINE [AGENT_ID AGENT_TYPE]: the one thing the guard still refuses.
guard_denies() {
  guard_check "$MAIN_SESSION" "${2:-}" "${3:-}" "$1"
  if [ "$CALL_DENIED" -eq 1 ]; then ok "the guard refuses: $1"; else bad "the guard refuses: $1"; fi
}
