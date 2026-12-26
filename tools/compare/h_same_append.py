#!/usr/bin/env python3
"""Same append: one command that writes lines does the same to the disk in the same order, and a kill leaves the same.

    h_same_append.py OLD NEW [--only NAME] [--kills 4]

Each case prepares a project in which an append has more to do than write its line: messages of the human wait, a last
line is torn, a log is damaged, lines of another machine stand in it, the table of an older engine has to be carried
over, a file cannot be written. Then one command writes. It is run again and killed before each thing it does to the
disk, and the next commands of the session have to make the same of what is left.

Not seen here: a message that comes in after the command wrote those that waited and before its own line. A test of the
engine has that (`append_section`).
"""
import json
import os
import shutil
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, Mask, World, copy_tree, difference, masked, read_tree, shape, text_difference  # noqa: E402
from d_same_sync import LOG, Net, changes, edit_seal, in_words  # noqa: E402

WS = "factory/spaces/log/events.jsonl"
UNTIED = "untied-session-0001"
ADD = ["cleanup", "add", "copy", "/tmp/new", "--why", "Made for new"]
HOOK = ["hooks", "add", "stop", "--reminder", "Look at the list."]
STATUS = ["status"]


def state(n):
    return next(p.parent for p in n.first.state.rglob("key"))


def prompt(n, text, session=World.MAIN):
    return json.dumps({"session_id": session, "cwd": str(n.first.root), "permission_mode": "default",
                       "hook_event_name": "UserPromptSubmit", "prompt": text})


def cut_short(n, text, session=World.MAIN):
    """The human speaks and the hook is killed right after the message was saved, so it waits."""
    w = n.first
    trace = n.base / "cut.trace"
    env = dict(w.env(session), BF_KILL_TRACE=str(trace))
    keep = n.base.parent / (n.base.name + ".cut")
    copy_tree(n.base, keep)
    w.engine.run(["human-turn"], w.root, env, prompt(n, text, session))
    steps = trace.read_text().splitlines()
    at = next(i for i, s in enumerate(steps) if "rename" in s and "follow-" in s) + 2
    copy_tree(keep, n.base)
    shutil.rmtree(keep)
    said = w.engine.run(["human-turn"], w.root, dict(env, BF_KILL_AT=str(at)), prompt(n, text, session))
    w.typed(text, session)
    trace.unlink(missing_ok=True)
    assert said[0] == -9 and list(w.state.rglob("turn-*.json")), "no message waits: %s" % (said,)


def torn(n, path):
    with open(n.first.root / path, "ab") as f:
        f.write(b'{"kind":"cleanup.added","key":"C-')


def broken(n, path):
    file = n.first.root / path
    file.write_bytes(edit_seal(file.read_bytes()))


def take_after_told(n):
    """The command says first what is wrong, and only words said after that take the log."""
    n.bf("first", "human-turn", stdin=prompt(n, "Take the log then."))
    n.bf("first", "head", "accept", "--quote", "Take the log then.")
    n.bf("first", "human-turn", stdin=prompt(n, "Take the log."))


def from_elsewhere(n, more=()):
    """Lines of the other machine's workspace log stand in the file, and nobody took them in."""
    n.must("second", *HOOK)
    n.must("second", "sync")
    for args in more:
        n.must("second", *args)
    n.first.git("fetch", "-q")
    got = n.first.git("show", "origin/main:" + WS)
    (n.first.root / WS).write_text(got)


# Each case prepares the disk and gives the command, what it reads and its session.
def plain(n):
    return ADD, "", World.MAIN


def a_hook(n):
    return HOOK, "", World.MAIN


def a_hook_goes(n):
    n.must("first", *HOOK)
    return ["hooks", "remove", "H-1", "--why", "done"], "", World.MAIN


def a_message(n):
    return ["human-turn"], prompt(n, "I have looked at it."), World.MAIN


def a_message_untied(n):
    return ["human-turn"], prompt(n, "A thought from here.", UNTIED), UNTIED


def messages_wait(n):
    cut_short(n, "The word goodbye matters most to me.")
    cut_short(n, "And so does hello.")
    return ADD, "", World.MAIN


def messages_wait_twice(n):
    """The files of messages that the log holds already are left over."""
    cut_short(n, "The word goodbye matters most to me.")
    kept = {f: f.read_bytes() for f in n.first.state.rglob("turn-*.json")}
    n.must("first", *ADD)
    for f, data in kept.items():
        f.write_bytes(data)
    cut_short(n, "And so does hello.")
    return ["cleanup", "add", "copy", "/tmp/newer", "--why", "Made for newer"], "", World.MAIN


