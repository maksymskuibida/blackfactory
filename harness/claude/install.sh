#!/usr/bin/env bash
# Install the Black Factory Claude Code harness into a project folder or into a workspace.
# Usage: harness/claude/install.sh [--workspace] <dir>
#   <dir> is either a project (a git repository that holds the code) or a workspace
#   (a folder made with `bf init --workspace`, which holds only the factory).
#   Everything goes into <dir>/.claude. A code repository that a workspace points at is never touched:
#   pass the workspace, not the repository. With --workspace the script refuses a folder that is not one.
#
# Before it copies anything, the script builds the engine by the release's own build command and runs the
# built binary's `bf --version --json`. It installs only when that run exits with 0 and prints one object whose
# field `test_seam` is the boolean false (C-24, S-22). Two variables name the build for a test with a stand-in
# binary: BF_INSTALL_BUILD_COMMAND (default `cargo build --release --locked -p bf`, as CI builds the release, run in the repository's root) and
# BF_INSTALL_BIN (default `target/release/bf` of the repository). The script asks nothing.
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
if [ "${1:-}" = "--workspace" ]; then
  workspace_flag=1
  shift
fi
if [ $# -ne 1 ] || [ ! -d "$1" ]; then
  sayerr install.usage
  sayerr install.usage.detail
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

# A folder inside a workspace is a code repository, not the place for the factory's files.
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
         "$project/.claude/commands/factory" "$project/.claude/ux" "$project/.claude/ux/drivers" "$project/.claude/settings.json"; do
  if [ -L "$p" ]; then
    refuse_link "$p" install.refuse.link.folder
  fi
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
# binary is asked for its `--version --json` before anything is copied (C-24, TH-5). Neither refusal prints a
# value of a variable or a home.
release_cmd="$(say install.release_build_command)"
build_cmd="${BF_INSTALL_BUILD_COMMAND:-$release_cmd}"
bin="${BF_INSTALL_BIN:-$repo_root/target/release/bf}"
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

# read_seam <program>: run `<program> --version --json`; sets ver_rc and seam (true, false or bad). It reads
# only that run's exit code and the field `test_seam`, never the plain `--version`.
read_seam() {
  ver_rc=0
  local out
  out="$("$1" --version --json 2>/dev/null </dev/null)" || ver_rc=$?
  seam="bad"
  if [ "$ver_rc" -eq 0 ]; then
    seam="$(printf '%s' "$out" | python3 -c '
import sys, json
try:
    v = json.loads(sys.stdin.read())
except Exception:
    print("bad")
    sys.exit(0)
t = v.get("test_seam") if isinstance(v, dict) else None
print("true" if t is True else "false" if t is False else "bad")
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

changed=0
not_installed=0
command_names=""
note() { echo "  $1"; }

# install_file <source> <destination>: copy when missing or different; keep a .bak of a replaced file.
install_file() {
  local src="$1" dst="$2" rel="${2#$project/}"
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  mkdir -p "$(dirname "$dst")"
  if [ -f "$dst" ]; then
    if cmp -s "$src" "$dst"; then
      note "$(say install.row.unchanged path="$rel")"
      return
    fi
    if [ -L "$dst.bak" ]; then
      refuse_link "$dst.bak" install.refuse.link.bak
    fi
    if cp "$dst" "$dst.bak" && cp "$src" "$dst"; then
      note "$(say install.row.updated path="$rel")"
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
}

# remove_file <path>: take out a file the harness no longer ships, keeping a .bak copy of it as install_file does.
remove_file() {
  local dst="$1" rel="${1#$project/}"
  if [ -L "$dst" ]; then
    refuse_link "$dst" install.refuse.link.file
  fi
  [ -f "$dst" ] || return 0
  if [ -L "$dst.bak" ]; then
    refuse_link "$dst.bak" install.refuse.link.bak
  fi
  if cp "$dst" "$dst.bak" && rm -f "$dst"; then
    note "$(say install.row.removed path="$rel")"
    changed=1
  else
    sayerr install.row.not_installed path="$rel" why="$(say install.row.not_installed.remove)"
    not_installed=$((not_installed + 1))
  fi
}

# render_all <output folder> <relative path below harness/claude> <source> ... : write each source to its output file,
# in one python3 call, with the bullets of its "## Worker rules" section (or "## Worker rules of the conductor") taken
# from worker-rules.toml, the rows that name the file. A line of prose in that section is kept after the bullets.
# The output file of a source is named by the relative path with "/" turned into "__" (written into the output folder).
render_all() {
  local outdir="$1"
  shift
  [ $# -gt 0 ] || return 0
  python3 - "$here/worker-rules.toml" "$outdir" "$@" <<'PYR'
import sys, json, re
data = sys.argv[1]
outdir = sys.argv[2]
jobs = [sys.argv[i:i + 2] for i in range(3, len(sys.argv), 2)]
# worker-rules.toml has a fixed shape: [[rule]] tables of key = "string" and key = ["string", ...] (an array may span
# lines), plus # comment lines. Read it with the standard library only, so that Python 3.9 works.
def value(v):
    return json.loads(re.sub(r",\s*\]", "]", v))
rules, cur, pending = [], None, None
for raw in open(data).read().split("\n"):
    line = raw.strip()
    if pending is not None:
        pending[1] += " " + line
        if pending[1].count("[") == pending[1].count("]"):
            cur[pending[0]] = value(pending[1])
            pending = None
        continue
    if not line or line.startswith("#"):
        continue
    if line == "[[rule]]":
        cur = {}
        rules.append(cur)
        continue
    k, _, v = line.partition("=")
    k, v = k.strip(), v.strip()
    if cur is None or not k:
        sys.exit("worker-rules.toml: unexpected line: " + raw)
    if v.startswith("[") and v.count("[") != v.count("]"):
        pending = [k, v]
    else:
        cur[k] = value(v)
for rel, src in jobs:
    out = outdir + "/" + rel.replace("/", "__")
    bullets = ["- " + r["text"] for r in rules if rel in r["files"]]
    lines = open(src).read().split("\n")
    res, i = [], 0
    while i < len(lines):
        line = lines[i]
        res.append(line)
        i += 1
        if line in ("## Worker rules", "## Worker rules of the conductor"):
            j = i
            while j < len(lines) and not lines[j].startswith("## "):
                j += 1
            prose = [l for l in lines[i:j] if l.strip() and not l.startswith("- ")]
            res.append("")
            res.extend(bullets)
            if prose:
                res.append("")
                res.extend(prose)
            res.append("")
            i = j
    text = "\n".join(res)
    if not text.endswith("\n"):
        text += "\n"
    text = text.replace("\n\n\n", "\n\n")
    open(out, "w").write(text)
PYR
}

rendered="$(mktemp -d)"
trap 'rm -rf "$rendered"' EXIT

# Render every file that carries worker rules (the skill and the role files) in one python3 call.
render_args=()
[ -f "$here/skills/factory/SKILL.md" ] && render_args+=("skills/factory/SKILL.md" "$here/skills/factory/SKILL.md")
for a in "$here"/agents/*.md; do
  [ -f "$a" ] || break
  render_args+=("agents/$(basename "$a")" "$a")
done
render_all "$rendered" ${render_args[@]+"${render_args[@]}"}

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
  install_file "$rendered/agents__$(basename "$a")" "$project/.claude/agents/$(basename "$a")"
done
# The 13 role files of the harness before the four: each one the project holds is taken out, with a .bak copy kept.
# reviewer.md and verifier.md are among the four and were replaced above. Any other agent file of the project stays.
for old_agent in builder design-reviewer designer fix-designer knowledge-writer lawyer legal-auditor repair-judge \
                 rule-proposer security-auditor security-expert uiux-designer uiux-verifier; do
  remove_file "$project/.claude/agents/$old_agent.md"
done
# A role file the project holds that the harness no longer has (for example one that was renamed) is named and left.
if [ -d "$project/.claude/agents" ]; then
  for g in "$project"/.claude/agents/*.md; do
    [ -f "$g" ] || continue
    if ! grep -qxF -- "$(basename "$g")" <<<"$agent_names"; then
      note "$(say install.row.left path=".claude/agents/$(basename "$g")" why="$(say install.row.left.agent)")"
    fi
  done
fi
say install.roles.count count="$agent_count"

# Group two: every skill folder of the harness with every file in it (the conductor's skill and the reference files
# beside it, the scripts/ folders and the rest), the chat strings the conductor's skill reads, and the page template
# it renders pages with. The conductor's folder comes first, and its SKILL.md is the rendered one.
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
    if [ "$s" = "factory/SKILL.md" ]; then
      install_file "$rendered/skills__factory__SKILL.md" "$project/.claude/skills/$s"
    else
      install_file "$here/skills/$s" "$project/.claude/skills/$s"
    fi
  done <<EOF_SKILLS
$skill_files
EOF_SKILLS
fi
if [ -f "$here/strings/chat.toml" ]; then
  install_file "$here/strings/chat.toml" "$project/.claude/skills/factory/chat.toml"
fi

# The page template is the joined page that views/dev/build.py writes from the shell and the parts, never the
# shell or a part.
tpl="$repo_root/views/templates/page.html"
if [ ! -f "$tpl" ]; then tpl=""; fi
if [ -n "$tpl" ]; then
  install_file "$tpl" "$project/.claude/skills/factory/page.html"
else
  sayerr install.warning.no_template
fi

# The commands of the human-absent flag (R-72), in both forms: the file in a `factory` folder of the commands, and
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

# The hook scripts the settings fragment wires (the Stop hook that asks for a stale unit map).
for h in "$here"/hooks/*.sh; do
  [ -f "$h" ] || break
  install_file "$h" "$project/.claude/hooks/$(basename "$h")"
done

# The UI/UX contracts, checklist and driver guides the UI/UX roles read: every file of ux/, kept at .claude/ux/.
ux_src="$here/ux"
ux_dst="$project/.claude/ux"
if [ -d "$ux_src" ]; then
  ux_files="$(cd "$ux_src" && find . -type f | sed 's|^\./||' | LC_ALL=C sort)"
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
      case "$g" in *.bak) continue ;; esac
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
  panel_files="$(cd "$panel_src" && find . -type f -not -path './tests/*' -not -path './fixtures/*' | sed 's|^\./||' | LC_ALL=C sort)"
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
      case "$g" in *.bak) continue ;; esac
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

# The engine's state folder: $BF_STATE_HOME, else $XDG_STATE_HOME/blackfactory, else ~/.local/state/blackfactory.
home = os.path.expanduser("~")
state = os.environ.get("BF_STATE_HOME")
if not state:
    xdg = os.environ.get("XDG_STATE_HOME")
    state = os.path.join(xdg, "blackfactory") if xdg else os.path.join(home, ".local", "state", "blackfactory")
state = os.path.abspath(state)
if state == home or state == "/":
    err("install.refuse.state_folder", path=state)
    sys.exit(2)
if state.startswith(home + os.sep):
    pat = "~/" + os.path.relpath(state, home) + "/**"
else:
    pat = "//" + state.lstrip("/") + "/**"
wanted_deny = list(frag.get("permissions", {}).get("deny", []))
for tool in ("Read", "Edit"):
    rule = "%s(%s)" % (tool, pat)
    if rule not in wanted_deny:
        wanted_deny.append(rule)

# The tool hook's matcher is `*`, so every tool the project's policy names (absent.deny_tools, guard.command_tools,
# guard.input_tools) reaches the guard and no name is added to the matcher here (C-42, R-74).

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

# Permission deny rules: add the missing ones, keep everything else.
perms = settings.setdefault("permissions", {})
if not isinstance(perms, dict):
    err("install.refuse.not_object.permissions", path=rel)
    sys.exit(2)
deny = perms.setdefault("deny", [])
if not isinstance(deny, list):
    err("install.refuse.not_list.deny", path=rel)
    sys.exit(2)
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

# The status line: set only when the project has none; an existing one is kept and named (R-47).
status_notes = []
want_status = frag.get("statusLine")
if want_status:
    cmd = want_status.get("command", "")
    if settings.get("statusLine"):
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
                    c["matcher"] = entry["matcher"]
                    added.append(s("install.added.matcher", event=event, hooks=", ".join(want), matcher=entry["matcher"]))
                for h in c.get("hooks", []):
                    for w in entry.get("hooks", []):
                        if key(h.get("command")) == key(w.get("command")) and h.get("command") != w.get("command"):
                            h["command"] = w["command"]
                            added.append(s("install.added.command", event=event, command=w["command"]))
            continue
        current.append(entry)
        added.append(s("install.added.hook", event=event, hooks=", ".join(want)))

if not added:
    print(s("install.settings.unchanged", path=rel))
    for n in status_notes:
        print(n)
    sys.exit(0)

os.makedirs(os.path.dirname(settings_path), exist_ok=True)
if existed:
    bak = settings_path + ".bak"
    n = 0
    while os.path.exists(bak):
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
for n in status_notes:
    print(n)
PY

echo
if [ "$not_installed" -gt 0 ]; then
  sayerr install.warning.not_installed count="$not_installed"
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
if [ -d "$project/factory" ]; then
  say install.records_untouched
fi
if [ "$mode" = "workspace" ]; then
  say install.next
else
  say install.next.project
fi
if [ "$not_installed" -gt 0 ]; then
  exit 1
fi
