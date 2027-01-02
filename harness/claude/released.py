"""What earlier releases shipped, in released.txt and released-settings.json, and whose an installed file is.

python3 released.py <version> <the folder harness/claude of that release>   adds a release to both files
python3 released.py --paths   names every file of the harness and every retired one
python3 released.py --judge <.claude folder>   is what the installer asks, with what `bf harness check --json --files` says on
its input. The texts that count as released are the ones built into the engine. When it says none, the ones of released.txt
count for the shipped files, and no file of an earlier flow counts as the factory's. It prints one line for each installed file that is not as
this folder ships it: `release` for the text of an earlier release, `hand` for any other text, which somebody changed by
hand, `panel` for a file in the folder of the old panel that is not as the factory wrote it, `own` for a file of the project's own at the path of an earlier flow, `gone` for a file that an earlier install put there and somebody deleted, and `kept` for one that the human wants to
keep as it is or gone. Then the hash of the shipped file, `-` for a retired one, and the path.
python3 released.py --fits   reads what `bf harness check --json --files` says, and prints `yes` when this folder ships the
same files with the same texts, no more and no fewer, and has the same lists
python3 released.py --same   does the same for a folder that is no factory yet too

The folder comes from the tag of the release, for example with `git archive v0.1.3 harness/claude | tar -x -C <empty folder>`.
Run it when the version is raised, for the release before. A second run with the same folder changes nothing.
"""

import hashlib
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LIST = os.path.join(HERE, "released.txt")
SETTINGS = os.path.join(HERE, "released-settings.json")
# A folder of the harness, and where the installer puts it below .claude/.
FOLDERS = [
    ("agents", "agents"),
    ("rules", "rules"),
    ("skills", "skills"),
    ("page", "skills/factory/page"),
    ("commands", "commands"),
    ("hooks", "hooks"),
    ("ux", "ux"),
]
# Where the installer put the panel before it was a plugin. It is judged as one folder.
OLD_PANEL = "skills/factory-panel"
FILES = [("strings/chat.toml", "skills/factory/chat.toml"), ("strings/no-engine.toml", "hooks/no-engine.toml")]


def without_settings(data):
    """An agent file without the lines of its head that the human sets, as the engine compares it."""
    out, fences = [], 0
    for i, line in enumerate(data.split(b"\n")):
        if line.rstrip() == b"---" and (i == 0 or fences == 1):
            fences += 1
        if not (fences == 1 and line.startswith((b"model:", b"effort:"))):
            out.append(line)
    return b"\n".join(out)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sources(root):
    """Each path below .claude/ with the bytes of the file that is installed there."""
    found = [(os.path.join(root, src), dst) for src, dst in FILES if os.path.isfile(os.path.join(root, src))]
    for src, dst in FOLDERS:
        for folder, _, names in os.walk(os.path.join(root, src)):
            for name in names:
                path = os.path.join(folder, name)
                rel = os.path.relpath(path, os.path.join(root, src)).replace(os.sep, "/")
                if name == ".DS_Store" or src == "page" and (name.endswith(".pyc") or "__pycache__" in rel):
                    continue
                found.append((path, dst + "/" + rel))
    out = {}
    for path, dst in found:
        with open(path, "rb") as f:
            out[dst] = f.read()
    return out


def compared(path, data):
    """The hash by which a file is known: the model and the effort of an agent file do not count."""
    return digest(without_settings(data) if path.startswith("agents/") else data)


def shipped(root):
    return {path: compared(path, data) for path, data in sources(root).items()}


def rows(name):
    """The lines `path hash hash` of a list."""
    try:
        with open(os.path.join(HERE, name), encoding="utf-8") as f:
            lines = [line.split() for line in f if line.strip() and not line.startswith("#")]
    except FileNotFoundError:
        lines = []
    return {words[0]: words[1:] for words in lines}


def behind_a_link(claude, path):
    """Whether a folder on the way to the file is a link: what lies there is not the factory's to touch."""
    parts = path.split("/")[:-1]
    return any(os.path.islink(os.path.join(claude, *parts[: n + 1])) for n in range(len(parts)))


def fits(is_factory):
    try:
        said = json.load(sys.stdin)
        files, lists = said["files"], said["lists"]
        if is_factory:
            said["folder"]
    except (ValueError, KeyError, TypeError):
        return "no_answer"
    have = {path: digest(data) for path, data in sources(HERE).items()}
    for name in lists:
        with open(os.path.join(HERE, name), "rb") as f:
            if digest(f.read()) != lists[name]:
                return "other_version"
    return "yes" if have == files else "other_version"


