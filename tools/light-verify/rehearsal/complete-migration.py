#!/usr/bin/env python3
"""Write a mechanically complete (and worthless) migration of an old run, to prove coverage.py can pass on a real log.

    python3 -I complete-migration.py OLD_FACTORY_DIR INTENT OUT_DIR

OUT_DIR gets `records/design.md` and `ledger.md`. Every approved meaning id is a source of some promise, every
answer, rule and open human finding is named by its id, the ledger lists every unit and checkpoint and the
plan machinery counts are stated. Nothing is read from the old run but its log, and nothing is written but OUT_DIR.
This is NOT a migration anyone should approve: the promises say nothing. It only tests the checker.
"""
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("oldlog", os.path.join(HERE, "oldlog.py"))
ol = importlib.util.module_from_spec(_spec)
sys.modules["oldlog"] = ol
_spec.loader.exec_module(ol)


def main(argv):
    if len(argv) != 3:
        sys.stderr.write("usage: complete-migration.py OLD_FACTORY_DIR INTENT OUT_DIR\n")
        return 2
    f = ol.facts(argv[0], argv[1])
    out = argv[2]
    if os.path.exists(out) and os.listdir(out):
        sys.stderr.write("complete-migration: %s is not empty\n" % out)
        return 2
    os.makedirs(os.path.join(out, "records"), exist_ok=True)
    meaning = sorted((i for i, a in f["approved"].items() if ol.kind_class(a["kind"]) != "machinery"), key=ol._num)
    L = ["# A complete but empty migration", "", "version: 1", "", "## 1. Promises"]
    for n in range(0, len(meaning), 10):
        chunk = meaning[n:n + 10]
        L += ["- X%d | promise | A placeholder that stands on %d old ids." % (n // 10 + 1, len(chunk)), "  from: " + ", ".join(chunk)]
    L += ["", "## 2. Human words kept", ""]
    for q in sorted({a["question"] for a in f["answers"]}):
        L.append("- ANS-%s | answer | The human answered %s." % (q, q))
    for r in f["rules"]["accepted"]:
        L.append("- ACC-%s | rule | The human accepted %s." % (r["id"], r["id"]))
    for r in f["rules"]["declined"]:
        L.append("- DEC-%s | declined-rule | The human declined %s." % (r["id"], r["id"]))
    for r in f["findings"]:
        if r["state"] == "open":
            L.append("- FND-%d-%d | finding | Open: %s." % (r["round"], r["index"], r["id"]))
    open(os.path.join(out, "records", "design.md"), "w").write("\n".join(L) + "\n")
    p = f["plan"]
    M = ["# Ledger", "", "## Built"]
    for key, name in (("built", "Built"), ("inflight", "In flight"), ("left", "Left")):
        if key != "built":
            M += ["", "## " + name]
        M.append("- LU-%s | %s | Units %s." % (key, key, ", ".join(p["units"][key]) or "none"))
        ck = {"built": "closed", "inflight": "open", "left": "left"}[key]
        M.append("- LK-%s | %s | Checkpoints %s." % (key, key, ", ".join(p["checkpoints"][ck]) or "none"))
    c = p["kind_counts"]
    M += ["", "## What the old flow approved",
          "- LM | note | %d units, %d checks, %d checkpoints, %d hand-overs and %d plan settings." % tuple(
              c.get(k, 0) for k in ("unit", "check", "checkpoint", "handoff", "plan_settings"))]
    open(os.path.join(out, "ledger.md"), "w").write("\n".join(M) + "\n")
    print("wrote %s" % out)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
