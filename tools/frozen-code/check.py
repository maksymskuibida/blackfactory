#!/usr/bin/env python3
"""The frozen-code check (C-32, R-85, D-196, TH-34): the run must not change the engine's loading, locking or log code.

    python3 tools/frozen-code/check.py <repository> [<commit>] [--main <ref>]

The list belongs to one run: a run that must leave some code alone adds `tools/frozen-code/list.toml`, and takes it
out when it ends. No list lies here now, and without one this script says that it cannot check and exits 1. A list
has `files = ["a/file.rs", "a/folder/"]` and one `[[function]]` table with `name` and `file` for each function:
`plan::load` is the free function `load` of plan.rs, `store::Project::get` is the method `get` of an `impl` of
`Project` in store.rs.

Reads `tools/frozen-code/list.toml` at the commit (the head by default), finds the merge base of the commit and the
main branch (`main`, else `origin/main`, unless --main names another ref), and reads each listed file, folder and
function at both with git. It prints one line and fails (exit 1) for every entry that differs, or that it cannot
find at either end. The text of a function runs from its `fn` line to its closing brace, found by counting braces
outside strings and comments.

It also prints one line for each change of `list.toml` or of this script since the merge base, naming what changed.
Such a change does not fail the check by itself, because a unit may need to follow a rename on main (D-196), but
it is always shown so the checkpoint review sees every edit of the list and the script (TH-34).

Lines: `FAIL <what>: <why>`, `NOTE <what>: <what changed>`, and a last line `frozen-code: ok` or
`frozen-code: failed (n)`. The check only reads and calls git: it writes nothing and makes no network call.
Standard library only.
"""
import re
import subprocess
import sys
import tomllib
from pathlib import Path

LIST_PATH = "tools/frozen-code/list.toml"
SCRIPT_PATH = "tools/frozen-code/check.py"
MAIN_REFS = ("main", "origin/main")


class Usage(Exception):
    pass


