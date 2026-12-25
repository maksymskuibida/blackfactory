"""Reader of an old run and of new records, for the rehearsal tools. Standard library only.

It shares no code with the engine. It reads the old log of one intent (JSON lines) and works out the facts a
migration must keep: what the human last approved under each id, the human's answers, the rules the human
accepted and declined, the human's findings and where each stands, and what was built. It also reads the
new records (the page format: a title, head lines, `## section`, `### group`, items `- ID | kind | Sentence.`
with indented parts). It never writes anything.
"""

import collections
import json
import os
import re
import unicodedata

# ---- constants a person may change in one place ----

# The part of a promise that names the old approved ids it stands on. `from: new` marks a promise with no source.
SOURCE_PART = "from"
SOURCE_NEW_WORD = "new"
# The units of an old text that a line keeps stand in brackets behind it: `[R-12 1-2, 4]`, `[R-12 field why]`,
# `[Q-4 all]`. `[by D-3]` names the text that replaced one, and keeps nothing.
UNITS_RE = re.compile(r"\[((?:[A-Z]{1,2}-\d+|idea\.md))\s+(?:all\b|field\s|\d)[^\]]*\]")
# Kinds of approved record that claim nothing by themselves: a plain item may keep them, and no promise has to.
BACKGROUND_KINDS = {"idea", "idea-file", "markets", "legal", "question"}
# The section that lists approved ids that were not carried, one line each (id, kind, one sentence of why).
NOT_CARRIED_SECTION = re.compile(r"not\s+carried", re.I)
# Words that decide which ledger list a unit or a checkpoint stands in.
BUCKET_WORDS = (
    ("left", re.compile(r"\bleft\b|remaining|not\s+started|to\s+do\b|todo|still\s+to|to\s+be\s+(?:done|built)|waiting", re.I)),
    ("inflight", re.compile(r"in[\s-]*flight|running|in\s+progress|under\s+way|started", re.I)),
    ("built", re.compile(r"built|landed|finished|complete[d]?|done|merged", re.I)),
)
# The ledger shows ids by these letters.
UNIT_LETTER = "U"
CHECKPOINT_LETTER = "K"
# A human's words count as quoted when this many words in a row appear in the new records.
QUOTE_WORDS = 6
# Kinds of approved record that carry meaning, and kinds that are plan machinery of the old flow.
MEANING_KINDS = {"idea", "idea-file", "requirement", "decision", "component", "threat", "target",
                 "markets", "legal", "journey", "screen"}
MACHINERY_KINDS = {"unit", "check", "checkpoint", "handoff", "plan_settings", "question"}
# Fallback kind by id letters, when the log holds no record for an approved id.
LETTER_KINDS = {"I": "idea", "R": "requirement", "D": "decision", "C": "component", "T": "target",
                "TH": "threat", "M": "markets", "L": "legal", "J": "journey", "S": "screen",
                "U": "unit", "X": "check", "K": "checkpoint", "H": "handoff", "PL": "plan_settings",
                "Q": "question"}
# Words for each kind of plan machinery, to find a stated count in the new records.
MACHINERY_WORDS = {
    "unit": r"units?",
    "check": r"checks?",
    "checkpoint": r"checkpoints?",
    "handoff": r"hand-?overs?|handoffs?",
    "plan_settings": r"plan[ _]settings",
}

ID_RE = re.compile(r"(?<![A-Za-z0-9_.-])(?:[A-Z]{1,2}-\d+|idea\.md)(?![A-Za-z0-9_-])")


class Fail(Exception):
    """A usage or reading problem (not a gap)."""


# ---------------------------------------------------------------- text helpers

def words_of(text):
    t = unicodedata.normalize("NFKC", text or "").lower().replace("\u2019", "'")
    return re.findall(r"[a-z0-9]+", t)


def ngrams(words, n=QUOTE_WORDS):
    return {" ".join(words[i:i + n]) for i in range(len(words) - n + 1)}


def id_in(text, ident):
    """Whether `ident` stands in `text` as a whole token (Q-1 is not found inside Q-12 or XQ-1)."""
    return re.search(r"(?<![A-Za-z0-9_.-])" + re.escape(ident) + r"(?![A-Za-z0-9_-])", text) is not None


