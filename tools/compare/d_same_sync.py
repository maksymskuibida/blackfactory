#!/usr/bin/env python3
"""Same sync: old and new leave the same behind when machines share a project, and when a sync is cut off.

    d_same_sync.py OLD NEW [--only NAME] [--kills 12]

One remote and three machines: the first, a second one with the key, and a reader without it. Each case brings them
to a state by the commands of the old engine. Then `bf sync` runs, once with each engine, and after it the next sync
of the same machine and one of another. Compared after each: exit code, texts, every file of every machine (logs, heads, quick
copies), the commits, and every branch of the remote.

Then the sync is run again and killed before each single thing it does to the disk, a program it starts (git)
included. Compared: what lies there, and what the next sync makes of it.
"""
import json
import os
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor, wait
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, Mask, World, copy_tree, difference, masked, read_tree, shape, text_difference  # noqa: E402

SECOND = "7d2e4a10-aaaa-bbbb-cccc-1234567890ab"
LOG = "factory/spaces/default/intents/main/log/events.jsonl"


class Net:
    """The three machines and the remote, below one folder."""

    def __init__(self, base, engine):
        self.base = Path(base)
        self.first = World(base, engine, "first")
        self.second = World(base, engine, "second")
        self.reader = World(base, engine, "reader")
        self.bare = self.base / "remote.git"
        self.sessions = {"first": World.MAIN, "second": SECOND, "reader": SECOND}

    def make(self):
        self.first.begin()
        self.first.git("init", "-q", "--bare", "-b", "main", str(self.bare))
        self.first.git("remote", "add", "origin", str(self.bare))
        self.first.git("push", "-q", "-u", "origin", "main")
        self.must("first", "sync")
        for world in (self.second, self.reader):
            self.first.git("clone", "-q", str(self.bare), str(world.root))
            for key, value in (("user.name", "Compare"), ("user.email", "compare@example.invalid")):
                world.git("config", key, value)
            world.state.mkdir()
        copy_tree(self.first.state, self.second.state)
        self.says("second", "Use intent main.")
        self.must("second", "intent", "use", "main", "--quote", "Use intent main.")
        self.must("second", "sync")

    def bf(self, name, *args, **more):
        world = getattr(self, name)
        # Each command one second after the last, so that the lines have an order.
        self.first.now = self.second.now = self.reader.now = world.now + 1
        return world.bf(*args, session=self.sessions[name], **more)

    def must(self, name, *args):
        code, out, err = self.bf(name, *args)
        if code != 0:
            sys.exit("setting up failed on %s: bf %s\n%s%s" % (name, " ".join(args), out, err))

    def says(self, name, text, session=None):
        world = getattr(self, name)
        self.first.now = self.second.now = self.reader.now = world.now + 1
        code, out, err = world.human(text, session=session or self.sessions[name])
        if code != 0:
            sys.exit("setting up failed on %s: the human says %r\n%s%s" % (name, text, out, err))

    def adds(self, name, what):
        self.must(name, "cleanup", "add", "copy", "/tmp/" + what, "--why", "Made for " + what)

    def on_remote(self, change, path=LOG):
        """A commit on the remote that no engine made: `change` gets the bytes of the file and gives the new ones."""
        world = World(self.base, self.first.engine, "by-hand")
        self.first.git("clone", "-q", str(self.bare), str(world.root))
        file = world.root / path
        file.write_bytes(change(file.read_bytes()))
        world.git("-c", "user.name=x", "-c", "user.email=x@example.invalid", "commit", "-q", "-a", "-m", "by hand")
        world.git("push", "-q")
        subprocess.run(["rm", "-rf", str(world.root)], check=True)

    def refuse(self, pattern):
        hook = self.bare / "hooks/update"
        hook.parent.mkdir(exist_ok=True)
        hook.write_text('#!/bin/sh\ncase "$1" in %s) echo "this branch takes no push" >&2; exit 1 ;; esac\n' % pattern)
        hook.chmod(0o755)


def gate_and_word(net, name, gate):
    """The human approves a gate on this machine."""
    net.must(name, "gate", "open", gate, "--kind", "design")
    net.must(name, "page", "set", "gate-" + gate, "https://pages.example.invalid/" + gate)
    net.says(name, "Yes, the design is right, approved.")
    net.must(name, "gate", "approve", gate, "--quote", "Yes, the design is right, approved.")


def edit_seal(data):
    lines = data.decode().splitlines()
    last = json.loads(lines[-1])
    last["h"] = "0" * len(last["h"])
    return ("\n".join(lines[:-1] + [json.dumps(last)]) + "\n").encode()


def nothing(net):
    pass


def here_only(net):
    net.adds("first", "one")


def there_only(net):
    net.adds("second", "two")
    net.must("second", "sync")


def parted(net):
    there_only(net)
    net.adds("first", "one")
    net.adds("first", "one-more")


def parted_human_there(net):
    net.says("second", "The word goodbye matters most to me.")
    parted(net)


def parted_human_here(net):
    parted(net)
    net.says("first", "I have looked at it.")
    net.adds("first", "after-the-message")


