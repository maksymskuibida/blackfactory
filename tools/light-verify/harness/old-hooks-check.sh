#!/usr/bin/env bash
# old-hooks-check.sh
#
# Does a project that still holds the OLD harness settings keep working against a new engine binary?
#
# What it does:
#   1. Makes a scratch project (git repository, `bf init`) and installs the OLD harness into it with the old
#      installer taken from OLD_REV (falls back to the old settings fragment when that installer refuses).
#      The hook entries it then reads from the project's settings.json are the ones an old install writes:
#      every (event, matcher, command), the status line, and the script the Stop entry calls. Entries of
#      earlier fragments in the history of the file are added (an install merges by the first words of a
#      command, so an older project can hold any of them).
#   2. Installs the NEW harness over it (HARNESS_DIR's install.sh), as an upgrade does.
#   3. For every entry and every realistic payload of its event, runs the command exactly as the old settings
#      spell it (`sh -c`, working folder the project, the variable the harness sets, `bf` on PATH resolving to
#      $BF), with the payload on standard input, and asserts:
#        - exit code 0, or 2 with a valid JSON decision on standard output (the blocking code);
#        - no line of standard error that looks like an error (error, unknown, unrecognized, panic,
#          Traceback, no such);
#        - standard output empty or valid JSON (the status line prints plain text);
#        - a JSON answer that names its event names the right one.
#   4. Probes the events the wider new settings add (pre-tool, post-tool, prompt, subagent-start,
#      subagent-stop, pre-compact, session-end) the same way, as `$BF hook <name>`.
#   5. Garbage input (empty, not JSON) is run for every entry too; it is shown, and it counts only when
#      HOOK_GARBAGE=assert (a hook must never fail the harness, but today's binary does on a bad payload).
#
# Usage:
#   BF=/path/to/new/bf ./old-hooks-check.sh          the new binary
#   BF=$HOME/.local/bin/bf ./old-hooks-check.sh      the old binary: proves the script itself (all answered)
# Environment:
#   BF            the binary under test (required)
#   OLD_REV       the revision of the old harness            (default: set below)
#   HARNESS_DIR   the new harness folder to install          (default: harness/claude of this repository)
#   NEW_INSTALL   no: skip the new install                  (default: yes)
#   HOOK_GARBAGE  info | assert | off                        (default: info)
#   VERIFY_SCRATCH  scratch parent (default ${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run)
# Writes only under the scratch folder. Ends with "PASS n / FAIL m"; exit 1 on any FAIL, 2 when it cannot run.
set -u -o pipefail

