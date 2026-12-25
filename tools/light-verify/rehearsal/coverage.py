#!/usr/bin/env python3
"""Check a migration of an old run against the old run's own log.

    python3 -I coverage.py OLD_FACTORY_DIR INTENT NEW_RECORDS_DIR [--ledger FILE] [--json]

It reads the old log of INTENT (`name`, `space/name`, or `first` for the flat first intent), works out the facts
a migration must keep, reads the new records (every *.md under NEW_RECORDS_DIR, and the ledger), and lists every
gap. It writes nothing and shares no code with the engine or with the migrator. Exit 0 when there is no gap,
1 when there is at least one, 2 when it cannot read its input.

What the new records must show (the exact names are constants at the top of oldlog.py):
  * every approved id that carries meaning is named by a promise, in the brackets behind its lines (`[R-12 1-2]`)
    or in its part `from:`, or stands as a line of the section "Not carried" (item id = the old id, the sentence says
    why). A background text (idea, markets, legal) may be kept by the brackets of any other item;
  * a promise that names no old id is a gap, unless it says `from: new`;
  * every id named as a source exists in the old log, and was approved (or is an answered question, a rule or a
    human finding);
  * every answer of the human, every rule accepted or declined and every human finding still open appears, by id
    or by QUOTE_WORDS words in a row of the human's own words;
  * the ledger lists units and checkpoints as built, in flight and left, and they agree with the old log;
  * the plan machinery counts (units, checks, checkpoints, hand-overs) are stated somewhere in the records.
"""

import importlib.util
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("oldlog", os.path.join(HERE, "oldlog.py"))
ol = importlib.util.module_from_spec(_spec)
sys.modules["oldlog"] = ol
_spec.loader.exec_module(ol)

# parts of a ledger item that may list unit or checkpoint ids (besides its id and its sentence)


def clip(text, n=110):
    text = " ".join((text or "").split())
    return text if len(text) <= n else text[: n - 1] + "\u2026"


class Gaps(object):
    def __init__(self):
        self.items = []

    def add(self, kind, ident, detail):
        self.items.append({"kind": kind, "id": ident, "detail": detail})

    def count(self, kind):
        return sum(1 for g in self.items if g["kind"] == kind)


