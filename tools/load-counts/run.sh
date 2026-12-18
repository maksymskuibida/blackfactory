#!/bin/sh
# Count the loads of the engine's commands on the large fixture (R-111, D-211, D-246).
#
#   run.sh --base <commit> [--dry-run]   the engine of <commit> with only the load counters added
#   run.sh --here          [--dry-run]   the engine of the working copy this script lies in, no patch
#   run.sh ... --stand-in <bin>          the tests' mode: <bin> is bf, and no clone, build or fixture is made
#   run.sh --compare <before> <after>    compare two saved outputs of this tool, marking a change of branch
#
# Every step runs on a copy under one temporary folder, which is removed at the end. Nothing runs in
# a workspace where a session works: each command gets its own state folder and an empty account home.
# A command whose answer is not the one expected of it (README.md, the table) fails the run, naming it.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
MODE=""
BASE=""
STAND=""
DRY=0
INTENT=large
SESSION=load-counts-1
TIE_WORDS="Use the intent large."
GO_ON="Go on."

usage() {
    echo "usage: run.sh --base <commit> [--dry-run] | run.sh --here [--dry-run] | run.sh --stand-in <bin>" >&2
    exit 2
}

while [ $# -gt 0 ]; do
    case "$1" in
    --base)
        [ $# -ge 2 ] || usage
        MODE=base
        BASE=$2
        shift 2
        ;;
    --here)
        MODE=here
        shift
        ;;
    --stand-in)
        [ $# -ge 2 ] || usage
        STAND=$2
        shift 2
        ;;
    --dry-run)
        DRY=1
        shift
        ;;
    --compare)
        [ $# -eq 3 ] || usage
        [ -f "$2" ] && [ -f "$3" ] || usage
        # Per command: the counters before and after with their change, but where the branch of a row
        # changed (an early return before, real work after) no gain is printed (R-111 acceptance 6).
        awk '
            FNR == 1 { file++ }
            /^== bf / { name = $0; sub(/^.*\(/, "", name); sub(/\)$/, "", name); order[name] = 1; if (file == 1 && !(name in seen)) { seen[name] = 1; names[++n] = name } next }
            /^branch: / { branch[file, name] = $0; next }
            /^[a-z_]+ +[0-9]+ +[0-9-]+$/ { v[file, name, $1] = $2; if (file == 1 && !((name, $1) in kk)) { kk[name, $1] = 1; keys[name] = keys[name] " " $1 } }
            END {
                for (i = 1; i <= n; i++) {
                    nm = names[i]
                    print "== " nm
                    b = branch[1, nm]; a = branch[2, nm]
                    if (b ~ /early return/ && a !~ /early return/ && a != "") {
                        print "branch changed: early return before, real work after"
                        continue
                    }
                    m = split(keys[nm], ks, " ")
                    for (j = 1; j <= m; j++) {
                        k = ks[j]; x = v[1, nm, k] + 0; y = v[2, nm, k] + 0
                        printf "%-28s %12d %12d %+12d\n", k, x, y, y - x
                    }
                }
            }' "$2" "$3"
        exit 0
        ;;
    *) usage ;;
    esac
done
[ -n "$MODE" ] || usage

if [ "$MODE" = base ]; then
    SHORT=$(printf '%s' "$BASE" | cut -c1-7)
    PATCH="$HERE/counters-$SHORT.patch"
    if [ ! -f "$PATCH" ]; then
        echo "no counters patch for $BASE: tools/load-counts/counters-$SHORT.patch is missing" >&2
        echo "patches present:" >&2
        ls "$HERE" | grep '^counters-' >&2 || true
        exit 2
    fi
fi

if [ "$DRY" = 1 ]; then
    TMP="${TMPDIR:-/tmp}"
    TMP="${TMP%/}/bf-load-counts.XXXXXX"
else
    TMP=${TMPDIR:-/tmp}
    TMP=$(mktemp -d "${TMP%/}/bf-load-counts.XXXXXX")
    # The physical path: the engine compares the paths of a payload and of its workspace.
    TMP=$(cd "$TMP" && pwd -P)
    [ -n "${LOAD_COUNTS_KEEP:-}" ] || trap 'rm -rf "$TMP"' EXIT INT TERM
fi
TMP=${TMP%/}

N=0
step() {
    N=$((N + 1))
    echo "step $N: $1"
}
show() {
    echo "    \$ $1"
}

if [ "$MODE" = base ] && [ -z "$STAND" ]; then
    ENGINE="$TMP/engine"
    TARGET="$TMP/target"
else
    ENGINE="$ROOT"
    TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
