#!/usr/bin/env python3
"""Answer one question: have exactly these files passed every required check, in this repository?

Three ask it. A push to main asks before its tests (ASKS=before-the-tests), to skip them. The release of a push to main
and the release of a tag that was pushed by hand ask it too (ASKS=release), and release nothing on a no.

The required checks are the jobs that the job `check` of ci.yml needs, and `check` itself. They are read from that line,
so they stand in one place. A job with a matrix has to be there with every part. The answer is yes in two cases, and no
in every other one, an error included:

A. ci.yml ran on main for this very commit, started by a push, by the clock or by hand. Every such run is over and ended
   green, in whatever order they ran, and in one of them every required check succeeded. A red one is made good only by
   running that one again. The release of a push to main asks from inside its own run: that one counts as over, since
   its checks are, and others that still run are not waited for.
B. The commit is the merge of a pull request that had the same files, and its checks are green:
   1. It is the merge of exactly one pull request into main, from a branch of this repository.
   2. Its tree is the tree of the pull request's last commit: every file is the same.
   3. That last commit holds what main was before. The run of a pull request tests the merge of the two, which then is
      the tree of that last commit too.
   4. The pull request never had another base, no other one came from its branch, and main was not forced, deleted or
      made again since it was opened. So its run can only have tested that merge.
   5. Every run of ci.yml that the pull request started for that last commit is over and ended green, with every
      required check in it. One that was skipped did not succeed.
   A run on main that makes A a no makes the whole answer a no, whatever the pull request says. One whose tests were
   skipped does not stand alone: then B has to hold.

The commit is written too, so that who builds can see that it builds the one that was asked about.

A pull request asks too, as a dry run: it prints what the answer would be if it were merged as it is and its own run ended
green. It is always a no for the jobs that ask, and it ends with an error only when the runs cannot be read at all, so
that a missing permission is seen there and not at a release.

A no has one of two kinds: `not-green`, the checks were read and do not prove these files, or `unread`, GitHub's answer
could not be read, which says nothing about the files.

It asks GitHub through `gh api`, prints what it compared, and writes `tested=`, `kind=`, `why=` and `commit=` to
the file GITHUB_OUTPUT names.
"""
import json
import os
import re
import subprocess
import sys
import time
from urllib.parse import quote

WORKFLOW = ".github/workflows/ci.yml"


class No(Exception):
    """Why the answer is no."""


class Unread(No):
    """GitHub's answer could not be read."""


def need(is_so, otherwise):
    if not is_so:
        raise No(otherwise)


def ask(path):
    for pause in (2, 8, None):
        try:
            o = subprocess.run(["gh", "api", path], capture_output=True, text=True, timeout=60)
            said = o.stderr.strip()[:200]
            if o.returncode == 0:
                return json.loads(o.stdout)
        except (subprocess.TimeoutExpired, ValueError) as e:
            said = f"{type(e).__name__}: {e}"[:200]
        # A 4xx is an answer, such as a missing permission: asking again gives the same one.
        if pause is None or "HTTP 4" in said:
            raise Unread(f"GitHub did not answer {path}: {said}")
        time.sleep(pause)


def whole(path, key=None):
    """A list that fits one page of a hundred. A longer one is not read on: it is unclear."""
    answer = ask(f"{path}{'&' if '?' in path else '?'}per_page=100")
    if key is None:
        rows = answer
    else:
        rows = answer.get(key) if isinstance(answer, dict) else None
    if not isinstance(rows, list):
        raise Unread(f"GitHub's answer to {path} holds no list")
    if len(rows) >= 100:
        raise Unread(f"{path} holds more than one page")
    return rows


def required():
    """The jobs that `check` needs, and `check`: each name with the jobs that a run shows for it."""
    with open(WORKFLOW) as f:
        text = f.read()

    def section(name):
        # Something may stand behind the name on its line, a note or the whole job.
        key = re.search(rf"^  ([\"']?){re.escape(name)}\1[ ]*:", text, re.M)
        need(key, f"{WORKFLOW} has no job {name}")
        return re.split(r"^ {0,2}[^ \n#]", text[key.end():], maxsplit=1, flags=re.M)[0]

    line = re.search(r"^    needs: \[([a-z0-9, -]+)\]$", section("check"), re.M)
    need(line, f"{WORKFLOW} does not say what `check` needs")
    parts = {}
    for name in [n.strip() for n in line[1].split(",")] + ["check"]:
        job = section(name)
        parts[name] = [name]
        if re.search(r"\bmatrix\b.*:", re.sub(r"\$\{\{.*?\}\}", "", job)):
            # One row of plain values is all this reads. Another form is unclear.
            row = re.search(r"^      matrix:\n        [a-z]+: \[([a-z0-9, -]+)\]\n(?! {8})", job, re.M)
            need(row, f"{WORKFLOW} has a matrix in {name} that is not one row")
            parts[name] = [f"{name} ({v.strip()})" for v in row[1].split(",")]
    return parts


