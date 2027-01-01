#!/usr/bin/env bash
# Two versions of an article are built with the kit, and a browser reads them: marks, notes, what changed, the exact words.
# Needs node with Playwright. Usage: record/article.sh [SCRATCH_DIR]     (the pictures of the page land there)
set -eu -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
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
:root{--bg:#fbf8f3;--fg:#22201c;--mut:#5d574d}
@media (prefers-color-scheme:dark){:root{--bg:#171513;--fg:#ece7df;--mut:#b3aa9c}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:17px/1.6 Georgia,serif}
main{max-width:720px;margin:auto;padding:24px 16px 80px}
h1{font-size:34px;line-height:1.2}h2{margin-top:48px}
table{border-collapse:collapse;width:100%}td,th{border-bottom:1px solid;padding:8px;text-align:left}
</style>
<main>
<h1>Nobody waits for a slot that is gone</h1>
<div data-kit="bar" data-unread-only></div>
<div data-kit="news"></div>
<section data-part="Booking" id="booking"><h2>Two people cannot take one slot</h2>
<div data-point="double-booking"><h3>The second one hears it at once</h3>
<p data-promise="P-1">When two people press at the same moment, one gets the slot, and P-1 holds that.</p>
<details><summary>The time in between</summary><p>For <span data-was="an hour">a minute</span> both see it as free.</p></details></div>
<section data-point="keep"><h3>A slot is kept while someone types</h3>
<p>We keep it for a while. <ins>The screen counts down.</ins> <del>Nothing is shown.</del></p>
<div data-question="Q-3" data-item="Q-3"></div></section></section>
<section data-part="Reminders" id="reminders-part"><h2>A visit is not forgotten</h2>
<p data-point="reminders" data-promise="P-2">People get a message one day before they come, and they can answer it.</p>
<table><tr><th>Case</th><th>What happens</th></tr><tr data-point="no-phone"><td>No phone</td><td>The desk calls</td></tr></table>
<div data-point="old" data-only-read><p>Old bookings stay.</p><div data-item="D-4"></div></div></section>
<div data-point="ties"><h3>What this rests on</h3><p data-promise="P-1">It holds.</p><div data-item="D-5"></div>
<details><summary>Deeper</summary><p><button data-promise="P-2">Show the words</button></p></details></div>
<p data-point="drawing">A drawing: <svg width="20" height="20"><circle cx="10" cy="10" r="4"/></svg></p>
<section data-part="Desk"><h2 id="desk">The desk sees it too</h2><div data-point="desk"><p>One screen.</p><div data-item="D-5 Q-4"></div></div>
<p data-question="Q-4">Who may open it?</p></section>
<p>See <a href="#desk">the desk</a>. Back to <a href="#double-booking">double booking</a>.</p>
<div data-kit="everything"></div>
</main>
H
# The second version: a changed sentence, a changed promise, one point gone and one new.
sed -e 's/People get a message one day before they come/People get a short message two days before they come/' \
  -e '/data-point="ties"/s/P-1/P-1 Q-4/; /data-point="ties"/s/D-5/D-4/; s/r="4"/r="8"/' \
  -e '/data-point="old"/s/data-point="old" data-only-read><p>Old bookings stay/data-point="history" data-only-read><p>Old bookings stay for good/' "$WORK/one.html" >"$WORK/two.html"
for v in 1 2; do
  python3 -I - "$v" "$WORK/gate$v.json" <<'P'
import json,hashlib,sys
v=int(sys.argv[1]); 
P2="A reminder goes out one day before the visit." if v==1 else "A reminder goes out two days before the visit."
d={"title":"Gate plan","version":v,"intro":"The design gate plan of the salon calendar.","gate":"Do you approve this plan?",
"sections":[{"name":"Open list","note":"A yes closes these.","items":[{"id":"D-4","kind":"decision","text":"Old bookings stay readable.","facts":[{"k":"why","label":"Why","value":"<img src=x onerror=window.pwned=1>"},{"k":"who","label":"Who","value":"agent a of session 1234"}]}]},
{"name":"More","items":[{"id":"D-5","kind":"decision","text":"The desk sees a day at once." if v==1 else "The desk sees a week at once."},{"id":"Q-4","kind":"question","text":"Who may open it?","options":"a) the desk | b) all"}]},
{"name":"Promises","groups":[{"id":"J-1","name":"Bookings","items":[{"id":"P-1","kind":"promise","approve":True,"text":"Two people cannot book the same slot.","more":"The second gets a message </script><script>window.pwned=1</script>."},
{"id":"P-2","kind":"promise","approve":True,"text":P2},{"id":"Q-3","kind":"question","text":"How long is a slot kept?","options":"a) five minutes [my pick] | b) ten minutes"}]}]}],
"glossary":{"contract":"glossary/1","ids":{"P-1":{"kind":"promise","label":"Promise","title":"No double booking"},"D-4":{"kind":"decision","label":"Decision","title":"Old bookings"}}}}
d["press"]={"gate":f"design gate plan of shop, round {v}","note":"Note:","promises":2}
c=hashlib.sha256(json.dumps(d,ensure_ascii=False,separators=(',',':')).encode()).hexdigest()[:8]
for w in("approve","reject"): d["press"][w]=f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"]=c
json.dump(d,open(sys.argv[2],"w"),ensure_ascii=False)
P
done
python3 -I "$HERE/../../../harness/claude/page/article.py" "$WORK/one.html" "$WORK/gate1.json" --name visits --out "$WORK/v1" >/dev/null
python3 -I "$HERE/../../../harness/claude/page/article.py" "$WORK/two.html" "$WORK/gate2.json" --name visits --out "$WORK/v2" >/dev/null
node "$HERE/article.js" "$WORK/v1/visits" "$WORK/v2/visits" "$WORK"
