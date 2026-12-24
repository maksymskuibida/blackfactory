# The filter that git runs when it reads a file kept with Git LFS: the content comes in, its pointer goes out. A
# pointer and an empty file go out as they are. The settings of the checkout hold the first line of the pointers.
t=$(mktemp) && cat >"$t" || exit 1
v=$(git config filter.lfs.version)
if [ -z "$v" ] || [ ! -s "$t" ] || head -n 1 "$t" | LC_ALL=C grep -qxF "$v"; then
  cat "$t"
else
  h=$({ sha256sum || shasum -a 256; } <"$t" 2>/dev/null | cut -c1-64)
  echo "$v"
  echo "oid sha256:$h"
  echo "size $(($(wc -c <"$t")))"
fi
rm -f "$t"
