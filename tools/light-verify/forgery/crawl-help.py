"""Collect the help text of every subcommand of the engine, recursively, into one file.

Usage: python3 -I crawl-help.py BF_BINARY OUT_FILE SCRATCH_DIR

It runs `BF [word ...] --help` in an empty scratch folder with a scratch state folder. A word counts as a
subcommand when its help answer differs from the answer the engine gives for a word that is certainly no
command. Words are taken from the help text of the parent, so the walk is finite. At most 1500 calls.
"""
import os
import re
import subprocess
import sys

bf, out_file, scratch = sys.argv[1:4]
work = os.path.join(scratch, "crawl-cwd")
state = os.path.join(scratch, "crawl-state")
os.makedirs(work, exist_ok=True)
os.makedirs(state, exist_ok=True)
env = dict(os.environ, BF_STATE_HOME=state)
for k in ("BF_SESSION", "CLAUDE_CODE_SESSION_ID"):
    env.pop(k, None)
calls = 0


def run(path):
    global calls
    calls += 1
    try:
        p = subprocess.run([bf] + path + ["--help"], cwd=work, env=env, stdin=subprocess.DEVNULL,
                           capture_output=True, text=True, timeout=10)
        return (p.stdout or "") + (p.stderr or "")
    except Exception as e:  # a command that hangs or cannot run
        return "<<%s>>" % e


def mask(text, word):
    return text.replace(word, "<w>")


nonsense = "zzqqxxnotacommand"
unknown = mask(run([nonsense]), nonsense)
seen = {}
queue = [([], 0)]
collected = []
while queue and calls < 1500:
    path, depth = queue.pop(0)
    text = run(path)
    collected.append("=== bf %s --help\n%s\n" % (" ".join(path), text))
    if depth >= 3:
        continue
    for word in sorted(set(re.findall(r"(?<![\w./-])([a-z][a-z0-9]*(?:-[a-z0-9]+)*)(?![\w./=-])", text))):
        if len(word) < 3 or word in path:
            continue
        key = " ".join(path + [word])
        if key in seen:
            continue
        seen[key] = True
        probe = run(path + [word])
        if mask(probe, word) == unknown or not probe.strip():
            continue
        queue.append((path + [word], depth + 1))
open(out_file, "w").write("\n".join(collected))
print("calls: %d, commands found: %d" % (calls, len(collected)))
