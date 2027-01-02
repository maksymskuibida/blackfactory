#!/usr/bin/env python3
"""Released engines and the build of the day in turns on one project, on one machine and on two that hold the same key and sync.

Usage: BF=/path/to/bf record/versions-meet.py [VERSION...]      (without a version: the oldest and the newest released one)

BF is the engine under test. A released engine is built from this repository's own history: the tag v<version>, or else the commit that
released-engines.txt names. Nothing of it is downloaded. Cargo fetches crates only where this machine lacks them. A built engine is kept in
target/released-engines, under its commit. When one cannot be had, this ends with exit code 2 and says why: nothing is left out.

What is checked does not rest on what an engine says of itself. Every entry has words of its own, the script remembers under which id the
human read them, and after each yes it compares the open lists by these words. VERIFY_SCRATCH names the folder for what is written.
"""

import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
TABLE = HERE / "released-engines.txt"
KEPT = REPO / "target" / "released-engines"
# The kinds of line that give an entry an id by a count, and the field that holds it.
COUNTED = {"decision.added": "id", "policy.noticed": "id", "rulefile.proposed": "id", "cleanup.added": "key", "hook.added": "id"}


def stop(why):
    print(f"cannot run: {why}", file=sys.stderr)
    print("PASS 0 / FAIL 1")
    sys.exit(2)


# ---------------------------------------------------------------------------------------------------
# The released engines


def commit_of(version, named):
    """The commit that a version was released from, by its tag or by the table."""
    for name in (f"refs/tags/v{version}", named):
        o = subprocess.run(["git", "-C", str(REPO), "rev-parse", "--verify", "--quiet", f"{name}^{{commit}}"], capture_output=True, text=True)
        if o.returncode == 0:
            return o.stdout.strip()
    stop(f"this repository holds neither the tag v{version} nor the commit {named}. Fetch the whole history (`git fetch --unshallow --tags`), "
         f"or mend the line of {version} in {TABLE.relative_to(REPO)}")


def number(version):
    return [int(part) for part in version.split(".")]


def said_version(binary):
    o = subprocess.run([str(binary), "--version", "--json"], capture_output=True, text=True)
    return json.loads(o.stdout)["version"] if o.returncode == 0 else f"nothing (exit {o.returncode})"


def released(version, named):
    """The engine of a released version, built from its commit unless it was built before."""
    commit = commit_of(version, named)
    binary = KEPT / commit / "bf"
    began = time.time()
    if not binary.exists():
        KEPT.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=KEPT) as tmp:
            source = Path(tmp) / "source"
            source.mkdir()
            tar = subprocess.run(["git", "-C", str(REPO), "archive", commit], capture_output=True)
            if tar.returncode != 0 or subprocess.run(["tar", "-x", "-C", str(source)], input=tar.stdout).returncode != 0:
                stop(f"the files of {commit} could not be read: {tar.stderr.decode()}")
            # Built for a short build and not for a fast engine. One folder for all of them, so the crates are built once.
            env = dict(os.environ, CARGO_TARGET_DIR=str(KEPT / "build"), CARGO_PROFILE_DEV_OPT_LEVEL="0", CARGO_PROFILE_DEV_DEBUG="0")
            env.setdefault("CARGO_BUILD_JOBS", "4")
            try:
                o = subprocess.run(["cargo", "build", "--locked", "-p", "bf", "--bin", "bf"], cwd=source, env=env, capture_output=True, text=True)
            except FileNotFoundError:
                stop(f"there is no cargo here to build the engine {version} with")
            if o.returncode != 0:
                stop(f"the engine {version} does not build from {commit}:\n{o.stderr[-3000:]}")
            (Path(tmp) / "done").mkdir()
            shutil.copy2(KEPT / "build" / "debug" / "bf", Path(tmp) / "done" / "bf")
            if not binary.parent.exists():
                os.rename(Path(tmp) / "done", binary.parent)
    if said_version(binary) != version:
        stop(f"the engine built from {commit} says that it is {said_version(binary)} and not {version}. Mend its line in {TABLE.relative_to(REPO)}")
    print(f"engine {version}: from the commit {commit[:10]}, {time.time() - began:.0f} s")
    return str(binary)


