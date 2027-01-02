#!/usr/bin/env python3
"""Share the tests between jobs so that each takes about as long, and read what the tests took.

  parts.py filter LIST TIMES PART OF   the filter of nextest for one part (PART from 1 to OF)
  parts.py times JUNIT...              the text of a new TIMES file, from the reports of a whole run
  parts.py slowest JUNIT...            the ten slowest tests

LIST is what `cargo nextest list --message-format json` prints. Every test of it goes to exactly one part. The
tests of a module stay together, but those of a long module are dealt out one by one. The longest goes first, each to
the part that has the least so far. The tests of the `sync_*` modules are the exception: they start very many programs,
which costs more on a Mac than their times show beside the others. Each is dealt by itself, and all of them are spread
over the parts before anything else is. A module that TIMES does not name counts as an average one, so a new test file runs
without a change here. Every job works out the same parts from the same LIST.
"""
import json
import sys
import xml.etree.ElementTree as tree
from collections import defaultdict

# The modules whose tests are spread over the parts first, one by one.
SPREAD = "sync_"


def module(test):
    return test.split("::", 1)[0]


def listed(path):
    """The names of the tests the list selects, by module."""
    tests = defaultdict(set)
    with open(path) as f:
        suites = json.load(f)["rust-suites"].values()
    for suite in suites:
        for name, test in suite["testcases"].items():
            if test["filter-match"]["status"] == "matches":
                tests[module(name)].add(name)
    if not tests:
        raise SystemExit("the list selects no test")
    return tests


def shared(tests, seconds, of):
    """The modules and the single tests of each part, and how long each part should take."""
    average = sum(seconds.values()) / max(len(seconds), 1) or 1.0
    takes = {}
    whole = {m: len(names) * seconds.get(m, average) for m, names in tests.items()}
    # A module that takes more than a quarter of a part would make the parts uneven.
    long = sum(whole.values()) / of / 4
    for m, names in tests.items():
        if m.startswith(SPREAD) or whole[m] > long:
            takes.update({("test", name): whole[m] / len(names) for name in names})
        else:
            takes["module", m] = whole[m]
    parts, sums = [[] for _ in range(of)], [0.0] * of
    for unit in sorted(takes, key=lambda u: (not u[1].startswith(SPREAD), -takes[u], u)):
        at = sums.index(min(sums))
        parts[at].append(unit)
        sums[at] += takes[unit]
    return parts, sums


def filter_of(part):
    """The filter of nextest that selects these modules and single tests and no other."""
    out = []
    for kind, end in (("module", "(::|$)"), ("test", "$")):
        names = sorted(name for k, name in part if k == kind)
        if names:
            out.append(f"test(/^({'|'.join(names)}){end}/)")
    return " | ".join(out) or "none()"


def read_times(path):
    with open(path) as f:
        rows = [line.split() for line in f if line.strip() and not line.startswith("#")]
    return {name: float(seconds) for name, seconds in rows}


def reported(paths):
    """The name of each test of the reports with the seconds it took."""
    for path in paths:
        for case in tree.parse(path).getroot().iter("testcase"):
            yield case.get("name"), float(case.get("time"))


def main(args):
    what, rest = args[0], args[1:]
    if what == "filter":
        part, of = int(rest[2]), int(rest[3])
        if not 1 <= part <= of:
            raise SystemExit(f"there is no part {part} of {of}")
        parts, sums = shared(listed(rest[0]), read_times(rest[1]), of)
        print("seconds of each part, by the times on file:", [round(s) for s in sums], file=sys.stderr)
        print(filter_of(parts[part - 1]))
    elif what == "times":
        took = defaultdict(list)
        for name, seconds in reported(rest):
            took[module(name)].append(seconds)
        print("# The seconds that one test of each module takes, from the reports of a run. `tools/ci/parts.py times` writes it.")
        for name in sorted(took):
            print(name, f"{sum(took[name]) / len(took[name]):.3f}")
    elif what == "slowest":
        for name, seconds in sorted(reported(rest), key=lambda r: -r[1])[:10]:
            print(f"{seconds:8.1f} s  {name}")
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
