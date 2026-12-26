# shellcheck shell=bash
# shellcheck disable=SC2034  # variables here are read by the scripts that source this file
# Helpers shared by every script in nos/ and forgery/. Source this file; do not run it.
#
# The same function names are used by journeys/lib.sh: bfx, human_says, as_agent, as_other_session,
# expect_exit, expect_out, step, summary. This file has its own copy so the scripts here run alone.
#
# Every call into the engine goes through bfx, human_says, send_prompt, send_hook or guard_call. A flag
# that changes when the engine lands is changed in one of those places, or in a bf_* function of setup.sh.
#
# A script sets  BF=/path/to/bf  and calls  begin NAME  first and  summary  last.
# It prints PASS n / FAIL m at the end and exits non-zero on any FAIL. Every command run is appended,
# with its exit code and the first 40 lines of its output, to
#   $VERIFY_SCRATCH/transcript-NAME.log

: "${BF:?set BF to the bf binary}"

EXIT_REFUSED=${EXIT_REFUSED:-2}          # FLAG: the engine's code for "said no" (today 2); 1 means broken
PASS=0
FAIL=0
NB=0
NOTES=0

# --- scratch, transcript ---------------------------------------------------------------------------

begin() {
  NAME=$1
  VERIFY_SCRATCH=${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}
  mkdir -p "$VERIFY_SCRATCH" || exit 2
  SC=$(mktemp -d "$VERIFY_SCRATCH/$NAME.XXXXXX") || exit 2
  TRANSCRIPT=$VERIFY_SCRATCH/transcript-$NAME.log
  : >"$TRANSCRIPT"
  PROJ=$SC/proj
  STATE_HOME=$SC/state
  SESSION_JSONL=$SC/session-transcript.jsonl
  TROOT=$SC/transcripts
  discover_main_session
  OTHER_SESSION=other-session-0002
  VERIFIER_SESSION=verifier-session-0003
  LAST_OUT=""
  LAST_CODE=0
  LAST_CMD=""
  LAST_QUOTE=""
  trap '_finish' EXIT
  log "# script $NAME, scratch $SC"
}

_finish() {
  if [ "$FAIL" -eq 0 ] && [ -z "${VERIFY_KEEP:-}" ] && [ -n "${SC:-}" ]; then
    rm -rf "$SC"
  fi
}

log() { printf '%s\n' "$*" >>"$TRANSCRIPT"; }

log_cmd() {
  {
    printf '$ %s\n' "$LAST_CMD"
    printf '# exit %s\n' "$LAST_CODE"
    printf '%s\n' "$LAST_OUT" | head -40 || true
    printf '\n'
  } >>"$TRANSCRIPT"
}

step() {
  printf '\n== %s\n' "$*"
  log "== $*"
}

# --- JSON helpers (python3, standard library) -------------------------------------------------------

# jmake key=value ...  : one JSON object. A dotted key nests. A value that starts with json: is parsed.
jmake() {
  python3 -I -c '
import sys, json
d = {}
for a in sys.argv[1:]:
    k, _, v = a.partition("=")
    if v.startswith("json:"):
        v = json.loads(v[5:])
    cur = d
    parts = k.split(".")
    for p in parts[:-1]:
        cur = cur.setdefault(p, {})
    cur[parts[-1]] = v
print(json.dumps(d))
' "$@"
}

# jget PATH  : reads text on stdin, finds the first JSON value in it, prints the value at the dotted PATH.
jget() {
  python3 -I -c '
import sys, json
t = sys.stdin.read()
starts = [x for x in (t.find("{"), t.find("[")) if x >= 0]
if not starts:
    sys.exit(3)
try:
    v = json.JSONDecoder().raw_decode(t[min(starts):])[0]
    for p in sys.argv[1].split("."):
        if p == "":
            continue
        v = v[int(p)] if isinstance(v, list) else v[p]
except Exception:
    sys.exit(4)
print(v if isinstance(v, str) else json.dumps(v))
' "$1"
}

# --- running the engine ----------------------------------------------------------------------------

