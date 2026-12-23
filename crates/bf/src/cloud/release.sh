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

curl -fsSL --retry 3 -o "$work/$program" "$release/$program" || fail @FAIL_NO_RELEASE@
curl -fsSL --retry 3 -o "$work/$sums" "$release/$sums" || fail @FAIL_NO_RELEASE@
want="$(awk -v n="$program" '$2 == n || $2 == "*" n { print $1 }' "$work/$sums")" || want=""
[ -n "$want" ] || fail @FAIL_NO_SUM@
if command -v sha256sum >/dev/null 2>&1; then
  got="$(sha256sum "$work/$program")" || fail @FAIL_SUM_TOOL@
else
  got="$(shasum -a 256 "$work/$program")" || fail @FAIL_SUM_TOOL@
fi
got="${got%% *}"
[ "$got" = "$want" ] || fail @FAIL_HASH@

if mkdir -p "$dest" 2>/dev/null && [ -w "$dest" ]; then
  install -m 755 "$work/$program" "$dest/bf" || fail @FAIL_INSTALL@
elif command -v sudo >/dev/null 2>&1; then
  sudo install -m 755 "$work/$program" "$dest/bf" || fail @FAIL_INSTALL@
else
  fail @FAIL_DEST@
fi
[ "$("$dest/bf" --version)" = @VERSION_LINE@ ] || fail @FAIL_VERSION@
[ "$(bf --version)" = @VERSION_LINE@ ] || fail @FAIL_SHADOW@
bf --version
