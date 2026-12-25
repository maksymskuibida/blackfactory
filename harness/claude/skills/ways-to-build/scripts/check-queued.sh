#!/bin/sh
# Prints one line when more than LIMIT processes run a command that holds TEXT, for example a second test run
# that waits for the first. Silent otherwise. Changes nothing. A tool that starts itself under the same name
# counts once for each process, so set the limit for what you see on a quiet machine.
# Usage: sh check-queued.sh LIMIT TEXT
limit="${1:?usage: check-queued.sh LIMIT TEXT}"
text="${2:?usage: check-queued.sh LIMIT TEXT}"
list="$(ps -A -ww -o pid= -o ppid= -o args= 2>/dev/null)" || exit 0
# This script and the shells that called it hold the text too, so they are left out. So is every other copy of
# this script, with its shells and children: two watches that look at once must not count each other.
# A function, so that no command substitution spans lines: the old shell of macOS can misread one.
count_others() {
  printf '%s\n' "$list" | TEXT="$text" awk -v me="$$" '
  { pid[NR] = $1; up[$1] = $2; line[NR] = $0 }
  END {
    for (p = me; p > 1 && !(p in own); p = up[p]) own[p] = 1
    for (i = 1; i <= NR; i++)
      if (index(line[i], "check-queued.sh")) other[pid[i]] = 1
    for (i = 1; i <= NR; i++)
      if (!(pid[i] in own) && !(pid[i] in other) && !(up[pid[i]] in other) && up[pid[i]] != me &&
          index(line[i], ENVIRON["TEXT"])) n++
    print n + 0
  }'
}
count="$(count_others)"
if [ "$count" -gt "$limit" ]; then
  echo "$count processes run \"$text\" at once, and the limit is $limit"
fi
exit 0