fi
if [ -n "$STAND" ]; then
    BIN=$STAND
else
    BIN="$TARGET/debug/bf"
fi
FIXTURE="$TMP/fixture"
WORK="$TMP/work"
PREP="$TMP/prepared"
REL="$TMP/released"
HOME_EMPTY="$TMP/account-home"
HOME_MOVED="$TMP/moved-home"
FLAGS="--space default --intent $INTENT"
EARLY="early return: no intent in hand (cmd_hook, Project::discover)"

# name|arguments of bf|payload kind|hook_event_name of the payload
ON_CASES="status|status $FLAGS|none|
next|next $FLAGS|none|
brief|brief U-1 --role builder $FLAGS|none|
progress|progress $FLAGS|none|
guard-bash|guard --root WORKSPACE|guard|PreToolUse
human-turn|human-turn $FLAGS|turn|UserPromptSubmit
hook-start|hook start $FLAGS|start|SessionStart
hook-permission|hook permission $FLAGS|permission|PermissionRequest
hook-elicitation|hook elicitation $FLAGS|elicitation|Elicitation
hook-idle|hook idle $FLAGS|idle|Notification
hook-ask-answer|hook ask-answer $FLAGS|ask|PostToolUse
hook-stop|hook stop $FLAGS|stop|Stop"
OFF_CASES="guard-bash-flag-off|guard --root WORKSPACE|guard|PreToolUse
human-turn-flag-off|human-turn $FLAGS|turn|UserPromptSubmit"

echo "load counts: mode $MODE${BASE:+ $BASE}${STAND:+ $STAND}, temporary folder $TMP"

if [ "$MODE" = base ] && [ -z "$STAND" ]; then
    step "clone the engine repository under the temporary folder"
    show "git clone --local --quiet $ROOT $ENGINE"
    step "check out the base commit"
    show "git checkout --quiet --detach $BASE   (in $ENGINE)"
    step "apply the load counters alone"
    show "git apply -p1 $PATCH   (in $ENGINE)"
fi
if [ -z "$STAND" ]; then
    step "build bf with test_seam"
    show "cargo build --package bf --bin bf --features test_seam   (in $ENGINE, target $TARGET)"
    step "write the large fixture, the form large, through write_to of U-271, as one ignored test"
    show "BF_FIXTURE_OUT=$FIXTURE cargo test --package bf --test all -- --ignored --exact load_counts_tool::write_large_fixture   (in $ROOT)"
    step "make the fixture workspace a git repository"
    show "git init, git add, git commit   (in $FIXTURE/workspace)"
fi
step "prepare, not counted: copy the fixture to $PREP and tie the session $SESSION to the intent $INTENT"
show "bf human-turn --intent $INTENT, stdin hook_event_name UserPromptSubmit, session_id $SESSION, prompt \"$TIE_WORDS\"   (in $PREP/workspace)"
show "BF_SESSION=$SESSION bf intent use $INTENT --space default --quote \"$TIE_WORDS\"   (in $PREP/workspace)"
step "prepare, not counted: release the flag on a fresh copy of the prepared copy"
show "copy $PREP to $WORK, then move it to $REL"
show "ordinary turn first: bf human-turn --intent $INTENT, session_id $SESSION, prompt \"$GO_ON\"   (marks the session returning)"
show "then the release words: bf human-turn --intent $INTENT, session_id $SESSION, prompt <absent.release_word of the engine's strings>"
show "check that the flag is off by the replayed state: bf status --intent $INTENT on a copy of $REL has no human-absent line; else fail naming this step"
step "measure each command on its own fresh copy of the prepared copy, cold then warm, with BF_TEST_LOAD_STATS (flag on)"
echo "$ON_CASES" | while IFS='|' read -r name args kind event; do
    show "$name: copy $PREP to $WORK; bf $args (payload $kind${event:+, hook_event_name $event}) cold, then again warm; stats in $TMP/stats-$name-cold.json and $TMP/stats-$name-warm.json; check the answer expected of it; remove the copy"
done
if [ "$MODE" = base ]; then
    show "the six hook events are expected to end at once at a base commit: exit 0, no answer, every counter zero, no event, no journal line; their rows say \"$EARLY\""
else
    show "the six hook events are expected to do real work on this content: a counter above zero and the answer named for each; an early return fails naming the hook"
fi
step "measure the guard and the prompt hook with the flag released, each on its own fresh copy of $REL, cold then warm"
echo "$OFF_CASES" | while IFS='|' read -r name args kind event; do
    show "$name: copy $REL to $WORK; bf $args (payload $kind, hook_event_name $event) cold, then again warm; stats in $TMP/stats-$name-cold.json and $TMP/stats-$name-warm.json; check the answer expected of it and that the flag is still off; remove the copy"