def check(factory, intent, records_dir, ledger_file=None):
    f = ol.facts(factory, intent)
    if ledger_file is None:
        cand = os.path.join(os.path.dirname(os.path.abspath(records_dir)), "ledger.md")
        ledger_file = cand if os.path.isfile(cand) else None
    pages, led_pages, corpus, faults = ol.read_new(records_dir, [ledger_file] if ledger_file else [])
    gaps = Gaps()
    for fault in faults:
        gaps.add("records-do-not-parse", os.path.basename(fault.file), "line %d: %s" % (fault.line, fault.why))
    gram = ol.ngrams(ol.words_of(corpus))

    approved = f["approved"]
    meaning = {i for i, a in approved.items() if ol.kind_class(a["kind"]) in ("meaning", "unknown")}
    machinery = {i for i, a in approved.items() if ol.kind_class(a["kind"]) == "machinery"}

    # ---- promises and their sources ----
    promises, seen = [], {}
    for page in pages + led_pages:
        for it in page.promises():
            if it.id in seen:
                gaps.add("duplicate-promise-id", it.id, "%s line %d and %s line %d" % (os.path.basename(seen[it.id].file), seen[it.id].line, os.path.basename(it.file), it.line))
                continue
            seen[it.id] = it
            promises.append(it)
    answered_q = {a["question"] for a in f["answers"]}
    rule_ids = {r["id"] for r in f["rules"]["accepted"] + f["rules"]["declined"]} | set(f["rules"]["proposed"])
    finding_ids = {r["id"] for r in f["findings"]}
    # What the human picked between two old texts that contradict each other has an id of the new records.
    picked = {it.id for page in pages + led_pages for it in page.items if it.kind.lower() == "contradiction"}
    covered, new_marked = set(), 0
    for it in promises:
        ids, new = ol.source_ids(it)
        if not ids and not new:
            gaps.add("promise-without-source", it.id, "%s line %d: no old id in brackets or in a `%s:` part, and not marked `%s: %s`: %s" % (os.path.basename(it.file), it.line, ol.SOURCE_PART, ol.SOURCE_PART, ol.SOURCE_NEW_WORD, clip(it.sentence, 70)))
        if new:
            new_marked += 1
        for sid in sorted(ids - picked):
            if sid not in f["log_ids"] and sid not in finding_ids and sid not in rule_ids:
                gaps.add("source-invented", sid, "promise %s names a source that is nowhere in the old log" % it.id)
            elif sid not in approved and sid not in answered_q and sid not in rule_ids and sid not in finding_ids:
                gaps.add("source-never-approved", sid, "promise %s names a source the human never approved" % it.id)
            else:
                covered.add(sid)

    # ---- background texts, which any item may keep ----
    background = {i for i, a in approved.items() if a["kind"] in ol.BACKGROUND_KINDS}
    for page in pages + led_pages:
        for it in page.items:
            if not ol.NOT_CARRIED_SECTION.search(it.section + " " + it.group):
                covered |= ol.unit_ids(it) & background

    # ---- the section "Not carried" ----
    not_carried = {}
    for page in pages + led_pages:
        for it in page.items:
            if it.kind.lower() == "promise" or not ol.NOT_CARRIED_SECTION.search(it.section + " " + it.group):
                continue
            ids = set()
            if ol.ID_RE.fullmatch(it.id):
                ids.add(it.id)
            ids |= ol.expand_ids(" ".join(it.part(ol.SOURCE_PART)))
            if not ids:
                gaps.add("not-carried-names-no-id", it.id, "%s line %d: a line of Not carried must carry an old id as its id" % (os.path.basename(it.file), it.line))
            if len(ol.words_of(it.sentence)) < 3:
                gaps.add("not-carried-no-reason", it.id, "%s line %d: the sentence does not say why" % (os.path.basename(it.file), it.line))
            for i in sorted(ids):
                if i not in approved and i not in f["log_ids"]:
                    gaps.add("not-carried-unknown-id", i, "%s line %d: not in the old log" % (os.path.basename(it.file), it.line))
                not_carried[i] = it.sentence
    if not promises and not not_carried:
        gaps.add("no-promises", "-", "the new records hold no promise and no Not carried line")

    # ---- every approved id of a meaning kind ----
    for i in sorted(meaning, key=ol._num):
        if i not in covered and i not in not_carried:
            a = approved[i]
            gaps.add("approved-id-uncovered", i, "%s: %s (approved %s)" % (a["kind"], clip(a["title"], 80), a["at"]))

    # ---- the human's answers ----
    answers_open = 0
    for a in f["answers"]:
        words = ol.words_of(a["words"])
        if ol.id_in(corpus, a["question"]) or ol.quoted(words, gram):
            continue
        answers_open += 1
        why = "its words: " + clip(a["words"], 90) if a["have_words"] else "the human's turn %s is not in the log" % a["turn"]
        gaps.add("answer-missing", a["question"], "answered at %s; %s" % (a["at"], why))

    # ---- rules ----
    for kind, label in (("accepted", "rule-accepted-missing"), ("declined", "rule-declined-missing")):
        for r in f["rules"][kind]:
            if ol.id_in(corpus, r["id"]) or ol.quoted(ol.words_of(r["text"]), gram) or ol.quoted(ol.words_of(r["quote"] + " " + r["message"]), gram):
                continue
            gaps.add(label, r["id"], clip(r["text"] or r["quote"], 100))

    # ---- human findings still open ----
    open_f = [r for r in f["findings"] if r["state"] == "open"]
    for r in open_f:
        bare = "r%d.%d" % (r["round"], r["index"])
        by_id = ol.id_in(corpus, r["id"]) or re.search(r"(?<![A-Za-z0-9.])" + re.escape(bare) + r"(?![A-Za-z0-9.])", corpus) is not None
        by_words = any(ol.quoted(ol.words_of(w), gram) for w in r["words"] if w)
        if not (by_id or by_words):
            gaps.add("finding-open-missing", r["id"], clip(r["title"], 100))

    # ---- the ledger ----
    plan = f["plan"]
    ledger = {"U": {"built": set(), "inflight": set(), "left": set()}, "K": {"built": set(), "inflight": set(), "left": set()}}
    unplaced = 0
    # An id goes where it is named most directly: first the id an item is about (its own, or the first its
    # sentence names), then the others in a sentence, then the ones only its parts name.
    rows = []
    for page in led_pages:
        for it in page.items:
            if it.kind.lower() in ("promise", "machinery") or ol.NOT_CARRIED_SECTION.search(it.section + " " + it.group):
                continue
            plan_ids = lambda text: {i for i in ol.expand_ids(text) if ol.letters_of(i) in (ol.UNIT_LETTER, ol.CHECKPOINT_LETTER)}
            own = plan_ids(it.id)
            said = plan_ids(it.sentence)
            first = [m.group(0) for m in ol.ID_RE.finditer(it.sentence)][:1]
            about = own or (said & set(first))
            rest = plan_ids(" ".join(t for n, t in it.parts))
            if not (about or said or rest):
                continue
            b = ol.bucket_of(it)
            if b is None:
                unplaced += 1
                continue
            rows.append((b, (about, said, rest)))
    for level in range(3):
        placed = {i for l in ledger.values() for v in l.values() for i in v}
        for b, sets in rows:
            for i in sets[level] - placed:
                ledger[ol.letters_of(i)][b].add(i)
    for lists in ledger.values():
        lists["left"] -= lists["inflight"]  # "finish U-3" among what is left says no more than U-3 in flight
    truth = {
        "U": {"built": set(plan["units"]["built"]), "inflight": set(plan["units"]["inflight"]), "left": set(plan["units"]["left"])},
        "K": {"built": set(plan["checkpoints"]["closed"]), "inflight": set(plan["checkpoints"]["open"]), "left": set(plan["checkpoints"]["left"])},
    }
    names = {"U": "unit", "K": "checkpoint"}
    labels = {"built": "built", "inflight": "in flight", "left": "left"}
    for letter in ("U", "K"):
        tr, lg = truth[letter], ledger[letter]
        if not any(tr.values()):
            continue
        if not any(lg.values()):
            gaps.add("ledger-missing", names[letter] + "s", "the old log has %d %ss and the ledger lists none of them" % (sum(len(v) for v in tr.values()), names[letter]))
            continue
        for b in ("built", "inflight", "left"):
            if len(tr[b]) != len(lg[b]):
                gaps.add("ledger-count-differs", "%s/%s" % (names[letter], b), "old log: %d, ledger: %d" % (len(tr[b]), len(lg[b])))
            for i in sorted(tr[b] - lg[b], key=ol._num):
                if not any(i in lg[o] for o in lg):
                    gaps.add("ledger-id-missing", i, "the log says %s; the ledger does not list it" % labels[b])
            for i in sorted(lg[b] - tr[b], key=ol._num):
                true = [labels[o] for o in tr if i in tr[o]]
                if true:
                    gaps.add("ledger-wrong-list", i, "listed as %s but the log says %s" % (labels[b], true[0]))
                else:
                    gaps.add("ledger-id-invented", i, "listed as %s but no such %s in the old log" % (labels[b], names[letter]))

    # ---- the plan machinery counts are stated ----
    counts = f["plan"]["kind_counts"]
    low = corpus.lower()
    for kind, rx in ol.MACHINERY_WORDS.items():
        n = counts.get(kind, 0)
        if not n:
            continue
        pat = r"(?<![\w.-])%d\s+(?:[a-z-]+\s+){0,2}(?:%s)\b|\b(?:%s)\s*[:=]\s*%d\b" % (n, rx, rx, n)
        as_item = any(
            dict(it.parts).get("count", "").strip() == str(n) and re.fullmatch(r"(?:%s)" % rx, dict(it.parts).get("of", "").strip().lower())
            for page in pages + led_pages for it in page.items
        )
        if not as_item and not re.search(pat, low):
            gaps.add("machinery-count-not-stated", kind, "the old log approved %d %s ids and no line of the records says %d" % (n, kind, n))

    # ---- the account must add up ----
    meaning_n = len(meaning)
    sources_n = len(covered & meaning)
    nc_n = len(set(not_carried) & meaning - covered)
    machinery_n = len(machinery)
    summary = {
        "intent": f["intent"], "factory": f["factory"], "log_events": f["events"], "log_head": f.get("head"),
        "approved_total": len(approved), "approved_meaning": meaning_n, "approved_machinery": machinery_n,
        "approved_by_kind": counts, "dropped_by_approval": sorted(f["dropped"], key=ol._num),
        "meaning_from_sources": sources_n, "meaning_not_carried_only": nc_n,
        "meaning_uncovered": meaning_n - sources_n - nc_n,
        "answers": len(f["answers"]), "answers_missing": answers_open,
        "rules_accepted": len(f["rules"]["accepted"]), "rules_declined": len(f["rules"]["declined"]),
        "human_findings": len(f["findings"]), "human_findings_open": len(open_f),
        "human_findings_by_state": _tally(r["state"] for r in f["findings"]),
        "decisions_with_words": len(f["decisions"]), "approving_events": len(f["approvals"]),
        "units": {k: len(v) for k, v in plan["units"].items()},
        "checkpoints": {k: len(v) for k, v in plan["checkpoints"].items()},
        "new_records": {"files": len(pages) + len(led_pages), "ledger_files": len(led_pages), "ledger_items_in_no_list": unplaced, "promises": len(promises),
                        "promises_marked_new": new_marked, "not_carried_lines": len(not_carried),
                        "ledger_units": {k: len(v) for k, v in ledger["U"].items()},
                        "ledger_checkpoints": {k: len(v) for k, v in ledger["K"].items()}},
    }
    return summary, gaps.items, f


