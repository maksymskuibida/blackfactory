#!/usr/bin/env bash
# The same three questions on a question page and in an article, and a browser answers them (answers.js).
# Needs node with Playwright. Usage: record/answers.sh [SCRATCH_DIR]     (the pictures of the article land there)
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
cat >"$WORK/questions.md" <<'M'
# Open questions
page: questions

## The slots
- 1 | question | How long is a slot kept?
  advice: Five minutes.
  reason: It is enough to type a name.
  option: five minutes [advised]
  option: ten minutes, or | typed: more
- 2 | question | Who may open the calendar?
  advice: The desk.
  reason: It asks for it.
  options: the desk [advised] | all
- 3 | question | What is the part called?
  free-form: yes
M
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
<div data-kit="bar"></div>
<section data-point="keep"><h2>Nobody loses a slot while typing</h2><p data-promise="P-1">Whoever starts first has it for a while.</p>
<div data-question="Q-1"><p>A short time frees a slot that nobody takes. A long one lets a slow writer finish.</p><div data-kit="answer"></div></div></section>
<section data-part="Who sees the calendar of the shop"><div data-point="open"><h2>Who sees it</h2><div data-question="Q-2" data-kit="answer"></div></div></section>
<section data-point="name"><h2>What it is called</h2><div data-question="Q-3" data-kit="answer"></div></section>
<section data-point="later"><h2>Asked in the chat</h2><p data-question="Q-4">Whether the old bookings move.</p></section>
<div data-kit="done"></div>
<div data-kit="everything"></div>
</main>
H
for v in 1 2; do
  python3 -I - "$v" "$WORK/data$v.json" <<'P'
import hashlib, json, sys
v = int(sys.argv[1])
late = 'ten minutes, or | typed: more' if v == 1 else 'an hour'
d = {"title": "Gate plan", "version": v, "sections": [{"name": "Promises", "items": [
    {"id": "P-1", "kind": "promise", "approve": True, "text": "Two people cannot book the same slot."},
    {"id": "Q-1", "kind": "question", "text": "How long is a slot kept? <img src=x onerror=window.pwned=1>", "options": [{"key": "a", "text": "five minutes", "pick": True}, {"key": "b", "text": late}]},
    {"id": "Q-2", "kind": "question", "text": "Who may open the calendar?", "options": "a) the desk [my pick] | b) all"},
    {"id": "Q-3", "kind": "question", "text": "What is the part called?"},
    {"id": "Q-4", "kind": "question", "text": "Do the old bookings move?"}]}],
    "press": {"gate": f"design gate plan of shop, round {v}", "note": "Note:", "promises": 1}}
c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
for w in ("approve", "reject"):
    d["press"][w] = f"I {w} the {d['press']['gate']}, content {c}."
d["press"]["content"] = c
json.dump(d, open(sys.argv[2], "w"), ensure_ascii=False)
P
  python3 -I "$PAGE/article.py" "$WORK/article.html" "$WORK/data$v.json" --name slots --out "$WORK/a$v" >/dev/null
done
python3 -I "$PAGE/build.py" "$WORK/questions.md" --name slots --out "$WORK/q" >/dev/null
code=0
node "$HERE/answers.js" question "$WORK/q/slots" "$WORK" >"$WORK/question.txt" 2>&1 &
first=$!
node "$HERE/answers.js" article "$WORK/a1/slots" "$WORK" "$WORK/a2/slots" >"$WORK/article.txt" 2>&1 || code=1
wait "$first" || code=1
sed '/^PASS /d' "$WORK/question.txt" "$WORK/article.txt"
good=$(cat "$WORK/question.txt" "$WORK/article.txt" | grep -c '^  ok' || true)
wrong=$(cat "$WORK/question.txt" "$WORK/article.txt" | grep -c '^  FAIL' || true)
if [ "$code" -ne 0 ] && [ "$wrong" -eq 0 ]; then echo "  FAIL  the check did not run to its end"; wrong=1; fi
echo "PASS $good / FAIL $wrong / NOT BUILT 0"
exit "$code"
