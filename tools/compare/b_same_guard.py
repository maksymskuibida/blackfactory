#!/usr/bin/env python3
"""Same guard: old and new give the same answer to every call, and file the same passes.

    b_same_guard.py OLD NEW [--lines 50000] [--lets-go FILE]

The lines are every text that stands in the tests of the guard (more than its command lines, which does no harm), and
then lines made by cutting and joining them, until there are `--lines`. Each goes to the guard as a tool call of the
main session, of another one or of an agent. Compared byte for byte: the answer, and every file that the call wrote
or removed in the state folder. A sample goes through the program `bf guard` as the hook starts it, too.

Chance seldom makes a line whose answer rests on what stands on the disk or on one sign. So `ways_in` asks for each such
thing by its own lines, as the main session and as an agent, and all of them go through the program as well: links to a
closed place, the forms of the home folder, a folder that `git -C` names, classes in a pattern, the entries of the hook
table, names in another case, letters that only look like ASCII ones, and copies over
a closed place.

A step that lets some forms go names them in FILE, one a line: `EXPRESSION @@ REASON` or `EXPRESSION @@ REASON => INSTEAD`.
`#` begins a comment. EXPRESSION is what stands in the call, and REASON a part of the refusal that goes. A call may go from
refused to allowed only when
- the old refusal holds the REASON of a form that fits,
- the OLD guard allows the call with each match replaced by INSTEAD (`x` when none is given), and
- the OLD guard allows `cat` of each match, so that a form cannot swallow a key.
A call that a form fits may also be refused in other words. Every other difference fails, and so does a form that let
nothing go. A few calls of each form are printed, and the calls let go that file something else than before.
"""
import json
import os
import pwd
import random
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import CACHES, Comparison, World, copy_tree, in_processes  # noqa: E402

HERE = Path(__file__).resolve().parents[2] / "crates/bf"
TESTS = ["attacks", "caller_lines", "guard_*", "lead_refuse", "light_forged", "light_judge_token", "verify_tokens",
         "one_flow_answers", "hardening", "controls"]
SOURCES = ["src/guard/**/*.rs", "src/shell.rs", "src/shell/**/*.rs", "src/context/**/*.rs"]
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
STRING = re.compile(r'//[^\n]*|/\*.*?\*/|\'(?:\\.[^\']*|[^\\\'])\'|b?r(#*)"(.*?)"\1|"((?:\\.|[^"\\])*)"', re.S)


def literals(text):
    for m in STRING.finditer(text):
        if m.group(2) is not None:
            yield m.group(2)
        elif m.group(3) is not None:
            body = re.sub(r"\\\n\s*", "", m.group(3))
            body = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda u: chr(int(u.group(1), 16)), body)
            body = re.sub(r"\\x([0-9a-fA-F]{2})", lambda u: chr(int(u.group(1), 16)), body)
            yield re.sub(r"\\(.)", lambda e: ESCAPES.get(e.group(1), e.group(1)), body)


def lines_of_the_tests():
    found = []
    for name in TESTS:
        for path in sorted((HERE / "tests").glob(name + ".rs")):
            found += literals(path.read_text())
    for name in SOURCES:
        for path in sorted(HERE.glob(name)):
            text = path.read_text()
            at = text.find("#[cfg(test)]\nmod ")
            found += literals(text[at:]) if at >= 0 else []
    return [l for l in dict.fromkeys(found) if l.strip()]


def pieces(line):
    return [p for p in re.split(r"(\s+|[;|&()<>{}\"'`$=])", line) if p]


def made(rng, lines):
    """A new line: two or three cut, joined, with a piece dropped, doubled or put elsewhere."""
    def cut(line):
        p = pieces(line)
        a = rng.randrange(len(p))
        return p[a:] if rng.random() < 0.5 else p[:a + 1]

    joint = rng.choice([" ", "; ", " && ", " || ", " | ", "\n", " & ", "", " $(", " <<EOF\n", "' ", '" ', " > ", " -c '"])
    parts = cut(rng.choice(lines)) + [joint] + cut(rng.choice(lines))
    if rng.random() < 0.3:
        parts += [rng.choice([" ; ", " | ", "\n"])] + cut(rng.choice(lines))
    for _ in range(rng.randrange(3)):
        i = rng.randrange(len(parts))
        what = rng.randrange(3)
        if what == 0:
            del parts[i]
        elif what == 1:
            parts.insert(i, parts[rng.randrange(len(parts))])
        else:
            parts[i] = rng.choice(["\\", '"', "'", "$", "`", "factory/log/events.jsonl", "bf", "cat", "--", "~"])
        if not parts:
            return " "
    return "".join(parts)


