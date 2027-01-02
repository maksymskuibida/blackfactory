#!/usr/bin/env bash
# Install the Black Factory Claude Code harness into a project folder or into a workspace.
# Usage: harness/claude/install.sh [--workspace] [--engine <bf>] <dir>
#        harness/claude/install.sh --update [--while-open] [--workspace] [--engine <bf>] <dir>
#        --keep <file> and --replace <file>, each once for a file, go with both.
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
# With --engine <bf> it builds nothing and takes that program, which is read the same way. At the end the script compares its
# own files with those that the program ships, and warns when they are of another version.
#
# It writes over a file only when that file is word for word the text of a release, which released.py judges. It leaves a
# file that somebody changed by hand, shows the difference and says what to ask. The same holds for the factory's entries in
# settings.json: one that somebody changed or took out stays so. The human's answer goes in with --replace, which keeps a
# .bak copy, or with --keep. Before it changes settings.json it keeps a .bak copy, unless git holds that very text.
# A file that is kept is asked about again only when a release ships another text of it.
#
# --update is what a session runs by itself. It changes nothing when a verification or a final gate is open, unless the
# human's yes goes in with --while-open, or when this folder is not the harness of the engine.
#
# What it writes names no path of this machine, so that it can be committed and used on any other. Last it writes
# .claude/.bf-harness: the harness version and each file it wrote with its SHA-256, paths below .claude/.
# `bf sync` carries the files of that list, but not one that git ignores: the script says when git ignores some.
#
# Every line it prints is a key of strings/install.toml, which it reads. Claude Code marks the commands of its sessions. Anyone
# else who runs the script is a person: a key with `.person` at its end is then read in place of the one without, and
# what is meant for a session alone is not printed.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$here/../.." && pwd)"
STR="$here/strings/install.toml"
for_person=1
if [ -n "${CLAUDECODE:-}${CLAUDE_CODE_SESSION_ID:-}" ]; then
  for_person=""
fi
export BF_INSTALL_FOR_PERSON="$for_person"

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
  local of_person="${var}_person"
  if [ -n "$for_person" ] && [ -n "${!of_person+x}" ]; then
    var="$of_person"
  fi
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
update=0
while_open=0
# The answers of the human about files that were changed by hand, one path below .claude/ on a line.
keep=""
replace=""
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
    --update)
      update=1
      shift
      ;;
    --while-open)
      while_open=1
      shift
      ;;
    --keep | --replace)
      if [ $# -lt 2 ]; then break; fi
      answer="${2#./}"
      answer="${answer#.claude/}
"
      if [ "$1" = "--keep" ]; then keep="$keep$answer"; else replace="$replace$answer"; fi
      shift 2
      ;;
    *) break ;;
  esac
