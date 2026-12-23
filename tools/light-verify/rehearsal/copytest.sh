#!/usr/bin/env bash
# Test copy-run.sh and verify-untouched.sh on a small invented factory folder, including every refusal.
#   copytest.sh
# Works under $VERIFY_SCRATCH (default ${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run). Prints `PASS n / FAIL m`.
set -u -o pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=lib.sh
. "$HERE/lib.sh"

mkdir -p "$BASE" || exit 2
T="$BASE/rehearsal-copytest"
rm -rf "$T"
mkdir -p "$T/old/factory/log" "$T/old/factory/records" "$T/old/factory/.bf/build" "$T/old/factory/spaces/default/intents/x/log"
BASE_R="$(realdir "$BASE")"
printf 'project = "x"\n' >"$T/old/factory/config.toml"
printf '{"kind":"project.init","seq":1}\n' >"$T/old/factory/log/events.jsonl"
printf '{"kind":"session.switched","seq":1}\n' >"$T/old/factory/spaces/default/intents/x/log/events.jsonl"
printf 'id = "D-1"\n' >"$T/old/factory/records/D-1.toml"
printf 'junk\n' >"$T/old/factory/.bf/build/target.bin"
ln -s records/D-1.toml "$T/old/factory/link.toml"
SRC="$T/old/factory"

export COPY_RUN_QUIET_SECONDS=0
export COPY_RUN_ALLOWED_ROOTS="$T/old"
CR="$HERE/copy-run.sh"
VU="$HERE/verify-untouched.sh"

copy_run_all_pass() {
  local out
  out="$("$CR" "$SRC" "$T/copy1" 2>&1)" || return 1
  printf '%s\n' "$out" | grep -q '^PASS [0-9]* / FAIL 0$'
}
copy_holds_files() {
  [ -f "$T/copy1/factory/records/D-1.toml" ] && [ -L "$T/copy1/factory/link.toml" ] && [ ! -e "$T/copy1/factory/.bf" ]
}
manifests_written() {
  [ -s "$T/copy1/manifest/source-before.sha256" ] && [ -s "$T/copy1/manifest/copy.sha256" ]
}
catches_named() { # catches_named FILE-WORD CMD...
  local word="$1" out
  shift
  out="$("$@" 2>&1)" && return 1
  printf '%s\n' "$out" | grep -q "$word"
}
passes_and_lists() { # passes_and_lists WORD CMD...
  local word="$1" out
  shift
  out="$("$@" 2>&1)" || return 1
  printf '%s\n' "$out" | grep -q "$word"
}
quiet() { "$@" >/dev/null 2>&1; }

ok_if "a faithful copy is made and every check of copy-run.sh passes" copy_run_all_pass
ok_if "the copy holds the files and the link, and no .bf folder" copy_holds_files
ok_if "the manifests are written" manifests_written
ok_if "verify-untouched.sh passes on the original" quiet "$VU" "$SRC" "$T/copy1"
# a change of one byte in the original must be caught
printf 'id = "D-1"\nx = 1\n' >"$SRC/records/D-1.toml"
ok_if "a changed file of the original is caught and named" catches_named 'D-1.toml' "$VU" "$SRC" "$T/copy1"
printf 'id = "D-1"\n' >"$SRC/records/D-1.toml"
printf 'late\n' >"$SRC/records/D-2.toml"
ok_if "a file added to the original is caught" not quiet "$VU" "$SRC" "$T/copy1"
rm -f "$SRC/records/D-2.toml"
ok_if "the original, put back by hand, passes again" quiet "$VU" "$SRC" "$T/copy1"
# the copy: changes are listed; --expect-untouched is checked per path
printf 'changed\n' >"$T/copy1/factory/records/D-1.toml"
ok_if "a change in the copy is listed, and an untouched path passes" passes_and_lists 'D-1.toml' "$VU" --copy "$T/copy1" --expect-untouched spaces/default/intents/x
printf 'changed\n' >"$T/copy1/factory/spaces/default/intents/x/log/events.jsonl"
ok_if "a change under an expected-untouched path is caught" not quiet "$VU" --copy "$T/copy1" --expect-untouched spaces/default/intents/x

refused() { # refused LABEL EXPECTED-TEXT CMD...
  local label="$1" want="$2"; shift 2
  local o c
  o="$("$@" 2>&1)"
  c=$?
  [ "$c" -eq 2 ] && printf '%s\n' "$o" | grep -q "$want"
  ok "$label" $?
}
refused "a destination inside the source is refused" "contain one another" "$CR" "$SRC" "$SRC/inner"
refused "a destination that is not empty is refused" "is not empty" "$CR" "$SRC" "$T/copy1"
refused "a destination outside the scratch base is refused" "not under the scratch base" env VERIFY_SCRATCH="$BASE_R/other" "$CR" "$SRC" "$T/copy2"
mkdir -p "$T/outside/factory"; printf 'project = "x"\n' >"$T/outside/factory/config.toml"
refused "a source outside the allowed roots is refused as live" "not in an allowed root" "$CR" "$T/outside/factory" "$T/copy3"
refused "a source inside a refused root is refused" "refused root" env COPY_RUN_REFUSED_ROOTS="$T/old" "$CR" "$SRC" "$T/copy4"
refused "a folder that is no factory folder is refused" "not a factory folder" "$CR" "$T/old" "$T/copy5"
refused "a source that was changed a moment ago is refused as live" "looks live" env COPY_RUN_QUIET_SECONDS=3600 "$CR" "$SRC" "$T/copy6"
refused "a path outside the allowed roots is refused although it is not there" "not in an allowed root" "$CR" "$T/live-project/factory" "$T/copy7"
ok_if "a refused copy leaves no copy behind" not test -e "$T/copy7/factory"
rm -rf "$T"
finish
