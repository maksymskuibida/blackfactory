#!/usr/bin/env python3
"""How long the commands take, which git calls they make, and which of these they make again.

    times.py BF [OTHER_BF] [--megabytes 40] [--rounds 7] [--only WORD] [--calls]

BF is a release build of the engine. With OTHER_BF both run on copies of the same projects, by turns, and stand side by side.
For each command it prints the time (the median of the rounds, in milliseconds), the git calls, and how many of them
were asked before in the same command with the same words in the same folder and gave the same answer. `--calls` lists these.
The commands that take words of the human run three times: without a transcript of the session, with one, and with two
of the same session in two folders, each `--megabytes` long.
Every round starts from a fresh copy of the project, at the same place. Run it on a quiet machine.
"""
import argparse
import json
import os
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compare"))
from common import World, copy_tree, environment  # noqa: E402

# Stands in for git while calls are counted: it notes the folder, the words, the index and a sum of the answer.
NOTING_GIT = """#!/bin/sh
out=$(mktemp "%(notes)s/out.XXXXXX")
"%(git)s" "$@" >"$out"
code=$?
{ printf '%%s ' "$code" "$(cksum <"$out" | tr ' ' '-')" "${GIT_INDEX_FILE:+index}"; printf '\\037%%s' "$@"; } | tr '\\n' ' ' >>"%(notes)s/calls"
echo >>"%(notes)s/calls"
cat "$out"
rm -f "$out"
exit $code
"""
APPROVED = "Yes, the design is right, approved."
UNWRITTEN = "Yes, I looked at all of it."


class Program:
    def __init__(self, bf):
        self.bf = Path(bf).resolve()

    def run(self, args, cwd, env, stdin="", timeout=600):
        p = subprocess.run([self.bf, *args], cwd=cwd, env=env, input=stdin, capture_output=True, text=True,
                           errors="backslashreplace", timeout=timeout)
        return p.returncode, p.stdout, p.stderr


def row(i, text, **more):
    """A row of a transcript, as the harness writes one."""
    return json.dumps({"type": "user", "promptId": "prompt-%06d" % i, "sessionId": World.MAIN, **more,
                       "message": {"role": "user", "content": text}}) + "\n"