: "${BF:?set BF to the bf binary}"
case "$BF" in /*) ;; *) BF="$PWD/$BF" ;; esac
[ -x "$BF" ] || { echo "BF is not an executable file: $BF" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "python3 is needed" >&2; exit 2; }
command -v git >/dev/null 2>&1 || { echo "git is needed" >&2; exit 2; }

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="${KC_REPO:-$(git -C "$HERE" rev-parse --show-toplevel 2>/dev/null || true)}"
[ -n "$REPO" ] || { echo "run it inside the repository" >&2; exit 2; }
export BF
export OLD_REV="${OLD_REV:-0eabdb72}"
export HARNESS_DIR="${HARNESS_DIR:-$REPO/harness/claude}"
export NEW_INSTALL="${NEW_INSTALL:-yes}"
export HOOK_GARBAGE="${HOOK_GARBAGE:-info}"
export REPO
SCRATCH="${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}"
export WORK="$SCRATCH/old-hooks"
export TRANSCRIPT="$SCRATCH/old-hooks.transcript"
mkdir -p "$SCRATCH" || { echo "cannot make $SCRATCH" >&2; exit 2; }
git -C "$REPO" rev-parse --verify --quiet "$OLD_REV^{commit}" >/dev/null || { echo "unknown OLD_REV: $OLD_REV" >&2; exit 2; }
# Only this script's own folder under the scratch parent is ever emptied.
case "$WORK" in "$SCRATCH"/old-hooks) rm -rf "$WORK" ;; *) echo "bad work folder" >&2; exit 2 ;; esac
mkdir -p "$WORK" || exit 2

python3 -I - <<'PY'
import json, os, re, shutil, subprocess, sys, time

BF = os.environ["BF"]
OLD_REV = os.environ["OLD_REV"]
REPO = os.environ["REPO"]
HARNESS_DIR = os.environ["HARNESS_DIR"]
NEW_INSTALL = os.environ["NEW_INSTALL"] == "yes"
GARBAGE = os.environ["HOOK_GARBAGE"]
WORK = os.environ["WORK"]
TRANSCRIPT = os.environ["TRANSCRIPT"]

HOME = os.path.join(WORK, "home")
STATE = os.path.join(WORK, "state")
BINDIR = os.path.join(WORK, "bin")
PROJECT = os.path.join(WORK, "project")
OLDTREE = os.path.join(WORK, "old-tree")
SESSION = "5f0c2a7e-91b4-4d3a-8c1e-7a6b2d9e4f10"
TRANSCRIPT_FILE = os.path.join(WORK, "session.jsonl")
ERROR_WORDS = re.compile(r"error|unknown|unrecognized|panic|Traceback|no such", re.I)

for d in (HOME, STATE, BINDIR, PROJECT, os.path.join(HOME, ".claude")):
    os.makedirs(d, exist_ok=True)
os.symlink(BF, os.path.join(BINDIR, "bf")) if not os.path.exists(os.path.join(BINDIR, "bf")) else None

BASE_ENV = {k: v for k, v in os.environ.items()
            if k not in ("BF_SESSION", "CLAUDE_CODE_SESSION_ID", "BF_TEST_ACCOUNT_HOME")}
BASE_ENV.update({
    "HOME": HOME, "CLAUDE_CONFIG_DIR": os.path.join(HOME, ".claude"), "BF_STATE_HOME": STATE,
    "CLAUDE_PROJECT_DIR": PROJECT, "PATH": BINDIR + os.pathsep + os.environ.get("PATH", ""),
    "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t", "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t",
})


def log(label, rc, out, err):
    with open(TRANSCRIPT, "a") as fh:
        fh.write("$ %s\n# exit %s\n" % (label, rc))
        text = ("[stdout]\n" + out + "[stderr]\n" + err).split("\n")
        fh.write("\n".join(text[:40]) + "\n\n")


def run(cmd, stdin="", cwd=None, timeout=60, env=None, shell=False, label=None):
    t0 = time.time()
    try:
        r = subprocess.run(cmd, input=stdin.encode(), cwd=cwd or PROJECT, env=env or BASE_ENV,
                           capture_output=True, timeout=timeout, shell=shell,
                           executable="/bin/sh" if shell else None)
        rc, out, err = r.returncode, r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")
    except subprocess.TimeoutExpired as e:
        rc, out, err = 124, (e.stdout or b"").decode("utf-8", "replace"), "timeout after %ss" % timeout
    log(label or (cmd if isinstance(cmd, str) else " ".join(cmd)), rc, out, err)
    return rc, out, err, time.time() - t0


with open(TRANSCRIPT, "a") as fh:
    fh.write("# old-hooks-check %s  BF=%s OLD_REV=%s\n\n" % (time.strftime("%Y-%m-%d %H:%M:%S"), BF, OLD_REV))

# ---- engine calls: the one place to change when a flag changes ------------------------------------------------
def engine_init():
    return run([BF, "init"], cwd=PROJECT)


def install(script, label):
    env = dict(BASE_ENV)
    env["BF_INSTALL_BUILD_COMMAND"] = "true"   # the binary is given, nothing is built
    env["BF_INSTALL_BIN"] = BF
    return run(["bash", script, PROJECT], cwd=WORK, env=env, timeout=300, label=label)
# ---------------------------------------------------------------------------------------------------------------

with open(TRANSCRIPT_FILE, "w") as fh:
    fh.write(json.dumps({"type": "user", "message": {"role": "user", "content": "Please continue"}}) + "\n")

notes = []
run(["git", "init", "-q", "-b", "main", PROJECT], cwd=WORK)
run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q",
     "--allow-empty", "-m", "start"], cwd=PROJECT)
rc, out, err, _ = engine_init()
notes.append("bf init in the scratch project: exit %d" % rc)

# ---- old install --------------------------------------------------------------------------------------------
os.makedirs(OLDTREE, exist_ok=True)
arc = subprocess.run(["git", "-C", REPO, "archive", OLD_REV, "harness/claude"], capture_output=True)
if arc.returncode == 0:
    subprocess.run(["tar", "-x", "-C", OLDTREE], input=arc.stdout)
old_install = os.path.join(OLDTREE, "harness", "claude", "install.sh")
old_settings_path = os.path.join(PROJECT, ".claude", "settings.json")
old_settings = None
if os.path.exists(old_install):
    rc, out, err, _ = install(old_install, "old install.sh (%s)" % OLD_REV)
    notes.append("old installer: exit %d" % rc)
    if rc == 0 and os.path.exists(old_settings_path):
        with open(old_settings_path) as fh:
            old_settings = json.load(fh)
if old_settings is None:
    # fall back: the fragment is what the installer merges into settings.json
    notes.append("old installer did not install: using the old fragment as the settings")
    frag = subprocess.run(["git", "-C", REPO, "show", "%s:harness/claude/settings.fragment.json" % OLD_REV],
                          capture_output=True)
    old_settings = json.loads(frag.stdout.decode())
    hook_dir = os.path.join(PROJECT, ".claude", "hooks")
    os.makedirs(hook_dir, exist_ok=True)
    src = os.path.join(OLDTREE, "harness", "claude", "hooks")
    if os.path.isdir(src):
        for f in os.listdir(src):
            shutil.copy2(os.path.join(src, f), os.path.join(hook_dir, f))

# the scripts the old settings call, kept for the case that the new install removes them
old_scripts = {}
hook_dir = os.path.join(PROJECT, ".claude", "hooks")
if os.path.isdir(hook_dir):
    for f in os.listdir(hook_dir):
        with open(os.path.join(hook_dir, f), "rb") as fh:
            old_scripts[f] = fh.read()


def entries_of(settings):
    out = []
    for ev, es in (settings.get("hooks") or {}).items():
        for e in es:
            for h in e.get("hooks", []):
                if h.get("type", "command") == "command" and h.get("command"):
                    out.append({"event": ev, "matcher": e.get("matcher", ""), "command": h["command"],
                                "timeout": h.get("timeout", 30), "src": "old install"})
    sl = settings.get("statusLine")
    if isinstance(sl, dict) and sl.get("command"):
        out.append({"event": "statusLine", "matcher": "", "command": sl["command"], "timeout": 5,
                    "src": "old install"})
    return out


entries = entries_of(old_settings)
have = {(e["event"], e["matcher"], e["command"]) for e in entries}

# older fragments in the history of the file
revs = subprocess.run(["git", "-C", REPO, "log", "--format=%H", OLD_REV, "--", "harness/claude/settings.fragment.json"],
                      capture_output=True).stdout.decode().split()
for rev in revs:
    r = subprocess.run(["git", "-C", REPO, "show", "%s:harness/claude/settings.fragment.json" % rev], capture_output=True)
    try:
        frag = json.loads(r.stdout.decode())
    except ValueError:
        continue
    for e in entries_of(frag):
        k = (e["event"], e["matcher"], e["command"])
        if k not in have:
            have.add(k)
            e["src"] = "older fragment"
            entries.append(e)

# ---- new install --------------------------------------------------------------------------------------------
new_settings = {}
new_ok = False
if NEW_INSTALL:
    script = os.path.join(HARNESS_DIR, "install.sh")
    if os.path.exists(script):
        rc, out, err, _ = install(script, "new install.sh")
        notes.append("new installer: exit %d" % rc)
        new_ok = rc == 0
        if rc != 0:
            notes.append("new installer said: " + (err or out).strip().split("\n")[0][:150])
        if os.path.exists(old_settings_path):
            with open(old_settings_path) as fh:
                try:
                    new_settings = json.load(fh)
                except ValueError:
                    notes.append("settings.json is not JSON after the new install")
    else:
        notes.append("no install.sh in %s: new install skipped" % HARNESS_DIR)
else:
    notes.append("new install skipped (NEW_INSTALL=no)")
new_keys = {(e["event"], e["command"]) for e in entries_of(new_settings)}

# scripts the old settings call must exist; if the new install removed one, put the old copy back
restored = []
os.makedirs(hook_dir, exist_ok=True)
for name, body in old_scripts.items():
    p = os.path.join(hook_dir, name)
    if not os.path.exists(p):
        with open(p, "wb") as fh:
            fh.write(body)
        restored.append(name)
if restored:
    notes.append("the new install left out %s: the old copy was put back (a project not installed again keeps it)"
                 % ", ".join(restored))

# ---- payloads -----------------------------------------------------------------------------------------------
def base(ev, **kw):
    d = {"session_id": SESSION, "transcript_path": TRANSCRIPT_FILE, "cwd": PROJECT,
         "permission_mode": "default", "hook_event_name": ev}
    d.update(kw)
    return d


F = lambda *p: os.path.join(PROJECT, *p)
TOOLS = [
    ("Bash", {"command": "git status", "description": "Show the working tree status"}),
    ("Bash", {"command": "bf status --json", "description": "Show the run"}),
    ("Bash", {"command": "cargo test -p bf 2>&1 | tail -20", "description": "Run the tests", "timeout": 120000}),
    ("Write", {"file_path": F("src", "notes.txt"), "content": "hello\n"}),
    ("Edit", {"file_path": F("README.md"), "old_string": "a", "new_string": "b", "replace_all": False}),
    ("MultiEdit", {"file_path": F("README.md"), "edits": [{"old_string": "a", "new_string": "b"}]}),
    ("NotebookEdit", {"notebook_path": F("n.ipynb"), "new_source": "x", "cell_id": "c1", "edit_mode": "replace"}),
    ("Read", {"file_path": F("README.md"), "offset": 1, "limit": 50}),
    ("Grep", {"pattern": "fn main", "path": PROJECT, "output_mode": "content"}),
    ("Glob", {"pattern": "**/*.rs", "path": PROJECT}),
    ("AskUserQuestion", {"questions": [{"question": "Which one?", "header": "Pick",
                                         "options": [{"label": "a", "description": "A"}, {"label": "b", "description": "B"}],
                                         "multiSelect": False}]}),
    ("EnterPlanMode", {}),
    ("ExitPlanMode", {"plan": "1. Do the thing"}),
    ("mcp__computer-use__request_access", {"apps": ["Finder"], "reason": "to look"}),
    ("mcp__terminal__run_in_terminal", {"command": "ls -la"}),
    ("mcp__ccd_session__start_session", {"prompt": "do a thing", "title": "T"}),
    ("mcp__ccd_session_mgmt__send_message", {"session_id": "other", "message": "hello"}),
    ("WebFetch", {"url": "https://example.com", "prompt": "read it"}),
    ("Task", {"description": "look", "prompt": "find it", "subagent_type": "reviewer"}),
]
ANSWER_Q = "Which one?"
OLD_Q = ("You wrote to the run while the human-absent flag is on. Are you back? Answer `yes` to end the flag, "
         "or `stay absent` to keep it on.")