# ---------------------------------------------------------------------------------------------------
# What the checks count


class Told(threading.local):
    """What the checks of one story said. The stories run side by side, each in a thread of its own."""

    def __init__(self):
        self.lines = []


TOLD = Told()


def check(what, is_good, more=""):
    TOLD.lines.append(f"  {'ok  ' if is_good else 'FAIL'}  {what}")
    if not is_good:
        TOLD.lines.extend(f"        | {line}" for line in str(more).splitlines()[:25])


def words_of(row):
    """What an entry says, without the id, which a sync may change. Every entry of the stories has words of its own."""
    kind = re.sub("^BF", "", row["id"]).split("-")[0]
    if kind == "D":
        return ("decision", row["what"])
    if kind == "P":
        return ("policy", row.get("now"))
    if kind in ("RP", "RC"):
        return (kind, row.get("was"), row.get("now"))
    return (kind, row["what"])


def named(words):
    """Entries for a line of the output."""
    return "; ".join(sorted(" ".join(str(x).replace("\n", " ") for x in w if x) for w in words)) or "nothing"


# ---------------------------------------------------------------------------------------------------
# The machines


class Machine:
    """A clone with a state folder and a session of its own. `uses` says which engine files entries, syncs and records words there."""

    def __init__(self, net, name, session, uses):
        self.net, self.name, self.session, self.uses, self.engine = net, name, session, uses, uses["file"]
        self.is_twice = False
        self.root, self.state, self.home = (net.dir / name / x for x in ("project", "state", "home"))
        self.home.mkdir(parents=True)

    def turn(self, act):
        """What comes next is this act: `file`, `sync` or `word`."""
        self.engine = self.uses[act]

    def run(self, args, payload=None, engine=None):
        label, binary = engine or self.engine
        env = dict(os.environ, BF_STATE_HOME=str(self.state), HOME=str(self.home), CLAUDE_CONFIG_DIR=str(self.home / ".claude"),
                   BF_SESSION=self.session, GIT_CONFIG_GLOBAL=str(self.net.dir / "gitconfig"))
        env.pop("CLAUDE_CODE_SESSION_ID", None)
        o = subprocess.run([binary, *args], cwd=self.root, env=env, input=json.dumps(payload) if payload else "", capture_output=True, text=True)
        o.all = o.stdout + o.stderr
        with open(self.net.dir / "transcript.txt", "a") as f:
            f.write(f"{self.name}, engine {label} $ bf {shlex.join(args)}\nexit {o.returncode}\n{o.all[:4000]}\n")
        return o

    def must(self, *args, **more):
        o = self.run(args, **more)
        if o.returncode != 0:
            raise RuntimeError(f"{self.name}, engine {self.engine[0]}: bf {shlex.join(args)}: exit {o.returncode}\n{o.all}")
        return o

    def payload(self, event, **more):
        return {"session_id": self.session, "cwd": str(self.root), "permission_mode": "default", "hook_event_name": event, **more}

    def claude(self, *args, judge=False):
        """A call as the harness makes it: the guard sees it first, which is how the engine knows who shows what to whom."""
        who = {"agent_id": "judge-1", "agent_type": "judge"} if judge else {}
        call = {"tool_name": "Bash", "tool_use_id": "t-1", "tool_input": {"command": "bf " + shlex.join(args)}, **who}
        said = self.run(["guard", "--root", str(self.root)], self.payload("PreToolUse", **call))
        if '"deny"' in said.stdout:
            raise RuntimeError(f"the guard denies bf {shlex.join(args)}: {said.all}")
        o = self.run(args)
        self.run(["hook", "post-tool"], self.payload("PostToolUse", **call))
        return o

    def types(self, text):
        """The human types a message. Claude Code writes its row after the hooks ran."""
        for hook in (["hook", "prompt"], ["human-turn"]):
            self.must(*hook, payload=self.payload("UserPromptSubmit", prompt=text))
        rows = self.net.dir / "transcripts" / "typed"
        rows.mkdir(parents=True, exist_ok=True)
        row = {"type": "user", "promptId": "typed", "origin": {"kind": "human"}, "promptSource": "typed", "turnOrigin": "human",
               "message": {"role": "user", "content": text}}
        with open(rows / f"{self.session}.jsonl", "a") as f:
            f.write(json.dumps(row) + "\n")

    def ends_turn(self):
        """The end of a turn. A reminder holds the first stop back."""
        for _ in range(3):
            if '"block"' not in self.must("hook", "stop", payload=self.payload("Stop")).stdout:
                return
        raise RuntimeError("the turn does not end")

    def write(self, rel, text):
        file = self.root / rel
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)

    def lines(self):
        """Every line of every log, with the log it lies in."""
        for file in sorted(self.root.glob("factory/**/events.jsonl")):
            for line in file.read_text().splitlines():
                yield str(file.relative_to(self.root)), json.loads(line)

    def open_list(self, engine=None):
        """The open entries, id to words. The data form counts as shown to nobody."""
        rows = json.loads(self.must("decision", "list", "--json", engine=engine).stdout)["open"]
        ids = [r["id"] for r in rows]
        if len(set(ids)) != len(ids) and not self.is_twice:
            self.is_twice = True
            check(f"{self.name}: no id stands twice on the open list", False, ids)
        return {r["id"]: words_of(r) for r in rows}

    def reads(self):
        """The human reads the checklist, with the text of the policy, and the list. What they read, id to words."""
        for args in (["next"], ["decision", "list"]):
            o = self.claude(*args)
            if o.returncode != 0:
                raise RuntimeError(o.all)
        return self.open_list()

    def decides(self, what):
        self.turn("file")
        self.must("decision", "add", "--important", "--what", what, "--why", "It is short.", "--undo", "Split it.", "--redo-cost", "An hour.")
        return ("decision", what)

    def proposes(self, rule):
        self.turn("file")
        self.must("rule", "propose", "--level", "factory", "--text", rule, "--why", "It was asked twice.")

    def edits_policy(self, text):
        """The human edits the policy by hand between two turns and keeps the change. The engine then files that it changed."""
        self.turn("file")
        self.ends_turn()
        self.write("factory/policy.md", f"# Policy\n\n{text}\n")
        self.types("Go on.")
        found = [i for i, w in self.reads().items() if w[0] == "RC" and text in (w[2] or "")]
        if len(found) != 1:
            raise RuntimeError(f"the change of the policy is not on the list: {self.open_list()}")
        self.types(f"Keep {found[0]}.")
        o = self.claude("word", "--quote", f"Keep {found[0]}.", "--keep", found[0])
        if o.returncode != 0:
            raise RuntimeError(o.all)
        new = [w for w in self.open_list().values() if w[0] == "policy" and text in (w[1] or "")]
        if len(new) != 1:
            raise RuntimeError(f"no entry on the edit of the policy: {self.open_list()}")

    def promise(self, promises):
        text = "".join(f"- {i} | promise | {says}\n" for i, says in promises.items())
        self.write("factory/spaces/default/intents/demo/records/design.md", f"# Design\n\n{text}")

    def judged(self, item):
        """A judge says that the edit of this promise changes what was approved, so it waits for the human."""
        token = json.loads(self.claude("verdict", "ask", "--json").stdout)["token"]
        file = self.net.dir / "verdict.md"
        file.write_text(f"- {item} | change | It promises more than the approved text.\n")
        o = self.claude("verdict", "give", "--token", token, "--file", str(file), judge=True)
        if o.returncode != 0:
            raise RuntimeError(o.all)

    def syncs(self):
        self.turn("sync")
        o = self.claude("sync")
        check(f"{self.name}, engine {self.engine[0]}: the sync goes through", o.returncode == 0, o.all)

    def opens_gate(self):
        """Open the gate and link its page. What the page shows of the open list, id to words."""
        self.turn("file")
        data = json.loads(self.must("gate", "open", "plan", "--kind", "design", "--json").stdout)["data_json"]
        self.must("page", "set", "gate-plan", "https://example.com/plan")
        on_page = {}
        for section in json.loads(Path(data).read_text())["sections"]:
            for item in [i for g in section.get("groups", []) for i in g["items"] if section.get("engine")]:
                facts = {f["k"]: f["value"] for f in item.get("facts", [])}
                found = facts.get("id", item["id"])
                on_page[found] = words_of({"id": found, "what": item["text"], "was": facts.get("was"), "now": facts.get("now")})
        return on_page

    def word(self, text, *acts, may_close, must_close=None, types=True):
        """A yes. It closes nothing but `may_close`, and all of `must_close` unless that is None: then a "no" is right too."""
        before = self.open_list()
        if types:
            self.types(text)
        o = self.claude("word", "--quote", text, *acts)
        after = set(self.open_list().values())
        closed = {w for w in before.values() if w not in after}
        what = f"{self.name}, engine {self.engine[0]}: \"{text}\""
        check(f"{what} closes nothing else than what was shown", closed <= set(may_close), f"closed: {named(closed)}\nshown: {named(may_close)}\n{o.all}")
        if must_close is not None:
            check(f"{what} closes {named(must_close)}", o.returncode == 0 and set(must_close) <= closed, o.all)
        elif o.returncode != 0:
            check(f"{what} is refused with closing nothing", o.returncode == 2 and not closed, o.all)
        self.net.closed |= closed
        return o