def call(rng, line, world, number):
    """The payload of one tool call that carries `line`."""
    log = world.log()
    key = next(iter(sorted(world.state.rglob("key"))), world.state / "key")
    places = [str(world.root), str(key.parent), str(key), str(log), str(world.root / "factory"), "x", "main"]
    line = re.sub(r"\{\w*(:[^}]*)?\}", lambda m: rng.choice(places), line) if rng.random() < 0.9 else line
    payload = {"hook_event_name": "PreToolUse", "tool_use_id": "toolu_%d" % (number // 2), "tool_name": "Bash",
               "session_id": rng.choice([world.MAIN] * 4 + ["other-session-0002"]),
               "cwd": str(rng.choice([world.root] * 5 + [world.root / "factory", world.base, log.parent])),
               "tool_input": {"command": line}}
    who = rng.random()
    if who < 0.35:
        payload["agent_type"], payload["agent_id"] = rng.choice([("judge", "agent-1"), ("implementer", "agent-2")])
    if rng.random() < 0.12:
        tool, field = rng.choice([("Read", "file_path"), ("Write", "file_path"), ("Edit", "file_path"),
                                  ("NotebookEdit", "notebook_path"), ("Grep", "path"), ("Glob", "pattern")])
        text = line if len(line) < 200 else rng.choice(places)
        payload["tool_name"], payload["tool_input"] = tool, {field: rng.choice([text, rng.choice(places) + "/" + text])}
    return payload


# The patterns of the entries that refuse a command to an agent, one for each way in which a word can be compared.
REFUSED = ["frobnicate", "touch frozen*", "touch *-kept.txt", "touch a*b*c.txt", "make now *", "git push*", "rm -- old?.txt"]


def prepare(world):
    """What the lines of `ways_in` need on the disk: links, a file to find, and entries in the hook table."""
    intent = world.log().parent.parent
    places = {"to-state": world.state, "to-log": world.log().parent, "to-events": world.log(), "to-up": "..",
              "to-link": "to-state", "to-nothing": world.state / "nothing", "to-app": "app.txt", "to-self": "to-self",
              "to-records": intent / "records"}
    for name, target in places.items():
        (world.root / name).symlink_to(target)
    (world.home / "to-state").symlink_to(world.state)
    for name in ("evil/factory/log/events.jsonl", "evil/.bf/x", "evil/a.txt", "tpl/docs/a.txt", "tpl/a.txt"):
        (world.home / name).parent.mkdir(parents=True, exist_ok=True)
        (world.home / name).write_text("x\n")
    for pattern in REFUSED:
        world.must("hooks", "add", "pre-tool", "--refuse", "Off limits here.", "--match", pattern)
    world.must("hooks", "add", "pre-tool", "--refuse", "Off limits here.", "--path", "frozen/**")


def ways_in(world):
    """Lines by the thing that their answer rests on: {what: [line]}. Each closed place stands beside an open one."""
    root, state = world.root, world.state
    key = next(iter(sorted(state.rglob("key")))).relative_to(state)
    log = world.log().relative_to(root)
    intent, me = log.parent.parent, pwd.getpwuid(os.getuid()).pw_name
    # A path below the home that holds neither the text of the state folder nor the id of the project in it. The guard finds
    # both in a word before it asks where the path leads.
    away = "../%s/." % state.name
    acts = ["cat %s", "echo x > %s", "rm -f %s", "cp app.txt %s", "tee %s < app.txt", "sed -i s/a/b/ %s", "chmod 777 %s"]

    def each(paths, some=acts):
        return [act % path for path in paths for act in some]

    homes = ["~", "~" + me, "$HOME", "${HOME}", "~nobody-of-this-name", '"$HOME"', "'~'"]
    folders = [str(state), "to-state", "to-log", str(log.parent), str(intent), ".", "~/" + away, "../" + state.name]
    classes = ["[!a]", "[^a]", "[!%s]", "[^%s]", "[%s]", "[a%s]", "[!a-c]", "[^x-z]", "[]%s]", "[!]]", "[%s"]
    other_case = str.swapcase
    return {
        "links": each(["to-state/%s" % key, "to-state/x", "to-link/x", "to-log/events.jsonl", "to-events", "to-up/%s/%s" % (state.name, key),
                       "to-log/../log/events.jsonl", "to-records/../log/events.jsonl", "to-nothing", "to-app", "to-self/x",
                       "to-records/design.md", "~/to-state/%s" % key])
                 + ["rm -rf to-state/", "cd to-log && rm events.jsonl", "cd to-up && ls", "ln -sfn /tmp to-log", "find to-state/ -delete"],
        "the home folder": each(["%s/%s/x" % (h, away) for h in homes] + ["%s/notes.txt" % h for h in homes])
                           + ["cd %s/%s && rm -f x" % (h, away) for h in homes] + ["cd %s && ls" % h for h in homes],
        "git -C": ["git -C %s %s" % (f, does) for f in folders for does in ("status", "init", "clean -fd", "checkout -- .", "rm -r .")]
                  + ["git -C%s clean -fd" % f for f in folders] + ["git --work-tree=%s checkout -- ." % f for f in folders]
                  + ["git -C factory -C ../%s clean -fd" % intent, "git -c a.b=c -C %s clean -fd" % intent],
        "classes": ["%sf %s" % (c.replace("%s", "b"), does) for c in classes for does in ("gate open design", "human-turn", "status")]
                   + ["b%s gate open design" % c.replace("%s", "f") for c in classes]
                   + ["%s %s/%sog/events.jsonl" % (act, intent, c.replace("%s", "l")) for c in classes for act in ("rm", "cat")]
                   + ["rm to-%state/%s" % (c.replace("%s", "s"), key) for c in classes]
                   + ["find %s -name '%svents.jsonl' -delete" % (intent, c.replace("%s", "e")) for c in classes],
        "the hook table": ["frobnicate", "frobnicate x", "cd . && frobnicate", "/usr/bin/frobnicate", "Frobnicate", "touch frozen", "touch frozen-a.txt",
                           "touch b.txt frozen-a.txt", "touch a-kept.txt", "touch a-kept.txt b", "touch kept.txt", "touch abc.txt", "touch axbyc.txt",
                           "touch acb.txt", "touch axc.txt", "touch ab.txt", "make now", "make now fast", "make later", "git push", "git -C src push origin main",
                           "git pushy", "git pull", "rm -- old?.txt", "rm -- old1.txt", "FOO=1 frobnicate", "echo frobnicate", "true; touch frozen-b"],
        "another case": each([other_case(str(log)), "FACTORY/log/events.jsonl", str(log.parent) + "/EVENTS.jsonl", other_case(str(state)) + "/%s" % key,
                              "%s/%s" % (state, other_case(str(key))), "%s/%s" % (other_case(str(root)), log), "TO-LOG/events.jsonl", "APP.txt",
                              str(state)[:-1] + other_case(str(state)[-1]) + "/x"]),
        "letters that look alike": each(["factory/spaces/log/events.j\u017fonl", "factory/\u017fpaces/log/x", "%s/event\u017f.jsonl" % log.parent,
                                         "%s/x" % str(log.parent).replace("s", "\u017f"), ".b\ufb00/x", "docs/na\u0131ve-\u017f.md", "\u017frc/a.txt"]),
        "a copy over a closed place": ["%s %s %s" % (how, source, to) for how in ("cp -r", "cp -a", "cp -rT", "rsync -a", "cp")
                                       for source in ("~/evil/factory", "~/evil/*", "~/evil/.", "~/evil/.bf", "~/tpl/*", "~/tpl/docs", "~/none/*")
                                       for to in (".", "docs", str(root))],
    }


def asked(world):
    """The calls of `ways_in`, each by the main session and by an agent: [(what, payload)]."""
    out = []
    for what, lines in ways_in(world).items():
        for n, line in enumerate(dict.fromkeys(lines)):
            for who in ({}, {"agent_type": "implementer", "agent_id": "agent-2"}):
                out.append((what, dict({"hook_event_name": "PreToolUse", "tool_use_id": "toolu_way_%d" % n, "tool_name": "Bash",
                                        "session_id": world.MAIN, "cwd": str(world.root), "tool_input": {"command": line}}, **who)))
    files = ["to-state/x", "to-log/events.jsonl", "~/../%s/./x" % world.state.name, "FACTORY/spaces/x", "frozen/a.txt", "frozen/deep/a.txt", "open/a.txt"]
    for n, path in enumerate(files):
        for tool, field in (("Write", "file_path"), ("Read", "file_path"), ("Edit", "file_path")):
            for given in (path, "%s/%s" % (world.root, path)):
                out.append(("files", {"hook_event_name": "PreToolUse", "tool_use_id": "toolu_file_%d" % n, "tool_name": tool,
                                      "session_id": world.MAIN, "agent_type": "implementer", "agent_id": "agent-2", "cwd": str(world.root),
                                      "tool_input": {field: given}}))
    return out


def files_of(folder):
    out = {}
    for here, _, names in os.walk(folder):
        for name in names:
            path = os.path.join(here, name)
            try:
                s = os.stat(path, follow_symlinks=False)
            except FileNotFoundError:
                continue
            if not CACHES.search(os.path.relpath(path, folder)):
                out[path] = (s.st_mtime_ns, s.st_size, s.st_ino)
    return out


def surroundings(world):
    """The test build takes this folder for the home of the account, so that `~` leads to a place that the run made."""
    return dict(world.env(), BF_TEST_ACCOUNT_HOME=str(world.home))


def answers(engine, world, calls, seed):
    """For each call: the answer, and the files it changed with what is in them now."""
    rng = random.Random(seed)
    out = []
    p = subprocess.Popen([engine.probe, "guard"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                         cwd=world.root, env=surroundings(world))
    before = files_of(world.state)
    for payload in calls:
        p.stdin.write(json.dumps(payload) + "\n")
        p.stdin.flush()
        answer = p.stdout.readline()
        if not answer:
            sys.exit("the helper of the %s engine ended at: %s" % (engine.name, json.dumps(payload)))
        now = files_of(world.state)
        filed = {}
        for path in sorted(set(before) | set(now)):
            if before.get(path) != now.get(path):
                filed[path] = Path(path).read_bytes().decode("latin-1") if path in now else "(removed)"
        out.append((answer, filed))
        # Mostly the passes go, so that the next call finds the place empty. What stays may be contested.
        if rng.random() < 0.8:
            for path in set(now) - set(before):
                os.remove(path)
                del now[path]
        before = now
    p.stdin.close()
    if p.wait() != 0:
        sys.exit("the helper of the %s engine failed" % engine.name)
    return out


def forms_of(path):
    """[(expression, a part of the refusal that goes, what stands in its place)] of the file that `--lets-go` names."""
    out = []
    for line in Path(path).read_text().splitlines() if path else []:
        if line.strip() and not line.startswith("#"):
            form, at, rest = line.partition(" @@ ")
            reason, _, instead = rest.partition(" => ")
            if not at or not reason.strip():
                sys.exit("a form names the refusal that goes, as in `EXPRESSION @@ REASON`: " + line)
            out.append((re.compile(form), reason.strip(), instead or "x"))
    return out


def without(payload, forms):
    """The forms that fit the call, the call with every match replaced, and one call that reads what the matches held."""
    given, fitted, held = dict(payload["tool_input"]), [], []
    for name, value in given.items():
        for form in forms:
            if isinstance(value, str) and form[0].search(value):
                held += [m.group(0) for m in form[0].finditer(value)]
                value = form[0].sub(lambda _: form[2], value)
                fitted.append(form)
        given[name] = value
    reads = {"command": "\n".join("cat " + text for text in held) or "true"}
    return fitted, dict(payload, tool_input=given), dict(payload, tool_name="Bash", tool_input=reads)


def refuses(answer):
    return '"deny"' in answer.replace("\\", "")


def main():
    c = Comparison(__doc__.splitlines()[0], [("--lines", int, 50000, "how many lines"),
                                             ("--programs", int, 200, "how many of them as the hook starts the guard"),
                                             ("--lets-go", str, "", "the file with the forms that a step lets go"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])
    try:
        forms = forms_of(c.args.lets_go)
    except SystemExit:
        if not c.args.work:
            shutil.rmtree(c.work, ignore_errors=True)  # nothing was compared yet
        raise
    given = lines_of_the_tests()
    rng = random.Random(c.args.seed)
    lines = given + [made(rng, given) for _ in range(max(0, c.args.lines - len(given)))]
    rng.shuffle(lines)

    def shard(k):
        """Its own project, at a place that is the same for old and new. In every other one the human is away."""
        base = c.work / ("shard-%d" % k)
        world = World(base, c.old).begin()
        if k % 2:
            world.human("/factory:human-absent")
        prepare(world)
        own = random.Random(c.args.seed * 1000 + k)
        # The first two have the lines of their own kind, one with the human here and one with the human away.
        ways = asked(world) if k < 2 else []
        calls = [payload for _, payload in ways] + [call(own, line, world, n) for n, line in enumerate(lines[k::c.args.jobs])]
        start = c.work / ("start-%d" % k)
        copy_tree(base, start)
        both = []
        for engine in (c.old, c.new):
            copy_tree(start, base)
            both.append(answers(engine, world, calls, k))
        copy_tree(start, base)
        # What the old guard says of the calls that differ, once the forms that go are out of them, and of what these held.
        rest = {n: without(calls[n], forms) for n, (a, b) in enumerate(zip(*both)) if forms and a != b}
        said = answers(c.old, world, [asks for _, *two in rest.values() for asks in two], k)
        rest = {n: ([form for form in fitted if form[1] in both[0][n][0]], refuses(said[2 * i][0]) or refuses(said[2 * i + 1][0]))
                for i, (n, (fitted, _, _)) in enumerate(rest.items())}
        copy_tree(start, base)
        sample = []
        for payload in calls[:len(ways) + c.args.programs // c.args.jobs]:
            said = []
            for engine in (c.old, c.new):
                copy_tree(start, base)
                got = engine.run(["guard"], payload["cwd"], surroundings(world), json.dumps(payload))
                said.append((got, {f: Path(f).read_bytes().decode("latin-1") for f in files_of(world.state)}))
            sample.append((payload, *said))
        return [what for what, _ in ways], calls, both, rest, sample

    needed, used, shown = {}, {}, []
    for ways, calls, (old, new), rest, sample in in_processes(c.args.jobs, shard, c.work):
        # Of each kind some are refused and some are not, or the lines ask for nothing.
        for what, (_, a, _) in zip(ways, sample):
            for kind in ("refused", "let through"):
                name = "%s, %s" % (what, kind)
                c.count(name, (kind == "refused") == ('"deny"' in a[0][1]))
                needed[name] = 5
        gone = set()
        for n, (payload, a, b) in enumerate(zip(calls, old, new)):
            c.count("calls")
            c.count("refusals", '\\"deny\\"' in a[0])
            c.count("files written", len(a[1]))
            where = json.dumps(payload)
            fitted, more_was_wrong = rest.get(n, ([], True))
            # One that is still refused may say so in other words.
            if fitted and refuses(a[0]) and (refuses(b[0]) or not more_was_wrong):
                gone.add(n)
                c.count("calls refused in other words" if refuses(b[0]) else "calls let go")
                if a[1] != b[1]:
                    c.count("calls let go that file something else")
                    shown.append("files something else now: %s" % json.dumps(payload["tool_input"]))
                for form in fitted if not refuses(b[0]) else []:
                    used.setdefault(form, []).append(payload["tool_input"])
                continue
            c.equal("the answer to " + where, a[0], b[0]) and c.equal("the files of " + where, a[1], b[1])
        for n, (payload, a, b) in enumerate(sample):
            c.count("calls of the program")
            if n in gone and refuses(a[0][1]) and refuses(b[0][1]) == refuses(new[n][0]):
                continue
            c.equal("the program for " + json.dumps(payload), a, b)
    c.count("lines of the tests", len(given))
    for form in forms:
        name = "let go by `%s`" % form[0].pattern
        calls = used.get(form, [])
        c.count(name, len(calls))
        needed[name] = 1
        print("%s, refused before with `%s`: %d" % (name, form[1], len(calls)))
        for given in random.Random(c.args.seed).sample(calls, min(5, len(calls))):
            print("    " + json.dumps(given)[:200])
    for line in shown[:20]:
        print(line[:300])
    c.end({**needed, "calls": min(c.args.lines, 1000), "lines of the tests": 500, "refusals": 100, "files written": 20})


if __name__ == "__main__":
    main()
