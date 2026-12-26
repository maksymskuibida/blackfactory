
# From here on the program is known to be the right one. What was installed before stays until the last step.
# Whether a file is a link that leads to the name the program is installed under, step by step. A link that only
# ends at the same file as that name does not count: the copy below gives the name a new file.
leads_here() (
  at="$1"
  steps=0
  while [ -L "$at" ] && [ "$steps" -lt 40 ]; do
    to="$(readlink "$at")" || exit 1
    case "$to" in
      /*) at="$to" ;;
      *) at="${at%/*}/$to" ;;
    esac
    steps=$((steps + 1))
    [ "${at##*/}" != bf ] || [ ! "${at%/*}/" -ef "$dest" ] || exit 0
  done
  exit 1
)
shadowed() (
  set -f
  IFS=:
  for folder in $PATH; do
    folder="${folder:-.}"
    if [ "$folder" = "$dest" ] || [ "$folder" -ef "$dest" ]; then
      exit 1
    fi
    if [ -f "$folder/bf" ] && [ -x "$folder/bf" ] && ! leads_here "$folder/bf" &&
      [ "$("$folder/bf" --version 2>&1)" != "$said" ]; then
      exit 0
    fi
  done
  exit 1
)
if shadowed; then
  fail @FAIL_SHADOW@
fi

if mkdir -p "$dest" 2>/dev/null && [ -w "$dest" ]; then
  as_root=
elif command -v sudo >/dev/null 2>&1; then
  as_root=sudo
else
  fail @FAIL_DEST@
fi
# The copy is made beside the old program and takes its name in one step, so a copy that fails replaces nothing.
next="$dest/.bf.new.$$"
[ ! -d "$dest/bf" ] || fail @FAIL_INSTALL@
if ! $as_root install -m 755 "$new" "$next" || ! $as_root mv -f "$next" "$dest/bf"; then
  $as_root rm -f "$next"
  fail @FAIL_INSTALL@
fi
[ "$(bf --version 2>&1)" = "$said" ] || fail @FAIL_SHADOW@
bf --version
