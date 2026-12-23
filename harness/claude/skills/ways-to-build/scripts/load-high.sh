#!/bin/sh
# Prints one line when the load of the last minute is at least TIMES the number of processors. Silent
# otherwise. Changes nothing.
# Usage: sh load-high.sh TIMES
limit="${1:?usage: load-high.sh TIMES}"
# The system folders, where macOS keeps sysctl: a hook may start this with a short PATH.
PATH="$PATH:/usr/sbin:/sbin"
if [ -r /proc/loadavg ]; then
  load="$(cut -d' ' -f1 /proc/loadavg)"
else
  load="$(LC_ALL=C sysctl -n vm.loadavg 2>/dev/null | awk '{print $2}')"
fi
cpus="$(getconf _NPROCESSORS_ONLN 2>/dev/null)"
[ -n "$load" ] && [ -n "$cpus" ] || exit 0
LC_ALL=C awk -v l="$load" -v c="$cpus" -v t="$limit" 'BEGIN {
  if (l >= c * t) printf "the load is %s on %s processors, at or over %s times their number\n", l, c, t
}'
exit 0
