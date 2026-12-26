#!/usr/bin/env bash
# Install the Black Factory Claude Code harness into a project folder or into a workspace.
# Usage: harness/claude/install.sh [--workspace] [--engine <bf>] <dir>
#   <dir> is either a project (a git repository that holds the code) or a workspace
#   (a folder made with `bf init --workspace`, which holds only the factory).
#   Everything goes into <dir>/.claude. A code repository that a workspace points at is never touched:
#   pass the workspace, not the repository. With --workspace the script refuses a folder that is not one.
#
# Before it copies anything, the script builds the engine by the release's own build command and runs the
# built binary's `bf --version --json`. It installs only when that run exits with 0 and prints one object whose
# field `test_seam` is the boolean false. Two variables name the build for a test with a stand-in
# binary: BF_INSTALL_BUILD_COMMAND (default `cargo build --release --locked -p bf`, as CI builds the release, run in the repository's root) and
# BF_INSTALL_BIN (default `target/release/bf` of the repository). The script asks nothing.
# With --engine <bf> it builds nothing and takes that program, which is read the same way. At the end that program
# compares what was installed with what it ships, and the script warns when a file or setting it ships is missing or differs.
#
# What it writes names no path of this machine, so that it can be committed and used on any other. Last it writes
# .claude/.bf-harness: the harness version and each file it wrote with its SHA-256, paths below .claude/.
# `bf sync` carries the files of that list, but not one that git ignores: the script says when git ignores some.
#
# Every line it prints is a key of strings/install.toml, which it reads.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$here/../.." && pwd)"
STR="$here/strings/install.toml"

# The strings file is read once, by one python3 call, into variables named STR_<key with every character that is not
# a letter or a digit turned into _>. S <key> [name=value ...] then gives the text of a key with its {name} filled,
# then a newline, without starting a program.
eval "$(python3 - "$STR" <<'PYS'
import sys, json, re, shlex
seen = {}
for raw in open(sys.argv[1]).read().split("\n"):
    line = raw.strip()
    if not line or line.startswith("#"):
        continue
    k, _, v = line.partition("=")
    key = json.loads(k.strip())
    name = "STR_" + re.sub(r"[^A-Za-z0-9]", "_", key)
    if name in seen and seen[name] != key:
        sys.exit("install.sh: the strings keys " + seen[name] + " and " + key + " share a name")
    seen[name] = key
    print(name + "=" + shlex.quote(json.loads(v.strip())))
PYS
)"
S() {
  local var="STR_${1//[^A-Za-z0-9]/_}"
  if [ -z "${!var+x}" ]; then
    echo "install.sh: the strings file has no key $1" >&2
    return 1
  fi
  local text="${!var}" arg name value pat out rest
  shift
  for arg in "$@"; do
    name="${arg%%=*}"
    value="${arg#*=}"
    pat="{$name}"
    out=""
    rest="$text"
    while [[ "$rest" == *"$pat"* ]]; do
      out="$out${rest%%"$pat"*}$value"
      rest="${rest#*"$pat"}"
    done
    text="$out$rest"
  done
  printf '%s\n' "$text"
}
say() { S "$@"; }
sayerr() { S "$@" >&2; }

workspace_flag=0
engine=""
while :; do
  case "${1:-}" in
    --workspace)
      workspace_flag=1
      shift
      ;;
    --engine)
      engine="${2:-}"
      if [ ! -f "$engine" ] || [ ! -x "$engine" ]; then
        sayerr install.refuse.engine path="$engine"
        sayerr install.refuse.engine.step1
        sayerr install.refuse.again
        exit 2
      fi
      engine="$(cd "$(dirname "$engine")" && pwd)/$(basename "$engine")"
      shift 2
      ;;
    *) break ;;
  esac