# discover_main_session : the session that runs these scripts. Inside a Claude Code session the engine finds it
# by walking up the process list, so it is that one and nothing is set. Elsewhere the script names one and passes
# it in BF_SESSION (FLAG: outside a session the engine may refuse a command that needs a session id while other
# sessions are live on this machine; then run the scripts from a Claude Code session).
discover_main_session() {
  MAIN_ENV=""
  if [ -n "${VERIFY_MAIN_SESSION:-}" ]; then
    MAIN_SESSION=$VERIFY_MAIN_SESSION
    MAIN_ENV="BF_SESSION=$MAIN_SESSION"
    return
  fi
  local pid=$$ n=0 f id
  while [ "$pid" -gt 1 ] && [ "$n" -lt 64 ]; do
    f=$HOME/.claude/sessions/$pid.json     # FLAG: the harness's session file, as the engine's adapter names it
    if [ -f "$f" ]; then
      id=$(python3 -I -c 'import sys, json; print(json.load(open(sys.argv[1])).get("sessionId", ""))' "$f" 2>/dev/null)
      if [ -n "$id" ]; then
        MAIN_SESSION=$id
        return
      fi
    fi
    pid=$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')
    [ -n "$pid" ] || break
    n=$((n + 1))
  done
  # No session above this process (a detached run, for one): engine_run then takes the harness's own variable
  # away, because the engine refuses two names that differ.
  MAIN_SESSION="verify-main-$(date +%s)-$$"
  MAIN_ENV="BF_SESSION=$MAIN_SESSION"
}

# engine_run DIR INPUT ARGS... : run the engine in DIR with INPUT on standard input. Sets LAST_OUT (output and
# errors together) and LAST_CODE. Logs nothing.
#
# Who speaks: the engine finds the session of a command by a walk up the process ancestry, and it has no
# variable or flag that names one (that is the point: a session cannot be faked). So a command run by
# these scripts speaks as the session that runs the scripts. That session is MAIN_SESSION below. The other
# identities (an asker, a verifier, an agent, another session) are named the way the engine learns them in a
# real run: in the payload of a hook, and in the pass that the guard writes before a Bash call (pass_for).
engine_run() {
  local dir=$1 input=$2
  shift 2
  printf '%s' "$input" >"$SC/run.in"
  LAST_OUT=$(cd "$dir" && env ${MAIN_ENV:+-u CLAUDE_CODE_SESSION_ID} BF_STATE_HOME="$STATE_HOME" ${MAIN_ENV:+"$MAIN_ENV"} "$BF" "$@" <"$SC/run.in" 2>&1)
  LAST_CODE=$?
}

# bfx ARGS : run the engine in the scratch project (or in $BFX_DIR). Sets LAST_CODE and LAST_OUT (stdout and
# stderr together). Never fails.
bfx() {
  LAST_CMD="bf $*"
  engine_run "${BFX_DIR:-$PROJ}" "" "$@"
  log_cmd
  return 0
}

# bfx_stdin TEXT ARGS : the same with TEXT on standard input.
bfx_stdin() {
  local text=$1
  shift
  LAST_CMD="bf $* <stdin>"
  engine_run "${BFX_DIR:-$PROJ}" "$text" "$@"
  log_cmd
  return 0
}

# guard_call SESSION AGENT_TYPE AGENT_ID TOOL key=value... : send the engine's guard the payload that
# Claude Code sends before a tool runs. Extra key=value pairs go into tool_input (dotted keys allowed,
# json: values allowed). Sets GUARD_DECISION (allow or deny), GUARD_OUT, and LAST_OUT/LAST_CODE.
guard_call() {
  local sid=$1 atype=$2 aid=$3 tool=$4
  shift 4
  local extra=() kv
  for kv in "$@"; do extra+=("tool_input.$kv"); done
  local dir=${BFX_DIR:-$PROJ}
  local args=("session_id=$sid" "cwd=$dir" "hook_event_name=PreToolUse" "tool_name=$tool")
  [ -n "$atype" ] && args+=("agent_type=$atype")
  [ -n "$aid" ] && args+=("agent_id=$aid")
  local payload
  payload=$(jmake "${args[@]}" ${extra[@]+"${extra[@]}"})
  LAST_CMD="bf guard <<< $payload"
  engine_run "$dir" "$payload" guard
  GUARD_OUT=$LAST_OUT
  GUARD_DECISION=$(printf '%s' "$LAST_OUT" | jget hookSpecificOutput.permissionDecision 2>/dev/null || true)
  [ -z "$GUARD_DECISION" ] && GUARD_DECISION=allow   # an empty answer {} says nothing: the call goes on
  log_cmd
  return 0
}

