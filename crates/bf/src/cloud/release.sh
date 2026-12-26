#!/bin/sh
# @HEAD@
# @KEY@
set -eu

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

release=@RELEASE@
program=@PROGRAM@
origin=@ORIGIN@
sums=@SUMS@
dest="${BF_INSTALL_DIR:-/usr/local/bin}"

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || fail @FAIL_PLATFORM@
case ":$PATH:" in
  *":$dest:"*) ;;
  *) fail @FAIL_PATH@ ;;
esac

command -v curl >/dev/null 2>&1 || fail @FAIL_NO_CURL@

work="$(mktemp -d)" || fail @FAIL_NO_WORK@
trap 'rm -rf "$work"' EXIT
# The program is run from this folder, so it has to allow that. One mounted noexec does not.
printf '#!/bin/sh\n' >"$work/probe" && chmod 755 "$work/probe" || fail @FAIL_NO_WORK@
"$work/probe" 2>/dev/null || fail @FAIL_NO_RUN@

# The program is fetched first. When a later file is missing, the refusal names it.
fetch() {
  curl -fsSL --retry 3 -o "$work/$1" "$release/$1" && return
  [ "$1" != "$program" ] || fail @FAIL_NO_RELEASE@
  file="$1"
  fail @FAIL_NO_FILE@
}
# Sets `want` to what the checksum file says of a file, or to nothing.
wanted() {
  want="$(awk -v n="$1" '$2 == n || $2 == "*" n { print $1 }' "$work/$sums")" || want=""
}
check_sum() {
  if command -v sha256sum >/dev/null 2>&1; then
    got="$(sha256sum "$work/$1")" || fail @FAIL_SUM_TOOL@
  else
    got="$(shasum -a 256 "$work/$1")" || fail @FAIL_SUM_TOOL@
  fi
  got="${got%% *}"
  [ "$got" = "$want" ] || fail @FAIL_HASH@
}

fetch "$program"
fetch "$sums"
wanted "$program"
[ -n "$want" ] || fail @FAIL_NO_SUM@
check_sum "$program"

# The program is asked in the temporary folder. It has to answer with one line, the one of a clean build.
new="$work/$program"
chmod 755 "$new"
said="$("$new" --version 2>&1)" || fail @FAIL_VERSION@
case "$said" in
  *'
'*) fail @FAIL_LINES@ ;;
  @CHANGED_LINE@) fail @FAIL_CHANGED@ ;;
  @VERSION_LINE@ | @VERSION_LINE@", "*) ;;
  *) fail @FAIL_VERSION@ ;;
esac
# A release whose checksum file names the file with the commit has to hold it. An older release does not name it.
wanted "$origin"
if [ -n "$want" ]; then
  fetch "$origin"
  check_sum "$origin"
  commit="$(cat "$work/$origin")"
  short="$(printf '%.@SHORT@s' "$commit")"
  [ "$said" = @COMMIT_LINE@ ] || fail @FAIL_COMMIT@
else
  printf '%s\n' @NO_COMMIT@ >&2
fi