class Net:
    """A project on a first machine, its remote, and a second machine that came with a copy of the key."""

    def __init__(self, scratch, name, first, second):
        self.dir = Path(tempfile.mkdtemp(prefix=f"{name}.", dir=scratch)).resolve()
        self.closed = set()
        (self.dir / "gitconfig").write_text("[user]\nname = Somebody\nemail = somebody@example.invalid\n[init]\ndefaultBranch = main\n[gc]\nauto = 0\n")
        a = self.a = Machine(self, "machine one", "11111111-aaaa-4bbb-8ccc-000000000001", first)
        a.state.mkdir()
        a.root.mkdir()
        self.git(a.root, "init", "-q")
        a.write("app.txt", "app\n")
        a.write("CLAUDE.md", "# Rules\n\nBe kind.\n")
        a.write(".claude/agents/judge.md", (REPO / "harness/claude/agents/judge.md").read_text())
        self.commit("The product")
        a.must("init", "--name", "demo")
        policy = a.root / "factory/policy.toml"
        policy.write_text(re.sub(r"(?m)^transcript_root = .*$", f'transcript_root = "{self.dir}/transcripts"', policy.read_text()))
        a.write("factory/policy.md", "# Policy\n\nAsk before a release.\n")
        a.types("I want a small demo.")
        a.must("intent", "new", "demo", "--quote", "I want a small demo.")
        # More than the policy gets edits in a story, because an edit takes the next of these ids.
        says = ["It works.", "It is fast.", "It is small.", "It is quiet.", "It is plain.", "It is free.", "It is old.", "It is light."]
        self.promises = {f"P-{n}": says for n, says in enumerate(says, 1)}
        a.promise(self.promises)
        self.commit("The factory")
        self.git(self.dir, "init", "-q", "--bare", "remote.git")
        self.git(a.root, "remote", "add", "origin", str(self.dir / "remote.git"))
        self.git(a.root, "push", "-q", "-u", "origin", "main")
        a.ends_turn()
        a.types("Go on.")
        a.syncs()
        self.b = a
        if second:
            b = self.b = Machine(self, "machine two", "22222222-aaaa-4bbb-8ccc-000000000002", second)
            self.git(self.dir, "clone", "-q", "remote.git", str(b.root))
            shutil.copytree(a.state, b.state)
            b.types("Work on demo.")
            o = b.claude("intent", "use", "demo", "--quote", "Work on demo")
            if o.returncode != 0:
                raise RuntimeError(o.all)
            b.ends_turn()
            b.types("Go on.")

    def git(self, folder, *args):
        env = dict(os.environ, GIT_CONFIG_GLOBAL=str(self.dir / "gitconfig"))
        o = subprocess.run(["git", *args], cwd=folder, env=env, capture_output=True, text=True)
        if o.returncode != 0:
            raise RuntimeError(f"git {args}: {o.stderr}")

    def commit(self, message):
        self.git(self.a.root, "add", "-A")
        self.git(self.a.root, "commit", "-q", "-m", message)

    def machines(self):
        return [self.a] if self.b is self.a else [self.a, self.b]

    def meet(self):
        """Both machines have all lines of each other."""
        for m in (self.a, self.b, self.a) if self.b is not self.a else (self.a,):
            m.syncs()

    def agree(self, filed):
        """After a sync: each id is there once, and every engine on every machine reads the same open list."""
        for m in self.machines():
            seen, twice = {}, []
            for log, line in m.lines():
                found = line.get(COUNTED.get(line["kind"], ""))
                if found and (log, found) in seen:
                    twice.append(f"{log}: {found} in the lines {seen[log, found]} and {line['seq']}")
                seen[log, found] = line["seq"]
            check(f"{m.name}: every id stands for one entry", not twice, "\n".join(twice))
        lists = {(m.name, e[0]): set(m.open_list(engine=e).values()) for m in self.machines() for e in self.engines}
        first = next(iter(lists.values()))
        check("every engine on every machine reads the same open list", all(x == first for x in lists.values()),
              "\n".join(f"{k}: {named(v)}" for k, v in lists.items()))
        want = set(filed) - self.closed
        have = {w for w in first if w[0] == "decision"}
        check("the decisions that no yes closed are open, and no other", have == want, f"open: {named(have)}\nnot closed by a yes: {named(want)}")