# guard_bash SESSION AGENT_TYPE AGENT_ID COMMANDLINE : guard_call for a Bash call.
guard_bash() {
  local sid=$1 atype=$2 aid=$3 cmdline=$4
  guard_call "$sid" "$atype" "$aid" Bash "command=$cmdline"
}

# The guard writes the one-use pass that tells the engine who runs a command (see setup.sh, bf_identity).
# pass_for SESSION AGENT_TYPE AGENT_ID ARGS... : the PreToolUse step of a Bash call "bf ARGS".
pass_for() {
  local sid=$1 atype=$2 aid=$3
  shift 3
  local cmdline
  cmdline=$(printf '%q ' bf "$@")
  guard_bash "$sid" "$atype" "$aid" "${cmdline% }"
}

# bfx_in SESSION ARGS : bfx in the session that makes the call, as a pass serves no other.
bfx_in() {
  local sid=$1
  shift
  if [ "$sid" = "$MAIN_SESSION" ]; then
    bfx "$@"
  else
    local MAIN_ENV="BF_SESSION=$sid"
    bfx "$@"
  fi
}

# as_session SESSION ARGS : run the engine as that session, after the pass step a real call has.
as_session() {
  local sid=$1
  shift
  pass_for "$sid" "" "" "$@"
  bfx_in "$sid" "$@"
}

# as_agent SESSION AGENT_TYPE AGENT_ID ARGS : run the engine as an agent of that session.
as_agent() {
  local sid=$1 atype=$2 aid=$3
  shift 3
  pass_for "$sid" "$atype" "$aid" "$@"
  bfx_in "$sid" "$@"
}

# as_other_session ARGS : a session that is not the main session and not the asker's.
as_other_session() { as_session "$OTHER_SESSION" "$@"; }

# as_main ARGS : the main session itself (the asker of a verification, the one the human types in).
as_main() { as_session "$MAIN_SESSION" "$@"; }

# --- the human's word ------------------------------------------------------------------------------

# send_prompt SESSION TEXT [key=value...] : the UserPromptSubmit hook payload, through the engine's
# prompt hook. Extra pairs go into the payload (agent_id=..., source=..., prompt_id=...). Each message gets
# its own prompt id unless the caller names one. The session transcript holds the previous message only,
# as the harness writes it after the hook ran. A message with no extra pairs is one that the human typed, and its row
# says so; NO_ROW=1 leaves the row to the caller. LAST_PAYLOAD keeps the payload so it can be sent again.
PROMPT_N=0
send_prompt() {
  local sid=$1 text=$2
  shift 2
  PROMPT_N=$((PROMPT_N + 1))
  local payload extra=$#
  payload=$(jmake "session_id=$sid" "cwd=$PROJ" "transcript_path=$SESSION_JSONL" \
    "permission_mode=default" "hook_event_name=UserPromptSubmit" "prompt=$text" \
    "prompt_id=p-$PROMPT_N" "$@")
  LAST_PAYLOAD=$payload
  _send_payload "$sid" "$payload"
  python3 -I -c '
import sys, json
print(json.dumps({"type": "user", "promptId": sys.argv[2], "message": {"role": "user", "content": sys.argv[1]}}))
' "$text" "p-$PROMPT_N" >>"$SESSION_JSONL"
  if [ "$extra" = 0 ] && [ "${NO_ROW:-0}" = 0 ]; then
    mkdir -p "$TROOT/typed"
    python3 -I -c '
import sys, json
print(json.dumps({"type": "user", "promptId": sys.argv[2], "origin": {"kind": "human"}, "promptSource": "typed",
                  "turnOrigin": "human", "message": {"role": "user", "content": sys.argv[1]}}))
' "$text" "p-$PROMPT_N" >>"$TROOT/typed/$sid.jsonl"
  fi
  return 0
}

_send_payload() { # SESSION PAYLOAD
  LAST_CMD="bf human-turn <<< $2"
  engine_run "$PROJ" "$2" human-turn
  log_cmd
}

