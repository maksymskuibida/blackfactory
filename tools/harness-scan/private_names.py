#!/usr/bin/env python3
"""Fail when a covered line holds a private name or path of a list kept outside git (C-44).

    python3 tools/harness-scan/private_names.py <engine repo> <workspace> <names file>

The covered files are named by covered.txt beside this script. The names file is taken only as the third argument
(no variable, no default place); a missing argument or a file that does not exist fails, naming the argument, and so
does a file with no entry, so the scan never passes on an empty list. The file holds one entry to a line, a name or
a path; blank lines and lines that start with # are not entries. The entries are numbered from 1 in the order they
stand, not counting those lines.

A line matches without regard to case. A path under a home folder is also matched in its `~/` and `$HOME/` forms
(and `${HOME}/`), and an entry written in one of those forms is matched in the others too.

On a match the scan prints the file, the line number and the number of the entry, never the matched text, so no
report, log or page carries a private name. Exit code 0 passes, 1 means a match, 2 means a bad argument or rule.
It only reads and calls no program but `git`. Standard library only.
"""
import os
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from covered_files import ScanError, covered_files, need_folder, read_text, run  # noqa: E402

HOME_PREFIX = re.compile(r"^(?:/(?:Users|home)/[^/]+|/root|~|\$HOME|\$\{HOME\})/(.+)$")


def forms(entry):
    """The lower-cased texts one entry is matched by: itself and, for a path under a home folder, its other forms."""
    out = {entry}
    home = os.path.expanduser("~").rstrip("/")
    found = HOME_PREFIX.match(entry)
    rest = found.group(1) if found else None
    if rest is None and home and entry.startswith(home + "/") and len(entry) > len(home) + 1:
        rest = entry[len(home) + 1 :]
    if rest:
        out.update({f"~/{rest}", f"$HOME/{rest}", f"${{HOME}}/{rest}"})
        if home:
            out.add(f"{home}/{rest}")
    return {f.lower() for f in out}


def read_entries(value):
    if value is None:
        raise ScanError("missing argument <names file> (the third argument)")
    path = Path(value)
    if not path.is_file():
        raise ScanError("argument <names file> is not an existing file")
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        raise ScanError("argument <names file> cannot be read")
    entries = [line.strip() for line in text.splitlines()]
    entries = [e for e in entries if e and not e.startswith("#")]
    if not entries:
        raise ScanError("argument <names file> holds no entry")
    return entries


def main():
    args = sys.argv[1:]
    if len(args) > 3:
        raise ScanError("too many arguments, expected <engine repo> <workspace> <names file>")
    args += [None] * (3 - len(args))
    engine = need_folder(args[0], "<engine repo>")
    workspace = need_folder(args[1], "<workspace>")
    entries = read_entries(args[2])
    matchers = [(number, sorted(forms(e))) for number, e in enumerate(entries, start=1)]

    covered = covered_files(engine, workspace)
    if not covered:
        raise ScanError("covered.txt names no file that exists, so the scan would read nothing")
    found = 0
    for label, path in covered:
        text = read_text(path)
        if text is None:
            continue
        for line_number, line in enumerate(text.splitlines(), start=1):
            low = line.lower()
            for number, texts in matchers:
                if any(t in low for t in texts):
                    print(f"{label}:{line_number}: matches entry {number} of the names file")
                    found += 1
    if found:
        return 1
    print(f"private_names: ok, {len(covered)} covered files, {len(entries)} entries")
    return 0


if __name__ == "__main__":
    run(main)
