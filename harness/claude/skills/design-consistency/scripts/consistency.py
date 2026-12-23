#!/usr/bin/env python3
"""Report records of an intent that disagree with each other, one line each.

Usage: python3 consistency.py [--repo <checkout>] [--in <file>]

It reads JSON on standard input, or from `--in <file>`: an object whose `items` is a list of
records (each with `id`, `kind`, `title` and its other fields), or the plain list. With `--repo`,
and `space` and `intent` in the object, it also compares with the records of the last commit
(`git show`, records kept as `.toml` files in the folder layout of the earlier flow). It only
reads, and calls no program but `git show`. Standard library only, so the system python3 of any
machine runs it.
"""
import json
import re
import subprocess
import sys

TITLE_MAX = 140
LINK_FIELDS = ("links", "delivers", "depends_on", "proves", "after", "checks")
SCALAR_FIELDS = ("checkpoint", "unit", "from", "to")
NOT_PROSE = ("id", "title", "kind", "intent", "space", "stage", "maker") + LINK_FIELDS + SCALAR_FIELDS


def as_list(value):
    return [v for v in value if isinstance(v, str)] if isinstance(value, list) else []


def prose(record):
    """Every string a record holds, lists and tables walked, joined by newlines, but for the
    identity and link fields (a gone ID in a link field is the missing-link check's)."""
    found = []

    def walk(value):
        if isinstance(value, str):
            found.append(value)
        elif isinstance(value, list):
            for v in value:
                walk(v)
        elif isinstance(value, dict):
            for v in value.values():
                walk(v)

    for key, value in record.items():
        if key not in NOT_PROSE:
            walk(value)
    return "\n".join(found)


def missing_links(items, ids):
    for r in items:
        refs = [(f, x) for f in LINK_FIELDS for x in as_list(r.get(f))]
        refs += [(f, r[f]) for f in SCALAR_FIELDS if isinstance(r.get(f), str)]
        for field, x in refs:
            if x not in ids:
                yield f"missing-link {r['id']} {field} {x} does not exist"


def no_depends(items):
    for c in items:
        if c.get("kind") == "component" and "depends_on" not in c:
            yield f"no-depends {c['id']} is a component with no depends_on"


def cycles(items, kind):
    graph = {r["id"]: as_list(r.get("depends_on")) for r in items if r.get("kind") == kind}
    index, low, stack, on, found = {}, {}, [], set(), []
    sys.setrecursionlimit(10000)

    def visit(v):
        index[v] = low[v] = len(index)
        stack.append(v)
        on.add(v)
        for w in graph[v]:
            if w not in graph:
                continue
            if w not in index:
                visit(w)
                low[v] = min(low[v], low[w])
            elif w in on:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            group = []
            while True:
                w = stack.pop()
                on.discard(w)
                group.append(w)
                if w == v:
                    break
            if len(group) > 1 or v in graph[v]:
                found.append(sorted(group))

    for v in graph:
        if v not in index:
            visit(v)
    for group in sorted(found):
        yield f"cycle {kind} {' -> '.join(group + group[:1])}"


def long_titles(items):
    for r in items:
        t = r.get("title")
        if isinstance(t, str) and len(t) > TITLE_MAX:
            yield f"long-title {r['id']} has {len(t)} characters, over {TITLE_MAX}"


def git_show(repo, spec):
    try:
        done = subprocess.run(
            ["git", "show", spec], cwd=repo, capture_output=True, text=True, check=False
        )
    except OSError:
        return None
    return done.stdout if done.returncode == 0 else None


def old_title(copy):
    m = re.search(r'^title = (".*"|\'.*\')\s*$', copy, re.M)
    if not m:
        return None
    raw = m.group(1)
    if raw[0] == "'":
        return raw[1:-1]
    try:
        return json.loads(raw)
    except ValueError:
        return raw[1:-1]


def names(text, ident):
    return re.search(r"(?<![A-Za-z0-9-])" + re.escape(ident) + r"(?![A-Za-z0-9])", text)


def since_commit(items, ids, repo, space, intent):
    base = f"factory/spaces/{space}/intents/{intent}/records"
    listing = git_show(repo, f"HEAD:{base}")
    if listing is None:
        return
    for line in listing.splitlines()[2:]:
        gone = line.strip()
        if not gone.endswith(".toml") or gone[:-5] in ids:
            continue
        gone = gone[:-5]
        for r in items:
            if names(prose(r), gone):
                yield f"gone-id {r['id']} names {gone}, a record gone since the last commit"
    for c in items:
        copy = git_show(repo, f"HEAD:{base}/{c['id']}.toml")
        before = old_title(copy) if copy else None
        if not before or before == c.get("title"):
            continue
        for r in items:
            if r["id"] != c["id"] and before in prose(r):
                yield f'old-title {r["id"]} names the old title of {c["id"]}: "{before}"'


def report(data, repo):
    items = [r for r in data.get("items", []) if isinstance(r, dict) and "id" in r]
    ids = {r["id"] for r in items}
    out = list(missing_links(items, ids)) + list(no_depends(items))
    out += list(cycles(items, "component")) + list(cycles(items, "unit"))
    out += list(long_titles(items))
    if repo and data.get("space") and data.get("intent"):
        out += list(since_commit(items, ids, repo, data["space"], data["intent"]))
    return out


def main(argv):
    repo, path, args = None, None, list(argv)
    while args:
        flag = args.pop(0)
        if flag in ("--repo", "--in") and args:
            if flag == "--repo":
                repo = args.pop(0)
            else:
                path = args.pop(0)
        else:
            print("usage: consistency.py [--repo <workspace>] [--in <file>]", file=sys.stderr)
            return 2
    try:
        text = open(path).read() if path else sys.stdin.read()
        data = json.loads(text)
    except (OSError, ValueError) as err:
        print(f"consistency.py: cannot read the records: {err}", file=sys.stderr)
        return 2
    for line in report(data if isinstance(data, dict) else {"items": data}, repo):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
