#!/usr/bin/env bash
# Prove the original old run was not changed, or see what changed in the copy.
#
#   verify-untouched.sh SOURCE_FACTORY_DIR DEST_DIR                 the original against its manifest taken by copy-run.sh
#   verify-untouched.sh --copy DEST_DIR [--expect-untouched PATH]...  the copy against its manifest: lists what changed
#
# In --copy mode each PATH (relative to the copy's factory folder, e.g. spaces/default/intents/landing) must be
# byte for byte as it was copied: PASS if so, FAIL if any file under it was added, removed or changed. Without
# --expect-untouched the changes of the copy are only listed (the migrator is allowed to change it).
# Writes only temporary files under the scratch base. Prints `PASS n / FAIL m`; exit non-zero on any FAIL.
set -u -o pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=lib.sh
. "$HERE/lib.sh"

usage() { echo "usage: verify-untouched.sh SOURCE_FACTORY_DIR DEST_DIR | --copy DEST_DIR [--expect-untouched PATH]..." >&2; exit 2; }

mode=source
[ "${1:-}" = "--copy" ] && { mode=copy; shift; }
if [ "$mode" = source ]; then
  [ "$#" -eq 2 ] || usage
  SRC="$(realdir "$1")" || { echo "verify-untouched: $1 is not a folder" >&2; exit 2; }
  DEST="$(realdir "$2")" || { echo "verify-untouched: $2 is not a folder" >&2; exit 2; }
  baseline="$DEST/manifest/source-before.sha256"
  target="$SRC"
else
  [ "$#" -ge 1 ] || usage
  DEST="$(realdir "$1")" || { echo "verify-untouched: $1 is not a folder" >&2; exit 2; }
  shift
  baseline="$DEST/manifest/copy.sha256"
  target="$DEST/factory"
fi
[ -f "$baseline" ] || { echo "verify-untouched: $baseline is missing; copy-run.sh makes it" >&2; exit 2; }

mkdir -p "$BASE" || exit 2
now="$(mktemp "${TMPDIR:-/tmp}/verify.XXXXXX")" || exit 2
trap 'rm -f "$now"' EXIT
run manifest "$target" "$now"; ok "manifest of $( [ "$mode" = source ] && echo "the original" || echo "the copy" ) taken now" $?

changes="$(diff "$baseline" "$now" | grep '^[<>]' | sed 's/^< /removed or changed: /; s/^> /added or changed: /' | head -40)"
if [ "$mode" = source ]; then
  [ -z "$changes" ]; ok "the original is byte for byte as copy-run.sh found it" $?
  [ -z "$changes" ] || printf '%s\n' "$changes"
else
  n="$(diff "$baseline" "$now" | grep -c '^[<>]')"
  echo "INFO  the copy differs from its first state in $n manifest lines"
  [ -z "$changes" ] || printf '%s\n' "$changes"
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --expect-untouched)
        [ "$#" -ge 2 ] || usage
        p="${2#/}"; p="${p%/}"
        sub() { awk -v p="./$1" '{ f=$0; sub(/^[^ ]+  /, "", f); sub(/ -> .*$/, "", f); if (f == p || index(f, p "/") == 1) print }' "$2"; }
        diff <(sub "$p" "$baseline") <(sub "$p" "$now") >/dev/null
        ok "nothing under $p changed in the copy" $?
        shift 2 ;;
      *) usage ;;
    esac
  done
fi
finish
