#!/usr/bin/env python3
"""Test coverage.py and sample.py on a small invented old run and on hand-made migrations of it.

    python3 -I selftest.py [SCRATCH_DIR]

The old run is written by this script (about forty events, with the kinds the real logs use). One migration
passes, many broken ones each must be caught with the gap named next to them. Prints `PASS n / FAIL m` and
exits non-zero on any FAIL. Everything is written under SCRATCH_DIR (default: a folder under $VERIFY_SCRATCH).
"""

import json
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.environ.get("VERIFY_SCRATCH") or os.path.join(os.environ.get("XDG_CACHE_HOME") or os.path.join(os.environ.get("HOME", "."), ".cache"), "bf-light-verify", "run")
SCRATCH = sys.argv[1] if len(sys.argv) > 1 else os.path.join(BASE, "rehearsal-selftest")
TRANSCRIPT = os.path.join(SCRATCH, "transcript.txt")

STATE = {"pass": 0, "fail": 0}


# ------------------------------------------------------------ the invented old run

def write_old_run(root):
    fac = os.path.join(root, "factory")
    os.makedirs(os.path.join(fac, "log"))
    os.makedirs(os.path.join(fac, "spaces", "log"))
    os.makedirs(os.path.join(fac, "records"))
    open(os.path.join(fac, "config.toml"), "w").write("project = \"tracker\"\n")
    rows, seq = [], [0]

    def ev(kind, **kw):
        seq[0] += 1
        e = {"at": "2026-01-%02dT10:00:00Z" % (seq[0] % 28 + 1), "h": "h%d" % seq[0], "kind": kind,
             "prev": "h%d" % (seq[0] - 1), "seq": seq[0]}
        e.update(kw)
        rows.append(e)
        return seq[0]

    def rec(i, kind, title, text, **kw):
        r = {"id": i, "kind": kind, "title": title, "text": text}
        r.update(kw)
        return {"h": "x" + i, "rec": r, "title": title}

    ev("project.init", project="tracker")
    ev("human.turn", cwd="/work", session="s1", text="Build a small tracker for shared expenses.", transcript="absent")
    ev("design.made", record="D-5", record_kind="decision", role="designer", subject="architecture", lifted="")
    ev("question.asked", question="Q-1")
    t_ans = ev("human.turn", cwd="/work", session="s1", text="Keep every amount in whole cents, never floats, and round half up when splitting.", transcript="absent")
    ev("question.answered", question="Q-1", turn=t_ans)
    arch = {
        "I-1": rec("I-1", "idea", "A tracker for shared expenses", "People share costs and see who owes what."),
        "D-1": rec("D-1", "decision", "Amounts are floats", "Keep amounts as floating point numbers.", chosen="floats"),
        "D-2": rec("D-2", "decision", "Amounts are whole cents", "Keep amounts as whole cents and round half up.", chosen="cents"),
        "D-3": rec("D-3", "decision", "Every group has an owner", "A group has exactly one owner who can close it.", chosen="owner"),
        "R-1": rec("R-1", "requirement", "Split a bill", "A bill can be split between any members of a group."),
        "R-2": rec("R-2", "requirement", "See the balance", "A member sees what they owe and what is owed to them."),
        "C-1": rec("C-1", "component", "The ledger service", "One service keeps all entries and computes balances."),
        "T-1": rec("T-1", "target", "A balance appears in under a second", "The balance page loads in under one second."),
        "TH-1": rec("TH-1", "threat", "A member edits another member's entry", "Entries are signed by their author and cannot be edited by others."),
    }
    ev("gate.open", gate="architecture-r1", gate_kind="architecture", ref=None, round=1, snapshot=arch, tests_rule=True)
    t_ok = ev("human.turn", cwd="/work", session="s1", text="Looks right, approve it.", transcript="absent")
    ev("gate.approve", gate="architecture-r1", quote="approve it", simulated=False, turn=t_ok)
    plan = {
        "U-1": rec("U-1", "unit", "Entries", "Write the entry store."),
        "U-2": rec("U-2", "unit", "Splitting", "Write the split."),
        "U-3": rec("U-3", "unit", "Balances", "Write the balance page."),
        "U-4": rec("U-4", "unit", "Export", "Write the export."),
        "X-1": rec("X-1", "check", "Entries check", "Run the entry tests."),
        "X-2": rec("X-2", "check", "Balance check", "Run the balance tests."),
        "H-1": rec("H-1", "handoff", "Hand over entries", "Entries to balances."),
        "K-1": rec("K-1", "checkpoint", "First slice", "Entries and splitting."),
        "K-2": rec("K-2", "checkpoint", "Second slice", "Balances and export."),
    }
    ev("gate.open", gate="plan-r1", gate_kind="plan", ref=None, round=1, snapshot=plan, tests_rule=True)
    t_ok2 = ev("human.turn", cwd="/work", session="s1", text="Approve the plan.", transcript="absent")
    ev("gate.approve", gate="plan-r1", quote="Approve the plan", simulated=False, turn=t_ok2)
    ev("amend.open", amend="A-1", ids=["D-2"], impact={}, impact_ids=["D-2"], repair=False)
    t_am = ev("human.turn", cwd="/work", session="s1", text="Change D-2 so that rounding is half to even instead.", transcript="absent")
    ev("amend.approve", amend="A-1", closed_kept=[], content={"D-2": rec("D-2", "decision", "Amounts are whole cents", "Keep amounts as whole cents and round half to even.", chosen="cents")},
       quote="Change D-2", renamed=[], reopen_checkpoints=[], reopen_checks=[], reopen_units=[], turn=t_am, receipt_floor=0, tests_rule=True)
    ev("unit.start", unit="U-1", checkpoint="K-1", repo="app", branch="bf/U-1", base="bf/K-1")
    ev("unit.land", unit="U-1", checkpoint="K-1", repo="app", merge="a1")
    ev("unit.start", unit="U-2", checkpoint="K-1", repo="app", branch="bf/U-2", base="bf/K-1")
    ev("unit.land", unit="U-2", checkpoint="K-1", repo="app", merge="a2")
    ev("checkpoint.close", checkpoint="K-1", run="run-1", merged=False)
    ev("unit.start", unit="U-3", checkpoint="K-2", repo="app", branch="bf/U-3", base="bf/K-2")
    t_f1 = ev("human.turn", cwd="/work", session="s1", text="Why does the report page load the whole history on every open? Make it page by page.", transcript="absent")
    ev("checkpoint.finding.human", checkpoint="K-2", round=1, fix=False, quotes=["Why does the report page load the whole history on every open? Make it page by page."],
       findings=[{"action": "Why does the report page load the whole history on every open? Make it page by page.", "by": "human", "severity": "high",
                  "title": "Why does the report page load the whole history on every open? Make it page by page.", "turn": t_f1, "where": ""}], turn=t_f1, content="c1")
    t_f2 = ev("human.turn", cwd="/work", session="s1", text="Keep the old export format for now.", transcript="absent")
    ev("checkpoint.finding.human", checkpoint="K-2", round=2, fix=False, quotes=["Keep the old export format for now."],
       findings=[{"action": "Keep the old export format for now.", "by": "human", "severity": "medium",
                  "title": "Keep the old export format for now.", "turn": t_f2, "where": ""}], turn=t_f2, content="c1")
    t_r = ev("human.turn", cwd="/work", session="s1", text="resolve r2.1", transcript="absent")
    ev("checkpoint.finding.resolve", checkpoint="K-2", id="r2.1", ids=[{"index": 1, "round": 2}], quote="resolve r2.1", reason="settled", round=2, index=1, turn=t_r)
    with open(os.path.join(fac, "log", "events.jsonl"), "w") as fh:
        for r in rows:
            fh.write(json.dumps(r, sort_keys=True) + "\n")
    # the workspace log: rules
    ws = [
        {"_in": "workspace", "at": "2026-01-03T10:00:00Z", "kind": "rule.proposed", "id": "P-1", "rule": "P-1", "intent": "first", "space": "default", "layer": "project", "round": 1, "seq": 1,
         "text": "Every change to money code carries a test that uses whole cents.", "findings": []},
        {"_in": "workspace", "at": "2026-01-03T10:00:01Z", "kind": "rule.proposed", "id": "P-2", "rule": "P-2", "intent": "first", "space": "default", "layer": "project", "round": 1, "seq": 2,
         "text": "Report pages never load more than one page of history.", "findings": []},
        {"_in": "workspace", "at": "2026-01-04T10:00:00Z", "kind": "rule.accepted", "id": "P-1", "rule": "P-1", "proposal": "P-1", "log": "default/first", "layer": "project", "seq": 3,
         "quote": "P-1 goes to the project rules", "message": "P-1 goes to the project rules", "turn": 9},
        {"_in": "workspace", "at": "2026-01-04T10:00:02Z", "kind": "rule.declined", "id": "P-2", "rule": "P-2", "log": "default/first", "seq": 4,
         "quote": "decline P-2, the report page is a different job", "message": "decline P-2, the report page is a different job", "read_as": ["P-2"], "turn": 9},
    ]
    with open(os.path.join(fac, "spaces", "log", "events.jsonl"), "w") as fh:
        for r in ws:
            fh.write(json.dumps(r, sort_keys=True) + "\n")
    return fac


