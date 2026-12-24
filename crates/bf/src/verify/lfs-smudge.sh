# The filter that git runs when it writes a file kept with Git LFS: the pointer comes in, the content of the project's
# store goes out. A pointer to a content that is not there and a file that is no pointer go out as they are. The settings
# of the checkout name the store.
t=$(mktemp) && cat >"$t" || exit 1
o=$(LC_ALL=C sed -n 's/^oid sha256:\([0-9a-f]\{64\}\)$/\1/p' "$t" | head -n 1)
f=$(git config filter.lfs.store)/$(echo "$o" | cut -c1-2)/$(echo "$o" | cut -c3-4)/$o
[ -n "$o" ] && [ -f "$f" ] || f=$t
cat "$f"
r=$?
rm -f "$t"
exit $r