def _tally(it):
    out = {}
    for x in it:
        out[x] = out.get(x, 0) + 1
    return out


def render(summary, gaps):
    s = summary
    L = []
    L.append("OLD RUN  %s  (%s)" % (s["intent"], s["factory"]))
    h = s["log_head"] or {}
    L.append("  log: %d events, head seq %s, hash %s" % (s["log_events"], h.get("seq"), (h.get("hash") or "")[:16]))
    L.append("APPROVED IDS  %d  (meaning %d, plan machinery %d)" % (s["approved_total"], s["approved_meaning"], s["approved_machinery"]))
    L.append("  by kind: " + ", ".join("%s %d" % kv for kv in sorted(s["approved_by_kind"].items())))
    if s["dropped_by_approval"]:
        L.append("  dropped by a later approved round (not counted): " + ", ".join(s["dropped_by_approval"]))
    L.append("  approving events: %d; decisions with the human's words: %d" % (s["approving_events"], s["decisions_with_words"]))
    L.append("HUMAN  answers %d, rules accepted %d, rules declined %d, findings %d (%s)" % (
        s["answers"], s["rules_accepted"], s["rules_declined"], s["human_findings"],
        ", ".join("%s %d" % kv for kv in sorted(s["human_findings_by_state"].items())) or "none"))
    u, k = s["units"], s["checkpoints"]
    L.append("PLAN  units: approved %d, built %d, in flight %d, left %d; checkpoints: approved %d, closed %d, open %d, left %d" % (
        u["approved"], u["built"], u["inflight"], u["left"], k["approved"], k["closed"], k["open"], k["left"]))
    n = s["new_records"]
    L.append("NEW RECORDS  files %d (ledger %d), promises %d (marked new %d), not carried %d" % (n["files"], n["ledger_files"], n["promises"], n["promises_marked_new"], n["not_carried_lines"]))
    L.append("  ledger units: built %(built)d, in flight %(inflight)d, left %(left)d" % n["ledger_units"] + "; checkpoints: built %(built)d, in flight %(inflight)d, left %(left)d" % n["ledger_checkpoints"])
    L.append("ACCOUNT  meaning ids %d = %d from promises + %d only not carried + %d uncovered; plan machinery ids %d stated as counts" % (
        s["approved_meaning"], s["meaning_from_sources"], s["meaning_not_carried_only"], s["meaning_uncovered"], s["approved_machinery"]))
    L.append("")
    if gaps:
        kinds = {}
        for g in gaps:
            kinds[g["kind"]] = kinds.get(g["kind"], 0) + 1
        L.append("GAPS  %d  (%s)" % (len(gaps), ", ".join("%s %d" % kv for kv in sorted(kinds.items()))))
        for g in gaps:
            L.append("  GAP %-26s %-14s %s" % (g["kind"], g["id"], g["detail"]))
        L.append("")
        L.append("RESULT  FAIL  %d gaps" % len(gaps))
    else:
        L.append("GAPS  0")
        L.append("")
        L.append("RESULT  PASS  no gap")
    return "\n".join(L)


def main(argv):
    args, flags = [], {"json": False, "ledger": None}
    it = iter(argv)
    for a in it:
        if a == "--json":
            flags["json"] = True
        elif a == "--ledger":
            flags["ledger"] = next(it, None)
        elif a in ("-h", "--help"):
            print(__doc__)
            return 0
        else:
            args.append(a)
    if len(args) != 3:
        sys.stderr.write("usage: coverage.py OLD_FACTORY_DIR INTENT NEW_RECORDS_DIR [--ledger FILE] [--json]\n")
        return 2
    factory, intent, rec = args
    if not os.path.isdir(rec):
        sys.stderr.write("coverage: %s is not a directory\n" % rec)
        return 2
    try:
        summary, gaps, _f = check(factory, intent, rec, flags["ledger"])
    except ol.Fail as exc:
        sys.stderr.write("coverage: %s\n" % exc)
        return 2
    if flags["json"]:
        json.dump({"summary": summary, "gaps": gaps, "pass": not gaps}, sys.stdout, indent=1, sort_keys=True)
        sys.stdout.write("\n")
    else:
        print(render(summary, gaps))
    return 1 if gaps else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
