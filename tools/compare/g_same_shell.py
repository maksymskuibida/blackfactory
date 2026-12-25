#!/usr/bin/env python3
"""Same reading of shell lines: old and new find the same commands and the same calls of the engine in every line.

    g_same_shell.py OLD NEW [--lines 60000]

The lines are every text that stands in the tests of the guard, lines made by cutting and joining them, and as many again
with signs of the shell put in, taken out or changed. Compared is all that the reader gives of a line: the words, the
targets of redirects, the texts fed to a command, the shell and the subshells it stands in, and how a call is reached.
"""
import json
import random
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from b_same_guard import lines_of_the_tests, made  # noqa: E402
from common import Comparison, in_processes, text_difference  # noqa: E402

# What the reader has a rule of its own for.
SIGNS = ["\\", "'", '"', "$(", ")", "`", "$'", "\\x72", "\\157", "$[", "]", "${", "}", "${ ", "${|", "${x:-", "${(e)x}", "${x@P}", "$((", "((", "))", "(", "|",
         "||", "&", "&&", "&>", "&>>", ";", ";;", "\n", " ", "\t", "\r", "#", " # ", "<", ">", ">>", ">|", "<>", "<(", ">(", "=(", "<<", "<<-", "<<<", ">&", "<&", ">& ",
         "2>", "{fd}>", "<->", "<1-9>", "<<EOF\n", "<<'E F'\n", "<<$'E'\n", '<<$"E"\n', "\nE\n", "if((", "'for'((", "\nEOF\n", "\nE F\n", "<<$(x)\n", "x(N)", "x(e:'bf status':)", "(#qe{ls})", "@(a|b)", "a=(", "f()", "()",
         "case x in ", "x) ", "esac", "for x (", "for ((", "if [[ x ]] ", "then ", "do ", "done", "while ", "{ ", "coproc ", "function f ", "time ", "! ", "env ", "env -C / ",
         "env -S '", "sudo ", "xargs ", "sh -c '", "eval ", "trap 'bf next' EXIT", "source /dev/stdin", "find . -name x -exec ", " {} ;", " {} +", "cargo run -- ",
         "printf '%s\\n' ", "echo ", "cat ", "export ", "$x", "~", "=bf", "bf ", "BF ", "é"]


def bent(rng, line):
    """The line with one to six signs put in, taken out or changed."""
    out = line
    for _ in range(rng.randrange(1, 7)):
        i = rng.randrange(len(out) + 1)
        what = rng.randrange(4)
        if what == 0 and i < len(out):
            out = out[:i] + out[i + 1:]
        elif what == 1 and i < len(out):
            out = out[:i] + rng.choice(SIGNS) + out[i + 1:]
        else:
            out = out[:i] + rng.choice(SIGNS) + out[i:]
    return out


def main():
    c = Comparison(__doc__.splitlines()[0], [("--lines", int, 60000, "how many lines")])
    rng = random.Random(c.args.seed)
    given = lines_of_the_tests()
    lines = list(given)
    while len(lines) < c.args.lines:
        lines.append(made(rng, given))
        lines.append(bent(rng, rng.choice(lines)))
        lines.append("".join(rng.choice(SIGNS) for _ in range(rng.randrange(2, 9))))
    lines = [line for line in lines if len(line) < 4000]
    jobs = 4

    def shard(k):
        mine = lines[k::jobs]
        text = "".join(json.dumps(line) + "\n" for line in mine)
        said = []
        for engine in (c.old, c.new):
            p = subprocess.run([engine.probe, "shell"], input=text, capture_output=True, text=True, timeout=600)
            got = p.stdout.splitlines()
            if p.returncode != 0 or len(got) != len(mine):
                sys.exit("the %s helper ended after %d of %d lines: %s" % (engine.name, len(got), len(mine), p.stderr[-2000:]))
            said.append(got)
        return [(line, old, new) for line, old, new in zip(mine, *said) if old != new], len(set(said[0])), "".join(said[0])

    for differing, kinds, text in in_processes(jobs, shard, c.work):
        for line, old, new in differing:
            c.differs("the line " + json.dumps(line), text_difference(old, new))
        c.count("different readings", kinds)
        for what, sign in (("calls", "Call {"), ("subshells", "frame: [1"), ("heredocs", "heredoc: Some"), ("inputs", "input: Some"), ("pattern groups", "group: true"),
                           ("bound words", "bound: Some"), ("unknown scripts", "script_unknown: true"), ("input redirects", "reads: [\\\"")):
            c.count(what, text.count(sign))
    c.count("lines", len(lines))
    c.end({"lines": 10000, "different readings": 5000, "calls": 1000, "subshells": 100, "heredocs": 100, "inputs": 100, "pattern groups": 100,
           "bound words": 100, "unknown scripts": 20, "input redirects": 100})


if __name__ == "__main__":
    main()