def green_runs(runs, repo, branch, events, own=None):
    """The ids of the runs of ci.yml for this branch of this repository, by these events. A No when one is red, or not
    over. `own` is the run that asks."""
    runs = [r for r in runs if r["path"].split("@")[0] == WORKFLOW and r["event"] in events
            and r["head_branch"] == branch and (r["head_repository"] or {}).get("full_name") == repo]
    is_inside = own in [r["id"] for r in runs]
    out = []
    for r in runs:
        if r["id"] != own:
            if r["status"] != "completed":
                need(is_inside, f"run {r['id']} is not over")
                continue
            need(r["conclusion"] == "success", f"run {r['id']} ended with {r['conclusion']}: run it again")
        out.append(r["id"])
    return out


def results(repo, run, names, is_own):
    """How each required job ended in the run, by the name the run shows. The job of a called workflow is `name / job`."""
    for pause in (3, 3, 6, 12, 0):
        ended = {}
        for job in whole(f"repos/{repo}/actions/runs/{run}/jobs?filter=latest", "jobs"):
            ended.setdefault(job["name"].split(" / ")[0], []).append(job["conclusion"])
        # GitHub can show a job of the run that asks as not over for a moment.
        if not is_own or not any(None in ended.get(part, []) for parts in names.values() for part in parts):
            break
        time.sleep(pause)
    # A matrix that was left out is one job with the bare name. Such a job never counts as green.
    bare = {name: [h for h in ended.get(name, []) if h != "success"] for name in names}
    return {part: ended.get(part) or bare[name] or ["not there"] for name, parts in names.items() for part in parts}


def all_green(run, ended):
    for name, how in ended.items():
        need(all(h == "success" for h in how), f"in run {run}, {name} is {', '.join(map(str, how))}")
    print(f"green in run {run}: " + ", ".join(ended))


def on_main(repo, sha, names, own, is_before):
    """Whether a whole run on main for this commit is green. False when there is none, or its tests were skipped."""
    runs = whole(f"repos/{repo}/actions/runs?head_sha={sha}", "workflow_runs")
    if is_before:
        runs = [r for r in runs if r["id"] != own]
    runs = green_runs(runs, repo, "main", ("push", "schedule", "workflow_dispatch"), own)
    if not runs:
        print(f"no run on main for {sha}")
    is_whole = False
    for run in runs:
        ended = results(repo, run, names, run == own)
        if ended["check"] == ["success"] and any("skipped" in how for how in ended.values()):
            print(f"run {run} on main skipped its tests")
            continue
        all_green(run, ended)
        is_whole = True
    return is_whole


def in_its_pull_request(repo, sha, names):
    """Ends with a No unless the pull request that this commit merges passed with the same files."""
    merged = [p for p in whole(f"repos/{repo}/commits/{sha}/pulls") if p["merge_commit_sha"] == sha]
    need(len(merged) == 1, f"{sha} has no green run on main and is the merge of {len(merged)} pull requests")
    pull = ask(f"repos/{repo}/pulls/{merged[0]['number']}")
    number, head, branch = pull["number"], pull["head"]["sha"], pull["head"]["ref"]
    need(pull["merged"] is True and pull["merge_commit_sha"] == sha, f"#{number} was not merged as {sha}")
    need(pull["base"]["ref"] == "main" and pull["base"]["repo"]["full_name"] == repo, f"#{number} is not for main")
    need((pull["head"]["repo"] or {}).get("full_name") == repo, f"#{number} came from another repository")
    print(f"{sha} is the merge of #{number}, whose last commit is {head} on {branch}")

    commit = ask(f"repos/{repo}/git/commits/{sha}")
    proves(repo, pull, commit["tree"]["sha"], commit["parents"][0]["sha"], names)


