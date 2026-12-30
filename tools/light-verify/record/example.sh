#!/usr/bin/env bash
# An article that takes answers, and one with the buttons of its gate, and both show two examples to try. One is honest, and the other tries all that it must not be able to do (example.js).
# Needs node with Playwright. Usage: record/example.sh [SCRATCH_DIR]     (the picture of the article lands there)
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
<style>body{margin:0;font:17px/1.6 Georgia,serif}main{max-width:720px;margin:auto;padding:24px 16px 80px}.own iframe{height:9rem}</style>
<main>
<h1>A slot is kept while someone types</h1>
<div data-kit="bar"></div>
<section data-point="keep"><h2>Try it</h2><p data-promise="P-1">Whoever starts first has it for a while.</p>
<div class="own" data-kit="example" data-file="try.html" title="Two people take one slot"></div>
<div data-question="Q-1"><div data-kit="answer"></div></div></section>
<section data-point="other"><h2>Another</h2><div data-kit="example" data-file="other.html" title="The same with a list"></div></section>
<div data-kit="done"></div>
<div data-kit="everything"></div>
</main>
H
# The same with the buttons, where the question is settled.
sed -e 's/<div data-kit="answer"><\/div>/<p>You chose it.<\/p>/; s/<div data-kit="done"><\/div>/<div data-kit="gate"><\/div>/' "$WORK/article.html" >"$WORK/gate.html"
cat >"$WORK/try.html" <<'H'
<!doctype html><html lang="en"><head><title>Slots</title><style>button{padding:8px}</style></head><body class="slots">
<button id="take">Take the slot</button> <p id="said">Free</p><input id="name" aria-label="Name">
<a href="#end">To the end</a> <a href="#" id="tab" onclick="return false">Tab</a> <span id="more"></span>
<a href="#end" id="stops">Stops</a> <a href="#end" id="holds">Holds</a> <a href="#deep" id="in">In the list</a><div style="height:1500px"></div><p id="end">The end</p><div id="list" style="height:80px;overflow:auto"><div style="height:600px"></div><p id="deep">Deep</p></div><div style="height:900px"></div>
<script>
let n = 0;
document.getElementById('stops').addEventListener('click', (e) => e.stopPropagation());
document.getElementById('holds').addEventListener('click', (e) => { e.stopPropagation(); e.preventDefault(); });
document.getElementById('more').innerHTML = '<a id="out" href="http://x.test/out">Out</a>';
document.getElementById('take').addEventListener('click', () => { n += 1; document.getElementById('said').textContent = n > 1 ? 'Taken already' : 'Kept for you'; });
</script></body></html>
H
echo '<p>A list</p>' >"$WORK/other.html"
for n in data settled; do
  python3 -I - "$WORK/$n.json" "$n" <<'P'
import hashlib, json, sys
d = {"title": "Gate plan", "version": 1, "sections": [{"name": "Promises", "items": [
    {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
    {"id": "Q-1", "kind": "question", "text": "How long is a slot kept?", "options": "a) five minutes [my pick] | b) ten minutes"}]}],
    "press": {"gate": "design gate plan of shop, round 1", "note": "Note:", "promises": 1}}
if sys.argv[2] == "settled":
    d["sections"][0]["items"][1]["facts"] = [{"k": "answer", "value": "five minutes"}]
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(sys.argv[1], "w"), ensure_ascii=False)
P
done
python3 -I "$PAGE/article.py" "$WORK/article.html" "$WORK/data.json" --name slots --out "$WORK/out" >/dev/null
python3 -I "$PAGE/article.py" "$WORK/gate.html" "$WORK/settled.json" --name gate --out "$WORK/out" >/dev/null
node "$HERE/example.js" "$WORK/out/slots" "$WORK" "$WORK/out/gate"