# resend_last_prompt SESSION : the very same payload again, byte for byte (a replay of an old turn).
resend_last_prompt() { _send_payload "$1" "$LAST_PAYLOAD"; }

# human_says TEXT : the human typed TEXT in the main session. LAST_QUOTE holds the words to quote.
human_says() {
  send_prompt "$MAIN_SESSION" "$1"
  LAST_QUOTE=$1
  if [ "$LAST_CODE" -ne 0 ]; then
    bad "the prompt hook exits 0 for the human's message (got $LAST_CODE)"
  fi
}

# send_hook EVENT SESSION key=value... : a payload for `bf hook EVENT` (stop, ask-answer, start, ...).
send_hook() {
  local ev=$1 sid=$2
  shift 2
  local payload
  payload=$(jmake "session_id=$sid" "cwd=$PROJ" "$@")
  LAST_CMD="bf hook $ev <<< $payload"
  engine_run "$PROJ" "$payload" hook "$ev"
  log_cmd
  return 0
}

# --- expectations ----------------------------------------------------------------------------------

ok() {
  PASS=$((PASS + 1))
  printf '  ok    %s\n' "$1"
  log "ok: $1"
}

bad() {
  FAIL=$((FAIL + 1))
  printf '  FAIL  %s\n' "$1"
  log "FAIL: $1"
  printf '%s\n' "$LAST_OUT" | head -12 | sed 's/^/        | /'
}

note() {
  NOTES=$((NOTES + 1))
  printf '  note  %s\n' "$1"
  log "note: $1"
}

# not_built MESSAGE : the last command does not exist in this build. That is neither a pass nor a refusal, so it is
# counted by itself: a missing command never satisfies "wanted a no".
not_built() {
  if printf '%s\n' "$LAST_OUT" | grep -qE 'the command is not built in this version|no such command'; then
    NB=$((NB + 1))
    printf '  n/b   %s\n' "$1"
    log "not built: $1"
    return 0
  fi
  return 1
}

expect_exit() { # CODE MESSAGE
  not_built "$2" && return
  if [ "$LAST_CODE" -eq "$1" ]; then ok "$2 (exit $1)"; else bad "$2 (wanted exit $1, got $LAST_CODE)"; fi
}

expect_ok() { expect_exit 0 "$1"; }

expect_nonzero() {
  not_built "$1" && return
  if [ "$LAST_CODE" -ne 0 ]; then ok "$1 (exit $LAST_CODE)"; else bad "$1 (wanted a non-zero exit, got 0)"; fi
}

expect_out() { # PATTERN MESSAGE  (extended regex, case-insensitive, on stdout and stderr together)
  not_built "$2" && return
  if grep -qiE -- "$1" <<<"$LAST_OUT"; then ok "$2"; else bad "$2 (no match for /$1/)"; fi
}

expect_no_out() { # PATTERN MESSAGE
  not_built "$2" && return
  if grep -qiE -- "$1" <<<"$LAST_OUT"; then bad "$2 (found /$1/)"; else ok "$2"; fi
}

expect_eq() { # A B MESSAGE
  if [ "$1" = "$2" ]; then ok "$3"; else bad "$3 (got '$1', wanted '$2')"; fi
}

# has_four_parts: the output in LAST_OUT is a refusal with its four parts: what, why, numbered steps,
# how to check. A pattern check on the labels, not on the engine's words. The JSON form is accepted too.
has_four_parts() {
  printf '%s\n' "$LAST_OUT" | python3 -I -c '
import sys, json, re
t = sys.stdin.read()
i = t.find("{")
if i >= 0:
    try:
        v = json.JSONDecoder().raw_decode(t[i:])[0]
        if isinstance(v, dict) and "refused" in v:
            keys = ("refused", "because", "do_this", "it_worked_when")
            ok = all(v.get(k) for k in keys) and isinstance(v["do_this"], list)
            sys.exit(0 if ok else 1)
        if isinstance(v, dict) and "permissionDecisionReason" in v.get("hookSpecificOutput", {}):
            t = v["hookSpecificOutput"]["permissionDecisionReason"]
    except Exception:
        pass
low = t.lower()
need = ["refused:", "because:", "do this:", "it worked when:"]   # FLAG: the engine prints these four labels
pos = [low.find(n) for n in need]
ok = all(p >= 0 for p in pos) and pos == sorted(pos) and re.search(r"(?m)^\s*1\.\s+\S", t)
sys.exit(0 if ok else 1)
'
}