done
if [ $# -ne 1 ] || [ ! -d "$1" ]; then
  sayerr install.usage
  sayerr install.usage.detail
  sayerr install.usage.engine
  exit 1
fi

project="$(cd "$1" && pwd -P)"

mode="project"
if [ -f "$project/factory/workspace.toml" ]; then
  mode="workspace"
fi
if [ "$workspace_flag" = 1 ] && [ "$mode" != "workspace" ]; then
  sayerr install.refuse.not_workspace path="$project"
  sayerr install.refuse.not_workspace.step1
  sayerr install.refuse.again
  exit 2
fi

# The main checkout of the linked git worktree that the folder is, and nothing for any other folder.
main_checkout() {
  local common
  [ -f "$project/.git" ] || return 0
  common="$(git -C "$project" rev-parse --git-common-dir 2>/dev/null)" || return 0
  common="$(cd "$project" && cd "$common" 2>/dev/null && pwd -P)" || return 0
  if [ "${common##*/}" = ".git" ]; then
    printf '%s\n' "${common%/.git}"
  fi
}

# A folder inside a workspace is a code repository, not the place for the factory's files. A worktree of the
# workspace itself is the workspace, also when its branch holds no workspace file.
if [ "$mode" = "project" ]; then
  main="$(main_checkout)"
  if [ -n "$main" ] && [ -f "$main/factory/workspace.toml" ]; then
    mode="workspace"
  fi
fi
if [ "$mode" = "project" ]; then
  d="$(dirname "$project")"
  while [ "$d" != "/" ] && [ -n "$d" ]; do
    if [ -f "$d/factory/workspace.toml" ]; then
      sayerr install.refuse.in_workspace path="$project" workspace="$d"
      sayerr install.refuse.in_workspace.step1 workspace="$d"
      sayerr install.refuse.in_workspace.step2
      exit 2
    fi
    d="$(dirname "$d")"
  done
fi

if [ ! -e "$project/.git" ]; then
  sayerr install.refuse.no_git path="$project"
  if [ "$workspace_flag" = 1 ]; then
    sayerr install.refuse.no_git.workspace
  else
    sayerr install.refuse.no_git.project
  fi
  sayerr install.refuse.again
  exit 2
fi

# refuse_link <path> <step key>: a symbolic link could lead outside the project.
refuse_link() {
  sayerr install.refuse.link path="$1"
  sayerr "$2"
  sayerr install.refuse.again
  exit 2
}

# Never write through a symbolic link: it could lead outside the project.
skill_link_checks=()
for sd in "$here"/skills/*/; do
  [ -d "$sd" ] || break
  sd="${sd%/}"
  skill_link_checks+=("$project/.claude/skills/${sd##*/}")
done
for p in "$project/.claude" "$project/.claude/skills" ${skill_link_checks[@]+"${skill_link_checks[@]}"} \
         "$project/.claude/skills/factory-panel" "$project/.claude/hooks" "$project/.claude/agents" "$project/.claude/commands" \
         "$project/.claude/commands/factory" "$project/.claude/ux" "$project/.claude/ux/drivers" "$project/.claude/rules" "$project/.claude/settings.json" \
         "$project/.claude/.bf-harness" "$project/.claude/.bf-harness.bak"; do
  if [ -L "$p" ]; then
    refuse_link "$p" install.refuse.link.folder
  fi
done