def matcher_ok(matcher, tool):
    if matcher in ("", "*"):
        return True
    return re.fullmatch(matcher, tool) is not None


def cases_for(e):
    """The realistic payloads for one entry: a list of (case name, payload dict, extra note)."""
    ev, m = e["event"], e["matcher"]
    out = []
    if ev == "SessionStart":
        for src in ("startup", "resume", "clear", "compact"):
            if matcher_ok(m, src):
                out.append(("source " + src, base(ev, source=src, model="claude-sonnet-5-5")))
    elif ev == "UserPromptSubmit":
        out.append(("plain words", base(ev, prompt="Yes, go on with the plan.")))
        out.append(("absent command", base(ev, prompt="/factory:human-absent")))
        out.append(("long, several lines", base(ev, prompt="First line\nSecond line with \"quotes\" and ünïcode ✓\n" + "x" * 3000)))
    elif ev == "PreToolUse":
        for tool, ti in TOOLS:
            if matcher_ok(m, tool):
                out.append(("tool " + tool + (" (" + str(ti.get("command"))[:18] + ")" if tool == "Bash" else ""),
                            base(ev, tool_name=tool, tool_input=ti, tool_use_id="toolu_01A")))
        out.append(("Write in plan mode", base(ev, permission_mode="plan", tool_name="Write",
                                              tool_input={"file_path": F("a.txt"), "content": "x"}, tool_use_id="toolu_01B"))
                   if matcher_ok(m, "Write") else None)
        out.append(("Bash from a subfolder", dict(base(ev, tool_name="Bash", tool_input={"command": "ls"}, tool_use_id="toolu_01C"),
                                                 cwd=F("src")))
                   if matcher_ok(m, "Bash") else None)
        out.append(("Task of a subagent", dict(base(ev, tool_name="Bash", tool_input={"command": "ls"}, tool_use_id="toolu_01D"),
                                              agent_id="agent-1", agent_type="reviewer"))
                   if matcher_ok(m, "Bash") else None)
        out = [o for o in out if o]
    elif ev == "PermissionRequest":
        out.append(("Bash", base(ev, tool_name="Bash", tool_input={"command": "rm -rf build", "description": "clean"},
                                 permission_suggestions=[])))
        out.append(("Write", base(ev, tool_name="Write", tool_input={"file_path": F("a.txt"), "content": "x"})))
        out.append(("no tool", base(ev)))
    elif ev == "Elicitation":
        out.append(("form", base(ev, mcp_server_name="notes", message="Please give a name", mode="form",
                                 requested_schema={"type": "object", "properties": {"name": {"type": "string"}}})))
        out.append(("url", base(ev, mcp_server_name="notes", message="Sign in", mode="url", url="https://example.com/login")))
    elif ev == "Stop":
        out.append(("first stop", base(ev, stop_hook_active=False)))
        out.append(("stop after a block", base(ev, stop_hook_active=True)))
        out.append(("stop of a subagent", base(ev, stop_hook_active=False, agent_id="agent-1", agent_type="builder")))
    elif ev == "PostToolUse":
        for tool, ti in TOOLS:
            if tool == "AskUserQuestion" and matcher_ok(m, tool):
                q = ti["questions"][0]
                out.append(("answer", base(ev, tool_name=tool, tool_input=ti, tool_use_id="toolu_02A",
                                           tool_response={"questions": ti["questions"], "answers": {ANSWER_Q: "a"}})))
                out.append(("old release question", base(ev, tool_name=tool, tool_use_id="toolu_02B",
                                                        tool_input={"questions": [{"question": OLD_Q, "header": "Back?", "multiSelect": False,
                                                                                   "options": [{"label": "yes", "description": "end"},
                                                                                               {"label": "stay absent", "description": "keep"}]}]},
                                                        tool_response={"answers": {OLD_Q: "stay absent"}})))
            elif matcher_ok(m, tool) and tool in ("Bash", "Write"):
                out.append(("tool " + tool, base(ev, tool_name=tool, tool_input=ti, tool_use_id="toolu_02C",
                                                 tool_response={"stdout": "ok", "stderr": "", "interrupted": False})))
    elif ev == "Notification":
        nt = "idle_prompt"
        if matcher_ok(m, nt):
            out.append(("idle with a message", base(ev, notification_type=nt, message="Claude is waiting for your input")))
            out.append(("idle with no message", base(ev, notification_type=nt)))
    elif ev == "statusLine":
        out.append(("status line", {"session_id": SESSION, "transcript_path": TRANSCRIPT_FILE, "cwd": PROJECT,
                                    "model": {"id": "claude-sonnet-5-5", "display_name": "Sonnet 5.5"},
                                    "workspace": {"current_dir": PROJECT, "project_dir": PROJECT},
                                    "version": "2.1.0", "output_style": {"name": "default"},
                                    "cost": {"total_cost_usd": 0.12, "total_duration_ms": 45000,
                                             "total_lines_added": 3, "total_lines_removed": 1}}))
    else:
        out.append(("generic", base(ev)))
    return out