def quoted(words, gramset):
    """The human's words appear when QUOTE_WORDS words in a row of them appear in the new text."""
    if len(words) < QUOTE_WORDS:
        return False
    return any(" ".join(words[i:i + QUOTE_WORDS]) in gramset for i in range(len(words) - QUOTE_WORDS + 1))


def kind_class(kind):
    if kind in MEANING_KINDS:
        return "meaning"
    if kind in MACHINERY_KINDS:
        return "machinery"
    return "unknown"


def letters_of(ident):
    m = re.match(r"([A-Za-z]+)-", ident)
    return m.group(1).upper() if m else ""


def expand_ids(text):
    """Every id in the text, and the ids a range names: `U-3..U-9`, `U-3 to U-9`, `U-3 - U-9`, `U-3 through U-9`."""
    out = set(ID_RE.findall(text))
    rng = re.compile(r"(?<![A-Za-z0-9_.-])([A-Z]{1,2})-(\d+)\s*(?:\.\.|\u2026|-|\u2013|to|through|until)\s*(?:([A-Z]{1,2})-)?(\d+)(?![A-Za-z0-9_-])")
    for m in rng.finditer(text):
        a, lo, b, hi = m.group(1), int(m.group(2)), m.group(3), int(m.group(4))
        if (b is None or b == a) and lo <= hi and hi - lo <= 2000:
            for n in range(lo, hi + 1):
                out.add("%s-%d" % (a, n))
    return out


def unit_ids(item):
    """The old ids whose units the item keeps: the brackets behind its sentence and its plain lines."""
    return set(UNITS_RE.findall(" ".join([item.sentence] + item.part(""))))


def source_ids(item):
    """(old ids the item stands on, by its brackets or its source part; marked new)."""
    text = " ".join(item.part(SOURCE_PART))
    ids = expand_ids(text) | unit_ids(item)
    return ids, not ids and text.strip().lower().startswith(SOURCE_NEW_WORD)


# ---------------------------------------------------------------- the old run

def find_intent(factory, intent):
    """Return (intent folder, space, name, flat). `intent` is `name` or `space/name`; the flat first intent
    keeps its log in `factory/log`."""
    factory = os.path.abspath(factory)
    if "/" in intent:
        space, name = intent.split("/", 1)
    else:
        space, name = "default", intent
    folder = os.path.join(factory, "spaces", space, "intents", name)
    if os.path.isfile(os.path.join(folder, "log", "events.jsonl")):
        return folder, space, name, False
    if name in ("first", "flat", ".") and os.path.isfile(os.path.join(factory, "log", "events.jsonl")):
        return factory, space, "first", True
    raise Fail("no old log for intent %r under %s" % (intent, factory))


def read_jsonl(path):
    rows = []
    try:
        with open(path, "r", encoding="utf-8") as fh:
            for n, line in enumerate(fh, 1):
                if not line.strip():
                    continue
                try:
                    rows.append(json.loads(line))
                except ValueError:
                    raise Fail("%s line %d is not JSON" % (path, n))
    except OSError as exc:
        raise Fail("cannot read %s: %s" % (path, exc))
    return rows


def apply_renames(mapping, names):
    """Rename names at once: a pair [old, new] moves old to new, for every pair together."""
    return {mapping.get(n, n) for n in names}


