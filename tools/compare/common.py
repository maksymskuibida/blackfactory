"""What the comparisons share: the two engines, the scratch folder, reading a tree, and the report.

An engine is a folder with the programs `bf` and `compare_probe`, both of a test build, and `bf-release`, as it is
shipped (`build.sh` makes all three). Both
engines run in the same folder, one after the other, on the same files, with the same clock. So nearly everything has
to be equal byte for byte. What is made at random or holds the time of git (tokens, ids, commits, seals over them)
is given a number in the order in which it first appears: two trees are equal when the same things stand in the
same places, whatever they are called.
"""
import argparse
import difflib
import json
import os
import pickle
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

NOW = 1767225600  # the first second of 2026, the clock of every run

HEX = re.compile(r"(?<![0-9A-Za-z])[0-9a-f]{7,64}(?![0-9A-Za-z])")
# A file that is written and then renamed has the number of its process, and so has a message that waited.
PID = re.compile(r"(?:\.taken|bf-index-|\.output-)\d+|\.tmp-\d+-(?=[a-z])|\.tmp\d+-\d+|(?<=[-.a-z])P{2,8}(?![A-Za-z])|(?<!\d)\d{15,20}-\d+-(?=[0-9a-f])")
# How long a check ran, as data and in a sentence, and how busy the machine was.
SPAN = re.compile(r"((?:seconds|load)\"?\s*[=:]\s*|failed \d+, (?=[0-9.]+ s in all))[0-9][0-9.e-]*")
# The number of a process, and how long a log is, as a quick copy keeps it: such a number in the log makes it a byte
# longer or shorter.
LENGTH = re.compile(r'("pid":|"len":|"stamp":\[|"about":\{"lines":\[|"log":")\d+')
# A time of the disk in parts of a second. A seal can be all digits too, so only what begins like a time of today. The folder
# of a sync has a random name, which can be all digits too.
STAMP = re.compile(r"(?<![0-9A-Za-z])(?<!bf-sync-)1[6-9]\d{13,18}(?![0-9A-Za-z])")
TIME = re.compile(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d)?(\.\d+)?(Z| ?[+-]\d\d:?\d\d)?")


def steady(text):
    """The text without what no run repeats and nothing else names."""
    return LENGTH.sub(r"\1<length>", SPAN.sub(r"\1<span>", STAMP.sub("<stamp>", PID.sub("<process>", text))))


class Mask:
    """Gives every random or timed word a number by the order in which it is met. One for each side of a comparison."""

    def __init__(self):
        self.known = {}

    def __call__(self, text):
        return self._replaced(text, lambda key: self.known.setdefault(key, len(self.known) + 1))

    def known_in(self, text):
        """The same with a blank for every word that has no number yet, and none gets one."""
        return self._replaced(text, lambda key: self.known.get(key, 0))

    def _replaced(self, text, number_of):
        def number(m):
            # A commit is often written short: the first seven letters name it.
            key = m.group(0)[:7]
            if key.startswith("17672") and len(m.group(0)) == 10:
                return m.group(0)  # the seconds of the fixed clock
            return "<%d>" % number_of(key)

        def when(m):
            return m.group(0) if m.group(0).startswith("2026-01-01") else "<time>"

        return HEX.sub(number, steady(TIME.sub(when, text)))


def shape(text):
    """The text with every random word blanked, to sort by."""
    return HEX.sub("#", steady(TIME.sub("#", text)))


# Files that hold the place of a file on the disk (its inode and its times) to know it again. They are only a faster
# way to what the logs say. Whether each is there is compared, and what it answers is compared by the commands.
CACHES = re.compile(r"(^|/)(cache|state\.cache|[^/]*\.(memo|cache|lock))(/|$)|(^|/)lock$|\.lock$|(^|/)look\.stamps")


def read_tree(root, skip=()):
    """Every file below `root` but git's own, as {path: text}. A repository is given as what git says of it."""
    out = {}
    root = Path(root)
    for folder, folders, files in os.walk(root):
        here = Path(folder)
        rel = here.relative_to(root)
        folders.sort()
        if ".git" in folders or (here / "HEAD").is_file() and (here / "objects").is_dir():
            out[str(rel / "(git)")] = git_state(here)
        if ".git" in folders:
            folders.remove(".git")
        if (here / "HEAD").is_file() and (here / "objects").is_dir():
            folders[:] = []
            continue
        folders[:] = [f for f in folders if str(rel / f) not in skip]
        if not folders and not files:
            out[str(rel) + "/"] = "(empty folder)"
        for name in files:
            path = here / name
            key = str(rel / name)
            if key in skip:
                continue
            if path.is_symlink():
                out[key] = "(link) " + os.readlink(path)
            elif CACHES.search(key):
                out[key] = "(cache)"
            else:
                out[key] = path.read_bytes().decode("utf-8", errors="backslashreplace")
    return out


