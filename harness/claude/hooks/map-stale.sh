#!/bin/sh
# Stop hook of the conductor's main session. The engine decides: `bf hook stop-map` reads the session
# from the payload and blocks the stop once only for the conductor session of an intent whose unit map
# is behind the log. Does nothing, and exits 0, when bf is missing, the folder is not a factory project,
# or the stop was already blocked once this turn. Subagents end with SubagentStop, not wired here.
input=$(cat)
case "$input" in
  *'"stop_hook_active":true'* | *'"stop_hook_active": true'*) exit 0 ;;
esac
command -v bf >/dev/null 2>&1 || exit 0
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
printf '%s' "$input" | bf hook stop-map 2>/dev/null
exit 0