def parted_human_both(net):
    gate_and_word(net, "second", "design-2")
    net.must("second", "sync")
    gate_and_word(net, "first", "design-1")


def parted_one_gate(net):
    gate_and_word(net, "second", "design-1")
    net.must("second", "sync")
    gate_and_word(net, "first", "design-1")


def parted_workspace(net):
    """Messages of sessions that are tied to no intent lie in the log of the workspace."""
    net.says("second", "A thought from the other machine.", session="untied-session-0001")
    net.must("second", "sync")
    net.says("first", "A thought from here.", session="untied-session-0002")


def parted_intents(net):
    net.says("second", "Another tool that counts.")
    net.must("second", "intent", "new", "count", "--quote", "Another tool that counts.")
    net.must("second", "sync")
    net.says("first", "Another tool that sorts.")
    net.must("first", "intent", "new", "sort", "--quote", "Another tool that sorts.")


def remote_cut(net):
    there_only(net)
    net.must("first", "sync")
    net.adds("first", "one")
    net.on_remote(lambda d: b"".join(d.splitlines(True)[:-2]))


def remote_torn(net):
    parted(net)
    net.on_remote(lambda d: d[:-20])


def remote_foreign(net):
    parted(net)
    net.on_remote(edit_seal)


def torn_here(net):
    parted(net)
    with open(net.first.root / LOG, "ab") as f:
        f.write(b'{"kind":"cleanup.added","key":"C-')


def foreign_here(net):
    net.adds("first", "one")
    file = net.first.root / LOG
    file.write_bytes(edit_seal(file.read_bytes()))


def waiting_branch(net):
    """The remote takes nothing on its main branch, so the second machine's lines wait on a branch of their own."""
    net.refuse("refs/heads/main")
    net.adds("second", "two")
    net.bf("second", "sync")
    (net.bare / "hooks/update").unlink()
    net.adds("first", "one")


def refused(net):
    parted(net)
    net.refuse("refs/heads/main")


def refused_everywhere(net):
    parted(net)
    net.refuse("*")


def beside(net):
    """The checkout is on another branch than the one that holds the factory's state."""
    parted(net)
    net.first.git("switch", "-q", "-c", "feature")
    (net.first.root / "app.txt").write_text("app, changed\n")
    net.first.git("commit", "-q", "-m", "the feature", "app.txt")


def one_record(net):
    record = "factory/spaces/default/intents/main/records/design.md"
    for name, word in (("second", "loudly"), ("first", "softly")):
        file = getattr(net, name).root / record
        file.write_text(file.read_text().replace("prints the word hello", "prints the word hello " + word))
        if name == "second":
            net.must("second", "sync")


def rule_files(net):
    (net.second.root / "CLAUDE.md").write_text("# Rules\n\n- Errors go to the error stream.\n")
    net.second.commit("rules by hand")
    net.second.git("push", "-q")
    (net.first.root / "AGENTS.md").write_text("# Rules\n\n- Short names.\n")
    net.adds("first", "one")


def reader_hands_back(net):
    folder = net.reader.root / "factory/spaces/default/intents/main/handbacks"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "job").write_text("state: done\nbranch: job\n\nIt is built.\n")
    parted(net)


def product_changes(net):
    parted(net)
    (net.first.root / "app.txt").write_text("changed and not for the factory\n")
    (net.first.root / "staged.txt").write_text("staged\n")
    net.first.git("add", "staged.txt")


# What git is asked without a change to anything on the disk.
READS = {"rev-parse", "ls-files", "ls-tree", "cat-file", "show", "log", "status", "diff", "for-each-ref", "merge-base",
         "rev-list", "check-ignore", "check-attr", "diff-tree", "diff-index", "ls-remote", "show-ref", "version", "var"}


def in_words(step):
    """A line of the trace for a reader: of a call of git without the settings that every call has."""
    if not step.startswith("start "):
        return step
    out, skip = [], False
    for word in step[len("start "):].replace(" ", "\x1f", 1).split("\x1f"):
        if skip or word in ("-c", "-C"):
            skip = not skip
        elif word.strip():
            out.append(word.strip())
    return "start " + " ".join(out)


def changes(step):
    """Whether this step may leave something else on the disk than it found."""
    words = in_words(step).split()
    if words[0] in ("sync", "lock", "unlock"):
        return False
    return not (words[0] == "start" and words[1].endswith("git") and len(words) > 2 and words[2] in READS)


# The case, the machine that syncs, the machine that syncs after it, and whether the sync is also killed.
CASES = [
    (nothing, "first", "second", False), (here_only, "first", "second", True), (there_only, "first", "second", True),
    (parted, "first", "second", True), (parted_human_there, "first", "second", False),
    (parted_human_here, "first", "second", False), (parted_human_both, "first", "second", True),
    (parted_one_gate, "first", "second", False), (parted_workspace, "first", "second", True),
    (parted_intents, "first", "second", False), (remote_cut, "first", "second", False),
    (remote_torn, "first", "second", False), (remote_foreign, "first", "second", False),
    (torn_here, "first", "second", True), (foreign_here, "first", "second", False),
    (waiting_branch, "first", "second", True), (refused, "first", "second", True),
    (refused_everywhere, "first", "second", False), (beside, "first", "second", True),
    (one_record, "first", "second", False), (rule_files, "first", "second", False),
    (reader_hands_back, "reader", "first", True), (product_changes, "first", "second", False),
]


