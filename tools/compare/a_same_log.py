#!/usr/bin/env python3
"""Same log: old and new write the same logs, heads and quick copies in every journey, and read each other's.

    a_same_log.py OLD NEW [--only WORD] [--work FOLDER]

The journeys and the scripts of the refusals (`tools/light-verify/journeys`, `nos`, `forgery`) and `more-commands.sh`,
which runs the commands that none of them runs, go once with each engine. Compared: the counts of each script, its
transcript, every file it left (logs, heads, quick copies, records), and `steps`: what each call of `bf` did to the
disk, in order, with the locks it asked for and the files it made the disk keep.
Then each engine verifies and reads the projects of both, and must say the same of each.
The engine is the release build here, because the installer refuses a test build.
With `--work` the projects stay, for `c_same_standing.py --logs`.
"""
import os
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import NOW, Comparison, Mask, copy_tree, difference, masked, put_program, read_tree  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
SCRIPTS = REPO / "tools/light-verify"
SESSION = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab"
READS = [["log", "--verify"], ["log", "--json"], ["status", "--json"], ["next", "--json"], ["waiting"], ["gate", "list", "--json"],
         ["cleanup", "list", "--json"], ["decision", "list", "--json"], ["verify", "show", "--json"], ["ledger", "--json"],
         ["intent", "list", "--all", "--json"], ["hooks", "list", "--json"], ["duty", "list", "--json"], ["audit"]]

# `mktemp` for the scripts, with names that are the same in every run: a name is part of what they say.
MKTEMP = """#!/bin/sh
n=0
for last; do :; done
case $last in *XXXXXX) ;; *) last=${TMPDIR:-/tmp}/tmp.XXXXXX ;; esac
while :; do
  n=$((n + 1))
  name=${last%XXXXXX}$(printf 'RUN%03d' $n)
  case "$*" in -d* | *' -d'*) mkdir "$name" 2>/dev/null && break ;; *) (set -C; : >"$name") 2>/dev/null && break ;; esac
done
echo "$name"
"""


def scripts(only, source):
    found = sorted((source / "journeys").glob("*.sh")) + sorted((source / "nos").glob("[nrcm][0-9]*.sh")) \
        + sorted((source / "forgery").glob("*.sh"))
    skip = {"lib.sh", "run-all.sh", "forge-lib.sh", "setup.sh"}
    # The long ones first, so that none is left alone at the end.
    long = ["tool-hooks.sh", "other-machine.sh", "n39-watch-and-wake.sh"]
    found.sort(key=lambda s: s.name not in long)
    return [s for s in found if s.name not in skip and only in s.name]