def git_state(repo):
    """The branches, the commits by content, and what is staged, changed and not tracked. Of a bare repository also
    every file of every branch, because no working tree shows them."""
    def ask(*args):
        p = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, errors="backslashreplace")
        return p.stdout if p.returncode == 0 else "(git: %s) %s" % (p.returncode, p.stderr)

    refs = ask("for-each-ref", "--format=%(objectname) %(refname) %(symref)")
    commits = {}
    for entry in ask("log", "--all", "--format=%H%x00%P%x00tree %T by %an <%ae>%n%B%x01").split("\x01"):
        name, _, rest = entry.strip("\n").partition("\0")
        if name:
            parents, _, text = rest.partition("\0")
            commits[name] = (parents.split(), text)
    # From each branch along the first parents: git's own order goes by time, which two runs do not share.
    parts, seen = [refs], set()
    todo = [line.split()[0] for line in reversed(refs.splitlines())]
    while todo:
        name = todo.pop()
        if name in commits and name not in seen:
            seen.add(name)
            parents, text = commits[name]
            parts.append("commit %s of %s\n%s" % (name, " ".join(parents), text))
            todo += reversed(parents)
    if (repo / ".git").exists():
        parts += [ask("symbolic-ref", "-q", "HEAD"), ask("status", "--porcelain=v1", "--untracked-files=all"),
                  ask("diff", "--cached"), ask("stash", "list"), ask("worktree", "list", "--porcelain")]
        left = [n for n in ("MERGE_HEAD", "rebase-merge", "rebase-apply", "index.lock", "CHERRY_PICK_HEAD")
                if (repo / ".git" / n).exists()]
        parts.append("left behind: %s" % left)
    else:
        for line in refs.splitlines():
            ref = line.split()[1]
            for path in ask("ls-tree", "-r", "--name-only", "-z", ref).split("\0"):
                if path:
                    parts.append("%s:%s\n%s" % (ref, path, ask("show", "%s:%s" % (ref, path))))
    return "\n--\n".join(parts)


# A list of random words alone, wherever it stands: seals, ids of messages. The engine keeps such a set in the order of
# the words, which is as random as they are.
RANDOM_LIST = re.compile(r'\[\s*"[0-9a-f-]{7,64}"(?:\s*,\s*"[0-9a-f-]{7,64}")+\s*\]')


def in_one_order(text, mask):
    """The text with each such list put in the order of the numbers its words have already. The words without one are
    alike, so which of them stands first does not matter, but how many there are does."""
    def ordered(m):
        words = [mask.known_in(w) for w in json.loads(m.group(0))]
        if any(HEX.sub("", steady(w)).strip("<>-0123456789proces") for w in json.loads(m.group(0))):
            return m.group(0)
        return json.dumps(sorted(words))

    return RANDOM_LIST.sub(ordered, text)


def masked(tree, mask=None):
    """The tree with its random words numbered, file by file, in an order that the random words do not change."""
    mask = mask or Mask()
    alike = {}
    for key in tree:
        alike.setdefault((shape(key), shape(tree[key])), []).append(key)
    out = []

    def turn(one):
        # First the files that nothing else looks like. By then most random words are known, and tell apart the rest.
        # A file with a list in a random order comes last, because its order says nothing of which word is which.
        (_, text), keys = one
        return any(RANDOM_LIST.search(tree[k]) for k in keys), len(keys) > 1, one[0]

    for _, keys in sorted(alike.items(), key=turn):
        while keys:
            key = min(keys, key=lambda k: (mask.known_in(k), in_one_order(tree[k], mask)))
            keys.remove(key)
            out.append((mask(key), mask(in_one_order(tree[key], mask))))
    return sorted(out)


def difference(old, new, limit=12):
    """What differs between two masked trees, as lines of text. Empty when nothing does."""
    if old == new:
        return []
    lines = []
    a, b = dict(old), dict(new)
    for key in [k for k in a if k not in b]:
        lines.append("only old has %s" % key)
    for key in [k for k in b if k not in a]:
        lines.append("only new has %s" % key)
    for key in [k for k in a if k in b and a[k] != b[k]]:
        lines.append("%s differs:" % key)
        lines += text_difference(a[key], b[key], limit)
    return lines or ["the same files in another order"]


