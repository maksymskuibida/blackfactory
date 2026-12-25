#!/usr/bin/env bash
# knowledge-check.sh OLD_REV NEW_REV
#
# Lists every file under the harness folder (and the extra roots below) that exists at OLD_REV and is gone at
# NEW_REV, and shows for each one how much of its distinctive text (headings, long bullet lines) still has a near
# match somewhere in the harness folder at NEW_REV. The verdict column is left blank for a person to fill in:
#   procedure | knowledge-kept-in:<file> | LOST
#
# Usage:
#   knowledge-check.sh [OLD_REV [NEW_REV]]     defaults: OLD_REV=the old harness's  NEW_REV=HEAD
#   NEW_DIR=/path/to/tree knowledge-check.sh   compare against a plain directory (a tree with the same layout as
#                                              the repository root) instead of a revision. A NEW_REV that is an
#                                              existing directory is taken the same way.
# Environment:
#   KC_ROOTS    space separated roots searched for removed files   (default: harness/claude views docs)
#   KC_TARGET   space separated roots where kept text is searched   (default: harness/claude)
#   KC_SHOW     all | miss   which distinctive lines the detail shows (default: all)
#   KC_MAX      distinctive lines per file                          (default: 60)
#   KC_MIN_PCT  share of the old line's words that must match; a new line more than twice as long
#               (plus six words) is not taken as a match                (default: 70)
#   KC_REPO     the repository to read (default: the current directory's repository)
#
# Prints at the end "PASS n / FAIL m": PASS counts removed files with full coverage, FAIL counts removed files
# whose coverage is below 100 percent. Exit 0 when FAIL is 0 (also when nothing was removed), 1 otherwise, 2 when
# the script could not run. A FAIL here is not a defect: it is a row for a person to settle with a verdict.
set -u -o pipefail

OLD_REV="${1:-0eabdb72}"
NEW_REV="${2:-HEAD}"
if [ -n "${NEW_DIR:-}" ]; then NEW_REV="$NEW_DIR"; fi
export KC_ROOTS="${KC_ROOTS:-harness/claude views docs}"
export KC_TARGET="${KC_TARGET:-harness/claude}"
export KC_SHOW="${KC_SHOW:-all}"
export KC_MAX="${KC_MAX:-60}"
export KC_MIN_PCT="${KC_MIN_PCT:-70}"
export KC_REPO="${KC_REPO:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"

SCRATCH="${VERIFY_SCRATCH:-${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run}"
mkdir -p "$SCRATCH" || { echo "cannot make $SCRATCH" >&2; exit 2; }
TRANSCRIPT="$SCRATCH/knowledge-check.transcript"

command -v python3 >/dev/null 2>&1 || { echo "python3 is needed" >&2; exit 2; }
git -C "$KC_REPO" rev-parse --verify --quiet "$OLD_REV^{commit}" >/dev/null || { echo "unknown OLD_REV: $OLD_REV" >&2; exit 2; }
if [ ! -d "$NEW_REV" ]; then
  git -C "$KC_REPO" rev-parse --verify --quiet "$NEW_REV^{commit}" >/dev/null || { echo "unknown NEW_REV: $NEW_REV" >&2; exit 2; }
fi

{
  echo "# knowledge-check $(date '+%Y-%m-%d %H:%M:%S')  old=$OLD_REV new=$NEW_REV roots=[$KC_ROOTS] target=[$KC_TARGET]"
} >>"$TRANSCRIPT"

OUT="$SCRATCH/knowledge-check.out"
python3 -I - "$OLD_REV" "$NEW_REV" >"$OUT" <<'PY'
import os, re, subprocess, sys

old_rev, new_rev = sys.argv[1], sys.argv[2]
repo = os.environ["KC_REPO"]
roots = os.environ["KC_ROOTS"].split()
target = os.environ["KC_TARGET"].split()
show = os.environ["KC_SHOW"]
max_lines = int(os.environ["KC_MAX"])
min_pct = float(os.environ["KC_MIN_PCT"]) / 100.0
new_is_dir = os.path.isdir(new_rev)


def git(*args, binary=False):
    r = subprocess.run(["git", "-C", repo] + list(args), capture_output=True)
    if r.returncode != 0:
        sys.stderr.write("git %s failed: %s\n" % (" ".join(args), r.stderr.decode("utf-8", "replace")))
        sys.exit(2)
    return r.stdout if binary else r.stdout.decode("utf-8", "replace")


def ls_rev(rev, paths):
    out = git("ls-tree", "-r", "--name-only", rev, "--", *paths)
    return [p for p in out.split("\n") if p]