done
if [ $# -ne 1 ] || [ ! -d "$1" ] || { [ "$update" = 0 ] && [ "$while_open" = 1 ]; }; then
  sayerr install.usage
  sayerr install.usage.update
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
         "$project/.claude/hooks" "$project/.claude/agents" "$project/.claude/commands" \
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
if [ -z "$engine" ]; then
  say install.building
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
# The last line is `read`. It is missing when a log could not be read whole, so that nobody takes that for nothing open.
new_line="
"
open_work() {
  python3 - "$1" "$bin" <<'PYW'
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
whole = True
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
                    whole = whole and not line.strip()
                    continue
                if kind == "gate.opened" and e.get("gate_kind") == "final":
                    gate = e.get("gate")
                elif kind == "verify.started":
                    started = e.get("n")
                elif kind in ("verify.recorded", "verify.abandoned"):
                    closed.add(e.get("n"))
    except FileNotFoundError:
        continue
    except OSError:
        whole = False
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
if whole:
    print("read")
PYW
}
# git answers for several paths as soon as it ignores one of them, so each is asked for alone.
ignored() { git -C "$project" check-ignore -q "$1" 2>/dev/null; }
open_found=""
if [ "$mode" = "project" ] && ! { ignored .claude/settings.json && ignored .claude/skills/factory/SKILL.md && ignored .claude/agents/verifier.md; }; then
  open_found="$(open_work "$project" | grep -v '^read$' || true)"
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
if [ "$update" = 0 ]; then
  warn_open
fi

# With --update nothing is written with a harness that is not the one of the engine: the same files with the same texts, no
# more and no fewer, and the same lists of what a release shipped and of what is retired.
built_in="$( (cd "$project" && "$bin" harness check --json --files 2>/dev/null </dev/null) || true)"
if [ "$update" = 1 ]; then
  fits="$(python3 -B "$here/released.py" --fits <<<"$built_in")" || fits="no_answer"
  if [ "$fits" != "yes" ]; then
    sayerr "install.refuse.update.$fits"
    sayerr "install.refuse.update.$fits.step1"
    sayerr install.refuse.again
    exit 2
  fi
  # A session asks in every kind of folder: the instructions change under the work, also where .claude/ is in no content.
  # The records of a linked worktree are the main checkout's.
  if [ "$while_open" = 0 ]; then
    records="$project"
    main="$(main_checkout)"
    if [ -n "$main" ] && [ -d "$main/factory" ]; then
      records="$main"
    fi
    if ! open_found="$(open_work "$records")" || [ "${open_found##*"$new_line"}" != "read" ]; then
      sayerr install.refuse.update.open_unknown
      sayerr install.refuse.update.open_unknown.step1
      exit 2
    fi
    open_found="$(sed '$d' <<<"$open_found")"
    if [ -n "$open_found" ]; then
      while read -r what name intent; do
        sayerr "install.refuse.update.open_$what" name="$name" intent="$intent"
      done <<EOF_STOPS
$open_found
EOF_STOPS
      sayerr install.refuse.update.open.step1
      exit 2
    fi
  fi
fi

# Whose each installed file is that differs from the shipped one, as released.py says: the lines of `judged`.
judged="$(python3 -B "$here/released.py" --judge "$project/.claude" <<<"$built_in")"
of_release="$(sed -n 's/^release [^ ]* //p' <<<"$judged")"
by_hand="$(sed -nE 's/^(hand|gone) [^ ]* //p' <<<"$judged")"
kept_before="$(sed -n 's/^kept [^ ]* //p' <<<"$judged")"
# An answer has to name a file of the harness.
harness_paths=""
if [ -n "$keep$replace" ]; then
  harness_paths="$(python3 -B "$here/released.py" --paths)"
fi
while IFS= read -r name; do
  if [ -n "$name" ] && grep -qxF -- "$name" <<<"$keep" && grep -qxF -- "$name" <<<"$replace"; then
    sayerr install.refuse.two_answers path="$name"
    sayerr install.refuse.two_answers.step1
    sayerr install.refuse.again
    exit 2
  fi
  if [ -n "$name" ] && [ "$name" != "settings.json" ] && ! grep -qxF -- "$name" <<<"$harness_paths"; then
    sayerr install.refuse.no_such_file path="$name"
    sayerr install.refuse.no_such_file.step1
    sayerr install.refuse.again
    exit 2
  fi
done <<EOF_ANSWERS
$keep$replace
EOF_ANSWERS
# is_in <path below .claude/> <list>
is_in() { grep -qxF -- "$1" <<<"$2"; }

# The files of the old panel that are not as the factory wrote them. A link or a named pipe among them is never taken out, so an
# answer to replace one is refused here, before anything is written: a refusal later would leave half a panel.
panel_changed="$(sed -n 's/^panel - //p' <<<"$judged")"
while IFS= read -r name; do
  if [ -n "$name" ] && [ -L "$project/.claude/$name" ] && is_in "$name" "$replace"; then
    refuse_link "$project/.claude/$name" install.refuse.link.file
  fi
  if [ -n "$name" ] && [ ! -f "$project/.claude/$name" ] && is_in "$name" "$replace"; then
    sayerr install.refuse.no_file path="$project/.claude/$name"
    sayerr install.refuse.no_file.step1
    sayerr install.refuse.again
    exit 2
  fi
done <<EOF_PANEL_LINKS
$panel_changed
EOF_PANEL_LINKS

changed=0
not_installed=0
# The files that were left for the human, and those that they keep, each as a path below .claude/.
left=""
kept_now=""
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
    if [ ! -L "$bak" ] && [ -f "$bak" ] && cmp -s "$1" "$bak"; then
      kept_as="${bak#$project/}"
      return 0
    fi
    n=$((n + 1))
    bak="$1.bak.$n"
  done
  kept_as="${bak#$project/}"
  cp "$1" "$bak"
}