def text_difference(old, new, limit=12):
    """The lines that differ. Of two long ones only the part where they begin to differ."""
    found = list(difflib.unified_diff(old.splitlines(), new.splitlines(), "old", "new", n=0, lineterm=""))[2:]
    out = []
    for i, line in enumerate(found[:limit]):
        other = [o for o in found if o[:1] in "+-" and o[:1] != line[:1]]
        start = 1
        if line[:1] in "+-" and len(line) > 300 and other:
            shared = max(len(os.path.commonprefix([line[1:], o[1:]])) for o in other)
            start = max(1, shared - 80)
        out.append("    " + line[:1] + ("... " if start > 1 else "") + line[start:start + 300])
    return out + (["    ... and %d more lines" % (len(found) - limit)] if len(found) > limit else [])


class Engine:
    def __init__(self, name, folder):
        self.name = name
        self.bf = Path(folder).resolve() / "bf"
        self.probe = Path(folder).resolve() / "compare_probe"
        self.release = Path(folder).resolve() / "bf-release"
        for program in (self.bf, self.probe, self.release):
            if not os.access(program, os.X_OK):
                sys.exit("%s is no program. Do: build both engines with tools/compare/build.sh." % program)
        said = subprocess.run([self.bf, "--version"], capture_output=True, text=True).stdout
        if "test" not in said:
            sys.exit("%s is no test build, so it cannot be told the time. Do: use tools/compare/build.sh." % self.bf)

    def asks_once(self):
        """With `--asks-once`, where killpoint.c notes what it ignores of this engine."""
        base = os.environ.get("BF_KILL_ASKS_ONCE")
        return {"BF_KILL_ASKS_ONCE": base + "-" + self.name} if base else {}

    def run(self, args, cwd, env, stdin="", timeout=120):
        """Runs `bf` and gives (exit code, output, errors)."""
        p = subprocess.run([self.bf, *args], cwd=cwd, env={**env, **self.asks_once()}, input=stdin, capture_output=True, text=True,
                           errors="backslashreplace", timeout=timeout)
        return p.returncode, p.stdout, p.stderr


class Comparison:
    """One run of one comparison: its arguments, its scratch folder and what it found."""

    def __init__(self, title, options=None):
        parser = argparse.ArgumentParser(description=title)
        parser.add_argument("old", help="folder with the old engine")
        parser.add_argument("new", help="folder with the new engine")
        parser.add_argument("--work", help="folder to work in; it is kept (default: a new one that is removed)")
        parser.add_argument("--seed", type=int, default=1, help="where the random choices start (default 1)")
        parser.add_argument("--asks-once", action="store_true", help="ignore a repeat of a question to git whose answer nothing "
                            "changes, in both engines, and print how many (killpoint.c has the closed list)")
        for name, kind, default, text in options or []:
            parser.add_argument(name, type=kind, default=default, help="%s (default %s)" % (text, default))
        self.args = parser.parse_args()
        self.old, self.new = Engine("old", self.args.old), Engine("new", self.args.new)
        self.keeps = bool(self.args.work)
        self.work = Path(self.args.work or tempfile.mkdtemp(prefix="bf-compare-")).resolve()
        self.work.mkdir(parents=True, exist_ok=True)
        os.environ.pop("BF_KILL_ASKS_ONCE", None)
        if self.args.asks_once:
            os.environ["BF_KILL_ASKS_ONCE"] = str(self.work / "ignored")  # `Engine.asks_once` hands it on
            for engine in (self.old, self.new):
                Path(engine.asks_once()["BF_KILL_ASKS_ONCE"]).write_text("")
        self.started = time.time()
        self.found = 0
        self.counts = {}
        self.shim = self._shim()
        sys.excepthook = self._broke

    def _broke(self, kind, error, trace):
        """A run that breaks off gives a verdict too, and takes its scratch folder along."""
        traceback.print_exception(kind, error, trace)
        if not self.keeps:
            shutil.rmtree(self.work, ignore_errors=True)
        print("DIFFERENT: the comparison broke off, see above")
        sys.stdout.flush()

    def _shim(self):
        """The library that gives git the fixed clock. Every call of the engine and of git runs with it."""
        shim = self.work / "killpoint.so"
        made = subprocess.run(["cc", "-shared", "-fPIC", "-O1", "-o", str(shim),
                               str(Path(__file__).with_name("killpoint.c")), "-ldl"], capture_output=True, text=True)
        if made.returncode != 0:
            sys.exit("killpoint.c does not compile here (it needs Linux and a C compiler):\n" + made.stderr)
        os.environ["LD_PRELOAD"] = str(shim)
        return shim

    def count(self, what, n=1):
        self.counts[what] = self.counts.get(what, 0) + n

    def differs(self, where, lines):
        self.found += 1
        if self.found <= 20:
            print("DIFFERS %s" % where)
            for line in lines[:40]:
                print("  " + line)
            sys.stdout.flush()

    def equal(self, where, old, new):
        """Compares two texts or two JSON values."""
        if old != new:
            old, new = (v if isinstance(v, str) else json.dumps(v, indent=1, sort_keys=True) for v in (old, new))
            self.differs(where, text_difference(old, new))
            return False
        return True

    def end(self, need):
        """Prints the result and leaves. `need` names what must have been compared, so that an empty run never passes."""
        for what, least in need.items():
            if self.counts.get(what, 0) < least:
                self.differs("the comparison itself", ["only %d %s, at least %d are needed" % (
                    self.counts.get(what, 0), what, least)])
        if self.args.asks_once:
            old, new = (Path(e.asks_once()["BF_KILL_ASKS_ONCE"]).read_text().splitlines() for e in (self.old, self.new))
            print("--asks-once ignored %d steps of old and %d of new:" % (len(old), len(new)))
            for kind in sorted({*old, *new}):
                print("  %6d of old %6d of new  git %s" % (old.count(kind), new.count(kind), kind))
        if not self.keeps:
            shutil.rmtree(self.work, ignore_errors=True)
        done = ", ".join("%d %s" % (n, what) for what, n in sorted(self.counts.items()))
        print("%s: %s (%d s)" % ("EQUAL" if not self.found else "DIFFERENT, %d places" % self.found, done,
                                 time.time() - self.started))
        sys.exit(1 if self.found else 0)