def facts(factory, intent):
    folder, space, name, flat = find_intent(factory, intent)
    logpath = os.path.join(folder, "log", "events.jsonl")
    rows = read_jsonl(logpath)
    out = {"factory": os.path.abspath(factory), "intent": "%s/%s" % (space, name), "flat": flat,
           "log": logpath, "events": len(rows)}
    if rows:
        out["head"] = {"seq": rows[-1].get("seq"), "at": rows[-1].get("at"), "hash": rows[-1].get("h")}
    out["kinds"] = dict(collections.Counter(r.get("kind") for r in rows))
    turns = {r["seq"]: r for r in rows if r.get("kind") == "human.turn"}

    # ---- approvals: the last approved text per id ----
    opens, approved, dropped, approvals = {}, {}, {}, []
    for e in rows:
        k = e.get("kind")
        if k == "gate.open":
            opens[e["gate"]] = e
        elif k == "gate.approve":
            g = opens.get(e.get("gate"))
            if not g:
                continue
            snap = g.get("snapshot", {})
            stage_gate = not str(g.get("gate_kind", "")).startswith("checkpoint")
            snap_kinds = {(v.get("rec") or {}).get("kind") for v in snap.values() if v.get("rec")}
            if stage_gate:
                for oid, a in list(approved.items()):
                    if oid not in snap and a.get("kind") in snap_kinds and a.get("kind"):
                        dropped[oid] = dict(a, dropped_by=e["gate"], dropped_seq=e["seq"])
                        del approved[oid]
            for oid, v in snap.items():
                approved[oid] = _approved(oid, v, "gate:" + e["gate"], e, turns)
                dropped.pop(oid, None)
            approvals.append({"seq": e["seq"], "what": "gate " + e["gate"], "quote": e.get("quote", ""), "ids": len(snap)})
        elif k == "amend.approve":
            for oid, v in e.get("content", {}).items():
                approved[oid] = _approved(oid, v, "amend:" + e["amend"], e, turns)
                dropped.pop(oid, None)
            approvals.append({"seq": e["seq"], "what": "amendment " + e["amend"], "quote": e.get("quote", ""), "ids": len(e.get("content", {}))})
    out["approved"] = approved
    out["dropped"] = dropped
    out["approvals"] = approvals

    # ---- the human's answers ----
    answers = []
    for e in rows:
        if e.get("kind") == "question.answered":
            t = turns.get(e.get("turn"))
            answers.append({"question": e["question"], "turn": e.get("turn"), "seq": e["seq"], "at": e.get("at"),
                            "words": (t or {}).get("text", ""), "have_words": t is not None})
    out["answers"] = answers

    # ---- decisions that carry the human's words (information) ----
    decisions = []
    for e in rows:
        if e.get("quote") and e["kind"] not in ("gate.approve", "amend.approve"):
            decisions.append({"seq": e["seq"], "kind": e["kind"], "quote": e["quote"]})
    out["decisions"] = decisions

    # ---- rules, from the workspace log ----
    out["rules"] = _rules(factory, space, name)

    # ---- human findings ----
    out["findings"] = _findings(rows)

    # ---- plan machinery ----
    out["plan"] = _plan(rows, approved)

    # ---- every id that stands anywhere in the log ----
    ids = set()
    with open(logpath, "r", encoding="utf-8") as fh:
        for line in fh:
            ids.update(ID_RE.findall(line))
    rec_dir = os.path.join(folder, "records")
    if os.path.isdir(rec_dir):
        for f in os.listdir(rec_dir):
            stem = f.rsplit(".", 1)[0]
            if ID_RE.fullmatch(stem):
                ids.add(stem)
    out["log_ids"] = ids
    return out


def _approved(oid, v, src, e, turns):
    rec = v.get("rec")
    kind = (rec or {}).get("kind") or LETTER_KINDS.get(letters_of(oid), "idea-file" if oid == "idea.md" else "unknown")
    return {"id": oid, "kind": kind, "title": v.get("title") or (rec or {}).get("title", ""), "h": v.get("h"),
            "rec": rec, "src": src, "seq": e["seq"], "at": e.get("at"), "quote": e.get("quote", ""),
            "turn": e.get("turn"), "turn_text": (turns.get(e.get("turn")) or {}).get("text", "")}