# stays <source> <destination>: whether the installer leaves the installed file as it is, because somebody changed it by hand.
# It says so, and shows the difference while nobody has decided.
stays() {
  local rel="${2#$project/}"
  local name="${rel#.claude/}"
  if is_in "$name" "$replace"; then
    return 1
  fi
  if is_in "$name" "$kept_before" || { is_in "$name" "$keep" && is_in "$name" "$by_hand"; }; then
    note "$(say install.row.left path="$rel" why="$(say install.row.left.kept)")"
    kept_now="$kept_now$name
"
    return 0
  fi
  is_in "$name" "$by_hand" || return 1
  note "$(say install.row.left path="$rel" why="$(say install.row.left.by_hand)")"
  left="$left$name
"
  if [ ! -e "$2" ]; then
    say install.difference.gone path="$rel"
  elif [ -n "$1" ]; then
    say install.difference path="$rel"
    diff -u -L "$rel" -L "$(say install.difference.shipped)" "$2" "$1" | sed 's/^/    /' || true
  fi
  return 0
}

# is_a_releases <path below .claude/>: whether the file is replaced with no copy, because a release has its text.
is_a_releases() {
  [ "$1" = ".bf-harness" ] || is_in "$1" "$of_release"
}

# install_file <source> <destination>: copy when missing or different; keep a copy of a replaced file.
install_file() {
  local src="$1" dst="$2" rel="${2#$project/}"
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  # A copy into a named pipe would wait for a reader.
  if [ -e "$dst" ] && [ ! -f "$dst" ]; then
    sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.no_file)"
    not_installed=$((not_installed + 1))
    return
  fi
  if [ -f "$dst" ]; then
    if cmp -s "$src" "$dst"; then
      note "$(say install.row.unchanged path="$rel")"
      written="$written$rel
"
      return
    fi
    if [ "$rel" != ".claude/.bf-harness" ] && stays "$src" "$dst"; then
      return
    fi
    if is_a_releases "${rel#.claude/}" && cp "$src" "$dst"; then
      note "$(say install.row.updated.release path="$rel")"
    elif ! is_a_releases "${rel#.claude/}" && keep_copy "$dst" && cp "$src" "$dst"; then
      note "$(say install.row.updated path="$rel" copy="$kept_as")"
    else
      sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.copy)"
      not_installed=$((not_installed + 1))
      return
    fi
  else
    if stays "$src" "$dst"; then
      return
    fi
    if mkdir -p "$(dirname "$dst")" && cp "$src" "$dst"; then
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
  # Nothing is taken out through a linked folder: it can lie outside the project.
  local up="${dst%/*}"
  while [ "$up" != "$project" ] && [ "$up" != "/" ]; do
    if [ -L "$up" ]; then
      refuse_link "$up" install.refuse.link.folder
    fi
    up="${up%/*}"
  done
  if stays "" "$dst"; then
    return 0
  fi
  if is_a_releases "${rel#.claude/}" && rm -f "$dst"; then
    note "$(say install.row.removed.release path="$rel")"
    changed=1
    taken_out="$taken_out$rel
"
  elif [ -f "$dst" ] && keep_copy "$dst" && rm -f "$dst"; then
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
# when its content is one the factory shipped. One that only the list of an earlier install names was changed by hand and is
# asked about. Any other file there is the project's own: it is named and left. So is every other file of the project.
retired_found="$(sed -nE -e 's/^(release|hand) - /take /p' -e 's/^own - /own /p' <<<"$judged")"
own_named=""
# The panel is a plugin now, and its old copy here would win over the installed plugin. It goes as a whole or not at all: when
# somebody changed or added a file in it, and the human did not say to replace that one, all of it stays.
panel_rel="skills/factory-panel"
panel_stays=""
while IFS= read -r name; do
  [ -n "$name" ] || continue
  if is_in "$name" "$replace"; then
    retired_found="$retired_found
take $name"
  else
    panel_stays="${panel_stays:-$name}"
  fi
done <<EOF_PANEL
$panel_changed
EOF_PANEL
if [ -n "$panel_stays" ]; then
  note "$(say install.row.left.panel path=".claude/$panel_rel" file=".claude/$panel_stays")"
  retired_found="$(grep -v "^[a-z]* $panel_rel/" <<<"$retired_found" || true)"
fi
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
# A folder of the old panel goes with the last file that was taken out of it. Any other empty folder is not the factory's.
while IFS= read -r old_file; do
  case "$old_file" in
    ".claude/$panel_rel/"*)
      d="${old_file%/*}"
      while [ "$d" != ".claude/${panel_rel%/*}" ] && rmdir "$project/$d" 2>/dev/null; do
        d="${d%/*}"
      done
      ;;
  esac