def in_processes(jobs, work, folder):
    """`work(0)` to `work(jobs - 1)`, each in a process of its own, and what they give back, in that order."""
    children = []
    for k in range(jobs):
        sys.stdout.flush()
        pid = os.fork()
        if pid == 0:
            code = 1
            try:
                (Path(folder) / ("part-%d" % k)).write_bytes(pickle.dumps(work(k)))
                code = 0
            except SystemExit as e:
                print(e, file=sys.stderr)
            except BaseException:
                traceback.print_exc()
            finally:
                sys.stderr.flush()
                os._exit(code)
        children.append(pid)
    if [k for k, pid in enumerate(children) if os.waitpid(pid, 0)[1] != 0]:
        raise RuntimeError("a part of the comparison failed")
    for k in range(jobs):
        yield pickle.loads((Path(folder) / ("part-%d" % k)).read_bytes())


def put_program(source, target):
    """Copies a program that is started next. A process of its own does it: while one thread holds the new file open,
    a program that another thread starts would inherit it, and the system would refuse to run the file as busy."""
    subprocess.run(["cp", "-p", str(source), str(target)], check=True)


def copy_tree(source, target):
    """Puts `source` at `target` as it is, links and times too. What stood there goes."""
    shutil.rmtree(target, ignore_errors=True)
    Path(target).parent.mkdir(parents=True, exist_ok=True)
    # Not by Python itself, for the reason given at `put_program`.
    subprocess.run(["cp", "-a", str(source), str(target)], check=True)


def environment(home, state, session=None, **more):
    """The clean environment of every engine call: an own home folder, an own state folder, a fixed clock."""
    env = {"PATH": os.environ["PATH"], "HOME": str(home), "BF_STATE_HOME": str(state), "LANG": "C.UTF-8", "TZ": "UTC",
           "BF_TEST_NOW": str(NOW), "GIT_CONFIG_NOSYSTEM": "1", "TMPDIR": str(home), "BF_TEST_ACCOUNT_HOME": str(home),
           "LD_PRELOAD": os.environ.get("LD_PRELOAD", "")}
    if session:
        env["BF_SESSION"] = session
    if "BF_KILL_TRACE" in os.environ:
        env["BF_KILL_TRACE"] = os.environ["BF_KILL_TRACE"]
    env.update({k: str(v) for k, v in more.items()})
    return env