def ls_dir(base, paths):
    found = []
    for p in paths:
        top = os.path.join(base, p)
        if os.path.isfile(top):
            found.append(p)
            continue
        for dp, _dn, fns in os.walk(top):
            for fn in fns:
                found.append(os.path.relpath(os.path.join(dp, fn), base))
    return sorted(found)


def read_rev(rev, path):
    return git("show", "%s:%s" % (rev, path), binary=True).decode("utf-8", "replace")


def read_new(path):
    if new_is_dir:
        with open(os.path.join(new_rev, path), "rb") as fh:
            return fh.read().decode("utf-8", "replace")
    return read_rev(new_rev, path)


old_files = ls_rev(old_rev, roots)
if new_is_dir:
    new_files = set(ls_dir(new_rev, roots))
else:
    new_files = set(ls_rev(new_rev, roots))

removed = [p for p in old_files if p not in new_files]

# Rename detection (revisions only): git diff says where a removed path went.
renamed = {}
if not new_is_dir and removed:
    out = git("diff", "--name-status", "-M30%", old_rev, new_rev, "--", *roots)
    for row in out.split("\n"):
        cols = row.split("\t")
        if len(cols) == 3 and cols[0].startswith("R"):
            renamed[cols[1]] = (cols[2], cols[0])

# The corpus: every text line under the target roots at the new side.
if new_is_dir:
    tfiles = ls_dir(new_rev, target)
else:
    tfiles = ls_rev(new_rev, target)

WORD = re.compile(r"[a-z0-9_]+")


def norm_words(text):
    text = text.lower()
    text = re.sub(r"[`*#>|]", " ", text)
    return WORD.findall(text)


corpus = []  # (frozenset words, path, line no)
for tf in tfiles:
    try:
        body = read_new(tf)
    except OSError:
        continue
    lines = body.split("\n")
    for i, ln in enumerate(lines):
        w = norm_words(ln)
        if w:
            corpus.append((frozenset(w), tf, i + 1))
    # two lines joined, so a re-wrapped sentence still matches
    for i in range(len(lines) - 1):
        w = norm_words(lines[i] + " " + lines[i + 1])
        if len(w) >= 6:
            corpus.append((frozenset(w), tf, i + 1))

index = {}
for n, (ws, _p, _l) in enumerate(corpus):
    for w in ws:
        index.setdefault(w, []).append(n)


