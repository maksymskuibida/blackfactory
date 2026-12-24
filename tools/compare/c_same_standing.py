#!/usr/bin/env python3
"""Same standing: old and new read the same out of every log, whole or damaged.

    c_same_standing.py OLD NEW [--cases 20000] [--logs FOLDER]

The logs come from the generator of the flow's own tests (`flow/gen.rs`), and from the projects below `--logs`, for
example the folder that `a_same_log.py --work` left. Each is read whole and then damaged: a field dropped, its type
changed, a kind that nobody knows, a line lost, doubled or moved. Compared: the folded state, the decoded events,
the standing, and the state of the spaces.
"""
import copy
import json
import os
import random
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, in_processes, text_difference  # noqa: E402

WRONG = [None, True, 0, -1, 7, 1.5, 2 ** 63, "", "x", "design", [], ["x"], [1], {}, {"id": 1}]


def places(value, path=()):
    """The path of every field and item in a line."""
    if isinstance(value, dict):
        for key in value:
            yield path + (key,)
            yield from places(value[key], path + (key,))
    elif isinstance(value, list):
        for i, item in enumerate(value):
            yield path + (i,)
            yield from places(item, path + (i,))


def damaged(rng, case):
    """A copy of the case with one to three damages, and what they are."""
    case = copy.deepcopy(case)
    done = []
    for _ in range(rng.choice([1, 1, 1, 2, 3])):
        lines = case["lines"]
        if not lines:
            break
        i = rng.randrange(len(lines))
        what = rng.randrange(10)
        spots = list(places(lines[i])) if isinstance(lines[i], dict) else []
        if what < 7 and spots:
            path = rng.choice(spots)
            at = lines[i]
            for step in path[:-1]:
                at = at[step]
            if what < 3:
                done.append("line %d lost %s" % (i + 1, list(path)))
                del at[path[-1]]
            elif what < 6:
                at[path[-1]] = copy.deepcopy(rng.choice(WRONG))
                done.append("line %d has %r at %s" % (i + 1, at[path[-1]], list(path)))
            else:
                lines[i]["kind"] = rng.choice(["nobody.knows", "", "word.recorded", "human.turn", "gate.opened"])
                done.append("line %d is of the kind %r" % (i + 1, lines[i]["kind"]))
        elif what == 7:
            done.append("line %d is lost" % (i + 1))
            del lines[i]
        elif what == 8:
            done.append("line %d stands twice" % (i + 1))
            lines.insert(i, copy.deepcopy(lines[i]))
        else:
            j = rng.randrange(len(lines))
            done.append("lines %d and %d changed places" % (i + 1, j + 1))
            lines[i], lines[j] = lines[j], lines[i]
    return case, "; ".join(done)


def stored(folder):
    """Every log below a folder, each once."""
    seen = set()
    for path in sorted(Path(folder).rglob("events.jsonl")):
        lines = []
        for line in path.read_text(errors="replace").splitlines():
            try:
                lines.append(json.loads(line))
            except ValueError:
                pass
        # The words of two logs are the same when their kinds are: the rest is random.
        name = tuple(str(l.get("kind")) for l in lines if isinstance(l, dict))
        if lines and name not in seen:
            seen.add(name)
            yield str(path), {"lines": lines, "promises": [], "content": {"repos": []}, "clean": True}


def main():
    c = Comparison(__doc__.splitlines()[0], [("--cases", int, 20000, "how many logs of the generator"),
                                             ("--damages", int, 3, "how many damaged copies of each"),
                                             ("--logs", str, "", "a folder with stored projects")])
    made = []
    for engine in (c.old, c.new):
        made.append(subprocess.run([engine.probe, "generate", str(c.args.cases), str(c.args.seed)],
                                   capture_output=True, text=True, check=True).stdout.splitlines())
    if made[0] != made[1]:
        print("NOTE the generator itself makes other logs in the two engines. The old one's are used.")
    cases = [("log %d" % n, json.loads(line)) for n, line in enumerate(made[0])]
    c.count("generated logs", len(cases))
    if c.args.logs:
        found = list(stored(c.args.logs))
        c.count("stored logs", len(found))
        cases += found * 40  # they are few and hold the kinds of line that the generator does not

    def shard(k):
        rng = random.Random(c.args.seed * 1000 + k)
        asked = []
        for name, case in cases[k::jobs]:
            asked.append((name, case))
            asked += [(name + ": " + what, d) for d, what in (damaged(rng, case) for _ in range(c.args.damages))]
        text = "".join(json.dumps(case) + "\n" for _, case in asked)
        said = []
        for engine in (c.old, c.new):
            p = subprocess.run([engine.probe, "fold"], input=text, capture_output=True, text=True)
            lines = p.stdout.splitlines()
            if p.returncode != 0:
                name, case = asked[len(lines)]
                lines.append("the helper ended: " + p.stderr[-2000:])
            said.append(lines + ["(no answer)"] * (len(asked) - len(lines)))
        return asked, said

    jobs = os.cpu_count() or 2
    known = set()
    for asked, (old, new) in in_processes(jobs, shard, c.work):
        for (name, case), a, b in zip(asked, old, new):
            c.count("logs read")
            known.add(a)
            if a != b:
                lines = ["the log: " + json.dumps(case)[:3000]]
                try:
                    x, y = json.loads(a), json.loads(b)
                    for part in x:
                        if x[part] != y.get(part):
                            split = [json.dumps(v[part], indent=1).replace(", ", ",\n") for v in (x, y)]
                            lines += [part + " differs:"] + text_difference(*split)
                except ValueError:
                    lines += text_difference(a, b)
                c.differs(name, lines)
    c.count("different answers", len(known))
    c.end({"logs read": min(c.args.cases, 1000), "different answers": min(c.args.cases, 1000) // 2})


if __name__ == "__main__":
    main()
