#!/bin/sh
# The frames run (D-70): mounts the built panel on reads captured from the built engine and prints
# each state as text at the widths 40, 64 and 120, with the contrast of each tone.
#
#   sh frames/run.sh [captures-dir]
#
# captures-dir holds one folder for each state, named for the state, with the output of each read
# command the panel runs: status.json, progress.json and waiting.json, and ledger.json and
# cleanup.json when the state has an intent. Without it the states come from the panel's own fixtures.
#
# The run copies the panel to a scratch folder, writes the captures there as the data the panel reads
# and runs the plugin test runner on the copy with the frames test alone. It reads captures only and
# runs no engine command; the panel's own folder is not changed.
#
# Exit 3: the harness's command-line program is not on this machine, so the screen is unreachable.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
dir=${1:-}

if ! command -v claude >/dev/null 2>&1; then
  echo "unreachable: the claude command is not on this machine, so the panel cannot be mounted" >&2
  exit 3
fi

# A capture is data: it is pasted into the run as a TypeScript value only after a JSON parser took it.
is_json() {
  if command -v jq >/dev/null 2>&1 && jq -e -s 'length == 1' "$1" >/dev/null 2>&1; then return 0; fi
  if command -v node >/dev/null 2>&1 && node -e 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))' "$1" >/dev/null 2>&1; then return 0; fi
  if command -v python3 >/dev/null 2>&1 && python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$1" >/dev/null 2>&1; then return 0; fi
  return 1
}

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cp -R "$here" "$scratch/panel"

for f in "$scratch"/panel/tests/*.test.*; do
  case "$f" in
    */frames.test.tsx) ;;
    *) rm -f "$f" ;;
  esac
done

if [ -n "$dir" ]; then
  out="$scratch/panel/frames/captures.ts"
  {
    echo "export type Capture = { status: unknown; progress: unknown; waiting: unknown; ledger: unknown; cleanup: unknown }"
    echo "export const captures: Record<string, Capture> = {"
    for d in "$dir"/*/; do
      name=$(basename "$d")
      case "$name" in
        *[!A-Za-z0-9._-]*) echo "refused: the state name $name holds a character outside letters, digits and . _ -" >&2; exit 2 ;;
      esac
      printf '  "%s": {\n' "$name"
      for k in status progress waiting ledger cleanup; do
        # With no intent the status line's command prints nothing.
        if [ "$k" = progress ] && [ -f "$d/$k.json" ] && [ ! -s "$d/$k.json" ]; then
          printf '    %s: null,\n' "$k"
        elif [ -f "$d/$k.json" ]; then
          if ! is_json "$d/$k.json"; then
            echo "refused: $d$k.json is not JSON" >&2
            exit 2
          fi
          printf '    %s: ' "$k"
          cat "$d/$k.json"
          echo ','
        elif [ "$k" = ledger ] || [ "$k" = cleanup ]; then
          printf '    %s: null,\n' "$k"
        else
          echo "refused: $d$k.json is missing" >&2
          exit 2
        fi
      done
      echo '  },'
    done
    echo "}"
  } > "$out"
fi

claude plugin test "$scratch/panel"