def _rules(factory, space, name):
    path = os.path.join(factory, "spaces", "log", "events.jsonl")
    if not os.path.isfile(path):
        return {"accepted": [], "declined": [], "proposed": {}}
    rows = read_jsonl(path)
    key = "%s/%s" % (space, name)
    proposed = {}
    for e in rows:
        if e.get("kind") == "rule.proposed":
            proposed[(e.get("intent") or "", e.get("id") or e.get("rule"))] = e
    def mine(e):
        if e.get("log"):
            return e["log"] == key
        return (e.get("intent") or "") == name
    acc, dec, retired = [], [], set()
    by_id = {}
    for e in rows:
        if e.get("kind") == "rule.proposed" and mine(e):
            by_id[e.get("id") or e.get("rule")] = e
    for e in rows:
        k = e.get("kind")
        rid = e.get("id") or e.get("rule") or e.get("proposal")
        if k in ("rule.accepted", "rule.declined", "rule.retired") and not mine(e) and not (not e.get("log") and rid in by_id):
            continue
        if k == "rule.accepted":
            p = by_id.get(rid, {})
            acc.append({"id": rid, "text": p.get("text", ""), "quote": e.get("quote", ""), "message": e.get("message", ""),
                        "seq": e.get("seq"), "at": e.get("at"), "layer": e.get("layer") or p.get("layer")})
        elif k == "rule.declined":
            p = by_id.get(rid, {})
            dec.append({"id": rid, "text": p.get("text", ""), "quote": e.get("quote", ""), "message": e.get("message", ""),
                        "seq": e.get("seq"), "at": e.get("at")})
        elif k == "rule.retired":
            retired.add(rid)
    # a rule that was declined and then accepted (or the reverse) stands by its last word
    last = {}
    for e in rows:
        if e.get("kind") in ("rule.accepted", "rule.declined", "rule.retired"):
            rid = e.get("id") or e.get("rule") or e.get("proposal")
            last[rid] = e["kind"]
    acc = [r for r in acc if last.get(r["id"]) == "rule.accepted"]
    dec = [r for r in dec if last.get(r["id"]) == "rule.declined"]
    return {"accepted": acc, "declined": dec, "proposed": {k[1]: v.get("text", "") for k, v in proposed.items() if mine(v)}}


def _findings(rows):
    """The human's findings of checkpoints and where each stands: resolved or settled by an explicit event,
    fixed (named in a fix that was then done), else open."""
    recs = []
    pending = {}

    def find(ck, rnd, idx):
        for r in recs:
            if r["ck"] == ck and r["round"] == rnd and r["index"] == idx:
                return r
        return None

    for e in rows:
        k = e.get("kind")
        ck = e.get("checkpoint")
        if k == "checkpoint.finding.human":
            for i, f in enumerate(e.get("findings", []), 1):
                quotes = [q for q in (e.get("quotes") or []) if q]
                recs.append({"ck": ck, "round": e["round"], "index": i, "title": f.get("title", ""),
                             "action": f.get("action", ""), "severity": f.get("severity"), "turn": e.get("turn"),
                             "seq": e["seq"], "at": e.get("at"), "fix": bool(e.get("fix")), "quotes": quotes,
                             "texts": [], "state": "open", "by": None, "reason": "",
                             "trail": [(e["seq"], k, "raised by the human in round %d" % e["round"])]})
        elif k == "checkpoint.finding.edit":
            for ref in e.get("ids", []):
                r = find(ck, ref.get("round"), ref.get("index"))
                if r:
                    r["trail"].append((e["seq"], k, "reworded by the human"))
                    if e.get("text"):
                        r["texts"].append(e["text"])
                    if e.get("quote"):
                        r["quotes"].append(e["quote"])
        elif k in ("checkpoint.finding.resolve", "checkpoint.finding.settle", "checkpoint.fix.finding.settle"):
            state = "resolved" if k.endswith("resolve") else "settled"
            for ref in e.get("ids", []):
                r = find(ck, ref.get("round"), ref.get("index"))
                if r:
                    r["trail"].append((e["seq"], k, "%s by %s" % (state, e.get("by") or "the human")))
                    r["state"] = state
                    r["by"] = e.get("by") or "human"
                    r["reason"] = e.get("reason", "")
        elif k == "checkpoint.fix.open":
            pending[ck] = [(ref.get("round"), ref.get("index")) for ref in e.get("finding_ids", []) if isinstance(ref, dict)]
            for rnd, idx in pending[ck]:
                r = find(ck, rnd, idx)
                if r:
                    r["trail"].append((e["seq"], k, "named in a fix that was opened"))
        elif k == "checkpoint.fix.done":
            for rnd, idx in pending.pop(ck, []):
                r = find(ck, rnd, idx)
                if r:
                    r["trail"].append((e["seq"], k, "that fix was done"))
                if r and r["state"] == "open":
                    r["state"] = "fixed"
        elif k == "checkpoint.fix.abort":
            for rnd, idx in pending.pop(ck, []):
                r = find(ck, rnd, idx)
                if r:
                    r["trail"].append((e["seq"], k, "that fix was aborted"))
        elif k == "amend.approve" and e.get("renamed"):
            mp = {a: b for a, b in e["renamed"]}
            for r in recs:
                r["ck"] = mp.get(r["ck"], r["ck"])
            pending = {mp.get(c, c): v for c, v in pending.items()}
    for r in recs:
        r["id"] = "%s:r%d.%d" % (r["ck"], r["round"], r["index"])
        words = []
        for w in [r["title"]] + r["texts"][-1:] + r["quotes"]:
            if w and w not in words:
                words.append(w)
        r["words"] = words
    return recs


