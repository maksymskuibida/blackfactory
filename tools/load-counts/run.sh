#!/bin/sh
# Count the loads of the engine's commands on the large fixture (R-111, D-211).
#
#   run.sh --base <commit> [--dry-run]   the engine of <commit> with only the load counters added
#   run.sh --here          [--dry-run]   the engine of the working copy this script lies in, no patch
#
# Every step runs on a copy under one temporary folder, which is removed at the end. Nothing runs in
# a workspace where a session works: each command gets its own state folder and an empty account home.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
MODE=""
BASE=""
DRY=0

usage() {
    echo "usage: run.sh --base <commit> [--dry-run] | run.sh --here [--dry-run]" >&2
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
    --dry-run)
        DRY=1
        shift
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
    TMP="${TMPDIR:-/tmp}"; TMP="${TMP%/}/bf-load-counts.XXXXXX"
else
    TMP=${TMPDIR:-/tmp}; TMP=$(mktemp -d "${TMP%/}/bf-load-counts.XXXXXX")
    trap 'rm -rf "$TMP"' EXIT INT TERM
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

if [ "$MODE" = base ]; then
    ENGINE="$TMP/engine"
    TARGET="$TMP/target"
else
    ENGINE="$ROOT"
    TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
fi
BIN="$TARGET/debug/bf"
FIXTURE="$TMP/fixture"
HOME_EMPTY="$TMP/account-home"
HOME_MOVED="$TMP/moved-home"

echo "load counts: mode $MODE${BASE:+ $BASE}, temporary folder $TMP"

if [ "$MODE" = base ]; then
    step "clone the engine repository under the temporary folder"
    show "git clone --local --quiet $ROOT $ENGINE"
    step "check out the base commit"
    show "git checkout --quiet --detach $BASE   (in $ENGINE)"
    step "apply the load counters alone"
    show "git apply -p1 $PATCH   (in $ENGINE)"
fi
step "build bf with test_seam"
show "cargo build --package bf --bin bf --features test_seam   (in $ENGINE, target $TARGET)"
step "write the large fixture through write_to, as one ignored test"
show "BF_FIXTURE_OUT=$FIXTURE cargo test --package bf --test all -- --ignored --exact load_counts_tool::write_large_fixture   (in $ROOT)"
step "make the fixture workspace a git repository"
show "git init, git add, git commit   (in $FIXTURE/workspace)"

# name, then the arguments of bf, then the stdin kind (none, hook, guard-bash, guard-write)
CASES="status|status --space default --intent first|none
next|next --space default --intent first|none
brief|brief U-1 --role builder --space default --intent first|none
progress|progress --space default --intent first|none
hook-human-turn|human-turn|hook
hook-permission|hook permission|hook
hook-elicitation|hook elicitation|hook
hook-stop|hook stop|hook
hook-stop-map|hook stop-map|hook
hook-ask-answer|hook ask-answer|hook
hook-idle|hook idle|hook
hook-start|hook start|hook
guard-bash|guard --root WORKSPACE|guard-bash
guard-write|guard --root WORKSPACE|guard-write"

step "measure each command on its own copy of the fixture, cold then warm, with BF_TEST_LOAD_STATS"
echo "$CASES" | while IFS='|' read -r name args kind; do
    show "$name: copy $FIXTURE to $TMP/copy-$name; bf $args (stdin $kind) cold, then again warm; stats in $TMP/stats-$name-cold.json and $TMP/stats-$name-warm.json; remove the copy"
done
step "print one table of counts per command"
step "remove the temporary folder $TMP"

if [ "$DRY" = 1 ]; then
    echo "dry run: nothing was run and nothing was made"
    exit 0
fi

# ---- the run ----

if [ "$MODE" = base ]; then
    git clone --local --quiet "$ROOT" "$ENGINE"
    (cd "$ENGINE" && git checkout --quiet --detach "$BASE" && git apply -p1 "$PATCH")
fi
(cd "$ENGINE" && CARGO_TARGET_DIR="$TARGET" cargo build --quiet --package bf --bin bf --features test_seam)
(cd "$ROOT" && BF_FIXTURE_OUT="$FIXTURE" cargo test --quiet --package bf --test all -- --ignored --exact load_counts_tool::write_large_fixture)
(
    cd "$FIXTURE/workspace"
    git init --quiet -b main
    git add -A
    git -c user.name=fixture -c user.email=fixture@example.invalid commit --quiet -m fixture
)
mkdir -p "$HOME_EMPTY" "$HOME_MOVED"

WS=""
payload() {
    case "$1" in
    hook) printf '{"session_id":"fixture-session","cwd":"%s","hook_event_name":"Hook","prompt":"hello"}' "$WS" ;;
    guard-bash) printf '{"session_id":"fixture-session","tool_name":"Bash","tool_input":{"command":"ls"},"cwd":"%s"}' "$WS" ;;
    guard-write) printf '{"session_id":"fixture-session","tool_name":"Write","tool_input":{"file_path":"%s/notes.txt","content":"x"},"cwd":"%s"}' "$WS" "$WS" ;;
    *) printf '' ;;
    esac
}

# One run of bf in the copy: the stats file named by $3, the exit code ignored (a refusal still counts).
one() {
    copy=$1
    args=$2
    stats=$3
    kind=$4
    WS="$copy/workspace"
    a=$(printf '%s' "$args" | sed "s|WORKSPACE|$WS|")
    payload "$kind" | (
        cd "$WS"
        # shellcheck disable=SC2086
        env -u CLAUDE_CODE_SESSION_ID -u BF_SESSION \
            BF_STATE_HOME="$copy/state" BF_TEST_ACCOUNT_HOME="$HOME_EMPTY" \
            HOME="$HOME_MOVED" CLAUDE_CONFIG_DIR="$HOME_MOVED" \
            BF_TEST_LOAD_STATS="$stats" "$BIN" $a >"$stats.out" 2>&1
    ) || true
}

# The counts of one stats file as "name value" lines: every number in the flat JSON object.
flat() {
    if [ -f "$1" ]; then
        tr ',' '\n' <"$1" | sed -n 's/^[{ ]*"\([a-z_]*\)": *\([0-9][0-9]*\)[ }]*$/\1 \2/p'
    fi
}

echo
echo "$CASES" | while IFS='|' read -r name args kind; do
    copy="$TMP/copy-$name"
    cp -R "$FIXTURE" "$copy"
    one "$copy" "$args" "$TMP/stats-$name-cold.json" "$kind"
    one "$copy" "$args" "$TMP/stats-$name-warm.json" "$kind"
    rm -rf "$copy"
    echo "== bf $args ($name)"
    echo "answer: $(head -n 1 "$TMP/stats-$name-cold.json.out" 2>/dev/null)"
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
done
echo "removing $TMP"