# the events the wider new settings add, probed as `$BF hook <name>`
PROBES = [
    ("Stop", "stop-map", base("Stop", stop_hook_active=False)),
    ("PreToolUse", "pre-tool", base("PreToolUse", tool_name="Bash", tool_input={"command": "git push origin main"}, tool_use_id="toolu_03A")),
    ("PostToolUse", "post-tool", base("PostToolUse", tool_name="Bash", tool_input={"command": "ls"}, tool_use_id="toolu_03B",
                                      tool_response={"stdout": "a\n", "stderr": "", "interrupted": False})),
    ("UserPromptSubmit", "prompt", base("UserPromptSubmit", prompt="Please go on")),
    ("SubagentStart", "subagent-start", base("SubagentStart", agent_id="agent-9", agent_type="builder")),
    ("SubagentStop", "subagent-stop", base("SubagentStop", agent_id="agent-9", agent_type="builder", stop_hook_active=False,
                                           agent_transcript_path=TRANSCRIPT_FILE)),
    ("PreCompact", "pre-compact", base("PreCompact", trigger="auto", custom_instructions="")),
    ("SessionEnd", "session-end", base("SessionEnd", reason="clear")),
]

# ---- running ------------------------------------------------------------------------------------------------
def judge(ev, command, rc, out, err, kind):
    """Return (ok, reasons)."""
    why = []
    out_s = out.strip()
    parsed = None
    if out_s:
        try:
            parsed = json.loads(out_s)
        except ValueError:
            parsed = None
            if kind != "statusline":
                why.append("stdout is not JSON")
    if rc == 124:
        why.append("timeout")
    elif rc == 2:
        blocking = isinstance(parsed, dict) and (parsed.get("decision") == "block" or
                                                  parsed.get("hookSpecificOutput", {}).get("permissionDecision") in ("deny", "ask"))
        if not blocking:
            why.append("exit 2 without a JSON decision")
    elif rc != 0:
        why.append("exit %d" % rc)
    for line in err.split("\n"):
        if line.strip() and ERROR_WORDS.search(line):
            why.append("stderr: " + line.strip()[:90])
            break
    if kind != "statusline":
        if isinstance(parsed, dict) and isinstance(parsed.get("hookSpecificOutput"), dict):
            name = parsed["hookSpecificOutput"].get("hookEventName")
            if name and name != ev:
                why.append("answer names event %s, not %s" % (name, ev))
        if out_s and parsed is not None and not isinstance(parsed, dict):
            why.append("JSON answer is not an object")
    if kind == "statusline" and not out_s and rc == 0:
        pass
    return (not why), why


