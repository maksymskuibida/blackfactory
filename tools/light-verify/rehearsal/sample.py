#!/usr/bin/env python3
"""Make the cards a reader agent compares: the "not carried" lines and a seeded sample of promises.

    python3 -I sample.py OLD_FACTORY_DIR INTENT NEW_RECORDS_DIR OUT_DIR [-n N] [--seed S] [--ledger FILE]

For every line of the section "Not carried" and for N promises picked at random (default 25, seeded, so the pick
can be repeated) it writes one markdown card under OUT_DIR: the new text, then the old approved text of each of
its sources, as the old log holds it. Every promise marked `from: new` gets a card too (nothing to compare, the
reader judges whether it is really new). It also writes `index.md` (what was picked and why) and `OLD-TITLES.md`
(every approved id with its kind and title, for looking up). It reads only; it writes only under OUT_DIR.
"""

import importlib.util
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("oldlog", os.path.join(HERE, "oldlog.py"))
ol = importlib.util.module_from_spec(_spec)
sys.modules["oldlog"] = ol
_spec.loader.exec_module(ol)

SKIP_FIELDS = ("h", "id")


def safe(name):
    return "".join(c if c.isalnum() or c in "-._" else "_" for c in name)


def rec_lines(rec):
    out = []
    first = ["kind", "title", "text", "chosen", "rejected"]
    order = [k for k in first if k in rec] + sorted(k for k in rec if k not in first)
    for key in order:
        if key in SKIP_FIELDS:
            continue
        val = rec[key]
        if isinstance(val, (list, dict)):
            val = ", ".join(str(v) for v in val) if isinstance(val, list) else str(val)
        val = str(val)
        if "\n" in val or len(val) > 160:
            out.append("**%s:**\n\n%s\n" % (key, "\n".join("> " + ln for ln in val.split("\n"))))
        else:
            out.append("**%s:** %s\n" % (key, val))
    return out


def old_text(f, ident):
    """The old approved text of one id, or the nearest thing the log holds for it (a Q answer, a rule, a finding)."""
    L = []
    a = f["approved"].get(ident) or f["dropped"].get(ident)
    if a:
        L.append("Approved by %s at %s (event %s)." % (a["src"], a["at"], a["seq"]))
        if a.get("dropped_by"):
            L.append("This id was later dropped by the approved round %s." % a["dropped_by"])
        if a["quote"]:
            L.append("The human's words at the approval: \u201c%s\u201d" % a["quote"])
        L.append("")
        L += rec_lines(a["rec"]) if a["rec"] else ["(The log keeps only the hash of this item, not its text.)"]
        L.append("")
    qs = [x for x in f["answers"] if x["question"] == ident]
    for x in qs:
        L.append("Answered at %s. The human's words (turn %s):\n" % (x["at"], x["turn"]))
        L.append("\n".join("> " + ln for ln in (x["words"] or "(not in the log)").split("\n")) + "\n")
    for r in f["rules"]["accepted"] + f["rules"]["declined"]:
        if r["id"] == ident:
            verdict = "accepted" if r in f["rules"]["accepted"] else "declined"
            L.append("Rule %s, %s at %s. Text of the rule:\n\n> %s\n\nThe human's words: \u201c%s\u201d\n" % (ident, verdict, r["at"], r["text"], r["quote"] or r["message"]))
    for r in f["findings"]:
        if r["id"] == ident:
            L.append("Human finding %s, state %s. The human's words:\n\n> %s\n" % (ident, r["state"], "\n> ".join(w for w in r["words"] if w)))
    if not L:
        L.append("NOT FOUND: the old log holds no approved text, answer, rule or finding under this id.\n")
    return L


def promise_card(f, it, ids, new):
    L = ["# Card for promise %s\n" % it.id,
         "Read READER-BRIEF.md first. Judge only what is written here and what you read yourself in the old log.\n",
         "## The promise (new text)\n",
         "- id: %s" % it.id, "- kind: %s" % it.kind, "- section: %s / %s" % (it.section, it.group or "-"),
         "- file: %s line %d\n" % (os.path.basename(it.file), it.line),
         "**Sentence:** %s\n" % it.sentence]
    for n, t in it.parts:
        L.append("**%s:** %s\n" % (n or "(text)", t))
    if new:
        L.append("## Sources\n\nThis promise says `from: new`. It has no old text to compare. Look in OLD-TITLES.md and the old texts: is it really new, and does it invent no more than it says?\n")
    for sid in sorted(ids, key=ol._num):
        L.append("## Source %s (old, as approved)\n" % sid)
        L += old_text(f, sid)
    return "\n".join(L) + "\n"


def nc_card(f, it, ids, reason):
    L = ["# Card for the Not carried line %s\n" % it.id,
         "Read READER-BRIEF.md first.\n",
         "## The migrator's reason (new text)\n",
         "- id: %s" % it.id, "- file: %s line %d\n" % (os.path.basename(it.file), it.line),
         "**Reason:** %s\n" % reason]
    for sid in sorted(ids, key=ol._num):
        L.append("## Old item %s (as approved)\n" % sid)
        L += old_text(f, sid)
    return "\n".join(L) + "\n"


