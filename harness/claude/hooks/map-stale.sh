#!/bin/sh
# Stop hook of the conductor's main session. If the unit map is behind the log, block the stop once
# and tell the conductor to republish it. Does nothing, and exits 0, when bf is missing, the folder is
# not a factory project, there is no plan yet, or the stop was already blocked once this turn.
# Subagents end with SubagentStop, which this hook is not wired to.
input=$(cat)
case "$input" in
  *'"stop_hook_active":true'* | *'"stop_hook_active": true'*) exit 0 ;;
esac
command -v bf >/dev/null 2>&1 || exit 0
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
answer=$(bf map stale 2>/dev/null)
[ $? -eq 1 ] || exit 0
# The answer may open with a line naming the space and the intent before the word `stale`.
printf '%s\n' "$answer" | grep -q '^stale' || exit 0
printf '%s\n' '{"decision":"block","reason":"The unit map is behind the log. Refresh the unit map now (the step in build-loop.md), then finish your turn."}'
exit 0