def transcript(path, megabytes, said):
    """A long session: every tenth row is of the human, the others are what tools gave back."""
    path.parent.mkdir(parents=True, exist_ok=True)
    filler = "The quick brown fox reads line %d of a file. " * 40
    size, i = 0, 0
    with open(path, "w") as f:
        while size < megabytes * 1_000_000:
            i += 1
            if i % 10 == 0:
                line = row(i // 10, "Please look at part %d." % i, origin={"kind": "human"})
            elif i % 10 < 5:
                line = json.dumps({"type": "user", "promptId": "prompt-%06d" % (i // 10), "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t-%d" % i, "content": filler.replace("%d", str(i))}]}}) + "\n"
            else:
                line = json.dumps({"type": "assistant", "message": {"role": "assistant", "content": [
                    {"type": "text", "text": filler.replace("%d", str(i))}]}}) + "\n"
            size += f.write(line)
        for n, text in enumerate(said):
            f.write(row(900_000 + n, text, origin={"kind": "human"}))


class Bench:
    def __init__(self, args):
        self.args = args
        self.work = Path(tempfile.mkdtemp(prefix="bf-times-")).resolve()
        self.at = self.work / "at"
        self.notes = self.work / "notes"
        self.notes.mkdir()
        self.git = shutil.which("git")
        self.programs = [Program(p) for p in args.bf]
        self.bin = self.work / "bin"
        self.bin.mkdir()
        self.plain_git()
        os.environ["PATH"] = "%s:%s" % (self.bin, os.environ["PATH"])
        self.said = 0
        self.rows = []

    def put_git(self, text):
        # The engine pins the program that it finds first, so the file changes and its place does not.
        new = self.bin / "git.new"
        new.write_text(text)
        new.chmod(0o755)
        new.rename(self.bin / "git")

    def plain_git(self):
        self.put_git('#!/bin/sh\nexec "%s" "$@"\n' % self.git)

    def noting_git(self):
        (self.notes / "calls").write_text("")
        self.put_git(NOTING_GIT % {"notes": self.notes, "git": self.git})

    def human(self, world, text, is_written=True):
        """The human says something, with the id that the harness gives it. The transcript names the same id."""
        payload = {"session_id": World.MAIN, "cwd": str(world.root), "permission_mode": "default", "prompt_id":
                   "prompt-%06d" % (900_000 + self.said), "hook_event_name": "UserPromptSubmit", "prompt": text}
        if is_written:
            rows = world.transcripts / "typed" / (World.MAIN + ".jsonl")
            rows.parent.mkdir(parents=True, exist_ok=True)
            with open(rows, "a") as f:
                f.write(row(900_000 + self.said, text, origin={"kind": "human"}))
        self.said += 1
        return world.bf("human-turn", stdin=json.dumps(payload))

    # ---- the projects ----

    def one_project(self):
        """One project with a gate that waits for the words of the human, who has said other things since."""
        world = World(self.at, self.programs[0])
        world.transcripts = self.work / "logs"
        world.begin()
        world.must("gate", "open", "design-1", "--kind", "design")
        world.must("page", "set", "gate-design-1", "https://pages.example.invalid/1")
        world.now += 1
        self.said = 0
        for text in [APPROVED] + ["This is remark %d." % i for i in range(6)]:
            self.human(world, text)
        (world.records() / "notes.md").write_text("# Notes\n")
        world.commit("notes")
        bare = self.at / "remote.git"
        world.git("init", "-q", "--bare", "-b", "main", str(bare))
        world.git("remote", "add", "origin", str(bare))
        world.git("push", "-q", "-u", "origin", "main")
        world.must("sync")
        world.must("gate", "approve", "design-1", "--quote", APPROVED)
        (world.root / "app.txt").write_text("hello\n")
        world.commit("the tool")
        world.must("gate", "open", "design-2", "--kind", "design")
        world.must("page", "set", "gate-design-2", "https://pages.example.invalid/2")
        self.human(world, APPROVED)
        for i in range(6):
            self.human(world, "This is a later remark %d." % i)
        # The harness has not written the row of this one yet.
        self.human(world, UNWRITTEN, is_written=False)
        return world

    def workspace(self):
        """A workspace with four code repositories, each behind its remote."""
        world = World(self.at, self.programs[0])
        world.home.mkdir(parents=True)
        world.root.mkdir()
        self.said = 0

        def repository(at):
            at.mkdir(exist_ok=True)
            world.git("init", "-q", "-b", "main", cwd=at)
            for key, value in (("user.name", "Times"), ("user.email", "times@example.invalid")):
                world.git("config", key, value, cwd=at)

        repository(world.root)
        world.must("init", "--workspace", "--name", "ws")
        world.own_transcripts()
        for name in ("app", "lib", "web", "docs"):
            origin = self.at / (name + "-origin")
            repository(origin)
            for n in ("one", "two"):
                (origin / "a.txt").write_text(n)
                world.git("add", "-A", cwd=origin)
                world.git("commit", "-q", "-m", n, cwd=origin)
                if n == "one":
                    world.git("clone", "-q", str(origin), str(world.root / name))
            world.must("repo", "add", name, "./" + name)
        self.human(world, "I want a table of units.")
        world.must("intent", "new", "table", "--quote", "I want a table of units.")
        self.human(world, "Yes, bring the code repositories up to date, approved.")
        return world

    # ---- one command ----

    def measure(self, group, world, kept, command, stdin=""):
        name = " ".join(command)
        if self.args.only not in group + " " + name:
            return
        cells = []
        env = world.env()

        def once(program, notes=False):
            shutil.rmtree(self.at, ignore_errors=True)
            copy_tree(kept, self.at)
            # The guard names who runs the command, as before every call of a session.
            call = {"session_id": World.MAIN, "cwd": str(world.root), "hook_event_name": "PreToolUse", "tool_name": "Bash",
                    "tool_input": {"command": shlex.join(["bf", *command])}}
            program.run(["guard"], world.root, env, json.dumps(call))
            if notes:
                self.noting_git()
            start = time.perf_counter()
            code, out, err = program.run(command, world.root, env, stdin)
            return (time.perf_counter() - start) * 1000, code, out + err

        # The first run after a copy reads from the disk, so one goes uncounted.
        once(self.programs[0])
        times = {p.bf: [] for p in self.programs}
        for _ in range(self.args.rounds):
            for p in self.programs:
                times[p.bf].append(once(p)[0])
        for p in self.programs:
            _, code, said = once(p, notes=True)
            self.plain_git()
            calls = Counter(line for line in (self.notes / "calls").read_text().splitlines())
            again = {c: n for c, n in calls.items() if n > 1}
            cells.append((statistics.median(times[p.bf]), sum(calls.values()), sum(n - 1 for n in again.values()), code))
            if self.args.calls:
                for c, n in sorted(calls.items(), key=lambda x: -x[1]):
                    words = c.split("\x1f")
                    print("    %2d x  %s%s" % (n, words[0].split("-")[0].split()[0] + " ", " ".join(words[1:])
                                              .replace(str(self.at), "@")
                                              .replace("-c user.name=Black Factory -c user.email=bf@localhost -c commit.gpgsign=false", "")
                                              .replace("-c core.hooksPath=/dev/null -c core.fsmonitor=false -c core.untrackedCache=false", "")))
            if code != cells[0][3]:
                sys.exit("%s ends with %s and %s:\n%s" % (name, cells[0][3], code, said))
        self.rows.append((group, name, cells))
        text = "  ".join("%8.1f ms %3d git %3d again" % c[:3] for c in cells)
        print("%-20s %-52s %s  exit %d" % (group, name[:52], text, cells[0][3]))
        sys.stdout.flush()

    def main(self):
        world = self.one_project()
        kept = self.work / "one"
        copy_tree(self.at, kept)
        for command in (["status"], ["next"], ["waiting"], ["log", "--verify"], ["doctor"], ["audit"], ["pulse"], ["progress"],
                        ["ledger"], ["verify", "start"], ["scan", "licences"], ["sync", "--check"], ["sync"],
                        ["cleanup", "list"], ["gate", "show", "design-2"], ["hook", "session-start"]):
            payload = json.dumps({"session_id": World.MAIN, "cwd": str(world.root), "hook_event_name": "SessionStart"})
            self.measure("one project", world, kept, command, payload if command[0] == "hook" else "")
        said = [APPROVED] + ["This is remark %d." % i for i in range(6)] + [APPROVED] \
            + ["This is a later remark %d." % i for i in range(6)]
        for folders in (0, 1, 2):
            logs = self.work / ("logs-%d" % folders)
            for n in range(folders):
                transcript(logs / ("project-%d" % n) / (World.MAIN + ".jsonl"), self.args.megabytes, said)
            shutil.rmtree(self.work / "logs", ignore_errors=True)
            if folders:
                logs.rename(self.work / "logs")
            for command in (["gate", "approve", "design-2", "--quote", APPROVED], ["word", "--quote", APPROVED, "--seen"],
                            ["word", "--quote", UNWRITTEN, "--seen"],
                            ["word", "--quote", "remark", "--seen"], ["waiting"], ["verify", "start"]):
                self.measure("%d logs" % folders, world, kept, command)
        shutil.rmtree(self.at)
        world = self.workspace()
        kept = self.work / "workspace"
        copy_tree(self.at, kept)
        for command in (["status"], ["next"], ["repo", "list"], ["repo", "sync", "app", "--quote",
                        "Yes, bring the code repositories up to date, approved."], ["repo", "sync"], ["doctor"], ["pulse"]):
            self.measure("workspace", world, kept, command)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("bf", nargs="+", help="one engine, or two to compare")
    parser.add_argument("--megabytes", type=int, default=40, help="how long each transcript is (default 40)")
    parser.add_argument("--rounds", type=int, default=7, help="how often each command is timed (default 7)")
    parser.add_argument("--only", default="", help="the rows with this in their name")
    parser.add_argument("--calls", action="store_true", help="list the git calls of each command")
    bench = Bench(parser.parse_args())
    try:
        bench.main()
    finally:
        shutil.rmtree(bench.work, ignore_errors=True)


if __name__ == "__main__":
    main()
