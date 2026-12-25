#!/usr/bin/env python3
"""Same typed words: old and new count the same messages as typed by the human, whatever the transcripts say.

    k_same_typed.py OLD NEW [--stories 80]

In each story the human's messages come in by the prompt hook, and the harness writes their rows into the transcripts of the
session, which lie in no folder, in one or in several. A row says that the human typed it, that another session or the harness
sent it, or nothing that is known. It can have the id of the message or none, its words or more around them, and can miss in
one of the folders. Between the commands a transcript grows, is replaced by another one, or goes. Then
the words are used: for a gate, a change, an intent, a space. After each step the exit code, the texts, every log and every
file of the state folder have to be equal.
The clock of the engine stands a day after the files, because an engine that keeps what it read trusts only a file that was
left alone for a moment. So that this way is really gone, the new engine plays each story once more with a clock before the
files, where nothing can be kept, and has to open the transcripts more often then.
What happens while one command runs is tested in the engine, in `context/caller/origin/held.rs`.
"""
import json
import os
import random
import subprocess
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import NOW, Comparison, Mask, World, copy_tree, difference, in_processes, masked, read_tree  # noqa: E402

SAID = ["Yes, approved.", "Approve the design.", "I saw the list, go on.", "Use intent main.", "Use intent other.",
        "Yes, approved. I saw the list.", "The judge may be less strict.", "Use space default."]
MARKS = [
    {"origin": {"kind": "human"}}, {"origin": {"kind": "human"}, "turnOrigin": "human", "promptSource": "typed"},
    {"promptSource": "typed"}, {"origin": {"kind": "peer"}, "turnOrigin": "peer", "promptSource": "system"},
    {"origin": {"kind": "task-notification"}}, {"promptSource": "sdk"}, {}, {"isMeta": True},
    {"origin": {"kind": "human"}, "isSidechain": True}, {"origin": {"kind": "coordinator"}, "isCompactSummary": True},
]
USES = [["gate", "approve", "design-1"], ["word", "--gate", "design-1", "--seen"], ["word", "--seen"], ["word", "--loosen-judge"],
        ["intent", "use", "main"], ["intent", "use", "other"], ["space", "use", "default"], ["policy", "accept"]]
OTHER = "other-session-0002"


def row(rng, prompt, text):
    mark = rng.choice(MARKS[:3] if rng.random() < 0.5 else MARKS)
    text = text if rng.random() < 0.8 else rng.choice(["He said: %s", "%s\n<system-reminder>A note.</system-reminder>"]) % text
    if rng.random() < 0.2:
        return {"type": "attachment", "attachment": {"type": "queued_command", "prompt": text, **mark}}
    content = text if rng.random() < 0.7 else [{"type": "text", "text": text}]
    return {"type": "user", "promptId": prompt, "message": {"role": "user", "content": content}, **mark}


def story(rng):
    """The steps, made before anything runs, so that both engines get the same."""
    folders = rng.choice([0, 1, 2, 2, 2, 3])
    said, steps = [], []
    for i in range(rng.randrange(6, 14)):
        session = World.MAIN if rng.random() < 0.85 else OTHER
        what = rng.random()
        if what < 0.5 or not said:
            text = rng.choice(SAID)
            said.append(text)
            steps.append(("say", session, (text, "prompt-%d" % i)))
            for f in range(folders):
                if rng.random() < 0.8:
                    steps.append(("row", session, (f, json.dumps(row(rng, "prompt-%d" % i, text)) + "\n")))
        elif what < 0.58 and folders:
            steps.append((rng.choice(["replace", "remove"]), session, (rng.randrange(folders), "")))
        else:
            quote = rng.choice(said)
            quote = quote if rng.random() < 0.6 else rng.choice(["approved", "Use", "the", "nobody said this"])
            steps.append(("bf", session, rng.choice(USES) + ["--quote", quote]))
    # At the end each of several messages is asked about.
    steps.append(("bf", World.MAIN, ["word", "--seen", "--quote", rng.choice(["approved", "e", "Use"])]))
    return steps