def git(repo, *args):
    """Run git in `repo`; return (exit code, stdout bytes). Never touches the network."""
    p = subprocess.run(
        ["git", "-C", str(repo), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        stdin=subprocess.DEVNULL,
    )
    return p.returncode, p.stdout


def git_text(repo, *args):
    code, out = git(repo, *args)
    return code, out.decode("utf-8", errors="surrogateescape")


def show(repo, rev, path):
    """The text of `path` at `rev`, or None when it is not there."""
    code, text = git_text(repo, "show", f"{rev}:{path}")
    return text if code == 0 else None


def object_id(repo, rev, path):
    """The id of the file or folder `path` at `rev`, or None when it is not there."""
    code, text = git_text(repo, "rev-parse", "--verify", "--quiet", f"{rev}:{path.rstrip('/')}")
    return text.strip() if code == 0 and text.strip() else None


def resolve_commit(repo, rev):
    code, text = git_text(repo, "rev-parse", "--verify", "--quiet", f"{rev}^{{commit}}")
    if code != 0 or not text.strip():
        raise Usage(f"no commit {rev} in {repo}")
    return text.strip()


def find_main(repo, given):
    for ref in (given,) if given else MAIN_REFS:
        code, text = git_text(repo, "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")
        if code == 0 and text.strip():
            return text.strip()
    raise Usage(f"no main branch ({given or ' or '.join(MAIN_REFS)}) in {repo}")


# ---------------------------------------------------------------------------------------------------------------
# Rust text: blank out comments and the inside of strings and characters, so braces can be counted.


RAW_STRING = re.compile(r'b?r(#*)"')


def mask(src):
    """The same text with comments and the contents of strings and characters replaced by spaces (newlines kept)."""
    out = list(src)
    n = len(src)

    def blank(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    i = 0
    while i < n:
        c = src[i]
        if c == "/" and src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
        elif c == "/" and src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif c in "rb" and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")) and RAW_STRING.match(src, i):
            m = RAW_STRING.match(src, i)
            end = src.find('"' + m.group(1), m.end())
            end = n if end < 0 else end + 1 + len(m.group(1))
            blank(m.end(), max(m.end(), end - 1 - len(m.group(1))))
            i = end
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            blank(i + 1, min(j, n))
            i = j + 1
        elif c == "'":
            if i + 1 < n and src[i + 1] == "\\":
                j = src.find("'", i + 3)
                j = n - 1 if j < 0 else j
                blank(i + 1, j)
                i = j + 1
            elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "'":
                blank(i + 1, i + 2)
                i += 3
            else:  # a lifetime
                i += 1
        else:
            i += 1
    return "".join(out)


def depths(masked):
    """depth[k] is the number of braces open before position k."""
    d, cur = [0] * (len(masked) + 1), 0
    for k, ch in enumerate(masked):
        d[k] = cur
        if ch == "{":
            cur += 1
        elif ch == "}":
            cur -= 1
    d[len(masked)] = cur
    return d


def close_of(masked, open_at):
    """The index just after the brace that closes the one at `open_at`, or None."""
    depth = 0
    for k in range(open_at, len(masked)):
        if masked[k] == "{":
            depth += 1
        elif masked[k] == "}":
            depth -= 1
            if depth == 0:
                return k + 1
    return None


def body_start(masked, after):
    """The index of the `{` that opens a function body found from `after`, or None for a function without one."""
    nest = 0
    for k in range(after, len(masked)):
        ch = masked[k]
        if ch in "([":
            nest += 1
        elif ch in ")]":
            nest -= 1
        elif nest == 0 and ch == ";":
            return None
        elif nest == 0 and ch == "{":
            return k
    return None


def function_text(src, name):
    """The text of the function `name` (a path such as `plan::load` or `store::Project::get_record`) in the Rust
    text `src`, from its `fn` line to its closing brace. Raises LookupError, saying why, when it is not exactly one."""
    parts = name.split("::")
    fn_name = parts[-1]
    owner = parts[-2] if len(parts) >= 3 and parts[-2][:1].isupper() else None
    masked = mask(src)
    depth = depths(masked)
    lo, hi, want = 0, len(masked), 0
    spans = [(0, len(masked), 0)]
    if owner:
        spans = []
        for m in re.finditer(r"(?m)^impl\b", masked):
            if depth[m.start()] != 0:
                continue
            ob = masked.find("{", m.end())
            if ob < 0 or not re.search(rf"\b{re.escape(owner)}\b", masked[m.end() : ob]):
                continue
            end = close_of(masked, ob)
            if end is not None:
                spans.append((ob, end, 1))
        if not spans:
            raise LookupError(f"no impl block of {owner}")
    found = []
    pattern = re.compile(rf"\bfn\s+{re.escape(fn_name)}\s*[<(]")
    for lo, hi, want in spans:
        for m in pattern.finditer(masked, lo, hi):
            if depth[m.start()] == want:
                found.append(m)
    if not found:
        raise LookupError(f"no function {fn_name}")
    if len(found) > 1:
        raise LookupError(f"{len(found)} functions {fn_name} in the same scope")
    m = found[0]
    ob = body_start(masked, m.end() - 1)  # the match ends on the `(` or `<`, which the scan counts
    if ob is None:
        raise LookupError(f"function {fn_name} has no body")
    end = close_of(masked, ob)
    if end is None:
        raise LookupError(f"function {fn_name} has no closing brace")
    start = src.rfind("\n", 0, m.start()) + 1
    return src[start:end]


# ---------------------------------------------------------------------------------------------------------------
# The list and the comparison.


def parse_list(text):
    data = tomllib.loads(text)
    entries = {}
    for path in data.get("files", []):
        entries[("path", path)] = {"path": path}
    for f in data.get("function", []):
        entries[("function", f["file"], f["name"])] = {"file": f["file"], "name": f["name"]}
    return data, entries


def label(key):
    return f"{key[1]}" if key[0] == "path" else f"{key[2]} ({key[1]})"


def read_tool_file(repo, commit, path, from_head):
    """A file of the tools at the commit; with no commit named, the working copy's own file when the commit has none."""
    text = show(repo, commit, path)
    if text is not None:
        return text, False
    if from_head:
        p = Path(repo) / path
        if p.is_file():
            return p.read_text(encoding="utf-8", errors="surrogateescape"), True
    return None, False


def compare_entry(repo, key, base, commit):
    """None when the entry is the same at both ends, else the reason it fails."""
    if key[0] == "path":
        path = key[1]
        a, b = object_id(repo, base, path), object_id(repo, commit, path)
        what = "folder" if path.endswith("/") else "file"
        if a is None and b is None:
            return f"cannot find the {what} at the merge base or at the commit"
        if a is None:
            return f"cannot find the {what} at the merge base"
        if b is None:
            return f"cannot find the {what} at the commit"
        if a == b:
            return None
        if path.endswith("/"):
            _, names = git_text(repo, "diff", "--name-only", base, commit, "--", path)
            files = ", ".join(names.split())
            return f"changed since the merge base ({files})"
        return "changed since the merge base"
    _, file, name = key
    texts = []
    for end, rev in (("merge base", base), ("commit", commit)):
        src = show(repo, rev, file)
        if src is None:
            return f"cannot find the file at the {end}"
        try:
            texts.append(function_text(src, name))
        except LookupError as e:
            return f"cannot find the function at the {end}: {e}"
    if texts[0] != texts[1]:
        return "changed since the merge base"
    return None


def describe_list_change(base_text, commit_text):
    """One line for each change of the list since the merge base."""
    lines = []
    if base_text is None:
        _, entries = parse_list(commit_text)
        return [f"list.toml: added with {len(entries)} entries"]
    if commit_text is None:
        return ["list.toml: removed"]
    if base_text == commit_text:
        return []
    b_data, b_entries = parse_list(base_text)
    c_data, c_entries = parse_list(commit_text)
    for key in b_entries:
        if key not in c_entries:
            lines.append(f"list.toml: entry dropped: {label(key)}")
    for key in c_entries:
        if key not in b_entries:
            lines.append(f"list.toml: entry added: {label(key)}")
    if not lines:
        lines.append("list.toml: edited, the entries are the same (comments, the base or the layout)")
    return lines


def run(repo, commit_arg, main_arg):
    commit = resolve_commit(repo, commit_arg or "HEAD")
    main = find_main(repo, main_arg)
    code, text = git_text(repo, "merge-base", commit, main)
    if code != 0 or not text.strip():
        raise Usage(f"no merge base of {commit[:9]} and the main branch in {repo}")
    base = text.split()[0]
    from_head = commit_arg is None
    out, failures = [], 0

    list_text, uncommitted = read_tool_file(repo, commit, LIST_PATH, from_head)
    if list_text is None:
        raise Usage(f"no {LIST_PATH} at {commit[:9]}")
    base_list = show(repo, base, LIST_PATH)
    if uncommitted:
        out.append(f"NOTE list.toml: read from the working copy, it is not at the commit")
    try:
        _, entries = parse_list(list_text)
    except (tomllib.TOMLDecodeError, KeyError, TypeError) as e:
        raise Usage(f"{LIST_PATH} cannot be read: {e}")
    if not entries:
        raise Usage(f"{LIST_PATH} lists nothing")

    for key, _ in entries.items():
        why = compare_entry(repo, key, base, commit)
        if why:
            failures += 1
            out.append(f"FAIL {label(key)}: {why}")

    try:
        out.extend(f"NOTE {line}" for line in describe_list_change(base_list, list_text))
    except (tomllib.TOMLDecodeError, KeyError, TypeError) as e:
        out.append(f"NOTE list.toml: changed, and the merge base's list cannot be read: {e}")

    script_text, script_uncommitted = read_tool_file(repo, commit, SCRIPT_PATH, from_head)
    base_script = show(repo, base, SCRIPT_PATH)
    if script_text is None and base_script is None:
        pass
    elif base_script is None:
        out.append("NOTE check.py: added since the merge base")
    elif script_text is None:
        out.append("NOTE check.py: removed since the merge base")
    elif script_text != base_script:
        out.append("NOTE check.py: edited since the merge base")

    out.append("frozen-code: ok" if not failures else f"frozen-code: failed ({failures})")
    return out, failures


def main(argv):
    args = argv[1:]
    main_ref = None
    if "--main" in args:
        i = args.index("--main")
        if i + 1 >= len(args):
            print("usage: check.py <repository> [<commit>] [--main <ref>]", file=sys.stderr)
            return 2
        main_ref = args[i + 1]
        del args[i : i + 2]
    if not 1 <= len(args) <= 2:
        print("usage: check.py <repository> [<commit>] [--main <ref>]", file=sys.stderr)
        return 2
    try:
        lines, failures = run(args[0], args[1] if len(args) == 2 else None, main_ref)
    except Usage as e:
        print(f"frozen-code: cannot check: {e}")
        return 1
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
