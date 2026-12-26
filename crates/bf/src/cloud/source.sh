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
# The program is run from this folder, so it has to allow that. One mounted noexec does not.
printf '#!/bin/sh\n' >"$work/probe" && chmod 755 "$work/probe" || fail @FAIL_NO_WORK@
"$work/probe" 2>/dev/null || fail @FAIL_NO_RUN@

git init -q "$work/src" || fail @FAIL_NO_WORK@
git -C "$work/src" fetch -q --depth 1 "$repository" "$commit" || fail @FAIL_FETCH_SOURCE@
git -C "$work/src" checkout -q --detach FETCH_HEAD || fail @FAIL_FETCH_SOURCE@
(cd "$work/src" && CARGO_TARGET_DIR="$work/target" env -u @KEY_VARIABLE@ cargo build --release --locked -p bf) || fail @FAIL_BUILD@

# The program is asked in the temporary folder. It has to answer with one line, the one of a clean build.
new="$work/target/release/bf"
said="$("$new" --version 2>&1)" || fail @FAIL_VERSION@
[ "$said" = @VERSION_LINE@ ] || fail @FAIL_VERSION@
