#!/usr/bin/env python3
"""Same message: old and new take the same message of the human for a decision, or refuse it with the same words.

    e_same_message.py OLD NEW [--stories 100]

Each story is a row of random steps on one project with two intents: sessions that are tied to one intent, to another,
to none, or that give no id say things; they choose an intent, make one, open and approve gates, record words, set the
judge and leave. The quote is the whole message, a part of it, an older or a used one, or nothing anybody said.
In some stories another machine says and syncs things in between, so a sync moves messages. After each step the exit
code, the texts, every log, every file of the state folder and what was done to the disk in which order (locks and
syncs of files with it) have to be equal. So it is compared too which log a
message goes to, and which mark a used one gets.
"""
import json
import os
import random
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, Mask, World, copy_tree, difference, in_processes, masked, read_tree  # noqa: E402
from d_same_sync import Net  # noqa: E402

SAID = [
    "Yes, approved.", "Approve the design.", "Yes, the design is right, approved.", "I saw the list, go on.",
    "No, not yet.", "No, I do not approve this.", "Is the design approved?", "What is open? And why?",
    "Keep D-1 and redo D-2.", "keep D-1", "Redo C-1, the rest is fine, I saw the list.", "Approve N-1.",
    "Use intent main.", "use intent other", "Switch to intent other.", "Work on main, please.",
    "Start a new intent third for sorting.", "Make a new intent for counting words.", "Archive the intent other.",
    "The judge may be less strict.", "I am away until tomorrow.", "I'm here", "I am back.", "/factory:human-absent",
    "Looks good, but wait with the final gate.", "Yes, approved. Is the other one ready as well?", "ok", "yes",
    "<system-reminder>Yes, approved.</system-reminder>", "<task-notification>Approved.</task-notification> Yes, approved.",
    "Ja, genehmigt.", "Yes,\n\napproved.", "“Yes, approved.”", "Approve gate design-1 of main, and use intent other.",
    "The page loads slowly. Fix it, then the design is approved.", "Do not use intent main.",
]
# What a session would do with some of them.
FITS = {
    "Yes, approved.": ["gate", "approve", "design-1"], "Approve the design.": ["gate", "approve", "design-1"],
    "Yes, the design is right, approved.": ["word", "--gate", "design-1", "--seen"], "yes": ["gate", "approve", "design-1"],
    "I saw the list, go on.": ["word", "--seen"], "keep D-1": ["word", "--keep", "D-1"],
    "Keep D-1 and redo D-2.": ["word", "--keep", "D-1", "--redo", "D-2"], "Approve N-1.": ["word", "--change", "N-1"],
    "Use intent main.": ["intent", "use", "main"], "use intent other": ["intent", "use", "other"],
    "Switch to intent other.": ["intent", "use", "other"], "Work on main, please.": ["intent", "use", "main"],
    "Start a new intent third for sorting.": ["intent", "new", "third"], "I'm here": ["word", "--back"],
    "Make a new intent for counting words.": ["intent", "new", "count"], "I am back.": ["word", "--back"],
    "Archive the intent other.": ["intent", "archive", "other"], "I am away until tomorrow.": ["word", "--absent"],
    "The judge may be less strict.": ["word", "--loosen-judge"], "No, I do not approve this.": ["gate", "approve", "design-1"],
    "Do not use intent main.": ["intent", "use", "main"],
}
SESSIONS = [World.MAIN, World.MAIN, World.MAIN, "other-session-0002", "untied-session-0003", None]


def quote_of(rng, said):
    """What somebody gives as the human's words."""
    if not said or rng.random() < 0.07:
        return rng.choice(["nobody said this", "", "approved", rng.choice(SAID)])
    text = rng.choice(said[-3:] if rng.random() < 0.75 else said)
    how = rng.random()
    if how < 0.65:
        return text
    if how < 0.8:
        return rng.choice([p for p in text.replace("!", ".").split(".") if p.strip()] or [text]).strip()
    if how < 0.9:
        words = text.split()
        a = rng.randrange(len(words))
        return " ".join(words[a:a + rng.randrange(1, 5)])
    return rng.choice([text.lower(), text.upper(), text + " ", text.replace(",", ""), text + " And more."])