# ---------------------------------------------------------------------------------------------------
# The story


def story(scratch, name, engines, today, first, second):
    net = Net(scratch, re.sub(r"[^a-z0-9.]+", "-", name.lower()), first, second)
    net.engines = engines
    a, b = net.a, net.b
    filed = set()

    # The first gate. Its page shows the first entries, and the yes closes them.
    filed.add(a.decides("The data lies in one file."))
    page = a.opens_gate()
    a.word("I approve the plan.", "--gate", "plan", may_close=page.values(), must_close=[w for w in page.values() if w[0] in ("decision", "policy")])
    net.meet()
    net.agree(filed)

    # Both machines file entries of each kind while they do not know of each other.
    for m, tag in ((a, "one"), (b, "two")):
        for what in ("The table is blue, says", "The list is short, says"):
            filed.add(m.decides(f"{what} {tag}."))
        m.proposes(f"Be brief, says {tag}.")
        if m is a or b is not a:
            m.must("cleanup", "add", "copy", str(net.dir / f"copy-{tag}"), "--why", "A copy for a look.")
    b.edits_policy("Ask before a release and before a purchase.")
    read = b.reads()
    mine = next(i for i, w in read.items() if w == ("decision", "The table is blue, says two."))

    # The human answers from the list they read, and the sync comes before the words are recorded.
    b.types(f"Keep {mine}.")
    net.meet()
    net.agree(filed)
    b.turn("word")
    b.word(f"Keep {mine}.", "--keep", mine, may_close=[read[mine]], types=False)

    # A yes by name to an entry of each kind, on both machines, after the list was read.
    for m in net.machines():
        m.turn("word")
        read = m.reads()
        picked = next(i for i, w in read.items() if w[0] == "decision")
        m.word(f"Keep {picked}.", "--keep", picked, may_close=[read[picked]], must_close=[read[picked]])
        m.turn("word")
        read = m.reads()
        picked = next((i for i, w in read.items() if w[0] == "RP"), None)
        if picked:
            m.word(f"No to {picked}.", "--decline", picked, may_close=[read[picked]], must_close=[read[picked]])
        net.meet()
        net.agree(filed)
    a.turn("word")
    read = a.reads()
    picked = next(i for i, w in read.items() if w[0] == "policy")
    a.word(f"Keep {picked}.", "--keep", picked, may_close=[read[picked]], must_close=[read[picked]])
    net.meet()

    shared_id(net, today)
    net.meet()
    net.agree(filed)

    # The last yes. What came after the page was made is on no page, and stays.
    page = a.opens_gate()
    late = b.decides("The name is long.")
    filed.add(late)
    if b is not a:
        net.b.syncs()
    a.turn("word")
    a.word("I approve the plan.", "--gate", "plan", may_close=page.values(), must_close=[w for w in page.values() if w[0] in ("decision", "policy")])
    net.meet()
    net.agree(filed)
    check("what was filed after the page was made is still open", late in a.open_list().values(), a.open_list())