def short_out(out, err):
    o = out.strip()
    if not o:
        s = "-"
    else:
        try:
            v = json.loads(o)
            s = "json{%s}" % ",".join(list(v)[:3]) if isinstance(v, dict) else "json"
        except ValueError:
            s = "text %dB" % len(o)
    if err.strip():
        s += " +err"
    return s


rows = []   # dicts
entry_no = 0


def do_entry(group, e, cmd_override=None):
    global entry_no
    entry_no += 1
    n = entry_no
    kind = "statusline" if e["event"] == "statusLine" else "hook"
    cmd = cmd_override or e["command"]
    cs = e.get("cases") or cases_for(e)
    if not cs:
        rows.append({"n": n, "group": group, "e": e, "case": "(no payload matches the matcher)", "rc": "-", "o": "-",
                     "ok": True, "info": True, "why": []})
    for name, payload in cs:
        body = json.dumps(payload)
        rc, out, err, secs = run(cmd, stdin=body, shell=True, timeout=max(10, int(e["timeout"]) + 5),
                                 label="[%s] %s | %s" % (e["event"], cmd, name))
        ok, why = judge(e["event"], cmd, rc, out, err, kind)
        rows.append({"n": n, "group": group, "e": e, "case": name, "rc": rc, "o": short_out(out, err), "ok": ok,
                     "info": False, "why": why})
        if name.startswith("plain words") or name.startswith("absent") or name.startswith("long"):
            with open(TRANSCRIPT_FILE, "a") as fh:   # the harness writes the message after the hook ran
                fh.write(json.dumps({"type": "user", "message": {"role": "user", "content": payload.get("prompt", "")}}) + "\n")
    if GARBAGE != "off":
        for name, body in (("garbage: empty input", ""), ("garbage: not JSON", "this is not json")):
            rc, out, err, secs = run(cmd, stdin=body, shell=True, timeout=max(10, int(e["timeout"]) + 5),
                                     label="[%s] %s | %s" % (e["event"], cmd, name))
            ok, why = judge(e["event"], cmd, rc, out, err, kind)
            rows.append({"n": n, "group": group, "e": e, "case": name, "rc": rc, "o": short_out(out, err), "ok": ok,
                         "info": GARBAGE != "assert", "why": why})


