#!/usr/bin/env bash
# A design with code, a picture and options goes through a gate, its page is built with the installed kit,
# and a browser reads it. Needs node with Playwright; without it the browser part is left out and said so.
# Usage: BF=/path/to/bf record/page.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=../journeys/lib.sh
. "$HERE/../journeys/lib.sh"
journey_begin record-page
make_project
flow_new_intent
write_design_records
cat >>"$RECORDS/design.md" <<'R'

## 3. Structure and code

- S-1 | structure | The converter has one table and one function.
  code:
    def convert(v, a, b):
        return v * TABLE[a] / TABLE[b]
  picture: table.png
- Q-1 | question | How should an unknown unit be answered?
  problem: A guess may be wrong.
  options: a) refuse it | b) guess the nearest [my pick] | c) ask
R
python3 -I - "$RECORDS/table.png" <<'P'
import struct, sys, zlib
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = (b"\0" + b"\xff\0\0\0\xff\0") * 2
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
                              + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
P
bfx gate open design --kind design
expect_exit 0
expect_page_builds design
PREVIEW=$(find "$WORK/pages" -name preview.html | head -1)
if node -e 'require("playwright")' 2>/dev/null; then
  node "$HERE/page.js" "$PREVIEW" "$WORK" >"$WORK/browser.txt" 2>&1
  code=$?
  sed -i.orig '/^PASS /d' "$WORK/browser.txt"
  cat "$WORK/browser.txt"
  PASS_N=$((PASS_N + $(grep -c '^  ok' "$WORK/browser.txt")))
  FAIL_N=$((FAIL_N + $(grep -c '^  FAIL' "$WORK/browser.txt")))
  if [ "$code" -ne 0 ] && ! grep -q '^  FAIL' "$WORK/browser.txt"; then bad "the browser check ran to its end"; fi
else
  say "  note  no Playwright here: the page was built and not opened"
fi
"$HERE/texts.sh" "$PROJECT" >"$WORK/texts.txt" 2>&1
sed '/^PASS /d' "$WORK/texts.txt"
PASS_N=$((PASS_N + $(grep -c '^  ok' "$WORK/texts.txt")))
FAIL_N=$((FAIL_N + $(grep -c '^  FAIL' "$WORK/texts.txt")))
finish