# Each rule file and its .bak.
for r in "$here"/rules/*.md; do
  [ -f "$r" ] || break
  for p in "$project/.claude/rules/${r##*/}" "$project/.claude/rules/${r##*/}.bak"; do
    if [ -L "$p" ]; then
      refuse_link "$p" install.refuse.link.file
    fi
  done
done

# Every folder between .claude/skills and each skill file (scripts/ and the rest), and each skill file with its .bak.
skills_check_dst="$project/.claude/skills"
if [ -d "$here/skills" ]; then
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    d="$skills_check_dst/${f%/*}"
    while [ "$d" != "$skills_check_dst" ] && [ "$d" != "." ] && [ "$d" != "/" ]; do
      if [ -L "$d" ]; then
        refuse_link "$d" install.refuse.link.folder
      fi
      d="${d%/*}"
    done
    for p in "$skills_check_dst/$f" "$skills_check_dst/$f.bak"; do
      if [ -L "$p" ]; then
        refuse_link "$p" install.refuse.link.file
      fi
    done
  done <<EOF_SKCHECK
$(cd "$here/skills" && find . -type f -not -name '.DS_Store' | sed 's|^\./||' | LC_ALL=C sort)
EOF_SKCHECK
fi

# Check every place the panel would write, and every .bak, for a symbolic link before writing anything.
panel_check_src="$here/panel"
panel_check_dst="$project/.claude/skills/factory-panel"
if [ -d "$panel_check_src" ]; then
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    case "$f" in
      */*) d="$panel_check_dst/${f%/*}" ;;
      *) d="$panel_check_dst" ;;
    esac
    while [ "$d" != "$panel_check_dst" ] && [ "$d" != "." ] && [ "$d" != "/" ]; do
      if [ -L "$d" ]; then
        refuse_link "$d" install.refuse.link.folder
      fi
      d="${d%/*}"
    done
    for p in "$panel_check_dst/$f" "$panel_check_dst/$f.bak"; do
      if [ -L "$p" ]; then
        refuse_link "$p" install.refuse.link.file
      fi
    done
  done <<EOF_CHECK
$(cd "$panel_check_src" && find . -type f -not -path './tests/*' -not -path './fixtures/*' | sed 's|^\./||' | LC_ALL=C sort)
EOF_CHECK
fi

say install.folder folder="$project" mode="$mode"

if [ ! -w "$project" ]; then
  sayerr install.error what="$(say install.error.not_writable path="$project")"
  exit 1
fi

# The engine's build: by the release's own command, which turns on no feature the release does not. The built
# binary is asked for its `--version --json` before anything is copied. Neither refusal prints a
# value of a variable or a home.
release_cmd="$(say install.release_build_command)"
build_cmd="${BF_INSTALL_BUILD_COMMAND:-$release_cmd}"
bin="${BF_INSTALL_BIN:-$repo_root/target/release/bf}"
if [ -n "$engine" ]; then
  build_cmd="true"
  bin="$engine"
fi
build_rc=0
(cd "$repo_root" && eval "$build_cmd") >/dev/null 2>&1 </dev/null || build_rc=$?
if [ "$build_rc" -ne 0 ]; then
  sayerr install.error what="$(say install.error.build build="$release_cmd" exit="$build_rc")"
  exit 1
fi
if [ ! -f "$bin" ] || [ ! -x "$bin" ]; then
  sayerr install.error what="$(say install.error.no_binary)"
  exit 1
fi

# read_seam <program>: run `<program> --version --json`; sets ver_rc, seam (true, false or bad) and ver (the
# version, or `unknown`). It reads only that run's exit code and the fields `test_seam` and `version`, never the
# plain `--version`.
read_seam() {
  ver_rc=0
  local out
  out="$("$1" --version --json 2>/dev/null </dev/null)" || ver_rc=$?
  seam="bad"
  ver="unknown"
  if [ "$ver_rc" -eq 0 ]; then
    read -r seam ver <<<"$(printf '%s' "$out" | python3 -c '
import sys, json, re
try:
    v = json.loads(sys.stdin.read())
except Exception:
    v = None
if not isinstance(v, dict):
    v = {}
t = v.get("test_seam")
n = v.get("version")
ok = isinstance(n, str) and re.fullmatch(r"[0-9A-Za-z.+-]+", n)
print("true" if t is True else "false" if t is False else "bad", n if ok else "unknown")
')"
  fi
}
read_seam "$bin"
if [ "$seam" = "true" ]; then
  sayerr install.refuse_test_seam_build build="$release_cmd"
  exit 2
fi
if [ "$seam" != "false" ]; then
  sayerr install.refuse_version_unreadable build="$release_cmd" exit="$ver_rc"
  exit 2
fi
harness_version="$ver"

# In a project folder .claude/ is part of what a verification saw, so an install can leave a final gate that waits
# for its yes, or a verification under way, standing on files that are no more. That is said before anything is
# written, and again at the end, with the two ways that work after the install. A workspace's .claude/ is in no code
# repository, and files that git ignores are in no content. An archived intent is passed over.
# The logs say which gate is the final one and which verification is open. The engine says whether the gate still
# waits; when it cannot say, the gate is taken to wait.
open_work() {
  python3 - "$project" "$bin" <<'PYW'
import sys, json, os, glob, subprocess
project, engine = sys.argv[1], sys.argv[2]
def ask(*args):
    o = subprocess.run([engine] + list(args), cwd=project, stdin=subprocess.DEVNULL, capture_output=True, timeout=120)
    return json.loads(o.stdout)
try:
    rows = ask("intent", "list", "--all", "--all-spaces", "--json")["intents"]
    archived = {(r["space"], r["name"]) for r in rows if r["archived"]}
except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
    archived = set()
runs = [("default", "first", os.path.join(project, "factory/log/events.jsonl"))]
for path in sorted(glob.glob(os.path.join(glob.escape(project), "factory/spaces/*/intents/*/log/events.jsonl"))):
    parts = path.split(os.sep)
    runs.append((parts[-5], parts[-3], path))
for space, intent, path in runs:
    if (space, intent) in archived:
        continue
    gate, started, closed = None, None, set()
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                try:
                    e = json.loads(line)
                    kind = e.get("kind")
                except (ValueError, AttributeError):
                    continue
                if kind == "gate.opened" and e.get("gate_kind") == "final":
                    gate = e.get("gate")
                elif kind == "verify.started":
                    started = e.get("n")
                elif kind in ("verify.recorded", "verify.abandoned"):
                    closed.add(e.get("n"))
    except OSError:
        continue
    if started is not None and started not in closed:
        print("verify", "V-%s" % started, intent)
    if gate is None:
        continue
    try:
        gates = ask("status", "--json", "--space", space, "--intent", intent)["gates"]
        row = next(g for g in gates if g["name"] == gate)
        waits = not (row.get("approved") or row.get("moved") or "outdated" in row)
    except (OSError, ValueError, KeyError, TypeError, StopIteration, subprocess.SubprocessError):
        waits = True
    if waits:
        print("gate", gate, intent)
PYW
}
# git answers for several paths as soon as it ignores one of them, so each is asked for alone.
ignored() { git -C "$project" check-ignore -q "$1" 2>/dev/null; }
open_found=""
if [ "$mode" = "project" ] && ! { ignored .claude/settings.json && ignored .claude/skills/factory/SKILL.md && ignored .claude/agents/verifier.md; }; then
  open_found="$(open_work || true)"
fi
warn_open() {
  local what name intent
  while read -r what name intent; do
    case "$what" in
      gate) sayerr install.warning.open_gate name="$name" intent="$intent" ;;
      verify) sayerr install.warning.open_verification name="$name" intent="$intent" ;;
    esac
  done <<EOF_OPEN
$open_found
EOF_OPEN
}
warn_open

changed=0
not_installed=0
command_names=""
# The files the installer wrote, one path below the project on a line.
written=""
# The retired files it took out, the same way.
taken_out=""
note() { echo "  $1"; }

# keep_copy <file>: keep the file beside itself as .bak, or .bak.1 and so on, so that no earlier copy is written
# over. A copy that already holds the same content is enough. `kept_as` is the copy, below the project.
kept_as=""
keep_copy() {
  local bak="$1.bak" n=0
  if [ -L "$bak" ]; then
    refuse_link "$bak" install.refuse.link.bak
  fi
  while [ -e "$bak" ] || [ -L "$bak" ]; do
    if [ ! -L "$bak" ] && cmp -s "$1" "$bak"; then
      kept_as="${bak#$project/}"
      return 0
    fi
    n=$((n + 1))
    bak="$1.bak.$n"
  done
  kept_as="${bak#$project/}"
  cp "$1" "$bak"
}

# install_file <source> <destination>: copy when missing or different; keep a copy of a replaced file.
install_file() {
  local src="$1" dst="$2" rel="${2#$project/}"
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  mkdir -p "$(dirname "$dst")"
  if [ -f "$dst" ]; then
    if cmp -s "$src" "$dst"; then
      note "$(say install.row.unchanged path="$rel")"
      written="$written$rel
"
      return
    fi
    if keep_copy "$dst" && cp "$src" "$dst"; then
      note "$(say install.row.updated path="$rel" copy="$kept_as")"
    else
      sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.copy)"
      not_installed=$((not_installed + 1))
      return
    fi
  else
    if cp "$src" "$dst"; then
      note "$(say install.row.created path="$rel")"
    else
      sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.copy)"
      not_installed=$((not_installed + 1))
      return
    fi
  fi
  changed=1
  written="$written$rel
"
}

# merge <shipped file> <installed file> <list of the last install> <path in it> <out>
# The model and the effort of a role are the human's. "merge" writes the shipped file with those lines as they stand in
# the installed one, for each that is not what the last install shipped, and prints what it kept. With no list it keeps
# each line the installed file has and the shipped one says otherwise.
role_settings_py='
import json, re, sys
KEYS = ("model", "effort")
def head(text):
    lines = text.splitlines(keepends=True)
    if not lines or lines[0].rstrip() != "---":
        return lines, None
    for i, line in enumerate(lines[1:], 1):
        if line.rstrip() == "---":
            return lines, i
    return lines, None
def values(text):
    lines, end = head(text)
    found = {}
    for line in lines[1:end] if end else []:
        m = re.match(r"(model|effort):(.*)", line)
        if m:
            found[m.group(1)] = m.group(2).strip()
    return found
def read(path):
    with open(path, encoding="utf-8", errors="surrogateescape", newline="") as f:
        return f.read()
def merge(shipped, installed, listing, name, out):
    text = read(shipped)
    ours, theirs = values(text), values(read(installed))
    try:
        entries = json.loads(read(listing))["files"]
        before = next((e.get("shipped") for e in entries if e.get("path") == name), None)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        before = None
    lines, end = head(text)
    kept = []
    # A file with no head says nothing of its settings.
    for key in KEYS if end and head(read(installed))[1] else ():
        have = theirs.get(key)
        known = isinstance(before, dict)
        if have == ours.get(key) or (known and have == before.get(key)) or (not known and have is None):
            continue
        kept.append(key + ": " + (have or "-"))
        at = next((i for i in range(1, end) if lines[i].startswith(key + ":")), end)
        lines[at:at + (at < end)] = [] if have is None else [key + ": " + have + "\n"]
        end = head("".join(lines))[1]
    with open(out, "w", encoding="utf-8", errors="surrogateescape", newline="") as f:
        f.write("".join(lines))
    print(", ".join(kept))
'

# install_role <source> <destination>: install_file, with the model and the effort that the human set.
install_role() {
  local src="$1" dst="$2" kept=""
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  if [ -f "$dst" ] && ! cmp -s "$src" "$dst"; then
    kept="$(python3 -c "$role_settings_py
merge(*sys.argv[1:])" "$src" "$dst" "$project/.claude/.bf-harness" "agents/$(basename "$dst")" "$role_tmp")"
    if [ -n "$kept" ]; then
      src="$role_tmp"
    fi
  fi
  install_file "$src" "$dst"
  if [ -n "$kept" ]; then
    note "$(say install.row.kept path="${dst#$project/}" set="$kept")"
  fi
}
# The temporary files. The path is given in full: without one, the `mktemp` of macOS ignores TMPDIR.
tmp_file() { mktemp "${TMPDIR:-/tmp}/bf-install.XXXXXX"; }
role_tmp="$(tmp_file)"
trap 'rm -f "$role_tmp"' EXIT

# remove_file <path>: take out a file the harness no longer ships, keeping a .bak copy of it as install_file does.
remove_file() {
  local dst="$1" rel="${1#$project/}"
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  [ -f "$dst" ] || return 0
  if keep_copy "$dst" && rm -f "$dst"; then
    note "$(say install.row.removed path="$rel" copy="$kept_as")"
    changed=1
    taken_out="$taken_out$rel
"
  else
    sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.remove)"
    not_installed=$((not_installed + 1))
  fi
}

# Group one: every role file of the harness folder, then the count.
say install.roles.heading
agent_names=""
agent_count=0
for a in "$here"/agents/*.md; do
  if [ ! -f "$a" ]; then
    sayerr install.row.not_installed path="agents/*.md" why="$(say install.row.not_installed.agent)"
    not_installed=$((not_installed + 1))
    break
  fi
  agent_names="$agent_names$(basename "$a")
"
  agent_count=$((agent_count + 1))
  install_role "$a" "$project/.claude/agents/$(basename "$a")"
done
# The rule file of the factory: what every session and agent of the project reads. Any other rule file of the project stays.
for r in "$here"/rules/*.md; do
  [ -f "$r" ] || break
  install_file "$r" "$project/.claude/rules/$(basename "$r")"
done
# Files of the earlier flow: a path of retired.txt (relative to .claude/) that the project still holds is taken out,
# with a copy kept, when the list of an earlier install names it or its content is one the factory shipped. Any other
# file there is the project's own: it is named and left. So is every other file of the project.
retired_found=""
if [ -f "$here/retired.txt" ]; then
  retired_found="$(python3 - "$here/retired.txt" "$project/.claude" <<'PYR'
import hashlib, json, os, sys
retired, claude = sys.argv[1:3]
try:
    with open(os.path.join(claude, ".bf-harness")) as f:
        listed = {e["path"] for e in json.load(f)["files"] if "sha256" in e}
except (OSError, ValueError, KeyError, TypeError):
    listed = set()
for line in open(retired):
    words = line.split()
    if not words or words[0].startswith("#"):
        continue
    path = os.path.join(claude, words[0])
    if not os.path.lexists(path):
        continue
    try:
        with open(path, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()
    except OSError:
        digest = None
    print("take" if words[0] in listed or digest in words[1:] else "own", words[0])
PYR
)"
fi
own_named=""
while read -r whose old_file; do
  case "$whose" in
    take) remove_file "$project/.claude/$old_file" ;;
    own)
      note "$(say install.row.left path=".claude/$old_file" why="$(say install.row.left.own)")"
      own_named="$own_named.claude/$old_file
"
      ;;
  esac
done <<EOF_RETIRED
$retired_found
EOF_RETIRED
# A role file the project holds that the harness no longer has (for example one that was renamed) is named and left.
if [ -d "$project/.claude/agents" ]; then
  for g in "$project"/.claude/agents/*.md; do
    [ -f "$g" ] || continue
    if ! grep -qxF -- "$(basename "$g")" <<<"$agent_names" && ! grep -qxF -- ".claude/agents/$(basename "$g")" <<<"$own_named"; then
      note "$(say install.row.left path=".claude/agents/$(basename "$g")" why="$(say install.row.left.agent)")"
    fi
  done
fi
say install.roles.count count="$agent_count"

# Group two: every skill folder of the harness with every file in it (the conductor's skill and the reference files
# beside it, the scripts/ folders and the rest), the chat strings the conductor's skill reads, and the page template
# it renders pages with. The main session's folder comes first.
say install.skill.heading
skill_files="$(cd "$here/skills" && find . -type f -not -name '.DS_Store' | sed 's|^\./||' | LC_ALL=C sort)"
if [ -z "$skill_files" ]; then
  sayerr install.row.not_installed path="skills/*" why="$(say install.row.not_installed.skill)"
  not_installed=$((not_installed + 1))
else
  skill_files="$(grep '^factory/' <<<"$skill_files" || true)
$(grep -v '^factory/' <<<"$skill_files" || true)"
  while IFS= read -r s; do
    [ -n "$s" ] || continue
    install_file "$here/skills/$s" "$project/.claude/skills/$s"
  done <<EOF_SKILLS
$skill_files
EOF_SKILLS
fi
if [ -f "$here/strings/chat.toml" ]; then
  install_file "$here/strings/chat.toml" "$project/.claude/skills/factory/chat.toml"
fi

# The page tool: the template and the two scripts that build a page from its data and write its read marks.
# Every file of page/ is kept at .claude/skills/factory/page/.
page_src="$here/page"
page_dst="$project/.claude/skills/factory/page"
if [ -d "$page_src" ]; then
  page_files="$(cd "$page_src" && find . -type f -not -name '.DS_Store' -not -name '*.pyc' -not -path '*/__pycache__/*' | sed 's|^\./||' | LC_ALL=C sort)"
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    install_file "$page_src/$f" "$page_dst/$f"
  done <<EOF_PAGE
$page_files
EOF_PAGE
else
  sayerr install.warning.no_template
fi

# The commands of the human-absent flag, in both forms: the file in a `factory` folder of the commands, and
# the file beside the other commands. The names are the ones the adapter lists in `absent_commands`; the panel for
# the Claude desktop app is every file of panel/ but tests/ and fixtures/.
say install.panel.heading
for c in "$here"/commands/factory/*.md; do
  [ -f "$c" ] || break
  install_file "$c" "$project/.claude/commands/factory/$(basename "$c")"
  command_names="$command_names /factory:$(basename "$c" .md)"
done
for c in "$here"/commands/*.md; do
  [ -f "$c" ] || break
  install_file "$c" "$project/.claude/commands/$(basename "$c")"
  command_names="$command_names /$(basename "$c" .md)"
done

# The hook scripts. map-stale.sh is a stub that exits 0: a session started before the engine was rebuilt still
# calls it from its loaded settings, and a missing file would be a hook error.
for h in "$here"/hooks/*.sh; do
  [ -f "$h" ] || break
  install_file "$h" "$project/.claude/hooks/$(basename "$h")"
done
# no-engine.sh speaks when `bf` is missing, with the texts of this file.
if [ -f "$here/strings/no-engine.toml" ]; then
  install_file "$here/strings/no-engine.toml" "$project/.claude/hooks/no-engine.toml"
fi

# The UI/UX contracts, checklist and driver guides the UI/UX roles read: every file of ux/, kept at .claude/ux/.
ux_src="$here/ux"
ux_dst="$project/.claude/ux"
if [ -d "$ux_src" ]; then
  ux_files="$(cd "$ux_src" && find . -type f -not -name '.DS_Store' | sed 's|^\./||' | LC_ALL=C sort)"
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    install_file "$ux_src/$f" "$ux_dst/$f"
  done <<EOF_UX
$ux_files
EOF_UX
  # A file the installed folder holds that the harness no longer has is named and left.
  if [ -d "$ux_dst" ]; then
    while IFS= read -r g; do
      [ -n "$g" ] || continue
      case "$g" in *.bak|*.bak.[0-9]*) continue ;; esac
      if ! grep -qxF -- "$g" <<<"$ux_files"; then
        note "$(say install.row.left path=".claude/ux/$g" why="$(say install.row.left.agent)")"
      fi
    done <<EOF_UXOLD
$(cd "$ux_dst" && find . -type f | sed 's|^\./||' | LC_ALL=C sort)
EOF_UXOLD
  fi
else
  sayerr install.warning.no_ux
fi

panel_src="$here/panel"
panel_dst="$project/.claude/skills/factory-panel"
if [ -d "$panel_src" ]; then
  panel_files="$(cd "$panel_src" && find . -type f -not -name '.DS_Store' -not -path './tests/*' -not -path './fixtures/*' | sed 's|^\./||' | LC_ALL=C sort)"
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    install_file "$panel_src/$f" "$panel_dst/$f"
  done <<EOF_PANEL
$panel_files
EOF_PANEL
  # A file the installed folder holds that the panel no longer has is named and left.
  if [ -d "$panel_dst" ]; then
    while IFS= read -r g; do
      [ -n "$g" ] || continue
      case "$g" in *.bak|*.bak.[0-9]*) continue ;; esac
      if ! grep -qxF -- "$g" <<<"$panel_files"; then
        note "$(say install.row.left path=".claude/skills/factory-panel/$g" why="$(say install.row.left.panel)")"
      fi
    done <<EOF_OLD
$(cd "$panel_dst" && find . -type f | sed 's|^\./||' | LC_ALL=C sort)
EOF_OLD
  fi
else
  sayerr install.warning.no_panel
fi

# Group three: merge the hook and permission fragment into settings.json without removing anything.
say install.settings.heading
python3 - "$here/settings.fragment.json" "$project/.claude/settings.json" "$project" "$STR" <<'PY'
import json, os, shutil, sys

frag_path, settings_path, project, strings_path = sys.argv[1:5]
rel = os.path.relpath(settings_path, project)

def s(key, **kw):
    text = None
    for raw in open(strings_path).read().split("\n"):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        k, _, v = line.partition("=")
        if json.loads(k.strip()) == key:
            text = json.loads(v.strip())
            break
    if text is None:
        sys.exit("install.sh: the strings file has no key " + key)
    for n, v in kw.items():
        text = text.replace("{" + n + "}", str(v))
    return text

def err(key, **kw):
    print(s(key, **kw), file=sys.stderr)

with open(frag_path) as f:
    frag = json.load(f)

# The deny rules of the fragment name the engine's default state folder under the home, which is the same on
# macOS and Linux, so they hold on any machine. A state folder of this machine's own is not written into the
# settings: the file travels with the repository. It is named to the human instead.
wanted_deny = list(frag.get("permissions", {}).get("deny", []))
home = os.path.expanduser("~")
usual = os.path.join(home, ".local", "state", "blackfactory")
state = os.environ.get("BF_STATE_HOME")
if not state:
    xdg = os.environ.get("XDG_STATE_HOME")
    state = os.path.join(xdg, "blackfactory") if xdg else usual
state = os.path.abspath(state)
if state in (home, "/"):
    err("install.refuse.state_folder", path=state)
    sys.exit(2)
own_state_rules = []
if state != usual:
    if state.startswith(home + os.sep):
        pat = "~/" + os.path.relpath(state, home) + "/**"
    else:
        pat = "//" + state.lstrip("/") + "/**"
    own_state_rules = ["%s(%s)" % (tool, pat) for tool in ("Read", "Edit")]

# The tool hook's matcher is `*`, so every tool the project's policy names (guard.command_tools,
# guard.input_tools) reaches the guard and no name is added to the matcher here.

settings = {}
existed = os.path.exists(settings_path)
if existed:
    with open(settings_path) as f:
        text = f.read()
    if text.strip():
        try:
            settings = json.loads(text)
        except ValueError as e:
            err("install.refuse.bad_json", path=rel, why=e)
            err("install.refuse.bad_json.fix")
            err("install.refuse.again")
            sys.exit(2)
    if not isinstance(settings, dict):
        err("install.refuse.not_object", path=rel)
        sys.exit(2)

added = []
removed = []

# Permission deny rules: add the missing ones, keep everything else.
perms = settings.setdefault("permissions", {})
if not isinstance(perms, dict):
    err("install.refuse.not_object.permissions", path=rel)
    sys.exit(2)
deny = perms.setdefault("deny", [])
if not isinstance(deny, list):
    err("install.refuse.not_list.deny", path=rel)
    sys.exit(2)
# An earlier installer wrote the absolute path of a state folder outside the home into this file, which travels.
for rule in [r for r in own_state_rules if "(//" in r]:
    while rule in deny:
        deny.remove(rule)
        removed.append(s("install.removed.deny_rule", rule=rule))
for rule in wanted_deny:
    if rule not in deny:
        deny.append(rule)
        added.append(s("install.added.deny_rule", rule=rule))

# Permission allow rules for routine factory commands: add the missing ones, keep everything else.
allow = perms.setdefault("allow", [])
if not isinstance(allow, list):
    err("install.refuse.not_list.allow", path=rel)
    sys.exit(2)
for rule in frag.get("permissions", {}).get("allow", []):
    if rule not in allow:
        allow.append(rule)
        added.append(s("install.added.allow_rule", rule=rule))

# The status line: set only when the project has none; an existing one is kept and named.
status_notes = []
want_status = frag.get("statusLine")
if want_status:
    cmd = want_status.get("command", "")
    have = settings.get("statusLine")
    if isinstance(have, dict) and have.get("command") == cmd:
        status_notes = [s("install.status_line.already", path=rel, command=cmd)]
    elif have:
        status_notes = [s("install.status_line.kept", path=rel), s("install.status_line.kept.note", path=rel, command=cmd)]
    else:
        settings["statusLine"] = want_status
        added.append(s("install.added.status_line", command=cmd))
        status_notes = [s("install.status_line.set", path=rel, command=cmd)]

hooks = settings.setdefault("hooks", {})
if not isinstance(hooks, dict):
    err("install.refuse.not_object.hooks", path=rel)
    sys.exit(2)

def key(cmd):
    # "bf guard --root x" and "bf guard" are the same hook: compare the first two words.
    # The engine's hook command takes the event's name too: each event is its own hook.
    words = (cmd or "").split()
    return " ".join(words[:3] if words[1:2] == ["hook"] else words[:2])

for event, entries in frag.get("hooks", {}).items():
    current = hooks.setdefault(event, [])
    for entry in entries:
        want = [h.get("command") for h in entry.get("hooks", [])]
        wkeys = [key(c) for c in want]
        holders = [c for c in current
                   if any(key(h.get("command")) in wkeys for h in c.get("hooks", []))]
        if holders:
            # Already wired. Bring an older matcher or command up to date, touch nothing else.
            for c in holders:
                if "matcher" in entry and c.get("matcher") != entry["matcher"]:
                    ours = [h for h in c.get("hooks", []) if key(h.get("command")) in wkeys]
                    others = [h for h in c.get("hooks", []) if key(h.get("command")) not in wkeys]
                    if others:
                        # A hook of the person's own shares the group: it keeps the matcher it had.
                        c["hooks"] = others
                        c = {"matcher": entry["matcher"], "hooks": ours}
                        current.append(c)
                    else:
                        c["matcher"] = entry["matcher"]
                    added.append(s("install.added.matcher", event=event, hooks=", ".join(want), matcher=entry["matcher"]))
                for h in c.get("hooks", []):
                    for w in entry.get("hooks", []):
                        if key(h.get("command")) == key(w.get("command")) and h.get("command") != w.get("command"):
                            h["command"] = w["command"]
                            added.append(s("install.added.command", event=event, command=w["command"]))
                        # A limit shorter than the hook needs cuts it off. A longer one is the person's choice.
                        limit, have = w.get("timeout"), h.get("timeout")
                        if key(h.get("command")) == key(w.get("command")) and limit and have is not None and have < limit:
                            h["timeout"] = limit
                            added.append(s("install.added.timeout", event=event, command=w["command"], limit=limit))
            continue
        current.append(entry)
        added.append(s("install.added.hook", event=event, hooks=", ".join(want)))

def name_own_state():
    if own_state_rules:
        print(s("install.state_folder.own", rules=", ".join(own_state_rules)))

if not added and not removed:
    print(s("install.settings.unchanged", path=rel))
    for n in status_notes:
        print(n)
    name_own_state()
    sys.exit(0)

os.makedirs(os.path.dirname(settings_path), exist_ok=True)
if existed:
    bak = settings_path + ".bak"
    n = 0
    while os.path.lexists(bak):
        n += 1
        bak = "%s.bak.%d" % (settings_path, n)
    shutil.copy2(settings_path, bak)
    print(s("install.backup", path=os.path.relpath(bak, project)))
with open(settings_path, "w") as f:
    json.dump(settings, f, indent=2)
    f.write("\n")
print(s("install.settings.updated" if existed else "install.settings.created", path=rel))
for a in added:
    print(s("install.settings.added", what=a))
for r in removed:
    print(r)
for n in status_notes:
    print(n)
name_own_state()
PY

written="$written.claude/settings.json
"

# The list of what was written: the harness version and each file with its hash. Only these files are the
# factory's to commit; anything else in .claude/ stays the human's. A retired file it took out, now or in an
# earlier run, stands there as removed, so that `bf sync` carries the removal to other machines.
list_tmp="$(tmp_file)"
trap 'rm -f "$list_tmp" "$role_tmp"' EXIT
printf '%s' "$written" | python3 -c "$role_settings_py"'
import hashlib, os
project, version, out, taken_out, harness = sys.argv[1:6]
written = sorted(set(sys.stdin.read().splitlines()))
entries = {}
try:
    with open(os.path.join(project, ".claude", ".bf-harness")) as f:
        before = [e["path"] for e in json.load(f)["files"] if e.get("removed") is True]
except (OSError, ValueError, KeyError, TypeError, AttributeError):
    before = []
for path in before + [rel[len(".claude/"):] for rel in taken_out.splitlines()]:
    if not os.path.lexists(os.path.join(project, ".claude", path)):
        entries[path] = {"path": path, "removed": True}
for rel in written:
    with open(os.path.join(project, rel), "rb") as f:
        digest = hashlib.sha256(f.read()).hexdigest()
    path = rel[len(".claude/"):]
    entries[path] = {"path": path, "sha256": digest}
    # What the harness shipped, so that the next install knows what the human set.
    if path.startswith("agents/"):
        entries[path]["shipped"] = values(read(os.path.join(harness, path)))
with open(out, "w") as f:
    json.dump({"version": version, "files": [entries[p] for p in sorted(entries)]}, f, indent=2)
    f.write("\n")
' "$project" "$harness_version" "$list_tmp" "$taken_out" "$here"
chmod 644 "$list_tmp"
install_file "$list_tmp" "$project/.claude/.bf-harness"
ignored="$(printf '%s.claude/.bf-harness\n' "$written" | git -C "$project" check-ignore --stdin 2>/dev/null | LC_ALL=C sort -u | wc -l | tr -d ' ' || true)"
# The old copies, of this run and of earlier ones, that `git add .claude` would take into a commit.
copies="$(git -C "$project" ls-files -z --others --exclude-standard -- .claude 2>/dev/null | tr '\0' '\n' | grep -cE '\.bak(\.[0-9]+)?$' || true)"

echo
if [ "$not_installed" -gt 0 ]; then
  sayerr install.warning.not_installed count="$not_installed"
fi
if [ "$ignored" -gt 0 ]; then
  sayerr install.warning.ignored count="$ignored"
fi
if [ "${copies:-0}" -gt 0 ]; then
  sayerr install.warning.copies count="$copies"
fi
if [ -n "$command_names" ]; then
  say install.commands names="$command_names"
fi
path_bf="$(command -v bf 2>/dev/null || true)"
if [ -n "$path_bf" ] && [ -x "$path_bf" ]; then
  say install.bf_found path="$path_bf"
  # The hooks run whatever `bf` is on the PATH, so that program is read the same way as the built one.
  if ! cmp -s "$path_bf" "$bin"; then
    read_seam "$path_bf"
    if [ "$seam" = "true" ]; then
      sayerr install.warning.path_bf_test_build path="$path_bf"
    elif [ "$seam" != "false" ]; then
      sayerr install.warning.path_bf_unreadable path="$path_bf" exit="$ver_rc"
    fi
  fi
else
  sayerr install.warning.no_bf path="$bin"
fi
# A program that was not built here can be of another version than this harness. It knows the hash of every file it
# ships, so it is asked. A folder that is no factory yet has no answer.
if [ -n "$engine" ]; then
  fits="$( (cd "$project" && "$bin" harness check --json 2>/dev/null </dev/null || true) | python3 -c '
import json, sys
try:
    print(json.load(sys.stdin).get("current"))
except (ValueError, AttributeError):
    print("None")
')"
  if [ "$fits" = "False" ]; then
    sayerr install.warning.engine_differs path="$bin"
  elif [ "$fits" != "True" ]; then
    say install.engine_not_compared
  fi
fi
if [ -d "$project/factory" ]; then
  say install.records_untouched
fi
if [ "$mode" = "workspace" ]; then
  say install.next
elif [ -f "$project/factory/config.toml" ]; then
  say install.next.project.set_up
else
  say install.next.project
fi
warn_open
if [ "$not_installed" -gt 0 ]; then
  exit 1
fi
