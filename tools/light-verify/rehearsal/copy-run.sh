#!/usr/bin/env bash
# Make a faithful scratch copy of ONE old run's `factory/` folder, and prove the original was not touched.
#
#   copy-run.sh SOURCE_FACTORY_DIR DEST_DIR
#
# The copy lands in DEST_DIR/factory (nothing above the factory folder is copied, no `.bf` build folder either).
# DEST_DIR/manifest holds a sha256 manifest of the original before and after the copy, and of the copy.
# verify-untouched.sh checks the original again later.
#
# Refuses, with the reason, when:
#   - the source is not a factory folder (no config.toml and no log);
#   - the source is not inside one of the roots in COPY_RUN_ALLOWED_ROOTS (colon list; default: the folder of the
#     scratch snapshots, ${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify; list the folder of a stopped run here to copy it). Anything else is treated as a LIVE run, which this script
#     never reads: take a snapshot with the run stopped, and copy the snapshot;
#   - the source is inside one of COPY_RUN_REFUSED_ROOTS (colon list), which wins over the allowed roots;
#   - some file of the source changed in the last COPY_RUN_QUIET_SECONDS (default 120): it looks live;
#   - DEST_DIR is inside the source, the source is inside DEST_DIR, DEST_DIR is not under the scratch base
#     (VERIFY_SCRATCH, default ${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run), or DEST_DIR is not empty.
# The source is only read. Needs rsync and shasum (or sha256sum).
set -u -o pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=lib.sh
. "$HERE/lib.sh"

ALLOWED="${COPY_RUN_ALLOWED_ROOTS:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify}"
REFUSED="${COPY_RUN_REFUSED_ROOTS:-}"
QUIET="${COPY_RUN_QUIET_SECONDS:-120}"

refuse() { # refuse WHAT WHY HOW
  printf 'REFUSED: %s\n  why: %s\n  to go on: %s\n' "$1" "$2" "$3" >&2
  note "REFUSED: $1"
  exit 2
}

[ "$#" -eq 2 ] || { echo "usage: copy-run.sh SOURCE_FACTORY_DIR DEST_DIR" >&2; exit 2; }
SRC_IN="$1"
DEST_IN="$2"

# the roots are tested on the written path first, so a refused place is refused even where it cannot be read
case "$SRC_IN" in
  /*) LEX="$SRC_IN" ;;
  *) LEX="$PWD/$SRC_IN" ;;
esac
check_roots() { # check_roots PATH
  local p="$1" root r allowed_here=1 oldifs="$IFS"
  IFS=':'
  for root in $REFUSED; do
    [ -n "$root" ] || continue
    r="$(realdir "$root")" || r="$root"
    if under "$p" "$r"; then IFS="$oldifs"; refuse "the source $p lies in a refused root" "$r is listed in COPY_RUN_REFUSED_ROOTS: a live run" "copy a snapshot of the run that someone made while it was stopped"; fi
  done
  for root in $ALLOWED; do
    [ -n "$root" ] || continue
    r="$(realdir "$root")" || r="$root"
    if under "$p" "$r"; then allowed_here=0; fi
  done
  IFS="$oldifs"
  [ "$allowed_here" -eq 0 ] || refuse "the source $p is not in an allowed root" "a run outside the allowed roots is taken to be LIVE, and a live run is never read here" "copy a stopped snapshot, or list its folder in COPY_RUN_ALLOWED_ROOTS if it is one"
}
check_roots "$LEX"
SRC="$(realdir "$SRC_IN")" || refuse "the source $SRC_IN is not a folder" "there is nothing to copy" "give the path of an old run's factory folder"
check_roots "$SRC"
[ -f "$SRC/config.toml" ] || [ -f "$SRC/log/events.jsonl" ] || refuse "$SRC is not a factory folder" "it holds neither config.toml nor log/events.jsonl" "give the factory folder itself, not the project folder above it"

if recently_changed "$SRC" "$QUIET"; then
  refuse "the source $SRC changed in the last $QUIET seconds" "it looks live, and a copy of a moving folder is not a faithful copy" "stop the run or take a snapshot; COPY_RUN_QUIET_SECONDS=0 turns this check off for a folder you know is still"
fi

mkdir -p "$BASE" || exit 2
BASE_R="$(realdir "$BASE")"
mkdir -p "$DEST_IN" || exit 2
DEST="$(realdir "$DEST_IN")"
if under "$DEST" "$SRC" || under "$SRC" "$DEST"; then refuse "DEST_DIR $DEST and the source $SRC contain one another" "a copy inside its source would be copied into itself" "choose a destination outside the source"; fi
under "$DEST" "$BASE_R" || refuse "DEST_DIR $DEST is not under the scratch base $BASE_R" "scripts of the rehearsal write only under the scratch base" "choose a destination under it, or set VERIFY_SCRATCH"
[ -z "$(ls -A "$DEST")" ] || refuse "DEST_DIR $DEST is not empty" "a copy must not mix with older files" "give a new or empty folder"

command -v rsync >/dev/null 2>&1 || { echo "copy-run: rsync is needed" >&2; exit 2; }
M="$DEST/manifest"
mkdir -p "$M" "$DEST/factory"
printf '%s\n' "$SRC" >"$M/source.path"

echo "source:       $SRC ($(du -sk "$SRC" | cut -f1) KB, $(find "$SRC" -name .bf -prune -o -type f -print | wc -l | tr -d ' ') files)"
run manifest "$SRC" "$M/source-before.sha256"; ok "manifest of the original written before the copy ($(wc -l <"$M/source-before.sha256" | tr -d ' ') lines)" $?
run rsync -a --exclude='.bf/' "$SRC/" "$DEST/factory/"; ok "rsync -a of the original into the destination" $?
echo "copy:         $DEST/factory ($(du -sk "$DEST/factory" | cut -f1) KB, $(find "$DEST/factory" -type f | wc -l | tr -d ' ') files)"
run manifest "$SRC" "$M/source-after.sha256"; ok "manifest of the original written after the copy" $?
cmp -s "$M/source-before.sha256" "$M/source-after.sha256"; ok "the original is the same before and after the copy" $?
run manifest "$DEST/factory" "$M/copy.sha256"; ok "manifest of the copy written" $?
cmp -s "$M/source-before.sha256" "$M/copy.sha256"; ok "the copy matches the original file for file (sha256)" $?
[ -z "$(find "$DEST/factory" -name .bf -print | head -1)" ]; ok "the copy holds no .bf build folder" $?
[ ! -e "$DEST/factory/factory" ]; ok "nothing above the factory folder was copied in" $?
chmod -R u+w "$DEST/factory" 2>/dev/null || true
printf 'copy ready: %s\nverify the original later with: verify-untouched.sh %s %s\n' "$DEST/factory" "$SRC" "$DEST"
finish