def _plan(rows, approved):
    unit_last, unit_land = {}, {}
    ck_state = {}
    for e in rows:
        k = e.get("kind")
        if k in ("unit.start", "unit.land"):
            unit_last[e["unit"]] = k
            if k == "unit.land":
                unit_land[e["unit"]] = e.get("checkpoint")
        if k == "checkpoint.close":
            ck_state[e["checkpoint"]] = "closed"
        elif e.get("checkpoint") and k != "checkpoint.close" and not k.startswith("amend."):
            ck_state.setdefault(e["checkpoint"], "open")
        if k == "amend.approve" and e.get("renamed"):
            mp = {a: b for a, b in e["renamed"]}
            ck_state = {mp.get(c, c): s for c, s in ck_state.items()}
    appr_units = sorted((i for i, a in approved.items() if a["kind"] == "unit"), key=_num)
    appr_ck = sorted((i for i, a in approved.items() if a["kind"] == "checkpoint"), key=_num)
    built = sorted((u for u, s in unit_last.items() if s == "unit.land"), key=_num)
    inflight = sorted((u for u, s in unit_last.items() if s == "unit.start"), key=_num)
    left = sorted(set(appr_units) - set(built) - set(inflight), key=_num)
    ck_closed = sorted((c for c, s in ck_state.items() if s == "closed"), key=_num)
    ck_open = sorted((c for c, s in ck_state.items() if s == "open"), key=_num)
    ck_left = sorted(set(appr_ck) - set(ck_closed) - set(ck_open), key=_num)
    counts = collections.Counter(a["kind"] for a in approved.values())
    return {"units": {"approved": appr_units, "built": built, "inflight": inflight, "left": left},
            "checkpoints": {"approved": appr_ck, "closed": ck_closed, "open": ck_open, "left": ck_left},
            "kind_counts": dict(counts)}


def _num(ident):
    m = re.search(r"(\d+)$", ident)
    return (letters_of(ident), int(m.group(1)) if m else 0)


# ---------------------------------------------------------------- the new records

class Item(object):
    def __init__(self, ident, kind, sentence, line, section, group, file):
        self.id, self.kind, self.sentence = ident, kind, sentence
        self.line, self.section, self.group, self.file = line, section, group, file
        self.parts = []

    def part(self, name):
        return [t for n, t in self.parts if n == name]

    def text(self):
        return "\n".join([self.sentence] + [t for _, t in self.parts])


class Page(object):
    def __init__(self, file):
        self.file, self.title, self.head, self.items = file, "", [], []

    def approved_kinds(self):
        out = []
        for k, v in self.head:
            if k == "approve":
                out += [s.strip().lower() for s in v.split(",") if s.strip()]
        return out

    def promises(self):
        named = self.approved_kinds()
        return [i for i in self.items if i.kind.lower() == "promise" or i.kind.lower() in named]


class ParseFault(Exception):
    def __init__(self, file, line, why):
        Exception.__init__(self, "%s line %d: %s" % (file, line, why))
        self.file, self.line, self.why = file, line, why


