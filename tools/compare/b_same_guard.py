#!/usr/bin/env python3
"""Same guard: old and new give the same answer to every call, and file the same passes.

    b_same_guard.py OLD NEW [--lines 50000]

The lines are every text that stands in the tests of the guard (more than its command lines, which does no harm), and
then lines made by cutting and joining them, until there are `--lines`. Each goes to the guard as a tool call of the
main session, of another one or of an agent. Compared byte for byte: the answer, and every file that the call wrote
or removed in the state folder. A sample goes through the program `bf guard` as the hook starts it, too.
"""
import json
import os
import random
import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import CACHES, Comparison, World, copy_tree, in_processes  # noqa: E402

HERE = Path(__file__).resolve().parents[2] / "crates/bf"
TESTS = ["attacks", "caller_lines", "guard_*", "lead_refuse", "light_forged", "light_judge_token", "verify_tokens",
         "one_flow_answers", "hardening", "controls"]
SOURCES = ["src/guard.rs", "src/guard/**/*.rs", "src/shellparse.rs", "src/shell/**/*.rs", "src/context/**/*.rs"]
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


def answers(engine, world, calls, seed):
    """For each call: the answer, and the files it changed with what is in them now."""
    rng = random.Random(seed)
    out = []
    p = subprocess.Popen([engine.probe, "guard"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                         cwd=world.root, env=world.env())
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


def main():
    c = Comparison(__doc__.splitlines()[0], [("--lines", int, 50000, "how many lines"),
                                             ("--programs", int, 200, "how many of them as the hook starts the guard"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])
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
        own = random.Random(c.args.seed * 1000 + k)
        calls = [call(own, line, world, n) for n, line in enumerate(lines[k::c.args.jobs])]
        start = c.work / ("start-%d" % k)
        copy_tree(base, start)
        both = []
        for engine in (c.old, c.new):
            copy_tree(start, base)
            both.append(answers(engine, world, calls, k))
        copy_tree(start, base)
        sample = []
        for payload in calls[:c.args.programs // c.args.jobs]:
            said = []
            for engine in (c.old, c.new):
                copy_tree(start, base)
                got = engine.run(["guard"], payload["cwd"], world.env(), json.dumps(payload))
                said.append((got, {f: Path(f).read_bytes().decode("latin-1") for f in files_of(world.state)}))
            sample.append((payload, *said))
        return calls, both, sample

    for calls, (old, new), sample in in_processes(c.args.jobs, shard, c.work):
        for payload, a, b in zip(calls, old, new):
            c.count("calls")
            c.count("refusals", '\\"deny\\"' in a[0])
            c.count("files written", len(a[1]))
            where = json.dumps(payload)
            c.equal("the answer to " + where, a[0], b[0]) and c.equal("the files of " + where, a[1], b[1])
        for payload, a, b in sample:
            c.count("calls of the program")
            c.equal("the program for " + json.dumps(payload), a, b)
    c.count("lines of the tests", len(given))
    c.end({"calls": min(c.args.lines, 1000), "lines of the tests": 500, "refusals": 100, "files written": 20})


if __name__ == "__main__":
    main()
