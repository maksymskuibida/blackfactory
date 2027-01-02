#!/bin/sh
# Says that the engine is missing or does not start. The other hooks call `bf` by name, and without a working one each
# of them fails without a word. Called as `no-engine.sh <event>` at SessionStart and UserPromptSubmit, with the hook's
# payload on standard input. When `bf` starts, this does nothing, but for one line to Claude, once in a session, when that
# `bf` is too old to send a file that lies in `states/` here. When not, it hands Claude one line each time, and the
# human a notice with the first prompt of the session. It never blocks a prompt. The texts are in no-engine.toml beside
# it, written so that each value is a JSON string too.
event="${1:-SessionStart}"
texts="${0%/*}/no-engine.toml"
text() { sed -n "s/^\"$1\" = \(\".*\"\)\$/\1/p" "$texts"; }
session_id() { sed -n 's/.*"session_id" *: *"\([A-Za-z0-9_-]*\)".*/\1/p' | head -n 1; }

# An engine from before `states/` passes over what lies there without a word. What it can send is asked of the engine itself:
# `bf sync --check` names every changed file that a sync would take, and it reaches no remote. A folder named after the session
# marks that the engine was asked.
old_engine() {
  root="${0%/*}/../.."
  any=""
  for file in "$root"/factory/states/* "$root"/factory/spaces/*/intents/*/states/*; do
    [ -f "$file" ] && any=1 && break
  done
  [ -n "$any" ] || return 0
  session="$(session_id)"
  asked="${TMPDIR:-/tmp}/bf-states.$session"
  [ -z "$session" ] || [ ! -d "$asked" ] || return 0
  name='[A-Za-z0-9._-]*'
  state="factory/\\(spaces/$name/intents/$name/\\)\\{0,1\\}states/[a-z0-9][a-z0-9._-]*"
  files="$(git -C "$root" status --porcelain --untracked-files=all -- factory 2>/dev/null |
    sed -n "s|^[ ?AM][ ?AM] \\(.*/\\)\\{0,1\\}\\($state\\)\$|\\2|p")"
  [ -n "$files" ] || return 0
  sends="$(cd "$root" && bf sync --check --json 2>/dev/null </dev/null)"
  case "$sends" in *'"uncommitted"'*) ;; *) return 0 ;; esac
  [ -z "$session" ] || mkdir "$asked" 2>/dev/null
  for file in $files; do
    case "$sends" in *"$file"*) return 0 ;; esac
  done
  line="$(text no_engine.states | sed "s|{file}|$file|")"
  [ -z "$line" ] || printf '{"hookSpecificOutput":{"hookEventName":"%s","additionalContext":%s}}\n' "$event" "$line"
}
case "$(bf --version 2>/dev/null </dev/null)" in "bf "*) old_engine; exit 0 ;; esac

# The shell passes over a file that is not executable, so the folders of the PATH are looked at by name.
found=missing
rest="$PATH:"
while [ -n "$rest" ]; do
  [ -f "${rest%%:*}/bf" ] && found=broken
  rest="${rest#*:}"
done
state="$(text "no_engine.$found" | tr -d '"')"
for_claude="$(text no_engine.claude | sed "s/{state}/$state/")"
for_human="$(text no_engine.human | sed "s/{state}/$state/")"
if [ -z "$state" ] || [ -z "$for_claude" ] || [ -z "$for_human" ]; then
  # Plain output of an exit with 0 is what Claude reads at these two events. It reads no error output.
  echo "bf is missing or does not start, and $texts cannot be read"
  exit 0
fi

# The notice goes with a prompt: at the session start the harness keeps it out of the message stream that the apps read.
# An empty folder named after the session marks that its human has seen the notice. Without an id, or where the folder
# cannot be made, the notice comes again: too often is better than never.
notice=""
if [ "$event" = UserPromptSubmit ]; then
  session="$(session_id)"
  seen="${TMPDIR:-/tmp}/bf-no-engine.$session"
  if [ -z "$session" ] || [ ! -d "$seen" ]; then
    notice="\"systemMessage\":$for_human,"
    [ -z "$session" ] || mkdir "$seen" 2>/dev/null
  fi
fi
printf '{%s"hookSpecificOutput":{"hookEventName":"%s","additionalContext":%s}}\n' "$notice" "$event" "$for_claude"
exit 0
