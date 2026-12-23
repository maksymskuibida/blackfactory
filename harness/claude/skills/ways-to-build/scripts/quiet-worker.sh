#!/bin/sh
# Prints one line that names each extra working copy of this repository with no commit for more than MINUTES.
# A copy made less than MINUTES ago is not named. Silent otherwise. Changes nothing.
# Usage: sh quiet-worker.sh MINUTES
limit="${1:?usage: quiet-worker.sh MINUTES}"
now="$(date +%s)"
# A function, so that no command substitution holds a loop: the old shell of macOS cannot read one.
quiet_copies() {
  git worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p' | sed 1d |
  while IFS= read -r copy; do
    dir="$(git -C "$copy" rev-parse --git-dir 2>/dev/null)" || continue
    [ "${dir#/}" != "$dir" ] || dir="$copy/$dir"
    made="$(find "$dir/gitdir" -mmin "+$limit" 2>/dev/null)"
    [ -n "$made" ] || continue
    last="$(git -C "$copy" log -1 --format=%ct 2>/dev/null)" || continue
    minutes=$(( (now - last) / 60 ))
    [ "$minutes" -gt "$limit" ] && printf '%s (%s minutes), ' "${copy##*/}" "$minutes"
  done
}
quiet="$(quiet_copies)"
if [ -n "$quiet" ]; then
  echo "no commit for more than $limit minutes in: ${quiet%, }"
fi
exit 0