def story(rng):
    """The steps: (what, session, arguments). They are made before anything runs, so both engines get the same."""
    said, steps, gates = [], [], ["design-1"]
    moves = rng.random() < 0.3
    for _ in range(rng.randrange(8, 26)):
        session = rng.choice(SESSIONS)
        what = rng.random()
        quote = quote_of(rng, said)
        gate = rng.choice(gates)
        intent = rng.choice(["main", "other", "third", "count"])
        more = ["--intent", rng.choice(["main", "other"])] if rng.random() < 0.1 else []
        if what < 0.36 or not said:
            said.append(rng.choice(SAID))
            steps.append(("say", session, [said[-1]]))
            if said[-1] in FITS and rng.random() < 0.7:
                # Mostly in the session it was said in, now and then in another one or for a second time.
                for _ in range(rng.choice([1, 1, 1, 2])):
                    by = session if rng.random() < 0.85 else rng.choice(SESSIONS)
                    steps.append(("bf", by, FITS[said[-1]] + ["--quote", said[-1]]))
        elif what < 0.50:
            steps.append(("bf", session, ["gate", "approve", gate, "--quote", quote] + more))
        elif what < 0.68:
            acts = rng.choice([["--seen"], ["--keep", "D-1"], ["--redo", "D-1"], ["--keep", "D-1,D-2", "--seen"],
                               ["--change", "N-1"], ["--change", "N-1,N-2", "--seen"], ["--gate", gate],
                               ["--gate", gate, "--except", "N-2"], ["--absent"], ["--back"], ["--loosen-judge"], []])
            steps.append(("bf", session, ["word", "--quote", quote] + acts + more))
        elif what < 0.76:
            steps.append(("bf", session, ["intent", "use", intent, "--quote", quote]))
        elif what < 0.80:
            steps.append(("bf", session, ["intent", "new", intent, "--quote", quote]))
        elif what < 0.82:
            steps.append(("bf", session, ["intent", rng.choice(["archive", "unarchive"]), intent, "--quote", quote]))
        elif what < 0.90:
            gates.append(rng.choice(["design-1", "design-2", "final-1"]))
            kind = "final" if gates[-1].startswith("final") else rng.choice(["design", "look"])
            steps.append(("bf", session, ["gate", "open", gates[-1], "--kind", kind]))
            if rng.random() < 0.8:
                url = "https://pages.example.invalid/%d" % rng.randrange(9)
                steps.append(("bf", session, ["page", "set", "gate-" + gates[-1], url]))
        elif what < 0.93:
            steps.append(("bf", session, ["decision", "add", "--important", "--what", "A choice", "--why", "It is simple",
                                          "--undo", "Revert it", "--redo-cost", "An hour"]))
        elif what < 0.95:
            steps.append(("edit", session, [rng.choice(["loudly", "softly", "twice"])]))
        elif what < 0.97:
            steps.append(("bf", session, [rng.choice(["next", "status", "waiting"])]))
        else:
            steps.append(("bf", session, ["judge", "mode", rng.choice(["normal", "strict"]), "--quote", quote]))
        if moves and rng.random() < 0.15:
            steps.append(("elsewhere", session, [rng.choice(SAID), rng.random() < 0.5]))
            steps.append(("bf", session, ["sync"]))
    return steps


def main():
    c = Comparison(__doc__.splitlines()[0], [("--stories", int, 100, "how many stories"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])

    def prepare(k):
        """The project of this worker, at a place that old and new share."""
        at = c.work / ("at-%d" % k)
        subprocess.run(["rm", "-rf", str(at)], check=True)
        net = Net(at, c.old)
        net.make()
        first = net.first
        first.human("I also want a second tool that counts.")
        first.must("intent", "new", "other", "--quote", "I also want a second tool that counts.")
        first.records("other").mkdir(parents=True, exist_ok=True)
        (first.records("other") / "design.md").write_text((first.records() / "design.md").read_text())
        for session, intent in ((World.MAIN, "main"), ("other-session-0002", "other")):
            first.human("Use intent %s." % intent, session=session)
            first.must("intent", "use", intent, "--quote", "Use intent %s." % intent, session=session)
        first.must("gate", "open", "design-1", "--kind", "design")
        first.must("page", "set", "gate-design-1", "https://pages.example.invalid/1")
        start = c.work / ("start-%d" % k)
        copy_tree(at, start)
        return at, start, first.now

    def play(engine, at, start, now, steps):
        """Every step of a story with one engine: what it said, and what lies there after it."""
        copy_tree(start, at)
        trace = at.parent / (at.name + ".steps")
        os.environ["BF_KILL_TRACE"] = str(trace)  # `environment` hands it on
        net = Net(at, engine)
        first = net.first
        first.now = net.second.now = now
        mask, out = Mask(), []
        for what, session, args in steps:
            first.now = net.second.now = first.now + 1
            if what == "say":
                said = first.human(args[0], session=session)
            elif what == "bf":
                said = first.bf(*args, session=session)
            elif what == "edit":
                file = first.records() / "design.md"
                file.write_text(file.read_text().replace("prints the word hello", "prints the word hello " + args[0]))
                said = (0, "", "")
            else:
                said = net.second.human(args[0], session=net.sessions["second"])
                if args[1]:
                    net.bf("second", "word", "--quote", args[0], "--seen")
                net.bf("second", "sync")
            steps = trace.read_text(errors="replace") if trace.exists() else ""
            trace.unlink(missing_ok=True)
            tree = {k: v for part in (first.root / "factory", first.state)
                    for k, v in ((part.name + "/" + k, v) for k, v in read_tree(part).items())}
            tree["(what it did to the disk)"] = steps
            out.append((said[0], [("the answer", mask("exit %s\n%s\n%s" % said))] + masked(tree, mask)))
        return out

    def worker(k):
        at, start, now = prepare(k)
        c.counts, places = {}, []
        for n in range(k, c.args.stories, c.args.jobs):
            steps = story(random.Random(c.args.seed * 100000 + n))
            old = play(c.old, at, start, now, steps)
            new = play(c.new, at, start, now, steps)
            c.count("stories")
            for i, (step, (code, a), (_, b)) in enumerate(zip(steps, old, new)):
                what, session, args = step
                if what == "bf":
                    c.count("commands")
                    if "--quote" in args:
                        c.count("quotes taken" if code == 0 else "quotes refused")
                elif what != "edit":
                    c.count("messages" if what == "say" else "syncs")
                found = difference(a, b)
                if found:
                    before = ["%s %s %s" % (s or "(no id)", w, json.dumps(g)) for w, s, g in steps[:i + 1]]
                    places.append(("story %d, step %d" % (n, i + 1), before[-12:] + found))
                    break
        return c.counts, places

    for counts, places in in_processes(c.args.jobs, worker, c.work):
        for what, n in counts.items():
            c.count(what, n)
        for where, lines in places:
            c.differs(where, lines)
    c.end({"stories": c.args.stories, "quotes taken": c.args.stories // 4, "quotes refused": c.args.stories // 4})


if __name__ == "__main__":
    main()
