#!/usr/bin/env bash
# An article in several versions: which word came with which, in the text, in the legend and in the exact words, read in a browser (versions.js).
# Needs node with Playwright. Usage: record/versions.sh [SCRATCH_DIR]     (the pages and pictures land there)
set -eu -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${1:-${VERIFY_SCRATCH:-$(mktemp -d)}}
mkdir -p "$WORK"
if ! node -e 'require("playwright")' 2>/dev/null; then
  echo "  note  no Playwright here: nothing was opened"
  echo "PASS 0 / FAIL 0 / NOT BUILT 1"
  exit 0
fi
python3 -I "$HERE/versions.py" "$HERE/../../../harness/claude/page/article.py" "$WORK"
node "$HERE/versions.js" "$WORK"