def best_match(words):
    ws = frozenset(words)
    n = len(ws)
    if n == 0:
        return None
    need = -(-int(min_pct * 1000) * n // 1000)  # ceil(min_pct * n)
    need = max(need, 1)
    # pigeonhole: a match shares at least one of any (n - need + 1) words
    rare = sorted(ws, key=lambda w: len(index.get(w, ())))[: n - need + 1]
    cands = set()
    for w in rare:
        cands.update(index.get(w, ()))
    best = (0.0, None)
    for c in cands:
        cws, p, l = corpus[c]
        if len(cws) > 2 * n + 6:
            continue  # a much longer line matches by chance: it holds most common words
        r = len(ws & cws) / n
        if r > best[0]:
            best = (r, (p, l))
    return best


BULLET = re.compile(r"^\s*([-*+]|\d+[.)])\s+(.*)$")
HEAD = re.compile(r"^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$")


def analyse(path, text):
    lines = text.split("\n")
    nonempty = [l for l in lines if l.strip()]
    heads, distinct = [], []
    is_md = path.endswith(".md")
    in_fence = False
    prose = []
    for ln in lines:
        s = ln.strip()
        if s.startswith("```"):
            in_fence = not in_fence
            continue
        if not s:
            continue
        if is_md and not in_fence:
            m = HEAD.match(ln)
            if m:
                heads.append(m.group(2))
                if len(norm_words(m.group(2))) >= 2:
                    distinct.append(("H", s))
                continue
            m = BULLET.match(ln)
            if m and len(m.group(2)) > 40:
                distinct.append(("B", m.group(2).strip()))
                continue
            if s.startswith("description:") and len(s) > 40:
                distinct.append(("D", s))
                continue
            if len(s) > 60 and not s.startswith("|") and not s.startswith("---"):
                prose.append(("P", s))
        elif not is_md:
            if len(s) > 40:
                distinct.append(("L", s))
        else:
            if len(s) > 40:
                prose.append(("C", s))
    if is_md and len(distinct) < 15:
        distinct.extend(prose[: 15 - len(distinct) + 15])
    if len(distinct) > max_lines:
        step = len(distinct) / float(max_lines)
        distinct = [distinct[int(i * step)] for i in range(max_lines)]
    return len(lines) - (1 if lines and lines[-1] == "" else 0), heads, nonempty[:3], distinct


KNOW = (
    "skills/code-knowledge/", "skills/audit-legal/", "skills/audit-security/", "skills/threat-model/",
    "skills/verify-checks/", "skills/verify-uiux/", "skills/legal-design/", "skills/review-design/",
    "skills/judge-verdict/", "skills/fix-design/", "skills/review-unit/", "skills/design-uiux/",
)
MIXED = (
    "skills/design-", "skills/build-unit/", "skills/rule-proposal/", "skills/bf-commands/", "agents/",
    "ux/", "worker-rules.toml", "README.md",
)
PROC = ("skills/factory/", "commands/", "hooks/", "install.sh", "strings/", "adapter.toml", "panel/")


def hint(path):
    if any(("/" + k) in path for k in KNOW):
        return "strong-role knowledge: must survive"
    if any(("/" + k) in path or path.endswith(k) for k in MIXED):
        return "mixed: method and procedure"
    if any(("/" + k) in path or path.endswith(k) for k in PROC):
        return "likely procedure"
    if path.startswith("docs/") or path.startswith("views/"):
        return "docs/views row: check the notes"
    return "unclassified"


rows = []
for p in removed:
    text = read_rev(old_rev, p)
    n, heads, first3, distinct = analyse(p, text)
    results = []
    for kind, ln in distinct:
        words = norm_words(ln)
        if not words:
            continue
        r, where = best_match(words) or (0.0, None)
        results.append((kind, ln, r, where, r >= min_pct))
    total = len(results)
    ok = sum(1 for x in results if x[4])
    cov = 100.0 * ok / total if total else 100.0
    rows.append({"path": p, "lines": n, "heads": heads, "first3": first3, "res": results,
                 "ok": ok, "total": total, "cov": cov, "hint": hint(p),
                 "ren": renamed.get(p)})

rows.sort(key=lambda r: (r["cov"], r["path"]))

print("# Knowledge check")
print("old: %s   new: %s%s" % (old_rev, new_rev, " (directory)" if new_is_dir else ""))
print("roots searched for removed files: %s" % " ".join(roots))
print("kept text is searched in: %s (%d files, %d lines)" % (" ".join(target), len(tfiles), len(corpus)))
print("near match: at least %d percent of the words of the old line, lowercase, punctuation ignored" % int(min_pct * 100))
print("old files: %d   at new: %d   removed: %d" % (len(old_files), len(old_files) - len(removed), len(removed)))
print()
if not removed:
    print("REMOVED: 0 (no file under the roots exists at the old revision and not at the new one)")
else:
    print("| # | file | lines | covered | cov % | hint | renamed to | verdict |")
    print("|---|------|------:|--------:|------:|------|-----------|---------|")
    for i, r in enumerate(rows, 1):
        ren = "%s (%s)" % r["ren"] if r["ren"] else ""
        print("| %d | %s | %d | %d/%d | %.0f | %s | %s | |" % (
            i, r["path"], r["lines"], r["ok"], r["total"], r["cov"], r["hint"], ren))
    print()
    print("Verdict values: procedure | knowledge-kept-in:<file> | LOST")
    print()
    for i, r in enumerate(rows, 1):
        print("## %d. %s" % (i, r["path"]))
        print("lines: %d   coverage: %d/%d (%.0f%%)   hint: %s" % (r["lines"], r["ok"], r["total"], r["cov"], r["hint"]))
        if r["ren"]:
            print("git sees a rename to: %s (%s)" % r["ren"])
        print("headings: %s" % (" | ".join(r["heads"]) if r["heads"] else "(none)"))
        print("first lines:")
        for ln in r["first3"]:
            print("    " + ln[:160])
        shown = [x for x in r["res"] if show == "all" or not x[4]]
        print("distinctive lines (%s):" % ("all" if show == "all" else "misses only"))
        for kind, ln, ratio, where, ok in shown:
            tag = "ok  " if ok else "MISS"
            loc = "%s:%d" % where if (where and ok) else ("closest %s:%d" % where if where else "no candidate")
            print("  [%s] %3d%% %s %s  <- %s" % (tag, int(ratio * 100), kind, ln[:150], loc))
        print()

full = sum(1 for r in rows if r["cov"] >= 100.0)
print("PASS %d / FAIL %d" % (full, len(rows) - full))
PY
rc=$?
if [ "$rc" -ne 0 ]; then
  echo "knowledge-check: the analysis step failed (exit $rc)" >&2
  exit 2
fi
{ echo "# output (first 40 lines)"; head -40 "$OUT"; } >>"$TRANSCRIPT"
cat "$OUT"
echo
echo "(full output: $OUT; transcript: $TRANSCRIPT)"
# Non-zero when a removed file is not fully covered: the table says which, and the person fills the verdicts.
if grep -q '^PASS [0-9]* / FAIL 0$' "$OUT"; then exit 0; fi
exit 1