def main():
    c = Comparison(__doc__.splitlines()[0], [("--stories", int, 80, "how many stories"),
                                             ("--jobs", int, os.cpu_count() or 2, "how many at a time")])

    def prepare(k):
        at = c.work / ("at-%d" % k)
        subprocess.run(["rm", "-rf", str(at)], check=True)
        world = World(at, c.old)
        world.now = int(time.time()) + 24 * 3600
        world.begin()
        policy = world.root / "factory/policy.toml"
        text = policy.read_text()
        root = 'transcript_root = "~/.claude/projects"'
        if root not in text:
            sys.exit("the policy names no folder of transcripts to put another one in for")
        policy.write_text(text.replace(root, 'transcript_root = "%s"' % (at / "transcripts")))
        world.human("I also want a second tool that counts.")
        world.must("intent", "new", "other", "--quote", "I also want a second tool that counts.")
        for session, intent in ((World.MAIN, "main"), (OTHER, "other")):
            world.human("Use intent %s." % intent, session=session)
            world.must("intent", "use", intent, "--quote", "Use intent %s." % intent, session=session)
        world.must("gate", "open", "design-1", "--kind", "design")
        world.must("page", "set", "gate-design-1", "https://pages.example.invalid/1")
        start = c.work / ("start-%d" % k)
        copy_tree(at, start)
        return at, start, world.now

    def play(engine, at, start, now, steps):
        """What each step said and left, and how often the engine opened a transcript."""
        copy_tree(start, at)
        world = World(at, engine)
        opens = at.parent / (at.name + ".opens")
        opens.write_text("")
        plain = world.env
        world.env = lambda session=World.MAIN: dict(plain(session), BF_OPENS=str(opens), BF_OPENS_BELOW=str(at / "transcripts"))
        world.now = now
        mask, out = Mask(), []
        for what, session, args in steps:
            world.now += 1
            said = (0, "", "")
            file = at / "transcripts" / ("project-%s" % args[0]) / (session + ".jsonl")
            if what == "say":
                text, prompt = args
                payload = {"session_id": session, "cwd": str(world.root), "permission_mode": "default", "prompt_id": prompt,
                           "hook_event_name": "UserPromptSubmit", "prompt": text}
                said = world.bf("human-turn", session=session, stdin=json.dumps(payload))
            elif what == "bf":
                said = world.bf(*args, session=session)
            elif what == "row":
                file.parent.mkdir(parents=True, exist_ok=True)
                with open(file, "a") as f:
                    f.write(args[1])
            elif what == "remove":
                file.unlink(missing_ok=True)
            elif file.exists():
                # What a session said counts as typed now, and the other way round.
                text = file.read_text().replace('"human"', '"PEER"').replace('"peer"', '"HUMA"')
                beside = file.with_suffix(".new")
                beside.write_text(text.replace('"PEER"', '"peer" ').replace('"HUMA"', '"human"'))
                beside.rename(file)
            tree = {part.name + "/" + k: v for part in (world.root / "factory", world.state) for k, v in read_tree(part).items()}
            out.append((said, [("the answer", mask("exit %s\n%s\n%s" % said))] + masked(tree, mask)))
        return out, len(opens.read_text().splitlines())

    def worker(k):
        at, start, now = prepare(k)
        c.counts, places = {}, []
        for n in range(k, c.args.stories, c.args.jobs):
            steps = story(random.Random(c.args.seed * 100000 + n))
            (old, opens_old), (new, opens_new) = (play(e, at, start, now, steps) for e in (c.old, c.new))
            _, opens_unkept = play(c.new, at, start, NOW, steps)
            c.count("stories")
            c.count("transcripts opened by old", opens_old)
            c.count("transcripts opened by new", opens_new)
            c.count("saved by what new keeps", opens_unkept - opens_new)
            c.count("stories where new keeps something", int(opens_unkept > opens_new))
            for i, ((what, session, args), (said, a), (_, b)) in enumerate(zip(steps, old, new)):
                if what == "bf":
                    c.count("quotes taken" if said[0] == 0 else "quotes refused")
                    c.count("refused as not typed", int("not typed" in said[2] + said[1]))
                found = difference(a, b)
                if found:
                    before = ["%s %s %s" % (w, s, json.dumps(g)) for w, s, g in steps[:i + 1]]
                    places.append(("story %d, step %d" % (n, i + 1), before + found))
                    break
        return c.counts, places

    for counts, places in in_processes(c.args.jobs, worker, c.work):
        for what, n in counts.items():
            c.count(what, n)
        for where, lines in places:
            c.differs(where, lines)
    n = c.args.stories
    c.end({"stories": n, "quotes taken": n // 4, "quotes refused": n // 4, "refused as not typed": n // 4,
           "saved by what new keeps": n, "stories where new keeps something": n // 4})


if __name__ == "__main__":
    main()