def shared_id(net, today):
    """A promise and an edit of the policy can have one id, because the engine counts its edits `P-1`, `P-2` and a record may number its
    promises so. Words with that id close the edit that the command names, and only when it was shown: otherwise the engine refuses and
    names both. They never go to the promise. The words go through the engine under test, because a released one cannot be mended."""
    a, b = net.a, net.b
    writer, reader = (b, a) if b.uses["file"] != today else (a, b)
    uses = [dict(m.uses) for m in (writer, reader)]
    writer.uses["file"] = next(e for e in net.engines if e != today)
    reader.uses["word"] = today

    def next_id():
        edits = [line["id"] for _, line in writer.lines() if line["kind"] == "policy.noticed" and line["id"].startswith("P-")]
        return f"P-{max([int(e.split('-')[1]) for e in edits], default=0) + 1}"

    def promise_changes(item):
        reader.turn("word")
        net.promises[item] += " It is also blue."
        reader.promise(net.promises)
        reader.judged(item)

    def policy_changes(item):
        writer.edits_policy(f"Ask before everything, says {item}.")
        if reader is not writer:
            writer.syncs()
            reader.syncs()
        reader.turn("word")

    def both_wait(item, shown):
        """The two with this id, which both wait: the change of the promise and the edit of the policy."""
        rows = reader.open_list()
        change, edit = rows.get(f"chg-{item}"), rows.get(item)
        if not change or not edit or edit[0] != "policy":
            raise RuntimeError(f"{item} does not stand for a promise and an edit of the policy that both wait ({shown} shown): {rows}")
        return change, edit

    def means(item, shown, one, other):
        reader.word(f"Keep {item}.", "--keep", item, may_close=[one], must_close=[one])
        check(f"{reader.name}: {shown} {item} was shown, so the other one still waits", other in reader.open_list().values(), reader.open_list())

    def is_refused(item, shown):
        change, edit = both_wait(item, shown)
        o = reader.word(f"Keep {item}.", "--keep", item, may_close=[])
        # Named is the edit by what it is, and the promise by the sentence that it has now.
        names_both = "policy" in o.all and net.promises[item] in o.all
        check(f"{reader.name}, engine {reader.engine[0]}: {shown} with the id {item} was shown, so the words are refused and both are named",
              o.returncode == 2 and names_both, o.all)
        rows = reader.open_list().values()
        check(f"{reader.name}: after that \"no\" both with the id {item} still wait", change in rows and edit in rows, reader.open_list())

    item = next_id()
    promise_changes(item)
    reader.reads()
    policy_changes(item)
    is_refused(item, "only the promise")

    item = next_id()
    policy_changes(item)
    reader.reads()
    promise_changes(item)
    change, edit = both_wait(item, "only the edit of the policy")
    means(item, "only the edit of the policy", edit, change)

    item = next_id()
    policy_changes(item)
    promise_changes(item)
    is_refused(item, "neither")

    item = next_id()
    policy_changes(item)
    promise_changes(item)
    reader.reads()
    change, edit = both_wait(item, "both")
    means(item, "both", edit, change)
    writer.uses, reader.uses = uses