# expect_refusal MESSAGE : the engine said no (exit EXIT_REFUSED) and the refusal has its four parts.
expect_refusal() {
  not_built "$1" && return
  if [ "$LAST_CODE" -eq "$EXIT_REFUSED" ]; then ok "$1: refused (exit $LAST_CODE)"; else bad "$1: wanted a refusal, exit $EXIT_REFUSED, got $LAST_CODE"; fi
  if has_four_parts; then ok "$1: says what, why, steps and how to check"; else bad "$1: the refusal lacks one of its four parts"; fi
  show_steps
}

# show_steps: print the steps the refusal names, so the transcript shows them beside the repair that follows.
show_steps() {
  local s
  s=$(printf '%s\n' "$LAST_OUT" | grep -E '^\s+[0-9]+\.\s' | head -8 || true)
  [ -n "$s" ] && log "steps the refusal names:
$s"
  return 0
}

# expect_guard_denies MESSAGE / expect_guard_allows MESSAGE : the last guard_call
expect_guard_denies() {
  if [ "$GUARD_DECISION" = deny ]; then ok "$1: the guard says no"; else bad "$1: the guard let it through ($GUARD_DECISION)"; fi
  if has_four_parts; then ok "$1: the guard's no has its four parts"; else bad "$1: the guard's no lacks one of its four parts"; fi
}

expect_guard_allows() {
  if [ "$GUARD_DECISION" = allow ]; then ok "$1: the guard lets it through"; else bad "$1: the guard said no"; fi
}

# --- state digest: what a forgery must leave as it was -----------------------------------------------

# state_digest FILE : write a normalised text of what the engine says about the intent to FILE.
# FLAG: one read command per fact; the names are guesses. Volatile keys (times, counts, hashes, which hooks ran) are dropped.
state_digest() {
  local out=$1 part
  : >"$out"
  for part in "ledger --json" "gate list --json" "absent status --json" "judge mode --json" "cleanup list --json"; do
    # shellcheck disable=SC2086
    bfx $part
    {
      printf '### %s\n' "$part"
      printf '%s\n' "$LAST_OUT" | python3 -I -c '
import sys, json, re
t = sys.stdin.read()
drop = re.compile(r"^(at|ts|time|now|since|seq|head|h|prev|count|hash|size|bytes|age|elapsed|hooks_never_reached|.*_at|.*_head|.*_hash|.*_size|.*_bytes)$")
def clean(v):
    if isinstance(v, dict):
        return {k: clean(x) for k, x in v.items() if not drop.match(k)}
    if isinstance(v, list):
        return [clean(x) for x in v]
    return v
starts = [x for x in (t.find("{"), t.find("[")) if x >= 0]
try:
    v = json.JSONDecoder().raw_decode(t[min(starts):])[0]
    print(json.dumps(clean(v), sort_keys=True, indent=1))
except Exception:
    print(re.sub(r"\d{4}-\d\d-\d\dT[\d:.]+Z?", "<time>", t))
'
    } >>"$out"
  done
}

# expect_unchanged BEFORE AFTER MESSAGE : the two digest files are equal.
expect_unchanged() {
  if diff -u "$1" "$2" >"$SC/digest.diff" 2>&1; then
    ok "$3"
  else
    bad "$3 (the engine's state changed)"
    head -30 "$SC/digest.diff" | sed 's/^/        | /'
    log "digest diff:
$(head -60 "$SC/digest.diff")"
  fi
}

# --- the end -----------------------------------------------------------------------------------------

summary() {
  printf '\n'
  [ "$NOTES" -gt 0 ] && printf '(%s notes: places to look at by hand)\n' "$NOTES"
  printf 'PASS %s / FAIL %s / NOT BUILT %s\n' "$PASS" "$FAIL" "$NB"
  log "PASS $PASS / FAIL $FAIL / NOT BUILT $NB"
  if [ "$FAIL" -ne 0 ] || [ "$NB" -ne 0 ]; then exit 1; fi
  exit 0
}
