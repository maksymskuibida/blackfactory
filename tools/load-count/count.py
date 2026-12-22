#!/usr/bin/env python3
"""The load count (C-45, R-107): the lines a role loads at its start, for each kind of work.

    python3 tools/load-count/count.py <engine binary> <harness folder> <kinds.toml>
        [--at before|after] [--commit <sha>] [--keep]

For each `[[kind]]` of the table it counts three parts and prints them as TOML on standard output:

- the lines of the kind's agent file, in `<harness folder>/claude/agents/` (`agent_before` at the base,
  `agent_after` with `--at after`);
- the lines of the skills the brief lists, each `.claude/skills/<name>/SKILL.md` that the brief names between
  the marks of its head, read in `<harness folder>/claude/skills/<name>/SKILL.md`. At the base no brief names a
  skill, so the count is zero. A kind with no brief gets the skills of its batch as `bf roles list --json`
  gives them, when the harness folder is the new one (it holds `implementer.md`), and none otherwise;
- the lines of the brief the kind's command writes, or, for a kind with a `subject` command, the lines that
  command prints.

A kind with a `reason` is one the tiny project cannot reach: it is named with the reason and counted on its
agent file and skills alone. A row for the conductor's skill counts every file of its folder.

Every count runs the engine only as a program, on a fresh copy of the tiny project of the table, in a temporary
folder outside the workspace, made with its own `bf init`, with its own state folder (TH-32). The engine runs as a child of this process like any command, and ties
it to a session by the process ancestry as always; nothing here hides it. Take the count from the human's own
terminal: the project is set up with the words of the human that the engine's `--quote` checks need, and the
engine of a test sets its own seam (`BF_TEST_ACCOUNT_HOME`, `CLAUDE_CONFIG_DIR`), which is passed on from this
process's environment. The folder is removed at the end unless `--keep` names it on standard error. `--commit`
gives the commit line; without it the line is the head of the repository the harness folder lies in.

Standard library only; it needs the `tomllib` of Python 3.11.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

HEAD_BEGIN = "<!-- bf:brief-head:begin -->"
HEAD_END = "<!-- bf:brief-head:end -->"
SKILL_PATH = re.compile(r"\.claude/skills/([A-Za-z0-9_-]+)/SKILL\.md")
TIMEOUT = 300


def lines_of(path):
    """The number of lines of a file, as an editor counts them."""
    return len(Path(path).read_text(encoding="utf-8").splitlines())


class Engine:
    """The engine binary, run as a program on one temporary project."""

    def __init__(self, binary, root, state, home):
        self.binary = str(binary)
        self.root = root
        self.state = state
        self.home = home

    def _env(self):
        env = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL")}
        # The test seam of the engine's session lookup, when a test of the engine sets it for its own account
        # folder (as `crates/bf/tests/common/mod.rs` does): it is passed on as it came and never made here.
        for k in ("BF_TEST_ACCOUNT_HOME", "CLAUDE_CONFIG_DIR"):
            if k in os.environ:
                env[k] = os.environ[k]
        env["HOME"] = str(self.home)
        env["BF_STATE_HOME"] = str(self.state)
        env["TMPDIR"] = str(self.home)
        return env

    def run(self, args, stdin=""):
        """Run `bf <args>` in the project, as a child of this process, and give (exit code, standard output,
        standard error). The engine ties the command to a session by the process ancestry as it does for any
        command; this script does nothing to hide it."""
        try:
            r = subprocess.run(
                [self.binary, *args], cwd=self.root, input=stdin, capture_output=True, text=True,
                env=self._env(), timeout=TIMEOUT,
            )
        except subprocess.TimeoutExpired:
            return -1, "", f"timed out after {TIMEOUT} seconds"
        return r.returncode, r.stdout, r.stderr

    def must(self, args, stdin=""):
        code, out, err = self.run(args, stdin)
        if code != 0:
            raise SystemExit(f"count.py: `bf {' '.join(args)}` failed ({code}):\n{out}{err}")
        return out


def git(root, *args):
    r = subprocess.run(
        ["git", "-C", str(root), "-c", "user.name=count", "-c", "user.email=count@example.invalid",
         "-c", "commit.gpgsign=false", *args],
        capture_output=True, text=True,
    )
    if r.returncode != 0:
        raise SystemExit(f"count.py: git {' '.join(args)} failed: {r.stderr}")
    return r.stdout.strip()


def human(eng, text):
    """A message of the human as the hook of the harness delivers it, with no session id."""
    payload = {
        "cwd": str(eng.root),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    }
    eng.must(["human-turn"], json.dumps(payload))


def make_project(binary, table, harness, base):
    """The tiny project of the table, in a fresh folder of `base`, with its own `bf init`."""
    root = base / "proj"
    state = base / "state"
    home = base / "home"
    for d in (root, state, home):
        d.mkdir()
    git(root, "init", "-q", "-b", "main")
    (root / "README.md").write_text("# toy\n")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "init")
    eng = Engine(binary, root, state, home)
    eng.must(["init", "--name", "toy"])
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "bf init")
    # The harness's agent files stand in the project as installed, before the first command that renews the
    # guard's table: a project with the new harness is one that holds `.claude/agents/implementer.md`, only
    # there does a brief carry its head (C-30), and the guard table marks it for the claim (C-28).
    agents = Path(harness) / "claude" / "agents"
    if agents.is_dir():
        dest = root / ".claude" / "agents"
        dest.mkdir(parents=True)
        for f in sorted(agents.glob("*.md")):
            shutil.copy(f, dest / f.name)
    p = table["project"]
    # The human's words start the intent the records belong to.
    human(eng, p["intent_words"])
    eng.must(["intent", "new", p["intent"], "--quote", p["intent_words"]])
    # The fixtures switch the role tokens off; the human accepts the policy change in words.
    pol = root / "factory" / "policy.toml"
    text = pol.read_text()
    if p["policy_from"] not in text:
        raise SystemExit("count.py: the policy of the engine has no `%s`" % p["policy_from"])
    pol.write_text(text.replace(p["policy_from"], p["policy_to"], 1))
    eng.must(["policy", "diff"])
    human(eng, p["policy_words"])
    eng.must(["policy", "accept", "--quote", p["policy_words"]])
    scratch = base / "records"
    scratch.mkdir()
    for i, rec in enumerate(table["record"]):
        f = scratch / f"rec{i}.toml"
        f.write_text(rec["text"])
        eng.must(["record", "put", rec["kind"], "--file", str(f)])
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "records")
    return eng


def listed_skills(text):
    """The skills a brief lists in its head, in order, each once."""
    if HEAD_BEGIN not in text or HEAD_END not in text:
        return []
    head = text[text.index(HEAD_BEGIN): text.index(HEAD_END)]
    seen = []
    for name in SKILL_PATH.findall(head):
        if name not in seen:
            seen.append(name)
    return seen


def batch_skills(eng, kind):
    """The skills of a kind's batch from the engine's kind table, for a kind with no brief file. Only a
    project with the new harness (an installed `implementer.md`) loads skills; the base gives none."""
    if not (eng.root / ".claude" / "agents" / "implementer.md").is_file():
        return []
    code, out, _ = eng.run(["roles", "list", "--json"])
    if code != 0:
        return []
    try:
        kinds = json.loads(out).get("kinds", [])
    except ValueError:
        return []
    names = []
    for k in kinds:
        if k.get("name") == kind:
            for s in k.get("batch", []):
                if s["skill"] not in names:
                    names.append(s["skill"])
    return names


def skill_lines(harness, names):
    total = 0
    for n in names:
        f = Path(harness) / "claude" / "skills" / n / "SKILL.md"
        if not f.is_file():
            raise SystemExit(f"count.py: the brief lists the skill `{n}`, and {f} does not exist")
        total += lines_of(f)
    return total


def claim(eng, k):
    """The claim of one kind's agent, as an agent runs it (C-28): the guard sees the call first and writes its
    pass, then `bf roles claim` binds the agent and stamps the head into the brief. The agent type is the
    kind's role, and each kind has an agent of its own, since one agent holds one kind. The project switched
    the role tokens off, so the claim takes the lifted form, which names the subject and the kind."""
    args = k["claim_after"]
    payload = {
        "tool_name": "Bash",
        "tool_input": {"command": "bf roles claim " + " ".join(args)},
        "cwd": str(eng.root),
        "session_id": "count-session",
        "agent_type": k["role"],
        "agent_id": "count-agent-" + k["name"],
    }
    code, out, err = eng.run(["guard"], json.dumps(payload))
    if code != 0 or '"deny"' in out:
        raise SystemExit(f"count.py: the guard refused the claim of `{k['name']}` ({code}):\n{out}{err}")
    return eng.must(["roles", "claim", *args])


def count_kind(eng, harness, k, at):
    row = {"role": k["role"], "piece": k["piece"]}
    agent = k["agent_after" if at == "after" else "agent_before"]
    f = Path(harness) / "claude" / "agents" / agent
    if not f.is_file():
        raise SystemExit(f"count.py: the agent file of `{k['name']}` is missing: {f}")
    row["agent"] = agent
    row["agent_lines"] = lines_of(f)
    skills = []
    brief_lines = 0
    if "reason" in k:
        row["reached"] = False
        row["reason"] = k["reason"]
        if "command" in k:
            row["command"] = k["command"]
        skills = batch_skills(eng, k["name"])
    elif "subject" in k:
        row["reached"] = True
        row["command"] = "bf " + " ".join(k["subject"])
        out = eng.must(k["subject"])
        brief_lines = len(out.splitlines())
        skills = batch_skills(eng, k["name"])
    else:
        row["reached"] = True
        brief = k["brief_after"] if at == "after" and "brief_after" in k else k["brief"]
        row["command"] = "bf " + " ".join(brief)
        out = eng.must([*brief, "--json"])
        path = Path(json.loads(out)["path"])
        if at == "after" and "claim_after" in k:
            # The count is taken after the claim has written the head into the brief (C-30).
            row["claim"] = "bf roles claim " + " ".join(k["claim_after"])
            claim(eng, k)
        text = path.read_text(encoding="utf-8")
        brief_lines = len(text.splitlines())
        skills = listed_skills(text)
    row["skills"] = skills
    row["skills_lines"] = skill_lines(harness, skills)
    row["brief_lines"] = brief_lines
    row["total"] = row["agent_lines"] + row["skills_lines"] + row["brief_lines"]
    return row


def conductor_row(harness, table):
    name = table["conductor"]["skill"]
    folder = Path(harness) / "claude" / "skills" / name
    files = sorted(p for p in folder.rglob("*") if p.is_file())
    if not files:
        raise SystemExit(f"count.py: the conductor's skill has no file in {folder}")
    return {"files": len(files), "skills_lines": sum(lines_of(p) for p in files)}


def q(s):
    return json.dumps(s, ensure_ascii=False)


def render(commit, at, version, table, rows, conductor):
    out = [
        "# The load count (C-45, R-107): lines loaded at the start of each kind of work.",
        f"commit = {q(commit)}",
        f"at = {q(at)}",
        f"engine = {q(version)}",
        'unit = "lines"',
        "",
    ]
    for k in table["kind"]:
        r = rows[k["name"]]
        out.append(f"[kind.{k['name']}]")
        out.append(f"role = {q(r['role'])}")
        out.append(f"piece = {q(r['piece'])}")
        out.append(f"reached = {'true' if r['reached'] else 'false'}")
        if "command" in r:
            out.append(f"command = {q(r['command'])}")
        if "claim" in r:
            out.append(f"claim = {q(r['claim'])}")
        if "reason" in r:
            out.append(f"reason = {q(r['reason'])}")
        out.append(f"agent = {q(r['agent'])}")
        out.append(f"agent_lines = {r['agent_lines']}")
        out.append("skills = [" + ", ".join(q(s) for s in r["skills"]) + "]")
        out.append(f"skills_lines = {r['skills_lines']}")
        out.append(f"brief_lines = {r['brief_lines']}")
        out.append(f"total = {r['total']}")
        out.append("")
    out.append("[conductor]")
    out.append(f"skill = {q(table['conductor']['skill'])}")
    out.append(f"files = {conductor['files']}")
    out.append(f"skills_lines = {conductor['skills_lines']}")
    out.append("")
    return "\n".join(out)


def head_of(repo_hint):
    r = subprocess.run(["git", "-C", str(repo_hint), "rev-parse", "HEAD"], capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 and r.stdout.strip() else "unknown"


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("engine")
    ap.add_argument("harness")
    ap.add_argument("kinds")
    ap.add_argument("--at", choices=["before", "after"], default="before")
    ap.add_argument("--commit")
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args(argv)
    engine = Path(a.engine).resolve()
    harness = Path(a.harness).resolve()
    with open(a.kinds, "rb") as f:
        table = tomllib.load(f)
    if not engine.is_file():
        raise SystemExit(f"count.py: no engine binary at {engine}")
    base = Path(tempfile.mkdtemp(prefix="bf-load-count-")).resolve()
    try:
        eng = make_project(engine, table, harness, base)
        rows = {k["name"]: count_kind(eng, harness, k, a.at) for k in table["kind"]}
        version = (eng.must(["version"]).strip().splitlines() or ["unknown"])[0]
        commit = a.commit or head_of(harness)
        sys.stdout.write(render(commit, a.at, version, table, rows, conductor_row(harness, table)))
        if a.keep:
            print(f"count.py: kept the project at {base}", file=sys.stderr)
    finally:
        if not a.keep:
            shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main(sys.argv[1:])