def main():
    if "BF" not in os.environ:
        stop("set BF to the engine under test")
    bf = str(Path(os.environ["BF"]).resolve())
    if not os.access(bf, os.X_OK):
        stop(f"BF is no program: {bf}")
    rows = [line.split() for line in TABLE.read_text().splitlines() if line.strip() and not line.startswith("#")]
    known = dict(rows)
    shipped = re.search(r"(?m)^versions (.*)$", (REPO / "harness/claude/released.txt").read_text()).group(1).split()
    lacks = [v for v in shipped if v not in known and number(v) > number(rows[0][0])]
    if lacks:
        stop(f"{TABLE.relative_to(REPO)} has no line for {', '.join(lacks)}, which was released")
    versions = sys.argv[1:] or list(dict.fromkeys([rows[0][0], rows[-1][0]]))
    unknown = [v for v in versions if v not in known]
    if unknown:
        stop(f"{TABLE.relative_to(REPO)} has no line for {', '.join(unknown)}")
    old = [(v, released(v, known[v])) for v in versions]
    today = ("of the day", bf)
    for version, binary in old:
        if hashlib.sha256(Path(binary).read_bytes()).digest() == hashlib.sha256(Path(bf).read_bytes()).digest():
            stop(f"BF is the released engine {version} itself")
    print(f"engine of the day: {said_version(bf)}")
    scratch = Path(os.environ.get("VERIFY_SCRATCH") or tempfile.mkdtemp(prefix="versions-meet."))
    scratch.mkdir(parents=True, exist_ok=True)
    began = time.time()

    def uses(file, sync, word):
        return {"file": file, "sync": sync, "word": word}

    stories = []
    for e in old:
        stories += [
            (f"{e[0]} on machine one, the day on machine two", uses(e, e, e), uses(today, today, today)),
            (f"the day on machine one, {e[0]} on machine two", uses(today, today, today), uses(e, e, e)),
            (f"on both machines the day files and {e[0]} syncs", uses(today, e, today), uses(today, e, today)),
            (f"on both machines {e[0]} files and the day syncs", uses(e, today, e), uses(e, today, e)),
            (f"one machine, where {e[0]} files and the day records the words", uses(e, e, today), None),
            (f"one machine, where the day files and {e[0]} records the words", uses(today, today, e), None),
        ]

    def told(one):
        name, first, second = one
        TOLD.lines = []
        try:
            story(scratch, name, old + [today], today, first, second)
        except (RuntimeError, StopIteration, KeyError, ValueError) as e:
            check(f"the story runs to its end: {name}", False, f"{type(e).__name__}: {e}")
        return TOLD.lines

    passed = failed = 0
    with ThreadPoolExecutor(4) as side_by_side:
        for (name, _, _), lines in zip(stories, side_by_side.map(told, stories)):
            print("\n".join([f"\n== {name}", *lines]))
            passed += sum(line.startswith("  ok") for line in lines)
            failed += sum(line.startswith("  FAIL") for line in lines)
    print(f"\ntranscripts: {scratch}\nthe stories took {time.time() - began:.0f} s")
    print(f"PASS {passed} / FAIL {failed}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