done <<EOF_PANEL_FOLDERS
$taken_out
EOF_PANEL_FOLDERS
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
# the file beside the other commands. The names are the ones the adapter lists in `absent_commands`.
say install.commands.heading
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

# Group three: merge the hook and permission fragment into settings.json without removing anything.
say install.settings.heading
settings_answer="ask"
if is_in settings.json "$replace"; then
  settings_answer="replace"
elif is_in settings.json "$keep"; then
  settings_answer="keep"
fi
settings_tmp="$(tmp_file)"
trap 'rm -f "$settings_tmp" "$role_tmp"' EXIT
python3 - "$here/settings.fragment.json" "$project/.claude/settings.json" "$project" "$STR" \
  "$here/released-settings.json" "$harness_version" "$settings_answer" "$settings_tmp" <<'PY'
import json, os, shutil, subprocess, sys

frag_path, settings_path, project, strings_path, released_path, version, answer, verdict_path = sys.argv[1:9]
rel = os.path.relpath(settings_path, project)

texts = {}
for raw in open(strings_path).read().split("\n"):
    line = raw.strip()
    if line and not line.startswith("#"):
        k, _, v = line.partition("=")
        texts[json.loads(k.strip())] = json.loads(v.strip())

def s(key, **kw):
    text = texts.get(key)
    if os.environ.get("BF_INSTALL_FOR_PERSON"):
        text = texts.get(key + ".person", text)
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
    # An editor may have put a byte order mark before the text.
    with open(settings_path, encoding="utf-8-sig") as f:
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
# What somebody changed or took out by hand of the factory's own entries. It stays, unless the answer is to replace it.
by_hand = []

# The settings that each release shipped, and the ones the last install here put in, by the version on its list.
try:
    with open(released_path) as f:
        releases = json.load(f)
except (OSError, ValueError):
    releases = []
try:
    with open(os.path.join(project, ".claude", ".bf-harness")) as f:
        last = json.load(f)
    entry = next((e for e in last["files"] if e.get("path") == "settings.json"), {})
except (OSError, ValueError, KeyError, TypeError, AttributeError):
    last, entry = {}, {}
# What the human decided to keep so, each as a list of words that names the entry and the value it has. The engine reads
# the same lists. Whatever is not among them is asked about.
decided = entry.get("kept_entries")
decided = decided if isinstance(decided, list) else []
kept = []
before = next((r["settings"] for r in releases if last.get("version") in r["versions"]), None)
if before is None and last.get("version") == version:
    before = frag
before = before or {}

def is_kept(name, line):
    if answer != "keep" and name not in decided:
        return False
    kept.append((name, line))
    return True

def taken_out(what, was_there, *name):
    """Whether the last install put this in and somebody took it out since."""
    name = list(name)
    if answer == "replace" or not was_there and name not in decided:
        return False
    if is_kept(name, s("install.settings.taken_out", what=what)):
        return True
    by_hand.append(s("install.settings.taken_out", what=what))
    return True

def changed(what, have, want, shipped_ones, *name):
    """Whether what stands there is of no release, so that it stays."""
    if answer == "replace" or have in shipped_ones:
        return False
    if is_kept(list(name) + [str(have or "")], s("install.settings.changed", what=what, have=have, want=want)):
        return True
    by_hand.append(s("install.settings.changed", what=what, have=have, want=want))
    return True

def hooks_of(settings, event):
    for group in settings.get("hooks", {}).get(event, []):
        for h in group.get("hooks", []):
            yield group.get("matcher"), h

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
    was_there = rule in before.get("permissions", {}).get("deny", [])
    if rule not in deny and not taken_out(s("install.added.deny_rule", rule=rule), was_there, "deny", rule):
        deny.append(rule)
        added.append(s("install.added.deny_rule", rule=rule))

# Permission allow rules for routine factory commands: add the missing ones, keep everything else.
allow = perms.setdefault("allow", [])
if not isinstance(allow, list):
    err("install.refuse.not_list.allow", path=rel)
    sys.exit(2)
for rule in frag.get("permissions", {}).get("allow", []):
    was_there = rule in before.get("permissions", {}).get("allow", [])
    if rule not in allow and not taken_out(s("install.added.allow_rule", rule=rule), was_there, "allow", rule):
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
    elif not taken_out(s("install.added.status_line", command=cmd), before.get("statusLine"), "statusLine"):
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