DEFAULT_TRANSCRIPTS = 'transcript_root = "~/.claude/projects"'


class World:
    """A project with one intent on one machine, driven by the commands that a session and its hooks run."""

    MAIN = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab"

    def __init__(self, base, engine, name="project"):
        self.base = Path(base)
        self.root = self.base / name
        self.state = self.base / (name + "-state")
        self.home = self.base / "home"
        self.transcripts = self.base / "transcripts"
        self.engine = engine
        self.now = NOW
        self.said = []

    def env(self, session=MAIN):
        return environment(self.home, self.state, session, BF_TEST_NOW=self.now)

    def bf(self, *args, session=MAIN, stdin="", cwd=None):
        said = self.engine.run([str(a) for a in args], cwd or self.root, self.env(session), stdin)
        # The harness writes the row after the hook. A story that gives a prompt its id writes the rows itself.
        if args[0] == "human-turn" and "prompt_id" not in stdin:
            told = json.loads(stdin)
            self.typed(told["prompt"], told["session_id"])
        return said

    def must(self, *args, **more):
        code, out, err = self.bf(*args, **more)
        if code != 0:
            sys.exit("setting up failed: bf %s\n%s%s" % (" ".join(map(str, args)), out, err))
        return out

    def git(self, *args, cwd=None):
        when = "@%d +0000" % self.now
        env = dict(self.env(), GIT_AUTHOR_DATE=when, GIT_COMMITTER_DATE=when)
        p = subprocess.run(["git", *args], cwd=cwd or self.root, env=env, capture_output=True, text=True)
        if p.returncode != 0:
            sys.exit("setting up failed: git %s\n%s" % (" ".join(args), p.stderr))
        return p.stdout

    def human(self, text, session=MAIN, cwd=None):
        """The human types `text`: what the prompt hook sends."""
        payload = {"session_id": session or self.MAIN, "cwd": str(cwd or self.root), "permission_mode": "default",
                   "hook_event_name": "UserPromptSubmit", "prompt": text}
        return self.bf("human-turn", session=session, stdin=json.dumps(payload), cwd=cwd)

    def typed(self, text, session=MAIN):
        """The row of a message that the human typed. The words count only when a transcript has one."""
        row = {"type": "user", "origin": {"kind": "human"}, "promptSource": "typed", "turnOrigin": "human",
               "message": {"role": "user", "content": text}}
        # A machine that came to the project later takes the default folder and not the one that the policy names.
        for folder in (self.transcripts, self.home / ".claude/projects"):
            rows = folder / "typed" / (session + ".jsonl")
            rows.parent.mkdir(parents=True, exist_ok=True)
            with open(rows, "a") as f:
                f.write(json.dumps(row) + "\n")

    def own_transcripts(self):
        """The policy names a folder of transcripts of this world, never the one of the account."""
        policy = self.root / "factory/policy.toml"
        text = policy.read_text()
        if DEFAULT_TRANSCRIPTS not in text:
            sys.exit("the policy names no folder of transcripts to put another one in for")
        policy.write_text(text.replace(DEFAULT_TRANSCRIPTS, 'transcript_root = "%s"' % self.transcripts))

    def begin(self, intent="main"):
        """A new project with one intent and three promises."""
        self.home.mkdir(parents=True, exist_ok=True)
        self.root.mkdir(parents=True)
        self.git("init", "-q", "-b", "main")
        for key, value in (("user.name", "Compare"), ("user.email", "compare@example.invalid"), ("commit.gpgsign", "false")):
            self.git("config", key, value)
        (self.root / "app.txt").write_text("app\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "first")
        self.must("init", "--name", "toy")
        self.own_transcripts()
        self.human("I want a tiny tool that prints the word hello.")
        self.must("intent", "new", intent, "--quote", "I want a tiny tool that prints the word hello.")
        self.records(intent).mkdir(parents=True, exist_ok=True)
        (self.records(intent) / "design.md").write_text(DESIGN)
        self.commit("the design")
        return self

    def records(self, intent="main"):
        return self.root / "factory/spaces/default/intents" / intent / "records"

    def log(self, intent="main"):
        return self.root / "factory/spaces/default/intents" / intent / "log/events.jsonl"

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", message)


DESIGN = """# Design

note: Three promises for a tiny tool.

## Requirements

- N-1 | promise | The tool prints the word hello.
- N-2 | promise | The tool prints the word goodbye when asked.
- N-3 | promise | The tool exits with the code zero.
"""