done
step "print one table of counts per command, with its exit code and the first line of its answer"
step "remove the temporary folder $TMP"

if [ "$DRY" = 1 ]; then
    echo "dry run: nothing was run and nothing was made"
    exit 0
fi

# ---- the run ----

fail() {
    echo "load counts: FAILED $1: $2" >&2
    exit 1
}

if [ "$MODE" = base ] && [ -z "$STAND" ]; then
    git clone --local --quiet "$ROOT" "$ENGINE"
    (cd "$ENGINE" && git checkout --quiet --detach "$BASE" && git apply -p1 "$PATCH")
fi
if [ -n "$STAND" ]; then
    mkdir -p "$FIXTURE/workspace/factory/spaces/default/intents/$INTENT/log" "$FIXTURE/state"
    : >"$FIXTURE/workspace/factory/spaces/default/intents/$INTENT/log/events.jsonl"
else
    (cd "$ENGINE" && CARGO_TARGET_DIR="$TARGET" cargo build --quiet --package bf --bin bf --features test_seam)
    (cd "$ROOT" && BF_FIXTURE_OUT="$FIXTURE" cargo test --quiet --package bf --test all -- --ignored --exact load_counts_tool::write_large_fixture)
    (
        cd "$FIXTURE/workspace"
        git init --quiet -b main
        git add -A
        git -c user.name=fixture -c user.email=fixture@example.invalid commit --quiet -m fixture
    )
fi
mkdir -p "$HOME_EMPTY" "$HOME_MOVED"

# The payload of a kind, for the workspace $1 and the hook_event_name $2; the prompt of a turn is $3.
payload() {
    common=$(printf '"session_id":"%s","cwd":"%s","transcript_path":"%s/transcript.jsonl","hook_event_name":"%s"' "$SESSION" "$1" "$1/.." "$2")
    case "$KIND" in
    turn) printf '{%s,"prompt":"%s"}' "$common" "$3" ;;
    guard) printf '{%s,"tool_name":"Bash","tool_input":{"command":"bf status"}}' "$common" ;;
    start) printf '{%s,"source":"startup"}' "$common" ;;
    permission) printf '{%s,"tool_name":"Bash","tool_input":{"command":"ls"}}' "$common" ;;
    elicitation) printf '{%s,"mcp_server_name":"stand","message":"input"}' "$common" ;;
    idle) printf '{%s,"message":"Claude is waiting for your input","notification_type":"idle_prompt"}' "$common" ;;
    ask) printf '{%s,"tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which way?","options":[{"label":"A"},{"label":"B"}]}]},"tool_response":{"answers":{"Which way?":"A"}}}' "$common" ;;
    stop) printf '{%s,"stop_hook_active":false}' "$common" ;;
    *) printf '' ;;
    esac
}

# One run of bf in the copy $1: arguments $2, stats file $3 (empty: none), payload kind $4, event $5,
# prompt $6. The answer goes to $OUT and the exit code to $CODE.
one() {
    o_copy=$1
    o_stats=$3
    KIND=$4
    o_ws="$o_copy/workspace"
    o_a=$(printf '%s' "$2" | sed "s|WORKSPACE|$o_ws|")
    OUT="${o_stats:-$o_copy/prep}.out"
    CODE=0
    payload "$o_ws" "$5" "${6:-}" >"$o_copy/payload.json"
    # The harness runs a hook inside the session, so the session is known to the command by its
    # environment, as the tie was made; the prompt hook and the commands of the fixture's intent are not.
    case "$KIND" in none | turn) SESSION_ENV="" ;; *) SESSION_ENV=$SESSION ;; esac
    (
        cd "$o_ws"
        # shellcheck disable=SC2086
        env -u CLAUDE_CODE_SESSION_ID -u BF_SESSION -u BF_TEST_LOAD_STATS \
            BF_STATE_HOME="$o_copy/state" BF_TEST_ACCOUNT_HOME="$HOME_EMPTY" \
            HOME="$HOME_MOVED" CLAUDE_CONFIG_DIR="$HOME_MOVED" \
            ${SESSION_ENV:+BF_SESSION="$SESSION_ENV"} \
            ${o_stats:+BF_TEST_LOAD_STATS="$o_stats"} "$BIN" $o_a <"$o_copy/payload.json" >"$OUT" 2>&1
    ) || CODE=$?
}