def only_done_waits(n):
    cut_short(n, "The word goodbye matters most to me.")
    kept = {f: f.read_bytes() for f in n.first.state.rglob("turn-*.json")}
    n.must("first", *ADD)
    for f, data in kept.items():
        f.write_bytes(data)
    return STATUS, "", World.MAIN


def untied_waits(n):
    cut_short(n, "A thought from here.", UNTIED)
    return HOOK, "", World.MAIN


def torn_intent(n):
    torn(n, LOG)
    return ADD, "", World.MAIN


def torn_workspace(n):
    torn(n, WS)
    return HOOK, "", World.MAIN


def torn_and_waits(n):
    cut_short(n, "The word goodbye matters most to me.")
    torn(n, LOG)
    return ["human-turn"], prompt(n, "And so does hello."), World.MAIN


def foreign(n):
    from_elsewhere(n)
    return ["human-turn"], prompt(n, "A thought from here.", UNTIED), UNTIED


def foreign_hook(n):
    from_elsewhere(n)
    return HOOK, "", World.MAIN


def old_table(n):
    """The table of an engine from before: a file of the state folder and no line."""
    n.must("first", *HOOK)
    s = state(n)
    copy = json.loads((s / "hooks.copy.json").read_text())
    (s / "hooks.table.json").write_text(json.dumps(copy["table"]).replace("the list.", "the old list."))
    (s / "hooks.carried").unlink(missing_ok=True)
    return HOOK, "", World.MAIN


def old_table_unread(n):
    s = state(n)
    (s / "hooks.table.json").write_text("{ no table")
    (s / "hooks.carried").unlink(missing_ok=True)
    return ["human-turn"], prompt(n, "A thought from here.", UNTIED), UNTIED


def ended_mark(n):
    n.must("first", *HOOK)
    s = state(n)
    copy = json.loads((s / "hooks.copy.json").read_text())
    copy["ended"] = {"H-1": "it fired"}
    (s / "hooks.copy.json").write_text(json.dumps(copy))
    return ["human-turn"], prompt(n, "A thought from here.", UNTIED), UNTIED


def copy_cannot_be_written(n):
    f = state(n) / "hooks.copy.json"
    f.unlink(missing_ok=True)
    f.mkdir()
    (f / "in-the-way").write_text("x")
    return HOOK, "", World.MAIN


def table_cannot_be_written(n):
    f = next(f for f in n.first.root.rglob("guard*.json") if ".git/" not in str(f))
    f.unlink()
    f.mkdir()
    (f / "in-the-way").write_text("x")
    return ADD, "", World.MAIN


def damaged(n):
    broken(n, LOG)
    return ADD, "", World.MAIN


def damaged_and_waits(n):
    cut_short(n, "The word goodbye matters most to me.")
    broken(n, LOG)
    return ["human-turn"], prompt(n, "And so does hello."), World.MAIN


def damaged_flag(n):
    n.says("first", "I am away until tomorrow.")
    n.must("first", "word", "--absent", "--quote", "I am away until tomorrow.")
    broken(n, LOG)
    return ["human-turn"], prompt(n, "I am back."), World.MAIN


def damaged_workspace(n):
    broken(n, WS)
    return HOOK, "", World.MAIN


def taken(n):
    broken(n, LOG)
    take_after_told(n)
    return ["head", "accept", "--quote", "Take the log."], "", World.MAIN


def taken_short(n):
    file = n.first.root / LOG
    file.write_bytes(b"".join(file.read_bytes().splitlines(True)[:-1]))
    take_after_told(n)
    return ["head", "accept", "--quote", "Take the log."], "", World.MAIN


def taken_both(n):
    broken(n, LOG)
    broken(n, WS)
    take_after_told(n)
    return ["head", "accept", "--quote", "Take the log."], "", World.MAIN


def new_intent(n):
    n.says("first", "Another tool that sorts.")
    return ["intent", "new", "sort", "--quote", "Another tool that sorts."], "", World.MAIN


def approved(n):
    n.must("first", "gate", "open", "design-1", "--kind", "design")
    n.must("first", "page", "set", "gate-design-1", "https://pages.example.invalid/1")
    n.says("first", "Yes, the design is right, approved.")
    return ["gate", "approve", "design-1", "--quote", "Yes, the design is right, approved."], "", World.MAIN


