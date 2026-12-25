#!/bin/sh
# Prints one line when a branch has had no new commit for more than MINUTES. Silent otherwise. Changes nothing.
# Usage: sh trunk-still.sh MINUTES [BRANCH]
limit="${1:?usage: trunk-still.sh MINUTES [BRANCH]}"
branch="${2:-HEAD}"
last="$(git log -1 --format=%ct "$branch" -- 2>/dev/null)" || exit 0
[ -n "$last" ] || exit 0
minutes=$(( ($(date +%s) - last) / 60 ))
if [ "$minutes" -gt "$limit" ]; then
  echo "$branch has had no new commit for $minutes minutes"
fi
exit 0