def main():
    c = Comparison(__doc__.splitlines()[0], [("--only", str, "", "one case by its name"),
                                             ("--kills", int, 12, "at most so many kills in a case, 0 for all of them"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])
    places = threading.local()
    count = iter(range(1000))
    ready = c.work / "ready"
    lock = threading.Lock()

    def base():
        """The folder of this worker. The paths are part of what is compared, so old and new share it."""
        if not hasattr(places, "base"):
            with lock:
                places.base = c.work / ("at-%d" % next(count))
        return places.base

    def prepared(case):
        """A tree of this case at this worker's place, kept beside it to start from again and again."""
        at = base()
        subprocess.run(["rm", "-rf", str(at)], check=True)
        net = Net(at, c.old)
        net.make()
        case(net)
        start = ready / at.name / case.__name__
        copy_tree(at, start)
        return at, start, net.first.now

    def run(engine, at, start, now, order, kill=0):
        """The syncs of one engine from the start: what each said and left."""
        copy_tree(start, at)
        net = Net(at, engine)
        mask = Mask()
        trace = at.parent / (at.name + ".trace")
        trace.unlink(missing_ok=True)
        out = []
        for n, (name, args) in enumerate(order):
            world = getattr(net, name)
            world.now = now + 10 * (n + 1)
            env = world.env(net.sessions[name])
            if n == 0:
                env.update(BF_KILL_TRACE=str(trace))
                if kill:
                    env["BF_KILL_AT"] = str(kill)
            said = engine.run(args, world.root, env)
            if n == 0 and said[0] == -9:
                c.count("kills")
            out.append(("bf %s on %s" % (" ".join(args), name),
                        [("the answer", mask("exit %s\n%s\n%s" % said))] + masked(read_tree(at), mask)))
        steps = trace.read_text().splitlines() if trace.exists() else []
        return out, steps

    def compare(where, old, new):
        for (step, a), (_, b) in zip(old, new):
            found = difference(a, b)
            if found:
                c.differs("%s, after %s" % (where, step), found)
                return

    def one(entry):
        case, name, other, kills = entry
        try:
            at, start, now = prepared(case)
        except SystemExit as e:
            c.differs(case.__name__, [str(e)])
            return
        order = [(name, ["sync"]), (name, ["sync"]), (other, ["sync"]), (name, ["log", "--verify"])]
        old, steps = run(c.old, at, start, now, order)
        new, new_steps = run(c.new, at, start, now, order)
        c.count("cases")
        c.count("steps", len(steps))
        compare(case.__name__, old, new)
        said = ["\n".join(shape(in_words(s)) for s in one) for one in (steps, new_steps)]
        if said[0] != said[1]:
            c.differs(case.__name__ + ", what is done to the disk and in which order", text_difference(*said))
        if not kills:
            return
        # A kill after a step that only reads leaves what the kill before it left.
        longer = max(steps, new_steps, key=len)
        chosen = [k for k in range(2, len(longer) + 1) if changes(longer[k - 2])]
        if c.args.kills and len(chosen) > c.args.kills:
            chosen = [chosen[i * len(chosen) // c.args.kills] for i in range(c.args.kills)]
        for k in chosen:
            pool.submit(killed, case, k, name, steps, order[:2] + order[3:]).add_done_callback(raised)

    def raised(done):
        if done.exception():
            c.differs("the comparison itself", [repr(done.exception())])

    def killed(case, k, name, steps, order):
        at = base()
        start = ready / at.name / case.__name__
        now_file = ready / at.name / (case.__name__ + ".now")
        if not start.exists():
            _, _, now = prepared(case)
            now_file.write_text(str(now))
        elif not now_file.exists():
            now_file.write_text(str(prepared(case)[2]))
        now = int(now_file.read_text())
        old, _ = run(c.old, at, start, now, order, k)
        new, _ = run(c.new, at, start, now, order, k)
        before = shape(in_words(steps[k - 1]))[:200] if k <= len(steps) else "the end"
        compare("%s, killed before step %d (%s)" % (case.__name__, k, before), old, new)

    chosen = [e for e in CASES if c.args.only in ("", e[0].__name__)]
    with ThreadPoolExecutor(c.args.jobs) as pool:
        # Each case hands its kills to the same pool before it ends, and leaving the block waits for those.
        started = [pool.submit(one, e) for e in chosen]
        for case in started:
            case.add_done_callback(raised)
        wait(started)
    c.end({"cases": len(chosen), "steps": 20 * len(chosen), "kills": 2 * sum(e[3] for e in chosen)})


if __name__ == "__main__":
    main()