def finding_card(f, r, pages):
    L = ["# Card for the human finding %s\n" % r["id"],
         "Read READER-BRIEF.md first. The state below was worked out by a tool from the events of the old log: "
         "open unless a later event resolved or settled it, or a fix that names it was done. Check it against the events yourself.\n",
         "## The old log\n",
         "- derived state: **%s**" % r["state"],
         "- raised at %s (event %s), in checkpoint %s, round %d, number %d" % (r["at"], r["seq"], r["ck"], r["round"], r["index"]),
         "- severity: %s; asked for as a fix: %s\n" % (r["severity"], "yes" if r["fix"] else "no"),
         "**The human's words:**\n"]
    L += ["> " + w.replace("\n", "\n> ") for w in r["words"] if w]
    L += ["", "**Events that touch it, in order:**\n"] + ["- event %s %s: %s" % t for t in r["trail"]]
    L += ["", "## What the new records say about it\n"]
    bare = "r%d.%d" % (r["round"], r["index"])
    hits = []
    for page in pages:
        for it in page.items:
            text = it.id + " " + it.text()
            if r["id"] in text or bare in text.replace(":", " ").split() or any(w and w.strip()[:40] in text for w in r["words"][:1]):
                hits.append(it)
    if not hits:
        L.append("Nothing in the new records names this finding or quotes it.\n")
    for it in hits:
        L.append("- %s line %d, %s / %s: %s %s" % (os.path.basename(it.file), it.line, it.section, it.group or "-", it.id, it.sentence))
        for n, t in it.parts:
            L.append("    %s: %s" % (n or "(text)", t))
    return "\n".join(L) + "\n"


def main(argv):
    args, n, seed, ledger = [], 25, 1, None
    it = iter(argv)
    for a in it:
        if a == "-n":
            n = int(next(it))
        elif a == "--seed":
            seed = int(next(it))
        elif a == "--ledger":
            ledger = next(it)
        elif a in ("-h", "--help"):
            print(__doc__)
            return 0
        else:
            args.append(a)
    if len(args) != 4:
        sys.stderr.write("usage: sample.py OLD_FACTORY_DIR INTENT NEW_RECORDS_DIR OUT_DIR [-n N] [--seed S] [--ledger FILE]\n")
        return 2
    factory, intent, rec, out = args
    try:
        f = ol.facts(factory, intent)
    except ol.Fail as exc:
        sys.stderr.write("sample: %s\n" % exc)
        return 2
    if not os.path.isdir(rec):
        sys.stderr.write("sample: %s is not a directory\n" % rec)
        return 2
    if ledger is None:
        cand = os.path.join(os.path.dirname(os.path.abspath(rec)), "ledger.md")
        ledger = cand if os.path.isfile(cand) else None
    pages, led, _corpus, faults = ol.read_new(rec, [ledger] if ledger else [])
    if faults:
        sys.stderr.write("sample: records do not parse: %s\n" % faults[0])
        return 2
    promises, not_carried = [], []
    for page in pages + led:
        for item in page.items:
            if item.kind.lower() == "promise" or item in page.promises():
                promises.append(item)
            elif ol.NOT_CARRIED_SECTION.search(item.section + " " + item.group):
                not_carried.append(item)
    if os.path.exists(out) and os.listdir(out):
        sys.stderr.write("sample: %s exists and is not empty\n" % out)
        return 2
    os.makedirs(out, exist_ok=True)
    written = []

    def put(name, text):
        with open(os.path.join(out, name), "w", encoding="utf-8") as fh:
            fh.write(text)
        written.append(name)

    for item in not_carried:
        ids = set()
        if ol.ID_RE.fullmatch(item.id):
            ids.add(item.id)
        ids |= ol.expand_ids(" ".join(item.part(ol.SOURCE_PART)))
        put("NC-%s.md" % safe(item.id), nc_card(f, item, ids, item.sentence))
    with_src, marked_new = [], []
    for item in promises:
        text = " ".join(item.part(ol.SOURCE_PART))
        ids = ol.expand_ids(text)
        if not ids and text.strip().lower().startswith(ol.SOURCE_NEW_WORD):
            marked_new.append((item, ids))
        else:
            with_src.append((item, ids))
    rnd = random.Random(seed)
    pick = rnd.sample(sorted(with_src, key=lambda x: x[0].id), min(n, len(with_src)))
    for item, ids in sorted(pick, key=lambda x: x[0].id):
        put("P-%s.md" % safe(item.id), promise_card(f, item, ids, False))
    for item, ids in marked_new:
        put("P-%s.md" % safe(item.id), promise_card(f, item, ids, True))
    for r in f["findings"]:
        put("F-%s.md" % safe(r["id"].replace(":", "-")), finding_card(f, r, pages + led))
    titles = ["# Every approved id of the old run\n", "| id | kind | title |", "|---|---|---|"]
    for i in sorted(f["approved"], key=ol._num):
        a = f["approved"][i]
        titles.append("| %s | %s | %s |" % (i, a["kind"], (a["title"] or "").replace("|", "/").replace("\n", " ")[:140]))
    put("OLD-TITLES.md", "\n".join(titles) + "\n")
    h = f.get("head") or {}
    idx = ["# Cards of this sample\n",
           "- old run: %s, log head seq %s, hash %s" % (f["intent"], h.get("seq"), h.get("hash")),
           "- seed %d, N %d" % (seed, n),
           "- promises in the new records: %d (with sources %d, marked new %d); picked %d" % (len(promises), len(with_src), len(marked_new), len(pick)),
           "- lines of Not carried: %d (all have a card)" % len(not_carried),
           "- human findings of the old run: %d (all have a card, with the state a tool worked out)\n" % len(f["findings"])]
    idx.append("## Cards\n")
    for name in sorted(written):
        if name not in ("OLD-TITLES.md",):
            idx.append("- %s" % name)
    put("index.md", "\n".join(idx) + "\n")
    print("wrote %d cards and 2 lists under %s (promises picked %d of %d with sources, %d marked new, %d not carried)" % (
        len(written) - 2, out, len(pick), len(with_src), len(marked_new), len(not_carried)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