# ------------------------------------------------------------ the passing migration

DESIGN = """# Design of the tracker

version: 1
approve: rule

## 1. What it keeps
### Money
- N-1 | promise | Every amount is kept in whole cents and a split rounds half to even.
  from: D-2, D-3, Q-1
  quote: Keep every amount in whole cents, never floats, and round half up when splitting.
- N-2 | promise | People can split a bill and see the balance.
  from: I-1, R-1, R-2
### The service
- N-3 | promise | One ledger service signs every entry and loads a balance in under a second.
  from: C-1, T-1, TH-1
- N-4 | promise | An export keeps the format of today until the human says otherwise.
  from: new

## 2. Not carried
- D-1 | not-carried | Replaced by D-2 in the amendment, so no promise stands on it.

## 3. Rules the human accepted
- RL-1 | rule | Every change to money code carries a test that uses whole cents.
  from: P-1
- RL-2 | declined-rule | P-2 was declined by the human, who said the report page is a different job.
"""

LEDGER = """# Ledger

## Built
- L-1 | built | Units U-1 and U-2 landed and checkpoint K-1 is closed.

## In flight
- L-2 | in-flight | Unit U-3 is being built in checkpoint K-2.

## Left
- L-3 | left | Unit U-4 is not started.

## Open work
- L-4 | open-finding | Report page: why does the report page load the whole history on every open? Make it page by page. (K-2:r1.1)
  waits: you

## What the old flow approved
- L-5 | note | 4 units, 2 checks, 2 checkpoints and 1 hand-over were approved and are not carried as items.
"""


