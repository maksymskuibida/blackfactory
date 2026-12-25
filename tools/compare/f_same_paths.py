#!/usr/bin/env python3
"""Same paths: old and new take every path for the same thing, and every log for one of the same flow.

    f_same_paths.py OLD NEW [--mixed 6000]

Asked are all names that the engine knows below a factory's folder, and many that it does not: in another case, with
dots, with double strokes, behind a link, as a backup or as litter, in the folder of an intent, of a space and of the
factory. Compared: the kind of the file, whether it is a rule file and of which space, how the disk spells it, how it
stands in a list and in a command. Then the first lines of logs, and runs on the disk with such logs.
"""
import json
import random
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, text_difference  # noqa: E402

FOLDERS = ["", "spaces", "spaces/s", "spaces/log", "spaces/seen", "spaces/.s", "spaces/s/intents", "spaces/s/intents/i",
           "spaces/s/intents/.i", "spaces/s/intents/i~", "spaces/s/code", "spaces/s/templates", "spaces/s/rules",
           "records", "jobs", "handbacks", "from", "log", "data", "receipts", "evidence", "legal", "mockups", "deep/er"]
NAMES = ["records", "jobs", "handbacks", "from", "log", "receipts", "evidence", "data", "legal", "ledger.json",
         "ledger.md", "idea.md", "request.md", "wave.json", "rules.md", "policy.toml", "policy.md", "checks.json",
         "config.toml", "workspace.toml", "licences.toml", "slowness.md", "events.jsonl", "a.md", "one", "One", "a b",
         "RULES.md", "Policy.toml", "Records", "key", "notes.txt", ".hidden", "..", ".", "", "x.tmp", "x.swp", "x.lock",
         "x~", "a.md.bak", "a.md.bak.1", "a.md.bak.x", "settings.json", "settings.local.json", ".bf-harness", "ä.md",
         "it's", "~", "-x", "_x", "9.a-b_c", "$HOME", "a\"b", "a\nb"]
OUTSIDE = ["CLAUDE.md", "claude.md", ".claude/CLAUDE.md", ".claude/rules", ".claude/rules/a.md", ".claude/rules/.a.md",
           ".claude/rules/deep/a.md", ".claude/settings.json", ".claude/settings.local.json", "CLAUDE.local.md",
           ".claude/rules/a.md.bak", ".claude/rules/a.md.bak.12", "docs/a.md", "docs/./a.md", "docs//a.md", "./docs/a.md/",
           "Docs/A.md", "link/a.md", "docs/../a.md", "../x", "/etc", "~/x", ".git/config", "a/.git/x", "gone/a.md", ""]
ROOTS = [[], ["CLAUDE.md", ".claude/CLAUDE.md", ".claude/rules"], ["docs", "link/a.md"], [""]]
FIRST = ['{"kind":"intent.begun"}', '{"seq":1,"kind":"intent.begun","format":1}', '{"kind":"project.init"}', "not json",
         "[]", '{"kind":7}', "{}", '{"kind":"INTENT.BEGUN"}', "\ufeff" + '{"kind":"intent.begun"}', "null"]


def questions(rng, top, mixed):
    paths = [f + "/" + n if f else n for f in FOLDERS for n in NAMES]
    paths += [p + "/deep.md" for p in paths] + OUTSIDE
    parts = sorted({part for p in paths for part in p.split("/")})
    paths += ["/".join(rng.choices(parts, k=rng.randint(1, 7))) for _ in range(mixed)]
    for path in paths:
        yield {"path": path, "factory": "factory", "roots": rng.choice(ROOTS), "top": top}
        for factory in ("factory", "a/factory"):
            yield {"path": factory + "/" + path, "factory": factory, "roots": rng.choice(ROOTS), "top": top}
    for path in OUTSIDE:
        for roots in ROOTS:
            yield {"path": path, "factory": "factory", "roots": roots, "top": top}


def logs():
    yield ""
    for first in FIRST:
        for before in ("", "\n", "  \n\n", " "):
            for after in ("", "\n", '\n{"kind":"intent.begun"}\n'):
                yield before + first + after
    # The longest first line that is read is 64 KiB.
    for size in (65000, 65500, 65536, 66000, 140000):
        yield '{"kind":"intent.begun","x":"%s"}\n' % ("x" * size)
        yield " " * size + '{"kind":"intent.begun"}\n'
        yield "\n" * size + '{"kind":"intent.begun"}\n'


def project(top):
    """A project with files to be spelled, and one run for each first line."""
    for path in ("docs/a.md", ".claude/rules/a.md", "factory/spaces/s/rules.md", "factory/policy.toml"):
        (top / path).parent.mkdir(parents=True, exist_ok=True)
        (top / path).write_text("x\n")
    (top / "CLAUDE.md").write_text("x\n")
    (top / "link").symlink_to("docs")
    runs = [["s", "none"], ["none", "none"], ["", ""], ["s", ""], ["..", ".."], ["s", "a/b"], ["S", "run-0"]]
    for n, text in enumerate(logs()):
        folder = top / "factory/spaces/s/intents" / ("run-%d" % n) / "log"
        folder.mkdir(parents=True)
        (folder / "events.jsonl").write_text(text)
        runs.append(["s", "run-%d" % n])
    # The first intent of an old project lies directly below the factory's folder.
    (top / "factory/log").mkdir()
    (top / "factory/log/events.jsonl").write_text('{"kind":"project.init"}\n')
    return runs + [["default", "first"], ["default", "main"], ["s", "first"]]


def main():
    c = Comparison(__doc__.splitlines()[0], [("--mixed", int, 6000, "how many paths of parts put together")])
    top = c.work / "project"
    runs = project(top)
    asked = list(questions(random.Random(c.args.seed), str(top), c.args.mixed))
    c.count("paths", len(asked))
    more = [{"log": text} for text in logs()] + [{"top": str(top), "run": run} for run in runs]
    c.count("logs", len(more))
    asked += more
    text = "".join(json.dumps(a) + "\n" for a in asked)
    said = []
    for engine in (c.old, c.new):
        p = subprocess.run([engine.probe, "paths"], input=text, capture_output=True, text=True)
        lines = p.stdout.splitlines()
        if p.returncode != 0 or len(lines) != len(asked):
            c.differs("the %s helper" % engine.name, ["it ended after %d of %d answers" % (len(lines), len(asked)),
                                                      p.stderr[-2000:]])
        said.append(lines)
    for a, old, new in zip(asked, *said):
        if old != new:
            c.differs("asked: " + json.dumps(a)[:300], text_difference(old, new))
    c.count("different answers", len(set(said[0])))
    kinds = {json.loads(line).get("kind") for line in said[0][:c.counts["paths"]]}
    c.count("kinds of file", len(kinds - {None}))
    old_runs = [json.loads(line) for line in said[0][-len(runs):]]
    c.count("old runs", sum(1 for r in old_runs if r["old"]))
    c.end({"paths": 5000, "different answers": 1000, "kinds of file": 8, "old runs": 20})


if __name__ == "__main__":
    main()