_ID_OK = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.~:@+-]{0,79}$")
_PART = re.compile(r"^([a-z][a-z0-9-]{0,19}):(.*)$")
_HEAD = re.compile(r"^([A-Za-z][A-Za-z0-9.-]*):(.*)$")


def parse_page(file, text):
    page = Page(file)
    in_section = in_changes = False
    section = group = ""
    cur = None
    open_part, open_indent = None, 0
    for n, raw in enumerate(text.split("\n"), 1):
        line = raw.rstrip()
        if not line.strip():
            in_changes = False
            continue
        indent = len(line) - len(line.lstrip(" "))
        body = line.strip()
        if line[indent:].startswith("\t"):
            raise ParseFault(file, n, "a tab in the indentation")
        if indent == 0:
            if body.startswith("# ") and not page.title and not in_section:
                page.title = body[2:].strip()
                continue
            if body.startswith("### "):
                group, cur, open_part = body[4:].strip(), None, None
                continue
            if body.startswith("## "):
                in_section, section, group = True, body[3:].strip(), ""
                cur, open_part, in_changes = None, None, False
                continue
            if body.startswith("- "):
                if not in_section and in_changes:
                    continue
                cells = [c.strip() for c in body[2:].split("|", 2)]
                if len(cells) == 3 and all(cells):
                    if not _ID_OK.match(cells[0]):
                        raise ParseFault(file, n, "id %r cannot carry a mark" % cells[0])
                    page.items.append(Item(cells[0], cells[1], cells[2], n, section, group, file))
                    cur, open_part = page.items[-1], None
                    continue
                if in_section:
                    raise ParseFault(file, n, "a line that looks like an item lacks an id, a kind or a sentence")
                continue
            if body.count("|") >= 2 and in_section:
                raise ParseFault(file, n, "a line that looks like an item lacks its dash")
            if not in_section:
                m = _HEAD.match(body)
                if m:
                    key = m.group(1).lower()
                    in_changes = key == "changes"
                    if not (in_changes and not m.group(2).strip()):
                        page.head.append((key, m.group(2).strip()))
            cur, open_part = None, None
            continue
        if cur is None:
            continue
        if open_part is not None and indent > open_indent:
            name, val = cur.parts[open_part]
            cur.parts[open_part] = (name, val + "\n" + body)
            continue
        m = _PART.match(body)
        cur.parts.append((m.group(1), m.group(2).strip()) if m else ("", body))
        open_part, open_indent = len(cur.parts) - 1, indent
    return page


def read_new(records_dir, ledger_files=()):
    """Read every *.md under records_dir, and the ledger files given. Returns (pages, ledger pages, raw text of
    all files with the promise ids blanked, faults)."""
    paths = []
    for root, _dirs, files in os.walk(records_dir):
        for f in sorted(files):
            if f.endswith(".md"):
                paths.append(os.path.join(root, f))
    ledgers = []
    for p in ledger_files:
        if os.path.isfile(p) and os.path.abspath(p) not in [os.path.abspath(x) for x in paths]:
            ledgers.append(p)
    pages, faults, corpus, led_pages = [], [], [], []
    ledger_set = {os.path.abspath(x) for x in ledgers}
    for p in sorted(paths) + ledgers:
        with open(p, "r", encoding="utf-8") as fh:
            text = fh.read()
        try:
            page = parse_page(p, text)
        except ParseFault as exc:
            faults.append(exc)
            corpus.append(text)
            continue
        is_ledger = os.path.abspath(p) in ledger_set or os.path.basename(p).lower().startswith("ledger")
        (led_pages if is_ledger else pages).append(page)
        blank = {it.line for it in page.promises()}
        lines = text.split("\n")
        for ln in blank:
            lines[ln - 1] = re.sub(r"^(\s*-\s*)[^|]*", r"\1", lines[ln - 1])
        corpus.append("\n".join(lines))
    return pages, led_pages, "\n".join(corpus), faults


def bucket_of(item):
    """The ledger list an item stands in: from its `state` part, its kind, its group, then its section."""
    for cand in item.part("state") + [item.kind, item.group, item.section]:
        for name, rx in BUCKET_WORDS:
            if rx.search(cand or ""):
                return name
    return None
