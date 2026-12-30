#!/usr/bin/env bash
# What leaves an article and a gate page once it is read, what never does, and how the reader gets it back, in a browser (unread.js), on a phone and wide.
# Needs node with Playwright. Usage: record/unread.sh [SCRATCH_DIR]     (the pictures of the pages land there)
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
cat >"$WORK/bar.html" <<'H'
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
<div data-kit="bar"></div>
<section data-part="Booking" id="booking"><h2>Booking</h2>
<div data-point="keep"><h3>Nobody loses a slot while typing</h3><p data-promise="P-1">Whoever starts first has it for a while.</p><p data-question="Q-1">You chose how long.</p></div>
<div data-point="desk"><h3>The desk sees the whole day on one screen, with every slot and who has it</h3><p>One screen.</p></div></section>
<section data-point="rule"><h2>A rule for later</h2><p>It waits for a word of its own.</p><div data-item="RP-1"></div></section>
<p data-point="kept">Old bookings stay. <span data-item="D-4"></span></p>
<section data-part="Loose" id="loose"><h2>Beside a point</h2><p data-point="only">The only one.</p><div data-item="RP-1"></div></section>
<section data-part="Words" id="words"><h2>Words beside a point</h2><p data-point="only2">The only one here.</p><div><p>A yes closes the list.</p></div></section>
<section data-part="Bare" id="bare"><h2>Nothing beside it</h2><div><p data-point="only3">The last one.</p></div></section>
<p>See <a href="#desk">the desk</a>.</p>
<section data-point="covers"><h2>What a yes covers</h2><p>One promise.</p><div data-kit="everything"></div><div data-kit="gate"></div></section>
</main>
H
# The same without a bar, and with the default turned off.
sed -e '/data-kit="bar"/d' "$WORK/bar.html" >"$WORK/plain.html"
sed -e 's/data-kit="bar"/& data-unread-only="off"/' "$WORK/bar.html" >"$WORK/off.html"
# A contradiction of a moved run, that a yes takes with its proposal.
cat >"$WORK/moved.html" <<'H'
<title>Moved</title>
<main><h1>Moved</h1><div data-kit="bar"></div>
<section data-point="pair"><h2>Two texts differ</h2><p data-question="W-1">Each says another hour.</p></section>
<section data-part="Beside" id="beside"><h2>Beside a point</h2><p data-point="near">Near it.</p><p data-question="W-1">Look at this one.</p></section>
<section data-part="Settled" id="settled"><h2>Settled</h2><p data-point="near2">Near that.</p><p data-question="Q-1">You chose it.</p></section>
<section data-point="told"><h2>Told</h2><p data-promise="P-1">Whoever starts first has it.</p><p data-question="Q-1">You chose.</p></section>
<div data-kit="everything"></div><div data-kit="gate"></div></main>
H
# Without a gate: a question that is answered here, and one that is only shown.
cat >"$WORK/asks.html" <<'H'
<title>How a slot is kept</title>
<main><h1>How a slot is kept</h1><div data-kit="bar"></div>
<section data-point="ask"><h2>How long</h2><div data-question="Q-1" data-kit="answer"></div></section>
<section data-point="shown"><h2>The other</h2><div data-item="Q-2"></div></section>
<section data-point="told"><h2>Told</h2><p data-promise="P-1">Whoever starts first has it.</p></section>
<div data-kit="everything"></div></main>
H
python3 -I - "$WORK" <<'P'
import hashlib, json, sys
def data(answer, more=(), name="design gate plan of shop, round 1"):
    d = {"title": "Gate plan", "version": 1, "gate": "Do you approve this plan?", "sections": [
        {"name": "Open list", "note": "A yes closes these, but not RP-1.", "items": [
            {"id": "D-4", "kind": "decision", "text": "Old bookings stay readable."},
            {"id": "RP-1", "kind": "rule", "text": "Every list has an end.", "facts": [{"k": "waits", "value": "you"}]}]},
        {"name": "Promises", "items": [
            {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
            {"id": "Q-1", "kind": "question", "text": "How long is a slot kept?", "options": "a) five minutes [my pick] | b) ten minutes", **answer}, *more]},
        {"name": "Notes", "items": [{"id": "N-1", "kind": "note", "text": "One screen."}, {"id": "N-2", "kind": "note", "text": "One list."}]}],
        "press": {"gate": name, "note": "Note:", "promises": 1}}
    c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
    for w in ("approve", "reject"):
        d["press"][w] = f"I {w} the {name}, content {c}."
    d["press"]["content"] = c
    return d
settled = {"facts": [{"k": "answer", "value": "five minutes"}]}
moved = data(settled)
moved["sections"].insert(0, {"name": "Contradictions", "note": "A yes to this gate takes the proposals.", "items": [{"id": "W-1", "kind": "contradiction", "text": "D-1 and D-2: the hour. Proposed: D-2 holds."}]})
moved["press"] = {k: moved["press"][k] for k in ("gate", "note", "promises")}
c = hashlib.sha256(json.dumps(moved, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
moved["press"].update({w: f"I {w} the {moved['press']['gate']}, content {c}." for w in ("approve", "reject")}, content=c)
for name, d in {"moved": moved, "gate": data(settled), "open": data({}), "asks": data({}, [{"id": "Q-2", "kind": "question", "text": "Who may open it?", "options": "a) the desk | b) all"}])}.items():
    with open(f"{sys.argv[1]}/{name}.json", "w") as f:
        json.dump(d, f, ensure_ascii=False)
P
for n in bar plain off asks moved; do
  python3 -I "$PAGE/article.py" "$WORK/$n.html" "$WORK/$(case $n in asks | moved) echo "$n" ;; *) echo gate ;; esac).json" --name "$n" --out "$WORK/out" >/dev/null
done
for n in gate open moved; do python3 -I "$PAGE/build.py" "$WORK/$n.json" --name "own-$n" --out "$WORK/out" >"$WORK/said-$n.txt"; done
node "$HERE/unread.js" "$WORK"