def shipped_of(event, command, field):
    """Every value that this version or an earlier release gave the field of a hook."""
    all_of = [frag] + [r["settings"] for r in releases]
    pairs = [(m, h) for one in all_of for m, h in hooks_of(one, event) if key(h.get("command")) == key(command)]
    return [m if field == "matcher" else h.get(field) for m, h in pairs]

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
                names = event + ": " + ", ".join(want)
                if "matcher" in entry and c.get("matcher") != entry["matcher"] and not changed(
                        names, c.get("matcher"), entry["matcher"], shipped_of(event, want[0], "matcher"), "matcher", event, want[0]):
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
                        if key(h.get("command")) == key(w.get("command")) and h.get("command") != w.get("command") and not changed(
                                event, h.get("command"), w["command"], shipped_of(event, w["command"], "command"), "command", event, w["command"]):
                            h["command"] = w["command"]
                            added.append(s("install.added.command", event=event, command=w["command"]))
                        # A limit shorter than the hook needs cuts it off. A longer one is the person's choice.
                        limit, have = w.get("timeout"), h.get("timeout")
                        if key(h.get("command")) == key(w.get("command")) and limit and have is not None and have < limit and not changed(
                                event + ": " + w["command"], have, limit, shipped_of(event, w["command"], "timeout"), "timeout", event, w["command"]):
                            h["timeout"] = limit
                            added.append(s("install.added.timeout", event=event, command=w["command"], limit=limit))
            continue
        was_there = any(key(h.get("command")) in wkeys for _, h in hooks_of(before, event))
        if taken_out(s("install.added.hook", event=event, hooks=", ".join(want)), was_there, "hook", event, want[0]):
            continue
        current.append(entry)
        added.append(s("install.added.hook", event=event, hooks=", ".join(want)))

for event in [e for e in hooks if not hooks[e]]:
    if event in frag.get("hooks", {}):
        del hooks[event]

for text, lines in [("install.settings.by_hand", by_hand), ("install.settings.by_hand.kept", [line for _, line in kept])]:
    if lines:
        print(s(text, path=rel))
        for line in lines:
            print(line)
# For the list of the install: whether something is to be asked, and what is kept.
with open(verdict_path, "w") as f:
    f.write("left\n" if by_hand else "\n")
    json.dump([name for name, _ in kept], f)

def name_own_state():
    if own_state_rules:
        print(s("install.state_folder.own", rules=", ".join(own_state_rules)))

if not added and not removed:
    print(s("install.settings.unchanged", path=rel))
    for n in status_notes:
        print(n)
    name_own_state()
    sys.exit(0)