for e in entries:
    do_entry(e["src"], e)
for ev, name, payload in PROBES:
    e = {"event": ev, "matcher": "", "command": "bf hook " + name, "timeout": 10, "src": "new event probe",
         "cases": [("realistic payload", payload)]}
    do_entry("new event probe", e)

# ---- report -------------------------------------------------------------------------------------------------
print("# Old hook entries against the binary under test")
print("binary: %s" % BF)
try:
    v = subprocess.run([BF, "--version"], capture_output=True, timeout=20).stdout.decode().strip()
    print("version: %s" % v)
except Exception:
    pass
print("old harness: %s   new harness: %s" % (OLD_REV, HARNESS_DIR if NEW_INSTALL else "(not installed)"))
for n_ in notes:
    print("note: " + n_)
print()
def cut(s, n):
    s = s.replace("|", "/")
    return s if len(s) <= n else s[: n - 1] + "…"


npass = nfail = ninfo = 0
fails = []
byentry = {}
order = []
for r in rows:
    if r["n"] not in byentry:
        byentry[r["n"]] = []
        order.append(r["n"])
    byentry[r["n"]].append(r)
    if r["info"]:
        if r["rc"] != "-":
            ninfo += 1
    elif r["ok"]:
        npass += 1
    else:
        nfail += 1
        fails.append(r)

