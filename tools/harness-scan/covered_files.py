"""The files both harness scans read, taken from covered.txt beside this file (C-44).

Used by reference_overlap.py and private_names.py; it is not a script of its own. It only reads, and calls no
program but `git` (for the merge base and the list of changed files). Standard library only.
"""
import fnmatch
import os
import subprocess
import sys
from pathlib import Path

COVERED = Path(__file__).resolve().parent / "covered.txt"
MAIN_BRANCHES = ("main", "origin/main", "master", "origin/master")


class ScanError(Exception):
    """A failure the scan reports as one line and exit code 2 (a bad argument, a bad rule, no main branch)."""


def parse_rules():
    """The rules of covered.txt as (reads, skip_names, skip_folders); a malformed line fails, naming its number."""
    reads, skip_names, skip_folders = [], [], []
    try:
        text = COVERED.read_text(encoding="utf-8")
    except OSError:
        raise ScanError("covered.txt beside the scripts cannot be read")
    for number, raw in enumerate(text.splitlines(), start=1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) == 3 and parts[0] == "read" and parts[1] in ("engine", "workspace"):
            reads.append((parts[1], parts[2]))
        elif len(parts) == 3 and parts[0] == "skip" and parts[1] == "name":
            skip_names.append(parts[2])
        elif len(parts) == 3 and parts[0] == "skip" and parts[1] == "folder":
            skip_folders.append(parts[2])
        else:
            raise ScanError(f"covered.txt line {number} is not a rule")
    if not reads:
        raise ScanError("covered.txt holds no read rule")
    return reads, skip_names, skip_folders


def git(repo, *args):
    """The output of `git -C repo <args>` as bytes; a git failure raises ScanError with the first args named."""
    try:
        done = subprocess.run(
            ["git", "-C", str(repo), *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False
        )
    except OSError:
        raise ScanError("git cannot be run")
    if done.returncode != 0:
        raise ScanError(f"git {args[0]} failed in the engine repository")
    return done.stdout


def changed_files(repo):
    """Paths (relative to the repository) changed since the merge base with the main branch, and new files."""
    base = None
    for branch in MAIN_BRANCHES:
        probe = subprocess.run(
            ["git", "-C", str(repo), "merge-base", "HEAD", branch],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
        if probe.returncode == 0 and probe.stdout.strip():
            base = probe.stdout.decode().strip()
            break
    if base is None:
        raise ScanError("the engine repository has no main branch to take a merge base with")
    changed = git(repo, "diff", "--name-only", "--no-renames", "--diff-filter=ACMRT", "-z", base)
    new = git(repo, "ls-files", "--others", "--exclude-standard", "-z")
    names = {n.decode("utf-8", "replace") for n in (changed + new).split(b"\0") if n}
    return sorted(names)


def skipped(relative, skip_names, skip_folders):
    """True when a path (relative, with / or the system separator) hits a skip rule."""
    parts = Path(relative).parts
    if any(part in skip_folders for part in parts[:-1]):
        return True
    return any(fnmatch.fnmatchcase(parts[-1], pattern) for pattern in skip_names)


def walk(root, skip_names, skip_folders):
    """Every file under root (a folder), by sorted path, leaving out skipped names and folders and links."""
    found = []
    for here, folders, files in os.walk(root, followlinks=False):
        folders[:] = sorted(f for f in folders if f not in skip_folders and f != ".git")
        for name in sorted(files):
            path = Path(here) / name
            if path.is_symlink() or not path.is_file():
                continue
            if skipped(path.relative_to(root), skip_names, skip_folders):
                continue
            found.append(path)
    return found


def covered_files(engine, workspace):
    """The sorted list of (label, path) pairs both scans read; the label is the path as shown in a report."""
    reads, skip_names, skip_folders = parse_rules()
    chosen = {}
    for where, what in reads:
        if where == "engine" and what == "changed":
            for relative in changed_files(engine):
                path = Path(engine) / relative
                if skipped(relative, skip_names, skip_folders) or path.is_symlink() or not path.is_file():
                    continue
                chosen[f"engine:{relative}"] = path
            continue
        if where == "workspace" and what == "installed":
            skills = Path(engine) / "harness" / "claude" / "skills"
            names = sorted(p.name for p in skills.iterdir() if p.is_dir()) if skills.is_dir() else []
            folders = [(workspace, f".claude/skills/{n}") for n in names]
        else:
            folders = [(engine if where == "engine" else workspace, what.rstrip("/"))]
        for base, relative in folders:
            top = Path(base) / relative
            if not top.is_dir():
                continue
            for path in walk(top, skip_names, skip_folders):
                label = f"{where}:{path.relative_to(base)}"
                chosen[label] = path
    return sorted(chosen.items())


def read_text(path):
    """The text of a file for a scan, or None for a binary file (a NUL byte in its first 8192 bytes)."""
    try:
        data = Path(path).read_bytes()
    except OSError:
        return None
    if b"\0" in data[:8192]:
        return None
    return data.decode("utf-8", "replace")


def need_folder(value, name):
    """The folder an argument names, or a ScanError that names the argument."""
    if value is None:
        raise ScanError(f"missing argument {name}")
    if not Path(value).is_dir():
        raise ScanError(f"argument {name} is not a folder")
    return Path(value)


def run(main):
    """Call main(); print a ScanError as one line to stderr and exit 2 (a failed scan exits 1)."""
    sys.dont_write_bytecode = True
    try:
        sys.exit(main())
    except ScanError as error:
        print(f"{Path(sys.argv[0]).name}: {error}", file=sys.stderr)
        sys.exit(2)
