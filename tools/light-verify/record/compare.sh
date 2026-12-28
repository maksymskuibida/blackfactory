#!/usr/bin/env bash
# An article, the yes that was given on it, and the next one: what the kit marks by itself since that yes, read in a browser (compare.js).
# Needs node with Playwright. Usage: record/compare.sh [SCRATCH_DIR]     (the pictures of the page land there)
set -eu -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/../../../harness/claude/page/article.py
WORK=${1:-${VERIFY_SCRATCH:-$(mktemp -d)}}
mkdir -p "$WORK"
if ! node -e 'require("playwright")' 2>/dev/null; then
  echo "  note  no Playwright here: nothing was opened"
  echo "PASS 0 / FAIL 0 / NOT BUILT 1"
  exit 0
fi
cat >"$WORK/one.html" <<'H'
<title>A calendar that reminds people</title>
<style>
:root{--bg:#fbf8f3;--fg:#22201c}
@media (prefers-color-scheme:dark){:root{--bg:#171513;--fg:#ece7df}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:17px/1.6 Georgia,serif}
main{max-width:720px;margin:auto;padding:24px 16px 80px}
</style>
<main>
<h1>Nobody waits for a slot that is gone</h1>
<div data-kit="bar"></div>
<div data-kit="news"></div>
<section data-point="reminder"><h2>A visit is not forgotten</h2><p>People get a message one day before they come, and they can answer it.</p></section>
<section data-point="keep"><h2>A slot is kept while someone types</h2><p>We keep it for an hour. Nothing is shown while the time runs, and it ends without a word.</p></section>
<section data-point="both"><h2>Both ways</h2><p>The desk opens at eight and closes at noon on every working day of the week.</p></section>
<section data-point="same"><h2>One slot, one person</h2><p data-promise="P-1">The second one hears it at once.</p></section>
<section data-point="rests"><h2>What it rests on</h2><p>The rule of the house holds here.</p><div data-item="P-2"></div><p data-promise="P-3">And one more.</p></section>
<section data-point="rewritten"><h2>Old bookings</h2><p>They move to a list of their own after a year.</p></section>
<p data-point="drawing">A drawing of the desk: <svg width="20" height="20"><circle cx="10" cy="10" r="4"/></svg></p>
<details><summary>Deeper</summary><p data-point="deep">It takes a minute to load the whole year at the desk.</p></details>
<p data-point="export">The list can be saved as a file.</p>
<p data-point="colours" data-title="Colours of the desk">Each desk has a colour.</p>
<div data-kit="everything"></div>
</main>
H
# The next article. In "keep" the writer marked one of the two changes, and in "whole" all of a new point.
sed -e 's/a message one day before/a short message two days before/' \
  -e 's#for an hour. Nothing is shown while the time runs#for <del>an hour</del> <ins>ten minutes</ins>. A clock is shown while the time runs#' \
  -e 's/at eight and/at nine and/' \
  -e 's#<p>They move.*year\.</p>#<p>Nobody needs to look for anything: the search finds each visit by its name.</p>#' \
  -e 's/r="4"/r="8"/' -e 's/a minute to load/a second to load/' -e '/data-point="export"/d' -e '/data-point="colours"/d' \
  -e 's#<div data-kit="everything">#<p data-point="phone">The desk calls who has no phone.</p>\n<p data-point="whole"><ins>Text for the blind is there.</ins></p>\n&#' "$WORK/one.html" >"$WORK/two.html"
# The third keeps all of the second but one word, for a reader who has seen the second.
sed -e 's/at nine and closes at noon/at nine and closes at one/' "$WORK/two.html" >"$WORK/three.html"
# The fourth has no place for the news.
sed -e '/data-kit="news"/d' "$WORK/two.html" >"$WORK/four.html"
data() { # NUMBER [MANIFEST]
  python3 -I - "$WORK" "$@" <<'P'
import hashlib, json, shutil, sys
work, n, was = sys.argv[1], int(sys.argv[2]), (sys.argv[3:] or [None])[0]
later = n > 1 and '/pairs/' not in work
d = {"title": "Gate plan", "version": n, "sections": [{"name": "Promises", "items": [
    {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
    {"id": "P-2", "kind": "promise", "approve": True, "text": "A reminder goes out `two` days before the visit." if later else "A reminder goes out `one` day before the visit."},
    {"id": "P-3", "kind": "promise", "approve": True, "text": "The clock runs down on the screen." if later else "The clock stays on the screen."}]}],
    "press": {"gate": f"design gate plan of shop, round {n}", "note": "Note:", "promises": 3}}
if was:
    shutil.copy(was, f"{work}/approved-gate-plan.json")
    d["approved_page"] = {"file": "approved-gate-plan.json", "sha256": hashlib.sha256(open(was, "rb").read()).hexdigest()}
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(f"{work}/gate{n}.json", "w"), ensure_ascii=False)
P
}
data 1
python3 -I "$TOOL" "$WORK/one.html" "$WORK/gate1.json" --name visits --out "$WORK/v1" >"$WORK/said1.txt"
data 2 "$WORK/v1/visits/manifest.json"
data 3 "$WORK/v1/visits/manifest.json"
n=2
for page in two three four; do
  python3 -I "$TOOL" "$WORK/$page.html" "$WORK/gate$([ "$n" -eq 3 ] && echo 3 || echo 2).json" --name visits --out "$WORK/v$n" >"$WORK/said$n.txt"
  n=$((n + 1))
done
# Small articles, each beside the one of the yes: NAME, then what the point "x" held and what it holds now. The last sentence keeps most of the point as it was.
TAIL=' The desk is open on every working day of the week, and who comes late is still helped.'
pair() {
  for n in a b; do
    local body=$2
    [ "$n" = a ] || body=$3
    printf '<title>Small</title><h1>Small</h1><div data-kit="news"></div>\n%s\n<p data-point="rest" data-promise="P-1 P-2 P-3">The rest.</p><div data-kit="everything"></div>\n' "${body//TAIL/$TAIL}" >"$WORK/$1.$n.html"
  done
  mkdir -p "$WORK/pairs/$1"
  python3 -I "$TOOL" "$WORK/$1.a.html" "$WORK/gate1.json" --name "$1-a" --out "$WORK/pairs" >/dev/null
  WORK=$WORK/pairs/$1 data 2 "$WORK/pairs/$1-a/manifest.json"
  python3 -I "$TOOL" "$WORK/$1.b.html" "$WORK/pairs/$1/gate2.json" --name "$1-b" --out "$WORK/pairs" >"$WORK/pairs/$1/said.txt"
}
# After a yes that no article was recorded for, and after one whose manifest is lost.
for why in no_article lost; do
  python3 -I - "$WORK/gate1.json" "$WORK/$why.json" "$why" <<'P'
import hashlib, json, sys
d = json.load(open(sys.argv[1]))
d["press"] = {k: d["press"][k] for k in ("gate", "note", "promises")}
d["approved_page"] = {"none": sys.argv[3]}
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(sys.argv[2], "w"), ensure_ascii=False)
P
done
python3 -I "$TOOL" "$WORK/one.html" "$WORK/no_article.json" --name visits --out "$WORK/v5" >/dev/null
sed -e '/data-kit="news"/d' "$WORK/one.html" >"$WORK/six.html"
python3 -I "$TOOL" "$WORK/six.html" "$WORK/lost.json" --name visits --out "$WORK/v6" >/dev/null
pair hour '<p data-point="x">We keep it for an hour.TAIL</p>' '<p data-point="x">We keep it for <del>an hour</del> <ins>an evening</ins>.TAIL</p>'
pair eight '<p data-point="x">It opens at eight.TAIL</p>' '<p data-point="x">It opens <del>at eight</del> <ins>at nine</ins>.TAIL</p>'
pair was '<p data-point="x">We keep it for an hour.TAIL</p>' '<p data-point="x">We keep it for <span data-was="an hour">an evening</span>.TAIL</p>'
pair euros '<p data-point="x">It costs 5 euros a month and 9 euros a year.TAIL</p>' '<p data-point="x">It costs <del>5 euros a month and 9 euros a year</del> <ins>6 euros a month and 10 euros a year</ins>.TAIL</p>'
pair joined '<p data-point="x">It takes one hour.TAIL</p>' '<p data-point="x">It takes <del>one</del><ins>two</ins> hour<ins>s</ins>.TAIL</p>'
pair still '<p data-point="x">It opens at eight.TAIL</p>' '<p data-point="x">It opens <del>eight</del> <ins>at nine</ins>.TAIL</p>'
pair rewritten2 '<p data-point="x">Old bookings move to a list.</p>' '<p data-point="x"><del>Old bookings move to a list.</del> <ins>The search finds each visit by its name.</ins></p>'
pair struck '<p data-point="x">Old bookings move to a list.</p>' '<p data-point="x"><del>Old bookings move to a list.</del></p>'
pair minus '<p data-point="x">The rate is 5 now.TAIL</p>' '<p data-point="x">The rate is <ins>about</ins> -5 now.TAIL</p>'
pair desk '<div data-point="x"><p>One goes to the old desk first.TAIL</p><p>Later the old desk is closed.</p></div>' '<div data-point="x"><p>One goes to <del>the old desk</del> <ins>a new room</ins> first.TAIL</p><p>Later is closed.</p></div>'
pair leftover '<p data-point="x">We keep it for <del>an hour</del> <ins>ten minutes</ins>.TAIL</p>' '<p data-point="x">We keep it for <del>an hour</del> <ins>ten minutes</ins>.TAIL</p>'
pair leftover2 '<p data-point="x">We keep it for <span data-was="an hour">ten minutes</span>.TAIL</p>' '<p data-point="x">We keep it for <span data-was="an hour">ten minutes</span> at most.TAIL</p>'
pair around '<ins><p data-point="x">We keep it for ten minutes.TAIL</p></ins>' '<ins><p data-point="x">We keep it for two minutes.TAIL</p></ins>'
pair svg '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room one</text></svg>TAIL</p>' '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room two</text></svg>TAIL</p>'
pair svggone '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room one</text></svg>TAIL</p>' '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room</text></svg>TAIL</p>'
pair svgmid '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room one here</text></svg>TAIL</p>' '<p data-point="x">The room: <svg width="80" height="20"><text x="0" y="15">Room here</text></svg>TAIL</p>'
pair wordless '<figure data-point="x"><svg width="20" height="20"><circle r="4"/></svg></figure>' '<figure data-point="x"><svg width="20" height="20"><circle r="8"/></svg></figure><figure data-point="fresh-one"><svg width="20" height="20"><circle r="2"/></svg></figure>'
# An example to try in the point: another one with the same words, the same one beside other words, and one that opens a dialog by itself beside a fold.
echo '<button>Take the slot</button>' >"$WORK/old.example.html"
echo '<button>Keep the slot</button>' >"$WORK/new.example.html"
echo '<input id="n"><dialog id="d"><input></dialog><script>let keys = 0; addEventListener("keydown", () => { keys += 1; }); setTimeout(() => d.showModal(), 1200)</script>' >"$WORK/opens.example.html"
example() { echo "<div data-kit=\"example\" data-file=\"$1.example.html\" title=\"A slot\"></div>"; }
pair example "<div data-point=\"x\"><p>Try it.TAIL</p>$(example old)</div>" "<div data-point=\"x\"><p>Try it.TAIL</p>$(example new)</div>"
pair besideexample "<div data-point=\"x\"><p>It opens at eight.TAIL</p>$(example old)</div>" "<div data-point=\"x\"><p>It opens at nine.TAIL</p>$(example old)</div>"
pair foldexample "<div data-point=\"x\"><p>Old bookings move to a list.</p>$(example opens)</div>" "<div data-point=\"x\"><p>The search finds each visit by its name.</p>$(example opens)</div>"
node "$HERE/compare.js" "$WORK"
