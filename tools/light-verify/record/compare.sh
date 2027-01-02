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
import hashlib, json, os, shutil, sys
work, n, was = sys.argv[1], int(sys.argv[2]), (sys.argv[3:] or [None])[0]
later = n > 1 and '/pairs/' not in work
d = {"title": "Gate plan", "version": n, "sections": [{"name": "Promises", "items": [
    {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
    {"id": "P-2", "kind": "promise", "approve": True, "text": "A reminder goes out `two` days before the visit." if later else "A reminder goes out `one` day before the visit."},
    {"id": "P-3", "kind": "promise", "approve": True, "text": "The clock runs down on the screen." if later or (n > 1 and os.environ.get("CHANGED")) else "The clock stays on the screen."}]}],
    "fingerprints": {"P-3": "6789ab" if n > 1 else "012345"},
    "press": {"gate": f"design gate plan of shop, round {n}", "note": "Note:", "promises": 3}}
if n > 1 and os.environ.get("FIX"):
    d["sections"].append({"name": "Notes", "items": [{"id": "fix-P-3-0123456789ab", "kind": "fix", "text": "P-3 was edited.", "facts": [{"k": "was", "value": "- P-3 | promise | The clock stays on the screen.\n  why: Nobody waits."}, {"k": "now", "value": "- P-3 | promise | The clock runs down on the screen.\n  why: Nobody waits."}]}]})
if n > 1 and os.environ.get("GONE"):
    del d["sections"][0]["items"][2]
    d["sections"].insert(0, {"name": "Open list", "items": [{"id": "chg-P-3", "kind": "change", "text": "P-3 is gone since you last approved.", "facts": [{"k": "was", "label": "Approved text", "value": "The clock stays on the screen."}, {"k": "now", "value": "Removed."}]}]})
    d["removed"] = [{"id": "P-3", "item": "chg-P-3"}]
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
    local rest="P-1 P-2 P-3"
    [ "$n" = a ] || body=$3
    if [ "$n" = b ] && [ -n "${GONE:-}" ]; then rest="P-1 P-2"; fi
    printf '<title>Small</title><h1>Small</h1><div data-kit="news"></div>\n%s\n<p data-point="rest" data-promise="%s">The rest.</p><div data-kit="everything"></div>\n' "${body//TAIL/$TAIL}" "$rest" >"$WORK/$1.$n.html"
  done
  mkdir -p "$WORK/pairs/$1"
  python3 -I "$TOOL" "$WORK/$1.a.html" "$WORK/gate1.json" --name "$1-a" --out "$WORK/pairs" >/dev/null
  if [ -n "${OLD:-}" ]; then sed -i.orig -E 's/"cells": ?"[^"]*", ?//' "$WORK/pairs/$1-a/manifest.json"; fi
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
# The seventh is the second with another word in a point that the yes did not know.
sed -e 's/The desk calls who has no phone/The desk writes to who has no phone/' "$WORK/two.html" >"$WORK/seven.html"
python3 -I "$TOOL" "$WORK/seven.html" "$WORK/gate2.json" --name visits --out "$WORK/v7" >/dev/null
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
# A promise of the point that changed beside another sentence of it: as a change, as what the judge called a fix, and one that stayed.
CHANGED=P-3 pair bothways '<p data-point="x" data-promise="P-3">It opens at eight.TAIL</p>' '<p data-point="x" data-promise="P-3">It opens at nine.TAIL</p>'
CHANGED=P-3 FIX=1 pair bothfix '<p data-point="x" data-promise="P-3">It opens at eight.TAIL</p>' '<p data-point="x" data-promise="P-3">It opens at nine.TAIL</p>'
pair onlysentence '<p data-point="x" data-promise="P-3">It opens at eight.TAIL</p>' '<p data-point="x" data-promise="P-3">It opens at nine.TAIL</p>'
# A promise that is gone: its entry in the point that rested on it, beside another promise in a fold of that point, and in another point.
GONE=1 pair gone '<div data-point="x" data-promise="P-3"><p>There is a clock.TAIL</p></div>' '<div data-point="x"><p>There is no clock.TAIL</p><div data-item="chg-P-3"></div></div>'
GONE=1 pair gonefold '<div data-point="x" data-promise="P-2 P-3"><p>There is a clock.TAIL</p></div>' '<div data-point="x" data-promise="P-2"><p>There is a clock.TAIL</p><details><summary>What went</summary><div data-item="chg-P-3"></div></details></div>'
GONE=1 pair goneelse '<div data-point="x" data-promise="P-3"><p>There is a clock.TAIL</p></div>' '<div data-point="x"><p>There is a clock.TAIL</p></div><div data-point="list"><p>What went.</p><div data-item="chg-P-3"></div></div>'
# That entry where the style of the page hides it, in each of these ways, also in a fold.
for how in 'display:none' 'visibility:hidden' 'opacity:0' 'height:0;overflow:hidden' 'position:absolute;left:-9999px'; do
  GONE=1 pair "hidden-${how//[^a-z]/}" '<div data-point="x" data-promise="P-3"><p>There is a clock.TAIL</p></div>' "<style>.off{$how}</style><div data-point=\"x\"><p>There is no clock.TAIL</p><details><summary>More</summary><div class=\"off\"><div data-item=\"chg-P-3\"></div></div></details><div class=\"off\"><div data-item=\"chg-P-3\"></div></div></div>"
done
pair foldrewritten '<details><summary>More</summary><p data-point="x">Old bookings move to a list.</p></details>' '<details><summary>More</summary><p data-point="x">The search finds each visit by its name.</p></details>'
pair foldnew '<p>One.</p>' '<details><summary>More</summary><p data-point="x">The search finds each visit by its name.</p></details>'
pair foldsame '<details><summary>More</summary><p data-point="x">Old bookings move to a list.</p></details>' '<details><summary>More</summary><p data-point="x">Old bookings move to a list.</p></details>'
# Tables of two and of three columns: cells that changed, a row that came or went, words within a cell, and a changed sentence beside a table that stayed.
SCREEN='<tr><td>17</td><td>taken</td><td>free</td></tr><tr><td>18</td><td>taken now</td><td>yours</td></tr>'
NAMES='<tr><td>17</td><td>Anna K.</td><td>free</td></tr><tr><td>18</td><td>Cleo M.</td><td>yours</td></tr>'
LIST='<tr><th>Case</th><th>What happens</th></tr><tr><td>No phone</td><td>The desk calls them</td></tr>'
table() { echo "<div data-point=\"x\"><p>$1</p><table>$2</table><p>$3.TAIL</p></div>"; }
pair cells "$(table See: "$SCREEN" Press)" "$(table See: "$NAMES" Press)"
pair cells2 "$(table See: "$LIST" Press)" "$(table See: "${LIST//desk calls/clerk writes to}" Press)"
pair cells3 "$(table See: "$LIST" Press)" "$(table See: "${LIST//No phone/Nothing}" Press)"
pair rowcame "$(table See: "$LIST" Press)" "$(table See: "$LIST<tr><td>No mail</td><td>A letter goes out</td></tr>" Press)"
pair rowwent "$(table See: "$SCREEN" Press)" "$(table See: "${SCREEN%%</tr>*}</tr>" Press)"
pair alike "$(table See: "${LIST/<tr><td>/<tr><td>No mail</td><td>A letter goes out</td></tr><tr><td>}" Press)" "$(table See: "$LIST" Press)"
pair beside "$(table 'One day is shown.' "$SCREEN" Press)" "$(table 'One week is shown.' "$SCREEN" Press)"
pair after "$(table See: "$SCREEN" Press)" "$(table See: "$SCREEN" Touch)"
pair byhand "$(table See: "$SCREEN" Press)" "$(table See: "${SCREEN/<td>taken</<td data-was=\"taken\">Anna K.<}" Press)"
pair somebyhand "$(table See: "$SCREEN" Press)" "$(table See: "${NAMES/<td>Anna K.</<td data-was=\"taken\">Anna K.<}" Press)"
# The words of a last cell that stand in the text beside it too, and of a table that is gone as a whole: also where the earlier article did not say which words stood in a table.
SMALL='<tr><td>17</td><td>Press</td></tr>'
pair lastcell "$(table See: "$SMALL" 'Press a slot')" "$(table See: "${SMALL/Press/}" 'Press a slot')"
pair tablewent "$(table See: "$SMALL" 'Touch a slot')" '<div data-point="x"><p>See:</p><p>Touch a slot.TAIL</p></div>'
OLD=1 pair tablewentold "$(table See: "$SMALL" 'Touch a slot')" '<div data-point="x"><p>See:</p><p>Touch a slot.TAIL</p></div>'
pair textwent "$(table 'One day is shown.' "$SMALL" 'Touch a slot')" "$(table 'One is shown.' "$SMALL" 'Touch a slot')"
pair row "<table><tr data-point=\"x\"><td>No phone</td><td>The desk calls</td><td>at nine</td></tr></table>" "<table><tr data-point=\"x\"><td>No mail</td><td>The desk calls</td><td>at ten</td></tr></table>"
# An example to try in the point: another one with the same words, the same one beside other words, and one that opens a dialog by itself beside a fold.
echo '<button>Take the slot</button>' >"$WORK/old.example.html"
echo '<button>Keep the slot</button>' >"$WORK/new.example.html"
echo '<input id="n"><dialog id="d"><input></dialog><script>let keys = 0; addEventListener("keydown", () => { keys += 1; }); setTimeout(() => d.showModal(), 1200)</script>' >"$WORK/opens.example.html"
example() { echo "<div data-kit=\"example\" data-file=\"$1.example.html\" title=\"A slot\"></div>"; }
pair example "<div data-point=\"x\"><p>Try it.TAIL</p>$(example old)</div>" "<div data-point=\"x\"><p>Try it.TAIL</p>$(example new)</div>"
pair besideexample "<div data-point=\"x\"><p>It opens at eight.TAIL</p>$(example old)</div>" "<div data-point=\"x\"><p>It opens at nine.TAIL</p>$(example old)</div>"
pair foldexample "<div data-point=\"x\"><p>Old bookings move to a list.</p>$(example opens)</div>" "<div data-point=\"x\"><p>The search finds each visit by its name.</p>$(example opens)</div>"
# The sample of a finished work, whose article tells five decisions and links to the design, and the same one where the design has no article.
SAMPLE=$HERE/../../../crates/bf/tests/fixtures/final_article
mkdir -p "$WORK/final"
cp "$SAMPLE/desk.png" "$SAMPLE/article.html" "$WORK/final"
sed -e 's#data-design="[^"]*"#data-design="none"#' "$SAMPLE/article.html" >"$WORK/final/without.html"
python3 -I - "$SAMPLE" "$WORK/final/gate.json" <<'P'
import hashlib, json, sys
def promises(name):
    out = {}
    for line in open(f"{sys.argv[1]}/{name}", encoding="utf-8"):
        if line.startswith("- "):
            i, _, text = line[2:].strip().split(" | ", 2)
            out[i] = [text]
        elif line.startswith("  ") and out:
            out[i].append(line.strip())
    return out
was, now = promises("design.md"), promises("now.md")
edits = [{"id": i, "what": "edited" if i in was and i in now else "added" if i in now else "removed", "was_known": True, "was": was.get(i, []), "now": now.get(i, [])}
         for i in [*now, *(i for i in was if i not in now)] if was.get(i) != now.get(i)]
d = {"title": "The tool library", "version": 1, "sections": [
    {"name": "Open list", "items": [{"id": "D-1", "kind": "decision", "text": "The search shows the hours of the desk as 9 to 17."}]},
    {"name": "Promises", "items": [{"id": i, "kind": "promise", "approve": True, "text": l[0]} for i, l in now.items()]}],
    "final": {"form": "final/1", "lines": ["Nobody has looked at this content for security faults yet."], "edits": edits, "checks": [], "promises": [{"id": i, "result": "pass", "seen": "It held.", "steps": ""} for i in now]},
    "press": {"gate": "final gate done of library, round 1", "note": "Note:", "promises": len(now)}}
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(sys.argv[2], "w"), ensure_ascii=False)
P
for page in article without; do
  python3 -I "$TOOL" "$WORK/final/$page.html" "$WORK/final/gate.json" --name "$page" --out "$WORK/final" >"$WORK/final/$page.txt"
done
node "$HERE/compare.js" "$WORK"