# The same run in the shape that `bf oldrun check` asks for: the old ids stand in brackets behind each line.
BRACKETS = """# Design of the tracker

## 1. What it keeps

- N-1 | promise | Every amount is kept in whole cents. [D-2 1]
  1. A split rounds half to even. [D-2 2]
  2. A group has exactly one owner who can close it. [D-3 1-2]
  pins: D-2 1f0c9a2e, D-3 77ab01cd
  quote: Keep every amount in whole cents, never floats, and round half up when splitting.
- N-2 | promise | A bill can be split between any members of a group. [R-1 1-2]
  1. A member sees what they owe and what is owed to them. [R-2 1, 2]
- N-3 | promise | One service keeps all entries and computes balances. [C-1 all]
  1. The balance page loads in under one second. [T-1 field text]
  2. Entries are signed by their author. [TH-1 1-2]
  see: N-1

## 2. Background

- B-1 | idea | People share costs and see who owes what. [I-1 all]
  from: I-1
  pins: I-1 5e6f7a8b
- W-1 | answer | Amounts are whole cents and never floats.
  from: Q-1

## 3. Not carried

- D-1 | dropped | Amounts are no floats any more. [D-1 all] [by D-2]
  pins: D-1 0a1b2c3d

## 4. Rules

- W-2 | rule | Accepted: Every change to money code carries a test that uses whole cents.
  from: P-1
- W-3 | rule | Declined: Report pages never load more than one page of history.
  from: P-2
"""


def passing():
    return {"records/design.md": DESIGN, "ledger.md": LEDGER}


def sub(files, name, old, new):
    out = dict(files)
    assert old in out[name], (name, old)
    out[name] = out[name].replace(old, new)
    return out


CASES = []  # (name, mutate(files) -> files, expected: None for pass, or a gap kind)


def case(name, expect, fn=lambda f: f, **kw):
    CASES.append((name, expect, fn, kw))


case("a complete migration passes", None)
case("the ledger names units as a range", None, lambda f: sub(f, "ledger.md", "Units U-1 and U-2 landed", "Units U-1..U-2 landed"))
case("an approved id that carried meaning is named nowhere", "approved-id-uncovered", lambda f: sub(f, "records/design.md", "from: C-1, T-1, TH-1", "from: C-1, T-1"))
case("a source id that is not in the old log", "source-invented", lambda f: sub(f, "records/design.md", "from: C-1, T-1, TH-1", "from: C-1, T-1, TH-1, D-99"))
case("a source id that exists but was never approved", "source-never-approved", lambda f: sub(f, "records/design.md", "from: C-1, T-1, TH-1", "from: C-1, T-1, TH-1, D-5"))
case("a promise with no source", "promise-without-source", lambda f: sub(f, "records/design.md", "  from: new\n", ""))
case("a dropped answer", "answer-missing", lambda f: sub(sub(f, "records/design.md", "from: D-2, D-3, Q-1", "from: D-2, D-3"), "records/design.md",
                                                       "  quote: Keep every amount in whole cents, never floats, and round half up when splitting.\n", ""))