# the per-payload listing goes to a file; the table below has one row per entry
cases_path = os.path.join(WORK, "cases.md")
with open(cases_path, "w") as fh:
    fh.write("| # | event | command | case | exit | stdout | verdict |\n|--:|---|---|---|--:|---|---|\n")
    for r in rows:
        e = r["e"]
        v = "n/a" if r["rc"] == "-" else (("info ok" if r["ok"] else "info: " + "; ".join(r["why"])) if r["info"] else ("ok" if r["ok"] else "FAIL: " + "; ".join(r["why"])))
        fh.write("| %d | %s | `%s` | %s | %s | %s | %s |\n" % (r["n"], e["event"], cut(e["command"], 60), cut(r["case"], 40), r["rc"], r["o"], cut(v, 100)))

print("| # | source | event | matcher | command | in new settings | payloads | ok | exit codes | stdout forms | garbage input |")
print("|--:|--------|-------|---------|---------|:---------------:|---------:|---:|------------|--------------|---------------|")
for n in order:
    rs = byentry[n]
    e = rs[0]["e"]
    real = [r for r in rs if not r["info"] and r["rc"] != "-"]
    garb = [r for r in rs if r["case"].startswith("garbage")]
    codes = sorted({str(r["rc"]) for r in real})
    forms = sorted({r["o"].split(" ")[0].split("{")[0] if r["o"] != "-" else "none" for r in real})
    if garb:
        gb = "exit " + "/".join(sorted({str(r["rc"]) for r in garb})) + (" ok" if all(r["ok"] for r in garb) else " BAD")
    else:
        gb = "-"
    kept = ("yes" if (e["event"], e["command"]) in new_keys else "no") if new_ok else "n/a"
    if e["src"] == "new event probe":
        kept = "-"
    print("| %d | %s | %s | %s | `%s` | %s | %d | %d | %s | %s | %s |" % (
        n, e["src"], e["event"], cut(e["matcher"], 22) or "-", cut(e["command"], 46), kept, len(real),
        sum(1 for r in real if r["ok"]), ",".join(codes) or "-", ",".join(forms) or "-", gb))
print()
print("one row per payload: %s" % cases_path)
print()
ents = {}
for r in rows:
    if r["info"]:
        continue
    ents.setdefault(r["n"], []).append(r["ok"])
print("entries: %d, all payloads answered: %d" % (len(ents), sum(1 for v in ents.values() if all(v))))
if GARBAGE != "assert":
    print("garbage rows are shown as info (HOOK_GARBAGE=%s): %d" % (GARBAGE, ninfo))
if fails:
    print()
    print("Failures:")
    for r in fails[:15]:
        print("  #%d [%s] %s | %s: %s" % (r["n"], r["e"]["event"], r["e"]["command"], r["case"], "; ".join(r["why"])))
    if len(fails) > 15:
        print("  ... and %d more (all rows: %s)" % (len(fails) - 15, cases_path))
print()
print("PASS %d / FAIL %d" % (npass, nfail))
sys.exit(1 if nfail else 0)
PY
rc=$?
echo "(transcript: $TRANSCRIPT)"
exit "$rc"