def goes_elsewhere(n):
    new_intent(n)
    n.must("first", "intent", "new", "sort", "--quote", "Another tool that sorts.")
    n.says("first", "Use intent main.")
    return ["intent", "use", "main", "--quote", "Use intent main."], "", World.MAIN


CASES = [v for k, v in list(globals().items()) if callable(v) and getattr(v, "__module__", "") == __name__
         and k not in ("state", "prompt", "cut_short", "torn", "broken", "take_after_told", "from_elsewhere")]
AFTER = [(STATUS, World.MAIN), (["hooks", "list", "--json"], World.MAIN), (["human-turn"], World.MAIN), (ADD, World.MAIN),
         (HOOK, World.MAIN), (["human-turn"], UNTIED), (["waiting"], World.MAIN), (["log", "--verify"], World.MAIN)]


def main():
    c = Comparison(__doc__.splitlines()[0], [("--only", str, "", "one case by its name"),
                                             ("--kills", int, 4, "at most so many kills in a case, 0 for all of them"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])
    codes = {}
    lock = threading.Lock()

    def run(engine, at, start, given, now, kill=0):
        copy_tree(start, at)
        n = Net(at, engine)
        args, stdin, session = given
        mask = Mask()
        trace = at.parent / (at.name + ".trace")
        trace.unlink(missing_ok=True)
        n.first.now = now + 5
        env = dict(n.first.env(session), BF_KILL_TRACE=str(trace))
        if kill:
            env["BF_KILL_AT"] = str(kill)
        said = engine.run(args, n.first.root, env, stdin)
        if kill and said[0] == -9:
            with lock:
                c.count("kills")
        out = [("bf " + " ".join(args), [("the answer", mask("exit %s\n%s\n%s" % said))] + masked(read_tree(at), mask))]
        for k, (more, who) in enumerate(AFTER if kill else []):
            n.first.now += 5
            text = prompt(n, "Said afterwards, %d." % k, who) if more == ["human-turn"] else ""
            answer = engine.run(more, n.first.root, n.first.env(who), text)
            out.append(("then bf " + " ".join(more), [("the answer", mask("exit %s\n%s\n%s" % answer))] + masked(read_tree(at), mask)))
        return out, trace.read_text().splitlines() if trace.exists() else [], said[0]

    def compare(where, old, new):
        for (step, a), (_, b) in zip(old, new):
            found = difference(a, b)
            if found:
                with lock:
                    c.differs("%s, after %s" % (where, step), found)
                return

    def one(k):
        case = CASES[k]
        at = c.work / ("at-%d" % k)
        n = Net(at, c.old)
        n.make()
        try:
            given = case(n)
        except (AssertionError, SystemExit, StopIteration) as e:
            with lock:
                c.differs(case.__name__, ["setting up failed: %r" % (e,)])
            return
        start = c.work / "ready" / case.__name__
        copy_tree(at, start)
        now = n.first.now
        old, steps, code = run(c.old, at, start, given, now)
        new, new_steps, _ = run(c.new, at, start, given, now)
        with lock:
            c.count("cases")
            c.count("steps", len(steps))
            codes[case.__name__] = (code, len(steps))
        compare(case.__name__, old, new)
        said = ["\n".join(shape(in_words(s)) for s in x) for x in (steps, new_steps)]
        if said[0] != said[1]:
            with lock:
                c.differs(case.__name__ + ", what is done to the disk and in which order", text_difference(*said))
        chosen = [i for i in range(2, len(steps) + 1) if changes(steps[i - 2])]
        if c.args.kills and len(chosen) > c.args.kills:
            chosen = [chosen[i * len(chosen) // c.args.kills] for i in range(c.args.kills)]
        for i in chosen:
            a, _, _ = run(c.old, at, start, given, now, i)
            b, _, _ = run(c.new, at, start, given, now, i)
            compare("%s, killed before step %d (%s)" % (case.__name__, i, shape(in_words(steps[i - 1]))[:160]), a, b)
        shutil.rmtree(at, ignore_errors=True)

    chosen = [k for k, v in enumerate(CASES) if c.args.only in ("", v.__name__)]
    with ThreadPoolExecutor(c.args.jobs) as pool:
        for done in [pool.submit(one, k) for k in chosen]:
            done.result()
    print("exit code and steps: " + ", ".join("%s %s/%d" % (k, *v) for k, v in sorted(codes.items())))
    c.end({"cases": len(chosen), "steps": 5 * len(chosen), "kills": 4 * len(chosen)})


if __name__ == "__main__":
    main()
