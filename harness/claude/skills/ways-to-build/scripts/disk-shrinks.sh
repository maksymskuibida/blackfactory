#!/bin/sh
# Prints one line when the disk that holds FOLDER lost more than MEGABYTES of free space since the last look.
# Silent otherwise, and at the first look. It keeps the free space it saw in one small file in the temporary
# folder and changes nothing else.
# Usage: sh disk-shrinks.sh MEGABYTES [FOLDER]
limit="${1:?usage: disk-shrinks.sh MEGABYTES [FOLDER]}"
folder="${2:-.}"
folder="$(cd "$folder" 2>/dev/null && pwd -P)" || exit 0
free="$(df -Pk "$folder" 2>/dev/null | awk 'NR == 2 {print $4}')"
[ -n "$free" ] || exit 0
seen="${TMPDIR:-/tmp}/bf-watch-disk-$(printf '%s' "$folder" | cksum | awk '{print $1}')"
before="$(cat "$seen" 2>/dev/null)"
printf '%s\n' "$free" > "$seen" 2>/dev/null || exit 0
case "$before" in ""|*[!0-9]*) exit 0 ;; esac
lost=$(( (before - free) / 1024 ))
if [ "$lost" -gt "$limit" ]; then
  echo "the disk of $folder lost $lost MB of free space since the last look, $((free / 1024)) MB are left"
fi
exit 0
