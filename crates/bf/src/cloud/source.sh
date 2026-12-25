#!/bin/sh
# @HEAD@
# @KEY@
set -eu

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

repository=@REPOSITORY@
commit=@COMMIT@
dest="${BF_INSTALL_DIR:-/usr/local/bin}"

case ":$PATH:" in
  *":$dest:"*) ;;
  *) fail @FAIL_PATH@ ;;
esac
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
fi
command -v cargo >/dev/null 2>&1 || fail @FAIL_NO_CARGO@

work="$(mktemp -d)" || fail @FAIL_NO_WORK@
trap 'rm -rf "$work"' EXIT

git init -q "$work/src" || fail @FAIL_NO_WORK@
git -C "$work/src" fetch -q --depth 1 "$repository" "$commit" || fail @FAIL_FETCH_SOURCE@
git -C "$work/src" checkout -q --detach FETCH_HEAD || fail @FAIL_FETCH_SOURCE@
(cd "$work/src" && CARGO_TARGET_DIR="$work/target" env -u @KEY_VARIABLE@ cargo build --release --locked -p bf) || fail @FAIL_BUILD@

if mkdir -p "$dest" 2>/dev/null && [ -w "$dest" ]; then
  install -m 755 "$work/target/release/bf" "$dest/bf" || fail @FAIL_INSTALL@
elif command -v sudo >/dev/null 2>&1; then
  sudo install -m 755 "$work/target/release/bf" "$dest/bf" || fail @FAIL_INSTALL@
else
  fail @FAIL_DEST@
fi
[ "$("$dest/bf" --version)" = @VERSION_LINE@ ] || fail @FAIL_VERSION@
[ "$(bf --version)" = @VERSION_LINE@ ] || fail @FAIL_SHADOW@
bf --version
