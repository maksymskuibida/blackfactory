#!/usr/bin/env bash
# An article with the buttons of its gate, a question and the report of a reader, and a browser presses them (press.js).
# Needs node with Playwright. Usage: record/press.sh [SCRATCH_DIR]     (the pictures of the article land there)
set -eu -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
PAGE=$HERE/../../../harness/claude/page
WORK=${1:-${VERIFY_SCRATCH:-$(mktemp -d)}}
mkdir -p "$WORK"
if ! node -e 'require("playwright")' 2>/dev/null; then
  echo "  note  no Playwright here: nothing was opened"
  echo "PASS 0 / FAIL 0 / NOT BUILT 1"
  exit 0
fi
cat >"$WORK/article.html" <<'H'
<title>A slot is kept while someone types</title>
<style>
:root{--bg:#fbf8f3;--fg:#22201c}
@media (prefers-color-scheme:dark){:root{--bg:#171513;--fg:#ece7df}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:17px/1.6 Georgia,serif}
main{max-width:720px;margin:auto;padding:24px 16px 80px}
</style>
<main>
<h1>A slot is kept while someone types</h1>
<section data-point="keep"><h2>Nobody loses a slot while typing</h2><p data-promise="P-1">Whoever starts first has it for a while.</p>
<div data-question="Q-1" data-kit="answer"></div></section>
<div data-kit="done"></div>
<div data-kit="everything"></div>
<div data-kit="report"></div>
<div data-kit="gate"></div>
</main>
H
printf 'One finding, mended: "a while" has a length now.\n<img src=x onerror=window.pwned=1>\nNot looked at: the old bookings.\n' >"$WORK/report.txt"
python3 -I - "$WORK/data.json" <<'P'
import hashlib, json, sys
d = {"title": "Gate plan", "version": 1, "sections": [{"name": "Promises", "items": [
    {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
    {"id": "Q-1", "kind": "question", "text": "How long is a slot kept?", "options": "a) five minutes [my pick] | b) ten minutes"}]}],
    "press": {"gate": "design gate plan of shop, round 1", "note": "Note:", "promises": 1}}
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(sys.argv[1], "w"), ensure_ascii=False)
P
python3 -I "$PAGE/article.py" "$WORK/article.html" "$WORK/data.json" --name slots --out "$WORK/draft" --draft >/dev/null
python3 -I "$PAGE/article.py" "$WORK/article.html" "$WORK/data.json" --name slots --out "$WORK/whole" --report "$WORK/report.txt" >/dev/null
node "$HERE/press.js" "$WORK/whole/slots" "$WORK/draft/slots" "$WORK"