case("a dropped accepted rule", "rule-accepted-missing", lambda f: sub(f, "records/design.md", "- RL-1 | rule | Every change to money code carries a test that uses whole cents.\n  from: P-1\n", ""))
case("a dropped declined rule", "rule-declined-missing", lambda f: sub(f, "records/design.md", "- RL-2 | declined-rule | P-2 was declined by the human, who said the report page is a different job.\n", ""))
case("a dropped open finding", "finding-open-missing", lambda f: sub(f, "ledger.md", "- L-4 | open-finding | Report page: why does the report page load the whole history on every open? Make it page by page. (K-2:r1.1)\n  waits: you\n", ""))
case("a ledger with a unit missing (count off by one)", "ledger-id-missing", lambda f: sub(f, "ledger.md", "Units U-1 and U-2 landed", "Unit U-1 landed"))
case("a ledger with the counts off by one", "ledger-count-differs", lambda f: sub(f, "ledger.md", "Units U-1 and U-2 landed", "Unit U-1 landed"))
case("a ledger with a unit in the wrong list", "ledger-wrong-list", lambda f: sub(sub(f, "ledger.md", "Unit U-4 is not started.", "Units U-3 and U-4 are not started."), "ledger.md", "Unit U-3 is being built in checkpoint K-2.", "Checkpoint K-2 is open."))
case("a ledger with an invented unit", "ledger-id-invented", lambda f: sub(f, "ledger.md", "Unit U-4 is not started.", "Units U-4 and U-9 are not started."))
case("no ledger at all", "ledger-missing", lambda f: {k: v for k, v in f.items() if k != "ledger.md"})
case("a wrong plan machinery count", "machinery-count-not-stated", lambda f: sub(f, "ledger.md", "4 units,", "5 units,"))
case("a not-carried line with no reason", "not-carried-no-reason", lambda f: sub(f, "records/design.md", "Replaced by D-2 in the amendment, so no promise stands on it.", "Superseded."))
case("a not-carried line with an id of the old log that does not exist", "not-carried-unknown-id", lambda f: sub(f, "records/design.md", "- D-1 | not-carried", "- D-77 | not-carried"))
case("a record that does not parse (tab in the indent)", "records-do-not-parse", lambda f: sub(f, "records/design.md", "  from: I-1, R-1, R-2", "\tfrom: I-1, R-1, R-2"))
case("two promises with the same id", "duplicate-promise-id", lambda f: sub(f, "records/design.md", "- N-4 | promise", "- N-3 | promise"))
case("no records at all", "no-promises", lambda f: {k: v for k, v in f.items() if k == "ledger.md"})

def bracketed(f):
    return dict(f, **{"records/design.md": BRACKETS})


def broken(old, new):
    return lambda f: sub(bracketed(f), "records/design.md", old, new)


case("a complete migration with its sources in brackets passes", None, bracketed)
case("a line deleted that alone named an id", "approved-id-uncovered", broken("  2. Entries are signed by their author. [TH-1 1-2]\n", ""))
case("an id named only as the text that replaced another", "approved-id-uncovered", broken(" [TH-1 1-2]", " [T-1 2] [by TH-1]"))
case("an id named only by `see:`", "approved-id-uncovered", broken("  2. Entries are signed by their author. [TH-1 1-2]\n  see: N-1", "  see: TH-1"))
case("a requirement kept only by a plain item", "approved-id-uncovered", broken("- N-2 | promise", "- N-2 | note"))
case("a background text kept by nothing", "approved-id-uncovered", broken(" [I-1 all]", ""))
case("brackets with an id that is not in the old log", "source-invented", broken("[TH-1 1-2]", "[TH-1 1-2] [D-99 1]"))
case("brackets with an id that was never approved", "source-never-approved", broken("[TH-1 1-2]", "[TH-1 1-2] [D-5 1]"))
case("a promise whose brackets are gone", "promise-without-source", broken("- N-3 | promise | One service keeps all entries and computes balances. [C-1 all]", "- N-9 | promise | It costs nothing.\n- N-3 | promise | One service keeps all entries and computes balances. [C-1 all]"))


# ------------------------------------------------------------ running

def log(cmd, code, out):
    with open(TRANSCRIPT, "a") as fh:
        fh.write("$ %s\n[exit %s]\n%s\n\n" % (" ".join(cmd), code, "\n".join(out.split("\n")[:40])))