def main():
    c = Comparison(__doc__.splitlines()[0], [("--only", str, "", "the scripts with this in their name"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])
    here = c.work / "run"      # where a script runs: the same place for both engines
    (c.work / "mktemp").write_text(MKTEMP)
    (c.work / "mktemp").chmod(0o755)
    # A copy of the scripts that puts no process number into a name.
    source = c.work / "repo/tools/light-verify"
    copy_tree(SCRIPTS, source)
    shutil.copy2(Path(__file__).with_name("more-commands.sh"), source / "journeys/more-commands.sh")
    for script in source.rglob("*.sh"):
        script.write_text(script.read_text().replace("-$$", "-PID"))
    names = scripts(c.args.only, source)
    # The scripts take `$RANDOM` into names and files. Bash gives the same row of numbers after the same start.
    (c.work / "bash-env").write_text("RANDOM=%d\n" % c.args.seed)

    def env(engine, folder):
        return {"PATH": str(folder / "bin") + ":" + os.environ["PATH"], "HOME": str(folder / "home"), "BF": str(folder / "bin/bf"),
                "VERIFY_SCRATCH": str(folder / "scratch"), "VERIFY_KEEP": "1", "VERIFY_MAIN_SESSION": SESSION,
                "BF_TEST_NOW": str(NOW), "BF_TEST_CLOCK": str(folder / "clock"), "BF_KILL_TRACE": str(folder / "steps"),
                "TZ": "UTC", "LANG": "C.UTF-8", "TMPDIR": str(folder / "tmp"),
                "LD_PRELOAD": os.environ["LD_PRELOAD"], "BASH_ENV": str(c.work / "bash-env"),
                "LV_REPO": str(REPO), "LV_HARNESS": str(REPO / "harness/claude"),
                **engine.asks_once()}

    def place(script, engine):
        """An empty folder for the script, with this engine as the program `bf`."""
        folder = here / script.stem
        shutil.rmtree(folder, ignore_errors=True)
        for name in ("bin", "home", "scratch", "tmp"):
            (folder / name).mkdir(parents=True)
        put_program(engine.release, folder / "bin/bf")
        put_program(c.work / "mktemp", folder / "bin/mktemp")
        return folder

    def play(script):
        """Runs one script with each engine and keeps what it left below `old` and `new`."""
        out = []
        for engine in (c.old, c.new):
            folder = place(script, engine)
            with open(folder / "console.txt", "w") as console:
                p = subprocess.run(["bash", str(script)], env=env(engine, folder), cwd=folder, stdin=subprocess.DEVNULL,
                                   stdout=console, stderr=subprocess.STDOUT, timeout=600)
            tree = read_tree(folder, skip=("bin", "home", "tmp"))
            # One script lists the texts inside the program file. The compiler cuts them as it likes: a word stands there
            # in pieces, and other pieces after any change of the code.
            tree = {k: "\n".join(l for l in t.split("\n") if not l.startswith("BF_ variables in the binary:"))
                    for k, t in tree.items() if not k.endswith(("help/strings.txt", "help/env.txt"))}
            tree["the exit code"] = str(p.returncode)
            keep = c.work / engine.name / script.stem
            shutil.rmtree(keep, ignore_errors=True)
            keep.parent.mkdir(exist_ok=True)
            shutil.move(folder, keep)
            out.append(tree)
        return out

    def projects(kept):
        """The projects that a script left: (project, state folder), below the kept folder."""
        for root in sorted(kept.rglob("factory")):
            if root.is_dir() and (root / "config.toml").is_file():
                state = next((s for s in (root.parent.parent / n for n in ("state", "state-home")) if s.is_dir()), None)
                if state:
                    yield root.parent.relative_to(kept), state.relative_to(kept)

    def read(script, engine, folder):
        """What an engine says of every project below the folder."""
        out = {}
        for project, state in projects(folder):
            e = dict(env(engine, folder), BF_STATE_HOME=str(folder / state), BF_SESSION=SESSION)
            intents = [["--space", p.parent.parent.name, "--intent", p.name]
                       for p in sorted((folder / project).glob("factory/spaces/*/intents/*")) if p.is_dir()]
            for args in READS:
                for more in intents or [[]]:
                    p = subprocess.run([folder / "bin/bf", *args, *more], cwd=folder / project, env=e, capture_output=True, text=True,
                                       errors="backslashreplace", stdin=subprocess.DEVNULL, timeout=120)
                    key = "%s: bf %s" % (project, " ".join(args + more))
                    out[key] = "exit %s\n%s\n%s" % (p.returncode, p.stdout, p.stderr)
        return out

    def one(script):
        began = time.time()
        trees = play(script)
        ran = time.time()
        found = difference(masked(trees[0], Mask()), masked(trees[1], Mask()))
        logs = [t for k, t in trees[0].items() if k.endswith("events.jsonl")]
        # Who reads whose projects. Each read starts from the project as the script left it.
        said = {}
        for writer in ("old", "new"):
            for engine in (c.old, c.new):
                folder = here / script.stem
                copy_tree(c.work / writer / script.stem, folder)
                put_program(engine.release, folder / "bin/bf")
                said[writer, engine.name] = read(script, engine, folder)
                shutil.rmtree(folder)
        reads = []
        for writer in ("old", "new"):
            a, b = said[writer, "old"], said[writer, "new"]
            lines = difference(masked(a, Mask()), masked(b, Mask()))
            if lines:
                reads.append((writer, lines))
        if os.environ.get("BF_COMPARE_TIMES"):
            print("%5.1f s run, %5.1f s read  %s" % (ran - began, time.time() - ran, script.name), file=sys.stderr)
        return script, found, logs, reads, len(said["old", "old"])

    with ThreadPoolExecutor(c.args.jobs) as pool:
        for script, found, logs, reads, asked in pool.map(one, names):
            c.count("scripts")
            c.count("logs", len(logs))
            c.count("lines of logs", sum(t.count("\n") for t in logs))
            c.count("answers to a read", asked * 2)
            if found:
                c.differs(script.name, found)
            for writer, lines in reads:
                c.differs("%s: what old and new read in the project that %s wrote" % (script.name, writer), lines)
    c.end({"scripts": len(names), "logs": len(names) // 2, "lines of logs": 5 * len(names), "answers to a read": len(names)})


if __name__ == "__main__":
    main()