# A turn of the session through the prompt hook, in the copy $1, with the words $2.
turn() {
    one "$1" "human-turn $FLAGS" "" turn UserPromptSubmit "$2"
}

# The intent's log events of a kind, and the lines of the journal, in the copy $1.
log_lines() {
    f="$1/workspace/factory/spaces/default/intents/$INTENT/log/events.jsonl"
    if [ -f "$f" ]; then wc -l <"$f" | tr -d ' '; else echo 0; fi
}
log_count() {
    f="$1/workspace/factory/spaces/default/intents/$INTENT/log/events.jsonl"
    if [ -f "$f" ]; then grep -c "\"human.turn\"" "$f" || true; else echo 0; fi
}
journal_count() {
    f=$(find "$1/state" -name waits.journal 2>/dev/null | head -n 1)
    if [ -n "$f" ]; then wc -l <"$f" | tr -d ' '; else echo 0; fi
}

# The counts of one stats file as "name value" lines: every number in the flat JSON object.
flat() {
    if [ -f "$1" ]; then
        tr ',' '\n' <"$1" | sed -n 's/^[{ ]*"\([a-z_]*\)": *\([0-9][0-9]*\)[ }]*$/\1 \2/p'
    fi
}

first_line() {
    head -n 1 "$1" 2>/dev/null || true
}

# The flag is off in the copy $1, by the replayed state: `bf status` has no human-absent line.
flag_is_off() {
    rm -rf "$TMP/chk"
    cp -R "$1" "$TMP/chk"
    one "$TMP/chk" "status $FLAGS" "" none ""
    [ "$CODE" = 0 ] && [ -s "$OUT" ] && ! grep -q "^human absent" "$OUT"
}

# Judge the answer of one run. $1 name, $2 phase (cold or warm), $3 copy, $4 turns before, $5 journal
# lines before; $CODE and $OUT are the run's.
expect() {
    name=$1
    phase=$2
    copy=$3
    line=$(first_line "$OUT")
    bad() { fail "bf $name ($phase)" "$1 (exit $CODE, first line: $line)"; }
    case "$name" in
    hook-*)
        total=$(flat "$sf" | awk '{ s += $2 } END { print s + 0 }')
        if [ "$MODE" = base ]; then
            # At a base commit the six hooks end at once, before any load (R-111 acceptance 5, Q-21).
            [ "$CODE" = 0 ] || bad "exit code is not 0 ($EARLY)"
            [ ! -s "$OUT" ] || bad "an answer where the named early return gives none ($EARLY)"
            [ "$total" = 0 ] || bad "a counter above zero where the named early return counts none ($EARLY)"
            [ "$(log_lines "$copy")" = "$l0" ] || bad "an event was added to the intent's log ($EARLY)"
            [ "$(journal_count "$copy")" = "$5" ] || bad "a line was added to the journal ($EARLY)"
            return 0
        fi
        # On the content in hand the hooks open the session's tied intent: an early return is a dark hook.
        if [ "$total" = 0 ] && [ ! -s "$OUT" ]; then
            bad "returned early (every counter is zero and no answer): the hook opens no intent"
        fi
        [ "$total" -gt 0 ] || bad "every counter is zero: the hook did no work"
        ;;
    esac
    case "$name" in
    status | next | brief | progress)
        [ "$CODE" = 2 ] && bad "a refusal: exit 2"
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        case "$line" in refused:*) bad "a refusal: the first line starts refused:" ;; esac
        [ -n "$line" ] || bad "an empty answer"
        if [ "$name" = brief ]; then
            [ -f "$line" ] || bad "the answer names no brief file that exists"
        fi
        ;;
    guard-bash | guard-bash-flag-off)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        if grep -q '"deny"\|permissionDecision.*deny\|"decision": *"block"' "$OUT"; then bad "the guard denied a call of bf status"; fi
        ;;
    human-turn | human-turn-flag-off)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        [ "$(log_count "$copy")" = "$(($4 + 1))" ] || bad "the intent's log did not get exactly one more human.turn event"
        case "$name" in
        *flag-off) flag_is_off "$copy" || bad "the flag is on again after the turn" ;;
        esac
        ;;
    hook-start)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        grep -q 'additionalContext' "$OUT" || bad "no added context in the answer"
        grep -qi 'absent' "$OUT" || bad "the added context carries no human-absent line"
        ;;
    hook-permission)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        grep -q 'deny' "$OUT" || bad "the answer does not deny"
        grep -q 'The human is away' "$OUT" || bad "the answer lacks the words of hooks.permission.denied"
        ;;
    hook-elicitation)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        grep -q 'decline' "$OUT" || bad "no answer (the empty decline)"
        ;;
    hook-idle)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        [ ! -s "$OUT" ] || bad "an answer where none is expected"
        [ "$(journal_count "$copy")" = "$(($5 + 1))" ] || bad "the journal did not get exactly one more line"
        ;;
    hook-ask-answer)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        [ ! -s "$OUT" ] || bad "an answer where none is expected"
        ;;
    hook-stop)
        [ "$CODE" = 0 ] || bad "exit code is not 0"
        if [ "$phase" = cold ]; then
            grep -q '"decision": *"block"' "$OUT" || bad "no turn back on the cold stop"
            grep -q 'bf next\|unit\|checkpoint\|gate\|builder' "$OUT" || bad "the turn back names no step of bf next"
        else
            [ ! -s "$OUT" ] || bad "an answer where none is expected on the warm stop"
        fi
        ;;
    esac
}

