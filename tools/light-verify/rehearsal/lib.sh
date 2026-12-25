# shellcheck shell=bash
# Shared helpers of the rehearsal scripts. Sourced, not run. bash 3.2 and zsh safe: no associative arrays.

# The scratch base: scripts write only under it. VERIFY_SCRATCH may be set by the caller.
BASE="${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}"
TRANSCRIPT="$BASE/transcript.txt"
PASS_N=0
FAIL_N=0

realdir() { (cd "$1" 2>/dev/null && pwd -P); }

# under CHILD PARENT: CHILD is PARENT or lies inside it (both absolute, resolved).
under() {
  case "$1/" in
    "$2"/*) return 0 ;;
    *) return 1 ;;
  esac
}

# note MESSAGE: a line to the transcript.
note() {
  mkdir -p "$BASE" 2>/dev/null || return 0
  printf '%s\n' "$*" >>"$TRANSCRIPT"
}

# run CMD ARGS...: run, and append the command, its exit code and its first 40 lines of output to the transcript.
run() {
  local out code
  out="$("$@" 2>&1)"
  code=$?
  mkdir -p "$BASE" 2>/dev/null || true
  {
    printf '$ %s\n[exit %s]\n' "$*" "$code"
    printf '%s\n' "$out" | head -40
    printf '\n'
  } >>"$TRANSCRIPT"
  return "$code"
}

ok() { # ok LABEL CONDITION-EXIT-CODE
  if [ "$2" -eq 0 ]; then
    PASS_N=$((PASS_N + 1))
    printf 'PASS  %s\n' "$1"
  else
    FAIL_N=$((FAIL_N + 1))
    printf 'FAIL  %s\n' "$1"
  fi
  note "$( [ "$2" -eq 0 ] && echo PASS || echo FAIL ): $1"
}

finish() {
  printf 'PASS %d / FAIL %d\n' "$PASS_N" "$FAIL_N"
  [ "$FAIL_N" -eq 0 ]
}

sha_cmd() {
  if command -v shasum >/dev/null 2>&1; then
    echo "shasum -a 256"
  else
    echo "sha256sum"
  fi
}

# manifest DIR OUTFILE: one line for every directory (D), symlink (L) and file (sha256) under DIR, sorted by path,
# leaving out any `.bf` folder (a build folder, never part of a run's state).
manifest() {
  local dir="$1" outfile="$2" sha tmp
  sha="$(sha_cmd)"
  tmp="$(mktemp "${TMPDIR:-/tmp}/manifest.XXXXXX")" || return 1
  (
    cd "$dir" || exit 1
    find . -name .bf -prune -o -type d -print | LC_ALL=C sort | sed 's/^/D  /'
    find . -name .bf -prune -o -type l -print | LC_ALL=C sort | while IFS= read -r p; do
      printf 'L  %s -> %s\n' "$p" "$(readlink "$p")"
    done
    find . -name .bf -prune -o -type f -print | LC_ALL=C sort >"$tmp.files"
    if [ -s "$tmp.files" ]; then
      # shellcheck disable=SC2086
      tr '\n' '\0' <"$tmp.files" | xargs -0 $sha
    fi
    rm -f "$tmp.files"
  ) >"$tmp" || { rm -f "$tmp"; return 1; }
  LC_ALL=C sort -k2 "$tmp" >"$outfile"
  rm -f "$tmp"
}

# newer_than_seconds DIR N: succeeds when some file under DIR changed in the last N seconds.
recently_changed() {
  local n="$2" mins
  [ "$n" -le 0 ] && return 1
  mins=$(((n + 59) / 60))
  [ -n "$(find "$1" -name .bf -prune -o -type f -mmin "-$mins" -print 2>/dev/null | head -1)" ]
}

# ok_if LABEL CMD ARGS...: PASS when the command succeeds.
ok_if() {
  local label="$1"
  shift
  "$@"
  ok "$label" $?
}

# not CMD ARGS...: succeeds when the command fails.
not() { ! "$@"; }