def changed_in_old_panel(claude, known):
    """The files of the old panel's folder that are not as the factory wrote them. A link counts, and so does what is no file at all,
    such as a named pipe, which is never opened: that would wait for a writer. A copy of the installer does not."""
    top = os.path.join(claude, OLD_PANEL)
    if os.path.islink(top) or behind_a_link(claude, OLD_PANEL):
        return [OLD_PANEL]
    found = []
    for folder, folders, names in os.walk(top):
        for name in folders + names:
            path = os.path.join(folder, name)
            rel = os.path.relpath(path, claude).replace(os.sep, "/")
            if os.path.islink(path):
                found.append(rel)
            elif name in names and name != ".DS_Store" and not re.search(r"\.bak(\.\d+)?$", name):
                if not os.path.isfile(path):
                    found.append(rel)
                    continue
                with open(path, "rb") as f:
                    if digest(f.read()) not in known(rel):
                        found.append(rel)
    return sorted(found)


def judge(claude):
    try:
        said = json.load(sys.stdin)
        released, retired = said["released"], said["retired"]
    except (ValueError, KeyError, TypeError):
        released, retired = rows("released.txt"), {path: [] for path in rows("retired.txt")}
    try:
        with open(os.path.join(claude, ".bf-harness"), encoding="utf-8") as f:
            listed = {e["path"]: e for e in json.load(f)["files"] if "sha256" in e}
    except (OSError, ValueError, KeyError, TypeError):
        listed = {}

    def installed(path):
        if not os.path.isfile(os.path.join(claude, path)):
            return None
        try:
            with open(os.path.join(claude, path), "rb") as f:
                return f.read()
        except OSError:
            return None

    for path, data in sorted(sources(HERE).items()):
        have = installed(path)
        entry = listed.get(path, {})
        if have == data or have is None and not entry:
            continue
        known = "" if have is None else compared(path, have)
        if entry.get("kept") == compared(path, data) and entry.get("kept_text") == known:
            whose = "kept"
        elif have is None:
            whose = "gone"
        elif compared(path, have) in released.get(path, []) + [compared(path, data)]:
            whose = "release"
        else:
            whose = "hand"
        print(whose, compared(path, data), path)
    changed = changed_in_old_panel(claude, lambda path: retired.get(path, []) + released.get(path, []))
    for path in changed:
        print("panel", "-", path)
    # A file at the path of an earlier flow is the factory's by its content, or by the list of an earlier install.
    for path, hashes in sorted(retired.items()):
        if path in changed:
            continue
        have = None if behind_a_link(claude, path) else installed(path)
        # An agent file is still the factory's when the human set nothing in it but the model or the effort.
        if have is not None and (digest(have) in hashes or compared(path, have) in released.get(path, [])):
            print("release", "-", path)
        elif have is not None and path in listed:
            print("hand", "-", path)
        elif os.path.lexists(os.path.join(claude, path)):
            print("own", "-", path)


def add_settings(version, root):
    """Keep the settings that the release shipped. Releases with the same ones stand together."""
    with open(os.path.join(root, "settings.fragment.json"), encoding="utf-8") as f:
        fragment = json.load(f)
    try:
        with open(SETTINGS, encoding="utf-8") as f:
            all_of = json.load(f)
    except FileNotFoundError:
        all_of = []
    for one in all_of:
        one["versions"] = [v for v in one["versions"] if v != version]
    same = next((one for one in all_of if one["settings"] == fragment), None)
    if same is None:
        same = {"versions": [], "settings": fragment}
        all_of.append(same)
    same["versions"].append(version)
    with open(SETTINGS, "w", encoding="utf-8") as f:
        json.dump([one for one in all_of if one["versions"]], f, indent=1)
        f.write("\n")


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--judge":
        return judge(sys.argv[2])
    if sys.argv[1:] in (["--fits"], ["--same"]):
        return print(fits(sys.argv[1] == "--fits"))
    if sys.argv[1:] == ["--paths"]:
        return print("\n".join(sorted(list(sources(HERE)) + list(rows("retired.txt")))))
    if len(sys.argv) != 3 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]) or not os.path.isdir(os.path.join(sys.argv[2], "skills")):
        sys.exit(__doc__.strip())
    version, root = sys.argv[1:3]
    head, versions, files = [], [], {}
    with open(LIST, encoding="utf-8") as f:
        for line in f.read().splitlines():
            words = line.split()
            if line.startswith("#"):
                head.append(line)
            elif words and words[0] == "versions":
                versions = words[1:]
            elif words:
                files[words[0]] = words[1:]
    for path, digest in shipped(root).items():
        if digest not in files.setdefault(path, []):
            files[path].append(digest)
    versions = sorted(set(versions + [version]), key=lambda v: [int(n) for n in v.split(".")])
    lines = head + [" ".join(["versions"] + versions)]
    lines += [" ".join([path] + sorted(files[path])) for path in sorted(files)]
    with open(LIST, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    add_settings(version, root)


if __name__ == "__main__":
    main()