def commit_with_it():
    """The commit that holds the file as it stands here, when git tracks it and nothing in it waits for a commit."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    def git(*args):
        o = subprocess.run(["git", "-C", project, *args], env=env, stdin=subprocess.DEVNULL, capture_output=True)
        return o.stdout if o.returncode == 0 else None
    try:
        commit = git("rev-parse", "--short=12", "--verify", "-q", "HEAD")
        if commit is None or git("ls-files", "--error-unmatch", "--", rel) is None:
            return None
        commit = commit.decode().strip()
        with open(settings_path, "rb") as f:
            return commit if git("cat-file", "blob", commit + ":./" + rel) == f.read() else None
    except OSError:
        return None

os.makedirs(os.path.dirname(settings_path), exist_ok=True)
held = commit_with_it() if existed else None
if held:
    # A copy would be one more file of the project, and git gives the text back.
    print(s("install.backup.in_git", path=rel, commit=held))
elif existed:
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
if [ "$(head -n 1 "$settings_tmp")" = "left" ]; then
  left="${left}settings.json
"
fi
settings_kept="$(tail -n 1 "$settings_tmp")"

# The list of what was written: the harness version and each file with its hash. Only these files are the
# factory's to commit; anything else in .claude/ stays the human's. A retired file it took out, now or in an
# earlier run, stands there as removed, so that `bf sync` carries the removal to other machines.
list_tmp="$(tmp_file)"
trap 'rm -f "$list_tmp" "$settings_tmp" "$role_tmp"' EXIT
printf '%s' "$written" | python3 -c "$role_settings_py"'
import hashlib, os
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[5])
import released
project, version, out, taken_out, harness, left, kept, shipped, settings_kept = sys.argv[1:10]
written = sorted(set(sys.stdin.read().splitlines()))
entries = {}
try:
    with open(os.path.join(project, ".claude", ".bf-harness")) as f:
        old = json.load(f)["files"]
    before = [e["path"] for e in old if e.get("removed") is True]
    # What the update left for the human stands there as it stood.
    entries = {e["path"]: e for e in old if e["path"] in left.splitlines()}
except (OSError, ValueError, KeyError, TypeError, AttributeError):
    before = []
for path in before + [rel[len(".claude/"):] for rel in taken_out.splitlines()]:
    if not os.path.lexists(os.path.join(project, ".claude", path)):
        entries[path] = {"path": path, "removed": True}
for rel in written:
    # Settings that somebody deleted and that stay so are no file.
    if not os.path.exists(os.path.join(project, rel)):
        continue
    with open(os.path.join(project, rel), "rb") as f:
        digest = hashlib.sha256(f.read()).hexdigest()
    path = rel[len(".claude/"):]
    entries[path] = {"path": path, "sha256": digest}
    # What the harness shipped, so that the next install knows what the human set.
    if path.startswith("agents/"):
        entries[path]["shipped"] = values(read(os.path.join(harness, path)))
# The entries of the settings that the human keeps as they are, also when the file is gone.
if json.loads(settings_kept):
    entries.setdefault("settings.json", {"path": "settings.json", "sha256": ""})
if "settings.json" in entries:
    entries["settings.json"].pop("kept_entries", None)
    if json.loads(settings_kept):
        entries["settings.json"]["kept_entries"] = json.loads(settings_kept)
# A file that the human keeps: its hash, and the one of the shipped file that it stands in place of.
# One that the harness no longer has leaves the list, and is then the human'"'"'s own.
there = {path: digest for _, digest, path in (line.split(" ", 2) for line in shipped.splitlines())}
for path in kept.splitlines():
    if there.get(path, "-") != "-":
        try:
            with open(os.path.join(project, ".claude", path), "rb") as f:
                data = f.read()
        except FileNotFoundError:
            data = None
        # The model and the effort of an agent file are no part of what was decided.
        text = "" if data is None else released.compared(path, data)
        digest = "" if data is None else hashlib.sha256(data).hexdigest()
        entries[path] = {"path": path, "sha256": digest, "kept": there[path], "kept_text": text}
with open(out, "w") as f:
    json.dump({"version": version, "files": [entries[p] for p in sorted(entries)]}, f, indent=2)
    f.write("\n")
' "$project" "$harness_version" "$list_tmp" "$taken_out" "$here" "$left" "$kept_now" "$judged" "$settings_kept"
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
# A program that was not built here can be of another version than this harness. It said above which files it ships, also in
# a folder that is no factory yet. An engine from before that answer cannot say it.
if [ -n "$engine" ] && [ "$update" = 0 ]; then
  fits="$(python3 -B "$here/released.py" --same <<<"$built_in")" || fits="no_answer"
  if [ "$fits" = "other_version" ]; then
    sayerr install.warning.engine_differs path="$bin"
  elif [ "$fits" != "yes" ]; then
    say install.engine_not_compared
  fi
fi
if [ -d "$project/factory" ]; then
  say install.records_untouched
fi
# The repository that the plugin comes from, as its manifest names it.
panel_repo="$(python3 -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    print("/".join(json.load(f)["repository"].split("/")[-2:]))
' "$here/panel/.claude-plugin/plugin.json" 2>/dev/null || true)"
if [ -n "$panel_repo" ]; then
  say install.panel repo="$panel_repo"
fi
if [ "$update" = 0 ] && [ -z "$for_person" ]; then
  say install.next.session
fi
if [ "$update" = 1 ]; then
  say install.update.done folder="$project" version="$harness_version"
elif [ "$mode" = "workspace" ]; then
  say install.next
elif [ -f "$project/factory/config.toml" ]; then
  say install.next.project.set_up
else
  say install.next.project
fi
if [ -n "$left" ]; then
  say install.left files="$(printf '%s' "$left" | sed 's|^|.claude/|' | paste -sd ',' - | sed 's/,/, /g')"
fi
if [ -n "$panel_stays" ]; then
  panel_left="$(while IFS= read -r name; do is_in "$name" "$replace" || echo ".claude/$name"; done <<<"$panel_changed" | paste -sd ',' - | sed 's/,/, /g')"
  say install.left.panel path=".claude/$panel_rel" files="$panel_left"
fi
warn_open
if [ "$not_installed" -gt 0 ]; then
  exit 1
fi