measure() {
    cases=$1
    from=$2
    echo "$cases" >"$TMP/cases"
    while IFS='|' read -r name args kind event; do
        copy="$WORK"
        rm -rf "$copy"
        cp -R "$from" "$copy"
        for phase in cold warm; do
            t0=$(log_count "$copy")
            j0=$(journal_count "$copy")
            l0=$(log_lines "$copy")
            sf="$TMP/stats-$name-$phase.json"
            one "$copy" "$args" "$sf" "$kind" "$event" "$GO_ON"
            expect "$name" "$phase" "$copy" "$t0" "$j0"
            echo "$CODE" >"$sf.code"
        done
        rm -rf "$copy"
        echo "== bf $args ($name)"
        echo "exit code: $(cat "$TMP/stats-$name-cold.json.code") cold, $(cat "$TMP/stats-$name-warm.json.code") warm"
        echo "answer: $(first_line "$TMP/stats-$name-cold.json.out" | cut -c1-200)"
        echo "answer (warm): $(first_line "$TMP/stats-$name-warm.json.out" | cut -c1-200)"
        case "$name" in
        hook-*) if [ "$MODE" = base ]; then echo "branch: $EARLY"; else echo "branch: real work"; fi ;;
        *) echo "branch: real work" ;;
        esac
        printf '%-28s %12s %12s\n' counter cold warm
        flat "$TMP/stats-$name-cold.json" >"$TMP/cold.txt"
        flat "$TMP/stats-$name-warm.json" >"$TMP/warm.txt"
        if [ ! -s "$TMP/cold.txt" ]; then
            echo "(no stats written)"
        else
            awk 'NR==FNR { w[$1] = $2; next } { printf "%-28s %12s %12s\n", $1, $2, ($1 in w) ? w[$1] : "-" }' \
                "$TMP/warm.txt" "$TMP/cold.txt"
        fi
        echo
    done <"$TMP/cases"
}

# Prepare: tie the session to the intent, with the engine's own commands.
cp -R "$FIXTURE" "$WORK"
turn "$WORK" "$TIE_WORDS"
(
    cd "$WORK/workspace"
    env -u CLAUDE_CODE_SESSION_ID \
        BF_SESSION="$SESSION" BF_STATE_HOME="$WORK/state" BF_TEST_ACCOUNT_HOME="$HOME_EMPTY" \
        HOME="$HOME_MOVED" CLAUDE_CONFIG_DIR="$HOME_MOVED" \
        "$BIN" intent use "$INTENT" --space default --quote "$TIE_WORDS" >"$TMP/tie.out" 2>&1
) || fail "the tie of the session to the intent" "bf intent use refused: $(first_line "$TMP/tie.out")"

# Prepare: release the flag with the engine's own way.
WORD=$(sed -n 's/^"absent.release_word" *= *"\(.*\)"$/\1/p' "$ENGINE/crates/bf/strings/en/absent.toml" 2>/dev/null | head -n 1)
[ -n "$WORD" ] || WORD="I'm here"
mv "$WORK" "$PREP"
cp -R "$PREP" "$WORK"
turn "$WORK" "$GO_ON"
turn "$WORK" "$WORD"
mv "$WORK" "$REL"
flag_is_off "$REL" || fail "the release of the flag" "the flag is still on after an ordinary turn and the words \"$WORD\""

echo
measure "$ON_CASES" "$PREP"
echo "---- with the flag released ----"
measure "$OFF_CASES" "$REL"
if [ "$MODE" = base ]; then
    echo "stat_walks, log_bytes_closed (both places) and hold_events_parsed are not counted at a base commit: no code counts them yet (README, Counters with no counting site yet); a zero there is no measurement"
fi
echo "removing $TMP"