def run(cmd):
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
    log(cmd, r.returncode, r.stdout)
    return r.returncode, r.stdout


def ok(cond, label):
    STATE["pass" if cond else "fail"] += 1
    print("%s  %s" % ("PASS" if cond else "FAIL", label))


def materialise(base, files):
    if os.path.isdir(base):
        shutil.rmtree(base)
    os.makedirs(os.path.join(base, "records"))
    for name, text in files.items():
        path = os.path.join(base, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        open(path, "w").write(text)
    return os.path.join(base, "records")


def tree_hash(root):
    import hashlib
    h = hashlib.sha256()
    for d, _dirs, files in sorted(os.walk(root)):
        for f in sorted(files):
            p = os.path.join(d, f)
            h.update(os.path.relpath(p, root).encode())
            h.update(open(p, "rb").read())
    return h.hexdigest()


def main():
    if os.path.isdir(SCRATCH):
        shutil.rmtree(SCRATCH)
    os.makedirs(SCRATCH)
    fac = write_old_run(os.path.join(SCRATCH, "old"))
    old_hash = tree_hash(fac)
    cov = [sys.executable, "-I", os.path.join(HERE, "coverage.py")]
    for n, (name, expect, fn, _kw) in enumerate(CASES, 1):
        files = fn(passing())
        rec = materialise(os.path.join(SCRATCH, "case-%02d" % n), files)
        code, out = run(cov + [fac, "first", rec, "--json"])
        try:
            data = json.loads(out)
        except ValueError:
            ok(False, "%s (the tool did not print JSON)" % name)
            continue
        kinds = {g["kind"] for g in data["gaps"]}
        if expect is None:
            ok(code == 0 and not data["gaps"], "%s: exit 0, no gap%s" % (name, "" if not kinds else " (got %s)" % sorted(kinds)))
        else:
            ok(code == 1 and expect in kinds, "%s: exit 1 and gap `%s`%s" % (name, expect, "" if expect in kinds else " (got %s)" % sorted(kinds)))
    # the text report
    rec = os.path.join(SCRATCH, "case-01", "records")
    code, out = run(cov + [fac, "first", rec])
    ok(code == 0 and "RESULT  PASS" in out, "the plain report of the passing migration says PASS")
    # a missing records folder is a usage error, not a gap
    code, _ = run(cov + [fac, "first", os.path.join(SCRATCH, "nowhere")])
    ok(code == 2, "a records folder that is missing exits 2")
    code, _ = run(cov + [fac, "nosuchintent", rec])
    ok(code == 2, "an intent with no log exits 2")
    # the old run was not touched by any of it
    ok(tree_hash(fac) == old_hash, "the invented old run is byte for byte as it was written")
    # sample.py
    out_dir = os.path.join(SCRATCH, "cards")
    code, out = run([sys.executable, "-I", os.path.join(HERE, "sample.py"), fac, "first", rec, out_dir, "-n", "2", "--seed", "7"])
    cards = sorted(os.listdir(out_dir)) if os.path.isdir(out_dir) else []
    ok(code == 0 and "NC-D-1.md" in cards and sum(1 for c in cards if c.startswith("P-")) == 3 and "index.md" in cards,
       "sample.py writes the not-carried card, two sampled promise cards, the card of the promise marked new, and an index (got %s)" % cards)
    if "NC-D-1.md" in cards:
        text = open(os.path.join(out_dir, "NC-D-1.md")).read()
        ok("Keep amounts as floating point numbers." in text and "Replaced by D-2" in text, "the not-carried card shows the old approved text beside the reason")
    ok(sum(1 for c in cards if c.startswith("F-")) == 2, "sample.py writes a card for each of the two human findings")
    if os.path.isfile(os.path.join(out_dir, "F-K-2-r1.1.md")):
        ftext = open(os.path.join(out_dir, "F-K-2-r1.1.md")).read()
        ok("derived state: **open**" in ftext and "page by page" in ftext and "L-4" in ftext, "the card of an open finding shows its state, its words and where the ledger says it")
    code2, _ = run([sys.executable, "-I", os.path.join(HERE, "sample.py"), fac, "first", rec, os.path.join(SCRATCH, "cards2"), "-n", "2", "--seed", "7"])
    same = sorted(os.listdir(os.path.join(SCRATCH, "cards2"))) == cards
    ok(code2 == 0 and same, "the same seed picks the same promises")
    print("PASS %d / FAIL %d" % (STATE["pass"], STATE["fail"]))
    return 1 if STATE["fail"] else 0


if __name__ == "__main__":
    sys.exit(main())