def proves(repo, pull, tree, before, names, own=None):
    """Ends with a No unless the pull request proves the files of `tree`, made when main was `before`. In a dry run `own`
    is the run that asks, which is not over and is left out."""
    number, head, branch = pull["number"], pull["head"]["sha"], pull["head"]["ref"]
    last = ask(f"repos/{repo}/git/commits/{head}")
    print(f"tree of the commit:       {tree}")
    print(f"tree of the pull request: {last['tree']['sha']}")
    need(tree == last["tree"]["sha"], f"the files differ from those of #{number}")
    between = ask(f"repos/{repo}/compare/{before}...{head}")
    need(between["behind_by"] == 0 and between["merge_base_commit"]["sha"] == before,
         f"#{number} does not hold what main was before, {before}")

    changes = [e["event"] for e in whole(f"repos/{repo}/issues/{number}/events")]
    need(not any("base" in e for e in changes), f"#{number} had another base")
    others = whole(f"repos/{repo}/pulls?state=all&head={repo.split('/')[0]}:{quote(branch, safe='')}")
    need([p["number"] for p in others] == [number], f"{branch} had more than one pull request")
    for kind in ("force_push", "branch_deletion", "branch_creation"):
        acts = whole(f"repos/{repo}/activity?ref=refs/heads/main&activity_type={kind}")
        need(all(a["timestamp"] < pull["created_at"] for a in acts), f"main had a {kind} since #{number} was opened")

    runs = whole(f"repos/{repo}/actions/runs?head_sha={head}&event=pull_request", "workflow_runs")
    need(all(r["head_sha"] == head for r in runs), f"GitHub gave a run of another commit than {head}")
    runs = green_runs(runs, repo, branch, ("pull_request",), own)
    need(runs, f"no run of {WORKFLOW} for {head}, the last commit of #{number}")
    for run in runs:
        if run != own:
            all_green(run, results(repo, run, names, False))


def dry_run(env, event, names):
    """What the answer would be after a merge. Ends with Unread when the runs cannot be read."""
    repo, own, pull = env["GITHUB_REPOSITORY"], int(env["GITHUB_RUN_ID"]), event["pull_request"]
    # These two are what every answer needs.
    whole(f"repos/{repo}/actions/runs?head_sha={pull['head']['sha']}&event=pull_request", "workflow_runs")
    whole(f"repos/{repo}/actions/runs/{own}/jobs?filter=latest", "jobs")
    print("the runs and their jobs can be read")
    try:
        pull = ask(f"repos/{repo}/pulls/{pull['number']}")
        need(pull["base"]["ref"] == "main", "it is not for main")
        need((pull["head"]["repo"] or {}).get("full_name") == repo, "it comes from another repository")
        proves(repo, pull, env["TREE"], event["pull_request"]["base"]["sha"], names, own)
        would = "yes, when this run ends green and main does not move: main then skips its tests, and a release may go"
    except Unread as e:
        would = f"no, something could not be read: {e}"
    except No as e:
        would = f"no: {e}. Main then runs every check itself, and a release waits for that"
    except Exception as e:
        would = f"no, unclear, {type(e).__name__}: {e}"
    print(f"dry run, merged as it is the answer would be {would}")


def answer(env):
    repo, sha, ref = env["GITHUB_REPOSITORY"], env["SHA"], env["GITHUB_REF"]
    is_before = {"before-the-tests": True, "release": False}[env["ASKS"]]
    with open(env["GITHUB_EVENT_PATH"]) as f:
        event = json.load(f)
    if env["GITHUB_EVENT_NAME"] == "pull_request" and is_before:
        dry_run(env, event, required())
        raise No("a pull request only asks as a dry run")
    is_main = ref == "refs/heads/main"
    need(env["GITHUB_EVENT_NAME"] == "push" and (is_main or ref.startswith("refs/tags/") and not is_before),
         "only a push to main, or the release of a tag, asks this")
    need(event["repository"]["fork"] is False, "this repository is a fork")
    if is_main:
        need(event["forced"] is False and event["created"] is False, "main was forced or made by this push")
        need(event["after"] == sha, "the event names another commit")
    names = required()
    print("required checks: " + ", ".join(names))
    if not on_main(repo, sha, names, int(env["GITHUB_RUN_ID"]), is_before):
        in_its_pull_request(repo, sha, names)


def main():
    try:
        answer(os.environ)
        tested, kind, why = "true", "", "exactly these files passed every required check"
    except Unread as e:
        tested, kind, why = "false", "unread", str(e)
    except No as e:
        tested, kind, why = "false", "not-green", str(e)
    except Exception as e:  # Whatever was not foreseen is unclear, and unclear is a no.
        tested, kind, why = "false", "unread", f"unclear, {type(e).__name__}: {e}"
    why = " ".join(why.split())
    print(f"tested: {tested}. {why}")
    with open(os.environ["GITHUB_OUTPUT"], "a") as f:
        f.write(f"tested={tested}\nkind={kind}\nwhy={why}\ncommit={os.environ['SHA']}\n")
    if kind == "unread" and os.environ["GITHUB_EVENT_NAME"] == "pull_request":
        print("::error::The runs of the checks could not be read, so after a merge no release could be made: "
              f"{why}. This says nothing about the files of this pull request. Look whether the job has `actions: read`, "
              "then run all jobs again.")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
