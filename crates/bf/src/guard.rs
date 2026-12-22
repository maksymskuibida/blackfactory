//! `bf guard`: the per-tool-call hook.
//!
//! It reads the tool call from stdin and the project's guard table, `.bf/guard.json`, and, to check the
//! table's signature, the key in the project's state folder. It starts no process and calls no git.
//! Paths are resolved against the disk: each symbolic link is read and followed, one whose target does
//! not exist included, and the part that exists is then put in its canonical form.
//!
//! The guard stops mistakes, drift and casual cheating and makes deliberate cheating visible. It cannot
//! stop an agent that has an unrestricted shell under the same account: see "What the engine does not
//! stop" in docs/engine.md.

use crate::refusal::Refusal;
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

mod absent;
pub mod bind;
mod design;
mod kind;

pub struct Decision {
    /// True when nothing in the table forbids the call.
    pub allow: bool,
    pub reason: String,
}

fn deny(refused: &str, because: &str, steps: &[&str], worked: &str) -> Decision {
    let r = Refusal {
        refused: refused.into(),
        because: because.into(),
        do_this: steps.iter().map(|s| s.to_string()).collect(),
        worked_when: worked.into(),
    };
    Decision {
        allow: false,
        reason: r.text(),
    }
}

fn allow() -> Decision {
    Decision {
        allow: true,
        reason: strings::t("sweep_core.guard.allow.1", &[]),
    }
}

/// Lexically normalise a path: resolve `.` and `..` without touching the disk.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

fn expand_home(p: &str) -> String {
    let rest = if p == "~" || p == "$HOME" {
        Some("")
    } else {
        p.strip_prefix("~/").or_else(|| p.strip_prefix("$HOME/"))
    };
    let Some(r) = rest else {
        return p.to_string();
    };
    // The account database is asked only for a path that names the home.
    let home = crate::session::home::account_home()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();
    if r.is_empty() {
        home
    } else {
        format!("{home}/{r}")
    }
}

/// An absolute path with `~` read as the home, and with its `.` and `..` parts still in it: the links are
/// followed before a `..` is taken, as the system does.
fn absolutize(p: &str, cwd: &str) -> String {
    let p = expand_home(p);
    if p.starts_with('/') {
        p
    } else {
        format!("{cwd}/{p}")
    }
}

/// How many links in a row are followed before the path is judged where it stands.
const LINK_BOUND: usize = 40;

/// Walk a path from the root, part by part, reading each link as it is met (an unresolved one too). A
/// `..` takes the parent of what has been resolved so far, not of the words before it, so
/// `link/../x` is the parent of the link's target. A relative target is taken from the folder that
/// holds the link. Stops after `LINK_BOUND` links and then takes the rest as it stands.
fn follow_links(path: &str) -> String {
    let mut stack: Vec<String> = Vec::new();
    let mut pending: std::collections::VecDeque<String> =
        path.split('/').map(|s| s.to_string()).collect();
    let mut links = 0;
    while let Some(seg) = pending.pop_front() {
        match seg.as_str() {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            _ => {
                stack.push(seg);
                let cur = format!("/{}", stack.join("/"));
                let is_link = fs::symlink_metadata(&cur)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false);
                if !is_link {
                    continue;
                }
                let Ok(t) = fs::read_link(&cur) else { continue };
                links += 1;
                if links > LINK_BOUND {
                    break;
                }
                stack.pop();
                let t = t.to_string_lossy().to_string();
                if t.starts_with('/') {
                    stack.clear();
                }
                for part in t.split('/').rev() {
                    pending.push_front(part.to_string());
                }
            }
        }
    }
    // What is left after the bound is taken lexically.
    let rest: Vec<String> = pending.into_iter().collect();
    let mut all = format!("/{}", stack.join("/"));
    if !rest.is_empty() {
        all.push('/');
        all.push_str(&rest.join("/"));
    }
    normalize(&all)
}

/// Absolute, normalised, and with symlinks followed, an unresolved one included.
fn resolve(p: &str, cwd: &str) -> String {
    let lex = follow_links(&absolutize(p, cwd));
    let mut base = lex.clone();
    let mut rest: Vec<String> = Vec::new();
    loop {
        if let Ok(c) = fs::canonicalize(&base) {
            let mut out = c.to_string_lossy().to_string();
            for r in rest.iter().rev() {
                out.push('/');
                out.push_str(r);
            }
            return normalize(&out);
        }
        match base.rfind('/') {
            Some(0) | None => return lex,
            Some(i) => {
                rest.push(base[i + 1..].to_string());
                base.truncate(i);
            }
        }
    }
}

/// What follows `base` in `path`, when `path` is `base` or lies below it. Names are compared without
/// regard to ASCII case, as on a volume that folds case; a name part that only looks like an ASCII one
/// (a long s, the Kelvin sign) is refused by `has_lookalike` where a path is judged.
fn under<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    let base = base.trim_end_matches('/');
    if path.len() < base.len() || !path.is_char_boundary(base.len()) {
        return None;
    }
    if !path[..base.len()].eq_ignore_ascii_case(base) {
        return None;
    }
    let rest = &path[base.len()..];
    if rest.is_empty() {
        return Some("");
    }
    rest.strip_prefix('/')
}

struct Zone<'a> {
    kind: &'a str, // "unit", "checkpoint" or "main"
    id: &'a str,
    base: String,
    files: Vec<String>,
    /// A sync of the main branch into this checkpoint is waiting for its resolver or reviewer.
    sync: bool,
    /// The audits of this checkpoint, `(check, role)`, as the audit directive names them.
    audits: Vec<(String, String)>,
    /// The working copy is in the signed table: a unit running or fixing, or a checkpoint's copy.
    at_work: bool,
    /// The space and the intent the working copy belongs to; empty for the main checkout and for a copy
    /// whose intent the path does not tell.
    space: String,
    intent: String,
    /// The full name of the branch of this working copy, when the table names it.
    branch: String,
}

impl Zone<'_> {
    /// Is this a working copy of another intent than `other`'s? Two copies of one number in two intents
    /// are two places, told apart by their paths and their intents (R-12).
    fn other_intent_than(&self, other: &Zone) -> bool {
        !self.intent.is_empty()
            && !other.intent.is_empty()
            && (self.space != other.space || self.intent != other.intent)
    }
}

/// The space and the intent a working copy lies in, read from its path below the work folder: a folder
/// of a space and of an intent come before the copy's own, for an intent that is not the flat first one.
/// The work folders a working copy may lie in: the main checkout's, then each worktree's `.bf/work` that
/// holds a copy a worktree session made (the table's `work_prefixes`).
fn work_prefixes(table: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in std::iter::once(&table["work_prefix"])
        .chain(table["work_prefixes"].as_array().into_iter().flatten())
    {
        if let Some(w) = w.as_str().filter(|w| !w.is_empty()) {
            out.push(w.to_string());
        }
    }
    out
}

fn place_of_copy(wp: &str, abs: &str) -> (String, String, String) {
    let rel = under(abs, wp).unwrap_or("");
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2
        && crate::store::layout::name_rule_ok(parts[0])
        && crate::store::layout::name_rule_ok(parts[1])
    {
        return (
            parts[0].to_string(),
            parts[1].to_string(),
            parts.get(2).map(|s| s.to_string()).unwrap_or_default(),
        );
    }
    (
        crate::store::layout::DEFAULT_SPACE.to_string(),
        crate::store::layout::FIRST_INTENT.to_string(),
        parts.first().map(|s| s.to_string()).unwrap_or_default(),
    )
}

fn zone_of<'a>(table: &'a Value, abs: &'a str) -> Zone<'a> {
    let mut best: Option<(&Value, usize)> = None;
    if let Some(ws) = table["worktrees"].as_array() {
        for w in ws {
            let path = w["path"].as_str().unwrap_or("");
            if !path.is_empty() && under(abs, path).is_some() {
                let l = path.len();
                if best.map(|b| l > b.1).unwrap_or(true) {
                    best = Some((w, l));
                }
            }
        }
    }
    match best {
        Some((w, _)) => Zone {
            kind: w["kind"].as_str().unwrap_or("unit"),
            id: w["id"].as_str().unwrap_or(""),
            base: w["path"].as_str().unwrap_or("").to_string(),
            files: w["files"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            sync: w["sync"].as_bool().unwrap_or(false),
            audits: w["audits"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| {
                            (
                                x["check"].as_str().unwrap_or("").to_string(),
                                x["role"].as_str().unwrap_or("").to_string(),
                            )
                        })
                        .filter(|(c, r)| !c.is_empty() && !r.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            at_work: true,
            // A row of a table in today's form names no intent: it is the first intent's.
            space: w["space"]
                .as_str()
                .unwrap_or(crate::store::layout::DEFAULT_SPACE)
                .to_string(),
            intent: w["intent"]
                .as_str()
                .unwrap_or(crate::store::layout::FIRST_INTENT)
                .to_string(),
            branch: w["branch"].as_str().unwrap_or("").to_string(),
        },
        None => {
            // A working copy of a unit that has landed is no longer in the table. It is still a unit's
            // working copy (nothing may be written in it), not the main checkout. A path under the work
            // folder that no row names stays closed (D-53): the folder of an intent's copies is named by
            // its space and its intent, so the copy's own name is the third part there.
            // The work folder of the main checkout first, then those of the worktrees that hold a copy a
            // worktree session made: a path below one is judged the same way.
            for wp in work_prefixes(table) {
                let wp = wp.as_str();
                if let Some(rel) = under(abs, wp) {
                    let (space, intent, _) = place_of_copy(wp, abs);
                    let wp_trim = wp.trim_end_matches('/');
                    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
                    let nested = parts.len() >= 2
                        && crate::store::layout::name_rule_ok(parts[0])
                        && crate::store::layout::name_rule_ok(parts[1]);
                    // The folder of an intent's copies holds none of its own: a write there is judged as
                    // in an idle copy, so it stays closed.
                    let name: &str = if nested {
                        parts.get(2).copied().unwrap_or(parts[1])
                    } else {
                        parts.first().copied().unwrap_or("")
                    };
                    let base_of = |n: &str| {
                        if nested {
                            format!("{wp_trim}/{space}/{intent}/{n}")
                        } else {
                            format!("{wp_trim}/{n}")
                        }
                    };
                    if !name.is_empty() {
                        if name.starts_with("K-") && name.ends_with("-review") {
                            // A checkpoint reviewer's own copy: it builds, runs and probes there.
                            return Zone {
                                kind: "review",
                                id: name,
                                base: base_of(name),
                                files: vec![],
                                sync: false,
                                audits: vec![],
                                at_work: false,
                                space,
                                intent,
                                branch: String::new(),
                            };
                        }
                        if !name.starts_with("K-") {
                            return Zone {
                                kind: "unit",
                                id: name,
                                base: base_of(name),
                                files: vec![],
                                sync: false,
                                audits: vec![],
                                at_work: false,
                                space,
                                intent,
                                branch: String::new(),
                            };
                        }
                    }
                }
            }
            Zone {
                kind: "main",
                id: "",
                base: table["root"].as_str().unwrap_or("").to_string(),
                files: vec![],
                sync: false,
                audits: vec![],
                at_work: false,
                space: String::new(),
                intent: String::new(),
                branch: String::new(),
            }
        }
    }
}

fn is_protected_rel(table: &Value, rel: &str) -> bool {
    // A volume may fold case, and a path below a folder that does not exist yet is not folded by the
    // lookup of the real name: judge every protected path without regard to case.
    let rel = rel.to_lowercase();
    if let Some(a) = table["protected"].as_array() {
        for p in a.iter().filter_map(|x| x.as_str()) {
            let p = p.trim_end_matches('/').to_lowercase();
            if rel == p || rel.starts_with(&format!("{p}/")) {
                return true;
            }
        }
    }
    false
}

/// The places of the signed table's `protected_write` list that `rel` (a path below the project root)
/// lies in: the installed agent files (`.claude/agents/`), skills (`.claude/skills/`), hooks
/// (`.claude/hooks/`) and slash commands (`.claude/commands/`), which no agent writes, deletes, moves or
/// runs a file of but a script of a skill (TH-25, D-247). The list is written for every project, whichever
/// harness it holds.
fn is_protected_write_rel(table: &Value, rel: &str) -> bool {
    let rel = rel.to_lowercase();
    table["protected_write"].as_array().is_some_and(|a| {
        a.iter().filter_map(|x| x.as_str()).any(|p| {
            let p = p.trim_end_matches('/').to_lowercase();
            rel == p || rel.starts_with(&format!("{p}/"))
        })
    })
}

/// Is the path a file below `.claude/skills/<name>/scripts/` of the project, a place a skill's script may
/// be run from? The path is already resolved, so one with a `..` in it lies where its resolved form says.
fn is_skill_script_rel(rel: &str) -> bool {
    let low = rel.to_lowercase();
    let parts: Vec<&str> = low.split('/').collect();
    parts.len() >= 5
        && parts[0] == ".claude"
        && parts[1] == "skills"
        && !parts[2].is_empty()
        && parts[3] == "scripts"
        && parts[4..].iter().all(|x| !x.is_empty() && *x != "..")
}

/// Whether `abs` lies in a `protected_write` place of the project root, and may not be reached the way
/// `reach` says: every reach refuses a place of the list, but running a script of a skill.
fn in_protected_write(table: &Value, abs: &str, reach: Option<Reach>) -> bool {
    let root = table["root"].as_str().unwrap_or("");
    let Some(rel) = under(abs, root) else {
        return false;
    };
    if !is_protected_write_rel(table, rel) {
        return false;
    }
    !(matches!(reach, Some(Reach::Run)) && is_skill_script_rel(rel))
}

/// Protection inside a unit's or checkpoint's working copy. In a project folder the working copy holds a
/// copy of the factory's own files, which are protected; in a workspace it is a copy of a code
/// repository, whose own `factory/` or `.claude/` folders are its source like any other.
fn is_protected_in_wc(table: &Value, rel: &str) -> bool {
    if table["workspace"].as_bool() == Some(true) {
        // The harness reads `.claude/` and `.bf/` in the copy too, so nobody who works there writes them
        // (F-439). The repository's own `factory/` folder is its source.
        let low = rel.to_lowercase();
        return WORKSPACE_PROTECTED
            .iter()
            .any(|p| low == *p || low.starts_with(&format!("{p}/")));
    }
    is_protected_rel(table, rel)
}

/// The folders no builder writes in a working copy of a workspace. The repository's own `factory/`
/// folder is its source and stays open there (see `workspace.rs`); landing and the reviewer hold it.
const WORKSPACE_PROTECTED: [&str; 2] = [".claude", ".bf"];

thread_local! {
    /// The session id of the payload judged now, empty when the payload has none.
    static SESSION: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The copies of the workspace that the linked git worktrees of its repository hold, with the root of
    /// the table they were read for: git's list of worktrees is read once for a root.
    static COPIES: std::cell::RefCell<Option<(String, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The copies of the table's workspace that linked git worktrees hold (the layout reads git's list of
/// worktrees). The engine never reads a copy, so a copy's protected places are protected like the main
/// checkout's, with no place open to any session.
fn worktree_copies(table: &Value) -> Vec<String> {
    let root = table["root"].as_str().unwrap_or("");
    if root.is_empty() {
        return Vec::new();
    }
    COPIES.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((r, v)) = c.as_ref() {
            if r == root {
                return v.clone();
            }
        }
        let v: Vec<String> = crate::store::layout::worktree_copies(Path::new(root))
            .into_iter()
            .map(|p| p.to_string_lossy().trim_end_matches('/').to_string())
            .collect();
        *c = Some((root.to_string(), v.clone()));
        v
    })
}

/// The worktree copy of the workspace a path lies in, and the path below that copy.
fn in_copy<'a>(table: &Value, abs: &'a str) -> Option<(String, &'a str)> {
    worktree_copies(table)
        .into_iter()
        .find_map(|c| under(abs, &c).map(|r| (c, r)))
}

/// A protected place of a worktree's copy of the workspace: one the main checkout protects, or a name that
/// only looks like an ASCII one.
fn protected_in_copy(table: &Value, abs: &str) -> Option<(String, String)> {
    // A working copy a worktree session's command made lies below that worktree's `.bf/work`: it is
    // judged as a working copy, with exactly the rights of a copy in the main checkout.
    if zone_of(table, abs).kind != "main" {
        return None;
    }
    let (copy, rel) = in_copy(table, abs)?;
    (is_protected_rel(table, rel) || has_lookalike(rel)).then(|| (copy, rel.to_string()))
}

/// A hand-in place of a worktree's copy that the session judged now may write (J17): the drafts and the
/// pages below the copy's `.bf/` that the same session may write in the main checkout, and not from a
/// unit's working copy when the call names its folder. (A session tied to no intent is not judged at
/// all.) The idea file of the copy lies in git and stays closed: a worktree session hands the idea
/// in from its drafts folder (`bf hand-in idea`).
fn open_in_copy(table: &Value, rel: &str, cwd: &str) -> bool {
    if has_lookalike(rel) || rel.split('/').any(|p| p == "..") {
        return false;
    }
    let Some(below) = rel.strip_prefix(".bf/") else {
        return false;
    };
    if !crate::store::layout::is_hand_in_rel(Path::new(below)) {
        return false;
    }
    if zone_of(table, cwd).kind == "unit" {
        return false;
    }
    is_open_rel(table, rel, false)
}

/// A write into a protected place of a worktree's copy of the workspace, whatever the session: the
/// engine reads only the main checkout's file, which the refusal names.
fn copy_denial(table: &Value, abs: &str, raw: &str, cwd: &str) -> Option<Decision> {
    let (copy, rel) = protected_in_copy(table, abs)?;
    if open_in_copy(table, &rel, cwd) {
        return None;
    }
    if let Some(d) = shared_drafts_denial(table, &rel) {
        return Some(d);
    }
    // Another intent's drafts or pages in the copy: the refusal names the intent that owns them. Every
    // other place of the copy, its idea file among them, is refused as the copy's.
    if rel.starts_with(".bf/") {
        if let Some(d) = intent_folder_denial(table, &rel, &zone_of(table, cwd)) {
            return Some(d);
        }
    }
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let main = format!("{root}/{rel}");
    Some(deny(
        &strings::t("guard_worktree.copy.refused", &[("raw", raw)]),
        &strings::t(
            "guard_worktree.copy.because",
            &[("copy", &copy), ("root", root)],
        ),
        &[&strings::t("guard_worktree.copy.step", &[("main", &main)])],
        &strings::t("guard_worktree.copy.worked", &[]),
    ))
}

/// What the table says of the session judged now (D-53, TH-7).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tie {
    /// A table in today's form holds no sessions: today's rules.
    Legacy,
    /// Tied to an intent of a space.
    Intent {
        space: String,
        intent: String,
        conductor: bool,
    },
    /// Tied to a space and no intent.
    Space { space: String, conductor: bool },
    /// Tied to nothing, or a session the table has no row for.
    Outside,
}

/// The intent entry a path is in the drafts, the pages or the idea file of.
fn entry_of_path<'a>(table: &'a Value, rel: &str) -> Option<(&'a Value, bool)> {
    let low = rel.to_lowercase();
    for e in table["intents"].as_array()? {
        for key in ["drafts", "pages"] {
            let d = e[key]
                .as_str()
                .unwrap_or("")
                .trim_end_matches('/')
                .to_lowercase();
            if !d.is_empty() && (low == d || low.starts_with(&format!("{d}/"))) {
                return Some((e, false));
            }
        }
        let idea = e["idea"].as_str().unwrap_or("").to_lowercase();
        if !idea.is_empty() && low == idea {
            return Some((e, true));
        }
    }
    None
}

fn session_tie(table: &Value) -> Tie {
    let Some(intents) = table["intents"].as_array() else {
        return Tie::Legacy;
    };
    let sid = SESSION.with(|s| s.borrow().clone());
    if sid.is_empty() {
        // A payload with no session id, which the harness never sends: with one intent in the workspace
        // it is that intent's, as today's rules always read it; with several it is outside every one.
        if let [only] = intents.as_slice() {
            return Tie::Intent {
                space: only["space"].as_str().unwrap_or("").to_string(),
                intent: only["intent"].as_str().unwrap_or("").to_string(),
                conductor: false,
            };
        }
        return Tie::Outside;
    }
    let Some(row) = table["sessions"]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(sid.as_str())))
    else {
        return Tie::Outside;
    };
    let conductor = row["conductor"].as_bool().unwrap_or(false);
    match (row["space"].as_str(), row["intent"].as_str()) {
        (Some(s), Some(i)) => Tie::Intent {
            space: s.to_string(),
            intent: i.to_string(),
            conductor,
        },
        (Some(s), None) => Tie::Space {
            space: s.to_string(),
            conductor,
        },
        _ => Tie::Outside,
    }
}

/// Is the session judged now one the table names and ties to no intent? It has no row, or a row with a
/// space and no intent, or a row with neither. A row that names an intent, archived or not, is tied to
/// it: the table says so, and the rules for a tied session apply.
fn session_is_free(table: &Value) -> bool {
    table["sessions"].is_array()
        && !SESSION.with(|s| s.borrow().is_empty())
        && matches!(session_tie(table), Tie::Outside | Tie::Space { .. })
}

/// The human-absent entry the call is judged by: the section of the intent the payload's session is tied
/// to. A table in today's form holds one entry for the run; a session tied to no intent has none (R-74,
/// D-53).
fn absent_entry(table: &Value, _input: &Value) -> Value {
    let Some(sections) = table["sections"].as_array() else {
        return table["absent"].clone();
    };
    if let Tie::Intent { space, intent, .. } = session_tie(table) {
        if let Some(s) = sections.iter().find(|s| {
            s["space"].as_str() == Some(space.as_str())
                && s["intent"].as_str() == Some(intent.as_str())
        }) {
            return s["absent"].clone();
        }
    }
    // A session the table has no intent or no section for (an archived intent's) gets the rule of any
    // intent whose flag is on: it could act in that intent, and must not ask the human while it is on.
    sections
        .iter()
        .map(|s| &s["absent"])
        .find(|a| a["on"].as_bool() == Some(true))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Where the conductor and planners may write inside the protected folders: the drafts and the pages of
/// the intent the session is tied to, and, from the main checkout, its idea file. No other intent's, and
/// none for a session outside any intent (D-53).
fn is_open_rel(table: &Value, rel: &str, from_main: bool) -> bool {
    match session_tie(table) {
        Tie::Legacy => {
            rel.starts_with(".bf/drafts/")
                || rel == ".bf/drafts"
                || rel.starts_with(".bf/pages/")
                || rel == ".bf/pages"
                || rel == "factory/idea.md"
        }
        Tie::Intent { space, intent, .. } => match entry_of_path(table, rel) {
            Some((e, idea)) => {
                e["space"].as_str() == Some(space.as_str())
                    && e["intent"].as_str() == Some(intent.as_str())
                    && (!idea || from_main)
            }
            None => false,
        },
        _ => false,
    }
}

/// Is a path inside the drafts or the pages of some intent, whichever session asks? For a walk that
/// leaves those folders out, and not for a decision about a write.
fn is_intent_folder_rel(table: &Value, rel: &str) -> bool {
    match entry_of_path(table, rel) {
        Some((_, idea)) => !idea,
        None => {
            table["intents"].is_null()
                && (rel.starts_with(".bf/drafts/")
                    || rel == ".bf/drafts"
                    || rel.starts_with(".bf/pages/")
                    || rel == ".bf/pages")
        }
    }
}

fn transcript_root(table: &Value) -> &str {
    table["transcript_root"].as_str().unwrap_or("")
}

/// Is a write to this path refused as one into the harness's folders? Every path of the session folder
/// is, and in the transcript folder a transcript (`*.jsonl` at any depth), a new project or session
/// folder, and a folder that may hold transcripts. The rest of the transcript folder, Claude Code's
/// `memory/` folder of a project among it, is open: the engine reads the human's words only from a
/// transcript the harness names, never from another file there (C-6, D-51).
fn in_transcripts(table: &Value, abs: &str) -> bool {
    if in_session_folder(table, abs) {
        return true;
    }
    let t = transcript_root(table);
    let in_folder = (!t.is_empty() && under(abs, t).is_some()) || in_harness(table, abs);
    in_folder && !transcript_write_ok(table, abs)
}

/// The table's harness folders of one kind (`session` or `transcript`) as lower-case text: each absolute
/// folder and its real path from the table, and the real path of each read anew now.
fn harness_folders_of(table: &Value, kind: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in table["harness"]["folders"].as_array().into_iter().flatten() {
        if f["kind"].as_str() != Some(kind) {
            continue;
        }
        for k in ["abs", "real"] {
            let Some(p) = f[k].as_str().filter(|p| p.starts_with('/')) else {
                continue;
            };
            out.push(p.trim_end_matches('/').to_lowercase());
            out.push(resolve(p, "/").trim_end_matches('/').to_lowercase());
        }
    }
    out
}

/// The parts of the adapter's folder of one kind below the home, lower case (`.claude/sessions`).
fn harness_part(kind: &str) -> String {
    let d = if kind == "session" {
        crate::adapter::DATA.session_dir
    } else {
        crate::adapter::DATA.transcript_dir
    };
    d.trim_start_matches("~/").trim_matches('/').to_lowercase()
}

/// Where the parts of `part` stand among the segments of `abs`, as the index just after them.
fn after_part(abs: &str, part: &str) -> Option<usize> {
    let low = abs.to_lowercase();
    let segs: Vec<&str> = low.split('/').filter(|s| !s.is_empty()).collect();
    let want: Vec<&str> = part.split('/').filter(|s| !s.is_empty()).collect();
    if want.is_empty() {
        return None;
    }
    segs.windows(want.len())
        .position(|w| w == want.as_slice())
        .map(|k| k + want.len())
}

/// Does an absolute path lie in the harness's session folder, by the table's folders or by its parts?
fn in_session_folder(table: &Value, abs: &str) -> bool {
    let low = abs.to_lowercase();
    harness_folders_of(table, "session")
        .iter()
        .any(|f| !f.is_empty() && under(&low, f).is_some())
        || after_part(abs, &harness_part("session")).is_some()
}

/// The transcript folder a path lies in, as the path spells it, and the parts below it: by the policy's
/// transcript root, by the table's transcript folders, or by the folder's parts below any home.
fn transcript_parts(table: &Value, abs: &str) -> Option<(String, Vec<String>)> {
    let split = |f_len: usize| {
        let rest: Vec<String> = abs[f_len..]
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        (abs[..f_len].trim_end_matches('/').to_string(), rest)
    };
    let root = transcript_root(table).trim_end_matches('/').to_string();
    for f in std::iter::once(root).chain(harness_folders_of(table, "transcript")) {
        if !f.is_empty() && under(abs, &f).is_some() && abs.is_char_boundary(f.len()) {
            return Some(split(f.len()));
        }
    }
    let k = after_part(abs, &harness_part("transcript"))?;
    let segs: Vec<&str> = abs.split('/').filter(|s| !s.is_empty()).collect();
    let rest: Vec<String> = segs[k..].iter().map(|s| s.to_string()).collect();
    Some((format!("/{}", segs[..k].join("/")), rest))
}

/// May a write land on this path of the transcript folder? Only below a project folder that exists, and
/// never on a transcript (`*.jsonl`, any depth). In the project's `memory/` folder anything else may be
/// written. Elsewhere only a file inside a session folder that exists: no new session folder, no file
/// beside the session folders, and no folder that may hold transcripts.
fn transcript_write_ok(table: &Value, abs: &str) -> bool {
    if in_session_folder(table, abs) {
        return false;
    }
    let Some((f, rel)) = transcript_parts(table, abs) else {
        return false;
    };
    if rel.len() < 2
        || rel
            .iter()
            .any(|p| p.to_ascii_lowercase().ends_with(".jsonl"))
    {
        return false;
    }
    let project = format!("{f}/{}", rel[0]);
    if !Path::new(&project).is_dir() {
        return false;
    }
    if rel[1].eq_ignore_ascii_case("memory") {
        return true;
    }
    rel.len() > 2
        && Path::new(&format!("{project}/{}", rel[1])).is_dir()
        && !Path::new(abs).is_dir()
}

/// Does a word that names a harness folder name only places a write may land on (the memory folder of
/// a project, say), each by a plain path?
fn harness_word_open(table: &Value, cwd: &str, w: &str) -> bool {
    let naming: Vec<String> = tokens(w)
        .into_iter()
        .filter(|t| t.contains('/') || t.as_str() == "~")
        .filter(|t| harness_text(t) || in_harness(table, &resolve(t, cwd)))
        .collect();
    !naming.is_empty()
        && naming.iter().all(|t| {
            !t.contains(['$', '`', '*', '?', '[', '{'])
                && transcript_write_ok(table, &resolve(t, cwd))
        })
}

// ---------------------------------------------------------------- the harness's own folders (C-6, D-51)

thread_local! {
    /// The real paths of the table's harness folders, read anew at the first need of a call (C-6).
    static HARNESS_NOW: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// The parts below the home of the harness's session folder and transcript folder, lower case:
/// `.claude/sessions` and `.claude/projects` for Claude Code. They come from the adapter data in the
/// binary and name the folders under any home.
fn harness_parts() -> Vec<String> {
    [
        crate::adapter::DATA.session_dir,
        crate::adapter::DATA.transcript_dir,
    ]
    .iter()
    .map(|d| d.trim_start_matches("~/").trim_matches('/').to_lowercase())
    .filter(|d| !d.is_empty())
    .collect()
}

/// Do the parts of a path, taken one by one, hold the parts of a harness folder next to each other?
/// The text is read as written, case not told apart.
fn has_harness_parts(path: &str) -> bool {
    let low = path.to_lowercase();
    let segs: Vec<&str> = low.split('/').filter(|s| !s.is_empty()).collect();
    harness_parts().iter().any(|part| {
        let want: Vec<&str> = part.split('/').collect();
        !want.is_empty() && segs.windows(want.len()).any(|w| w == want.as_slice())
    })
}

/// The path as written, and with `.` and `..` taken out by text: either names a harness folder by its
/// parts below the home or by its `~` form. No lookup of the account is made.
fn harness_text(raw: &str) -> bool {
    has_harness_parts(raw) || has_harness_parts(&normalize(raw))
}

/// The folders the signed table carries for the harness, as lower-case text: each absolute folder and
/// its real path from the table, and the real path of each read anew now, so a link retargeted after the
/// table was written is matched by its new target. A table of today's form carries none.
fn harness_folder_set(table: &Value) -> Vec<String> {
    if let Some(v) = HARNESS_NOW.with(|c| c.borrow().clone()) {
        return v;
    }
    let mut out: Vec<String> = Vec::new();
    for f in table["harness"]["folders"].as_array().into_iter().flatten() {
        for k in ["abs", "real"] {
            let Some(p) = f[k].as_str().filter(|p| p.starts_with('/')) else {
                continue;
            };
            out.push(p.trim_end_matches('/').to_lowercase());
            out.push(resolve(p, "/").trim_end_matches('/').to_lowercase());
        }
    }
    out.sort();
    out.dedup();
    HARNESS_NOW.with(|c| *c.borrow_mut() = Some(out.clone()));
    out
}

/// Does an absolute path lie in a harness folder: by the table's folders (then and now) or by their
/// parts below the home, case not told apart?
fn in_harness(table: &Value, abs: &str) -> bool {
    let low = abs.to_lowercase();
    harness_folder_set(table)
        .iter()
        .any(|f| !f.is_empty() && under(&low, f).is_some())
        || has_harness_parts(abs)
}

/// Does a word of a command line, or the text of a redirect, name a harness folder: by its text, by the
/// table's absolute folders, or, for a path, by where it leads now?
fn names_harness(table: &Value, cwd: &str, w: &str) -> bool {
    if harness_text(w) {
        return true;
    }
    let low = w.to_lowercase();
    if harness_folder_set(table)
        .iter()
        .any(|f| !f.is_empty() && low.contains(f.as_str()))
    {
        return true;
    }
    tokens(w)
        .iter()
        .filter(|t| t.contains('/') || t.as_str() == "~")
        .any(|t| in_harness(table, &resolve(t, cwd)))
}

fn harness_denial() -> Decision {
    use crate::strings::t;
    deny(
        &t("guard_harness.folder.refused", &[]),
        &t("guard_harness.folder.because", &[]),
        &[&t("guard_harness.folder.step", &[])],
        &t("guard_harness.folder.worked", &[]),
    )
}

fn state_dir(table: &Value) -> &str {
    table["state_dir"].as_str().unwrap_or("")
}

/// The project's state folder as the call finds it, by the one resolver of C-3: `BF_STATE_HOME`, else
/// `XDG_STATE_HOME`, else the account's home from the account database, never `HOME`, with the table's
/// project id under it (T-2, D-48). It reads the key and files the pass there. At most one account lookup,
/// and none when a state variable is set. A table that names no state id (a bare table of a test)
/// keeps its own folder; with no home and no variable the folder is none, so no key is found.
pub fn state_dir_at_call(table: &Value) -> String {
    let id = table["state_id"].as_str().unwrap_or("");
    if id.is_empty() {
        return state_dir(table).to_string();
    }
    match crate::store::layout::state_base() {
        Some((b, _)) => b.join(id).to_string_lossy().to_string(),
        None => String::new(),
    }
}

#[cfg(feature = "test_seam")]
static OPENED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// The files the hook has read so far in this process (test seam build only).
#[cfg(feature = "test_seam")]
pub fn opened_files() -> Vec<PathBuf> {
    OPENED.lock().map(|o| o.clone()).unwrap_or_default()
}

/// A text file read by the hook. In the test build every file that was opened is noted, so a test can
/// count them (T-2).
pub fn read_counted(path: &Path) -> std::io::Result<String> {
    let r = fs::read_to_string(path);
    #[cfg(feature = "test_seam")]
    if r.is_ok() {
        if let Ok(mut o) = OPENED.lock() {
            o.push(path.to_path_buf());
        }
    }
    r
}

fn state_base(table: &Value) -> Option<&str> {
    let sd = state_dir(table);
    sd.rsplit_once('/').map(|(b, _)| b)
}

fn in_state(table: &Value, abs: &str) -> bool {
    let sd = state_dir(table);
    !sd.is_empty() && under(abs, sd).is_some()
}

fn state_denial() -> Decision {
    deny(
        &strings::t("sweep_core.guard.state_denial.1", &[]),
        &strings::t("sweep_core.guard.state_denial.2", &[]),
        &[&strings::t("sweep_core.guard.state_denial.3", &[])],
        &strings::t("sweep_core.guard.state_denial.4", &[]),
    )
}

/// Does a path name a lock file of the engine under `.bf/`, the folder of the workspace's locks, or the
/// folder of the places of heavy checks (TH-11)? A lock file is a name that ends in `.lock` below `.bf/`.
fn names_lock(table: &Value, abs: &str) -> bool {
    let places = table["places_dir"].as_str().unwrap_or("");
    if !places.is_empty() && under(abs, places).is_some() {
        return true;
    }
    let root = table["root"].as_str().unwrap_or("");
    let Some(rel) = under(abs, root) else {
        return false;
    };
    let low = rel.to_lowercase();
    let parts: Vec<&str> = low.split('/').filter(|p| !p.is_empty()).collect();
    // A working copy's own files (a `Cargo.lock` in it) are the work, not the engine's locks.
    if parts.first() != Some(&".bf") || parts.len() < 2 || parts[1] == "work" {
        return false;
    }
    // The engine's lock folder is `.bf/locks` and nothing deeper elsewhere (a draft folder named `locks`
    // is a draft folder); a lock file is a name that ends in `.lock` below `.bf/`.
    parts[1] == "locks" || parts.last().is_some_and(|l| l.ends_with(".lock"))
}

/// The names of the engine's lock files, which a pattern in a command may mean.
const LOCK_NAMES: &[&str] = &[
    "engine.lock",
    "log.lock",
    "workspace.lock",
    "tokens.lock",
    "main-note.lock",
    "sessions.lock",
    "marked.lock",
    "repo-code.lock",
    "land-k-1.lock",
    "unit-report-u-1.lock",
];

/// Does a word with a pattern character (`*`, `?`, `[`) in a path inside `.bf` name the lock folder or a
/// lock file? The pattern is read against the names the engine uses (TH-11).
fn glob_names_lock(table: &Value, t: &str, dir: &str) -> bool {
    if !t.contains(['*', '?', '[']) {
        return false;
    }
    let root = table["root"].as_str().unwrap_or("");
    let abs = normalize(&absolutize(t, dir));
    let Some(rel) = under(&abs, root) else {
        return false;
    };
    let low = rel.to_lowercase();
    let parts: Vec<&str> = low.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 || !seg_matches(parts[0], ".bf") || parts[1] == "work" {
        return false;
    }
    // A part of nothing but stars names every file; it is the folder's own listing, not a lock.
    let names = |pat: &str, hit: &dyn Fn(&str) -> bool| !pat.chars().all(|c| c == '*') && hit(pat);
    names(parts[1], &|p| seg_matches(p, "locks"))
        || parts
            .last()
            .is_some_and(|l| names(l, &|p| LOCK_NAMES.iter().any(|n| seg_matches(p, n))))
}

/// Whether a folder is the engine's own (`.bf`, apart from the working copies), where any bare name
/// may be a lock.
fn in_engine_dir(table: &Value, dir: &str) -> bool {
    let root = table["root"].as_str().unwrap_or("");
    let Some(rel) = under(dir, root) else {
        return false;
    };
    let low = rel.to_lowercase();
    let mut parts = low.split('/').filter(|p| !p.is_empty());
    parts.next() == Some(".bf") && parts.next() != Some("work")
}

/// Whether a word could spell the engine's folder `.bf` somewhere, in any way its braces, globs or
/// variables allow: the word read left to right as a machine that follows the three characters, where a
/// brace group gives any of the characters in it (a range gives its own), and a `*`, `?`, `[` or `$`
/// gives anything. One pass; the work grows with the word and no faster.
fn could_spell_engine_folder(w: &str) -> bool {
    could_spell_engine_folder_as(w, false)
}

/// `could_spell_engine_folder`; with `dotted_globs` a glob counts only after a written dot, as the shell
/// matches it (for the folder a `cd` names, where a plain `cd out*` must stay open).
fn could_spell_engine_folder_as(w: &str, dotted_globs: bool) -> bool {
    could_spell(w, ".bf", dotted_globs)
}

/// Whether a word could spell `pat` somewhere, in any way its braces, globs and variables allow. The
/// states are how many characters of `pat` were just spelled (bit 0 always holds). A brace group gives
/// one of its alternatives (a range one of its numbers or letters; a group with a brace or a variable in
/// it, any characters it holds), a glob or a variable gives anything. One pass over the word; the work
/// grows with the word and no faster.
fn could_spell(w: &str, pat: &str, dotted_globs: bool) -> bool {
    let pat: Vec<char> = pat.chars().map(|c| c.to_ascii_lowercase()).collect();
    if pat.is_empty() || pat.len() > 30 {
        return true;
    }
    let done: u32 = 1 << pat.len();
    // One literal character.
    let lit = |s: u32, ch: char| -> u32 {
        let mut n = 1u32;
        for (k, p) in pat.iter().enumerate() {
            if s >> k & 1 == 1 && ch.eq_ignore_ascii_case(p) {
                n |= 1 << (k + 1);
            }
        }
        n
    };
    // Any characters of a set, any number of them.
    let within = |mut s: u32, set: &dyn Fn(char) -> bool| -> u32 {
        loop {
            let mut n = s | 1;
            for (k, p) in pat.iter().enumerate() {
                if s >> k & 1 == 1 && set(*p) {
                    n |= 1 << (k + 1);
                }
            }
            if n == s {
                return s;
            }
            s = n;
        }
    };
    let c: Vec<char> = w.chars().collect();
    let mut close = vec![usize::MAX; c.len()];
    let mut open = Vec::new();
    for (i, ch) in c.iter().enumerate() {
        match ch {
            '{' => open.push(i),
            '}' => {
                if let Some(o) = open.pop() {
                    close[o] = i;
                }
            }
            _ => {}
        }
    }
    let mut s: u32 = 1;
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '{' if close[i] != usize::MAX => {
                let inner = &c[i + 1..close[i]];
                let text: String = inner.iter().collect();
                let flat = !inner.iter().any(|x| matches!(x, '{' | '}' | '$'));
                let alts = if flat { brace_alts(&text) } else { None };
                s = match alts {
                    // Each alternative is spelled whole, one of them.
                    Some(alts) => {
                        let mut u = 1u32;
                        for a in &alts {
                            let mut st = s;
                            for ch in a.chars() {
                                st = lit(st, ch);
                                if st & done != 0 {
                                    return true;
                                }
                            }
                            u |= st;
                        }
                        u
                    }
                    // Text in braces, or a group with another group or a variable in it.
                    None => within(s, &|p| {
                        inner.iter().any(|x| x.eq_ignore_ascii_case(&p)) || inner.contains(&'$')
                    }),
                };
                i = close[i] + 1;
            }
            '*' | '?' | '[' | '$' | '`' => {
                // A glob does not match a leading dot in a path part: for a folder named by a glob, it
                // counts only after a dot written out (`.?f`, `.*`).
                let after_dot = i > 0 && c[i - 1] == '.';
                if !dotted_globs || after_dot || matches!(c[i], '$' | '`') {
                    s = within(s, &|_| true);
                } else {
                    s = 1;
                }
                i += 1;
            }
            ch => {
                s = lit(s, ch);
                i += 1;
            }
        }
        if s & done != 0 {
            return true;
        }
    }
    false
}

/// The folders a command is told to work in by the standard options of the programs a build uses:
/// `make -C`, `make -sC`, `make --directory=`/`--dir=`, `tar -C`/`--directory`, `git -C` (before the
/// subcommand), `cargo --target-dir`/`--manifest-path`, `npm --prefix`, `env -C`/`--chdir`, and a
/// `CARGO_TARGET_DIR=` assignment. Other programs' options (`grep -C 3`, `git log -C`) are not folders.
fn folder_operands(prog: &str, words: &[String], i: usize) -> Vec<String> {
    let args = &words[i + 1..];
    let mut out: Vec<String> = Vec::new();
    for w in &words[..=i] {
        if let Some(v) = w.strip_prefix("CARGO_TARGET_DIR=") {
            out.push(v.to_string());
        }
    }
    // `env -C X prog ...`: the program the line runs comes after the wrapper.
    for (k, a) in words[..i].iter().enumerate() {
        if a == "-C" || a == "--chdir" {
            if let Some(n) = words.get(k + 1) {
                out.push(n.clone());
            }
        } else if let Some(v) = a.strip_prefix("--chdir=") {
            out.push(v.to_string());
        }
    }
    let attached = |a: &str, long: &str| -> Option<String> {
        // `--directory=X`, or an abbreviation of at least three letters (`--dir=X`).
        let (name, v) = a.strip_prefix("--")?.split_once('=')?;
        (name.len() >= 3 && long.starts_with(name)).then(|| v.to_string())
    };
    let separate = |a: &str, long: &str, next: Option<&String>| -> Option<String> {
        let name = a.strip_prefix("--")?;
        (name.len() >= 3 && long.starts_with(name)).then(|| next.cloned())?
    };
    match prog {
        "make" | "gmake" | "tar" => {
            for (k, a) in args.iter().enumerate() {
                if let Some(v) = attached(a, "directory") {
                    out.push(v);
                } else if let Some(v) = separate(a, "directory", args.get(k + 1)) {
                    out.push(v);
                } else if a.starts_with('-') && !a.starts_with("--") && a.len() >= 2 {
                    // `-C X`, `-sC X`, `-kC X`, and `-CX`.
                    if a.ends_with('C') {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                    } else if let Some(at) = a.find('C') {
                        if prog != "tar" || at == 1 {
                            let v = &a[at + 1..];
                            if !v.is_empty() {
                                out.push(v.to_string());
                            }
                        }
                    }
                }
            }
        }
        "git" => {
            let mut k = 0;
            while k < args.len() && args[k].starts_with('-') {
                match args[k].as_str() {
                    "-C" | "--work-tree" => {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                        k += 1;
                    }
                    "-c" | "--git-dir" | "--namespace" | "--exec-path" => k += 1,
                    a => {
                        if let Some(v) = a.strip_prefix("--work-tree=") {
                            out.push(v.to_string());
                        } else if let Some(v) = a.strip_prefix("-C").filter(|v| !v.is_empty()) {
                            out.push(v.to_string());
                        }
                    }
                }
                k += 1;
            }
        }
        "cargo" => {
            for (k, a) in args.iter().enumerate() {
                for flag in ["--target-dir", "--manifest-path"] {
                    if a == flag {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                    } else if let Some(v) = a.strip_prefix(&format!("{flag}=")) {
                        out.push(v.to_string());
                    }
                }
            }
        }
        "npm" => {
            for (k, a) in args.iter().enumerate() {
                if a == "--prefix" {
                    if let Some(n) = args.get(k + 1) {
                        out.push(n.clone());
                    }
                } else if let Some(v) = a.strip_prefix("--prefix=") {
                    out.push(v.to_string());
                }
            }
        }
        "env" => {
            for (k, a) in args.iter().enumerate() {
                if a == "-C" || a == "--chdir" {
                    if let Some(n) = args.get(k + 1) {
                        out.push(n.clone());
                    }
                } else if let Some(v) = a.strip_prefix("--chdir=") {
                    out.push(v.to_string());
                }
            }
        }
        _ => {}
    }
    out
}

/// The names a line sets from `mktemp` (`T=$(mktemp -d)`, ``T=`mktemp` ``, with or without a template).
fn mktemp_names(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for pat in ["=$(mktemp", "=`mktemp", "=\"$(mktemp"] {
        let mut from = 0;
        while let Some(at) = cmd[from..].find(pat) {
            let end = from + at;
            let name: String = cmd[..end]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if !name.is_empty() {
                out.push(name);
            }
            from = end + pat.len();
        }
    }
    out
}

/// The places of the words of a `git commit`, `git tag` or `git notes` that are the message (`-m <text>`,
/// `-am <text>`, `--message <text>`, `--message=<text>`, `-m<text>`).
fn commit_message_words(words: &[String]) -> Vec<usize> {
    let Some(i) = crate::shellparse::program_index(words) else {
        return Vec::new();
    };
    if basename(&words[i]) != "git" {
        return Vec::new();
    }
    let sub = words[i + 1..]
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(|s| s.as_str());
    if !matches!(sub, Some("commit" | "tag" | "notes")) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (k, a) in words.iter().enumerate().skip(i + 1) {
        if a == "--message" || (a.starts_with('-') && !a.starts_with("--") && a.ends_with('m')) {
            out.push(k + 1);
        } else if a.starts_with("--message=") || (a.starts_with("-m") && a.len() > 2) {
            out.push(k);
        }
    }
    out
}

/// The refusal of a word that names the state folder or a lock, however its braces and globs spell it.
fn word_path_denial(table: &Value, w: &str, dir_str: &str) -> Option<Decision> {
    // The whole word first: a brace list or a bracket class is cut apart by `tokens`, so the lock rule
    // judges each spelling the shell would make of the raw word.
    if w.contains(['{', '[']) {
        match brace_expand_bounded(w) {
            Some(spellings) => {
                for v in spellings {
                    let lockish = v.contains('/') || v.to_lowercase().ends_with(".lock");
                    if (lockish && names_lock(table, &resolve(&v, dir_str)))
                        || glob_names_lock(table, &v, dir_str)
                    {
                        return Some(lock_denial());
                    }
                }
            }
            // Too many spellings, too long a word, or a brace that never closes: the word is not judged
            // by its spellings, and it is refused when it could name a lock or reach the engine's
            // folder, in the folder or out of it.
            None => {
                if glob_names_lock(table, &braces_to_star(w), dir_str)
                    || in_engine_dir(table, dir_str)
                    || undecided_word_could_reach_engine(w)
                {
                    return Some(lock_denial());
                }
            }
        }
    }
    for t in tokens(w) {
        if (t.contains('/') || t == "~") && in_state_or_base(table, &resolve(&t, dir_str)) {
            return Some(state_denial());
        }
        // A bare name counts too when the command runs in `.bf` (after a `cd`): it is judged from the
        // folder it runs in, so `Cargo.lock` in a working copy stays open.
        let lockish = t.contains('/') || t.to_lowercase().ends_with(".lock");
        if lockish && names_lock(table, &resolve(&t, dir_str)) {
            return Some(lock_denial());
        }
        if glob_names_lock(table, &t, dir_str) {
            return Some(lock_denial());
        }
    }
    None
}

/// A word with a variable nothing set in the line (`$D/engine.lock`, `${D}/locks/x`) whose path after the
/// last variable names a lock file or the folder of the locks or of the places.
fn var_tail_names_lock(table: &Value, w: &str) -> bool {
    // A `~-` or `~name` first part is a folder the guard cannot know, as a variable is.
    let tilde = w.starts_with('~') && !w.starts_with("~/") && w.len() > 1;
    let tail: &str = if tilde {
        w.find('/').map(|i| &w[i..]).unwrap_or("")
    } else {
        let Some(at) = w.rfind('$') else {
            return false;
        };
        let rest = &w[at + 1..];
        let after = match rest.chars().next() {
            Some('{') => rest.find('}').map(|e| e + 1),
            Some('(') => rest.find(')').map(|e| e + 1),
            Some(_) => Some(
                rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len()),
            ),
            None => None,
        };
        let Some(after) = after else {
            return false;
        };
        &rest[after..]
    };
    if !tail.starts_with('/') {
        return false;
    }
    let places = table["places_dir"]
        .as_str()
        .and_then(|p| p.trim_end_matches('/').rsplit('/').next())
        .unwrap_or("")
        .to_lowercase();
    tail.split('/').filter(|s| !s.is_empty()).any(|s| {
        let s = s.to_lowercase();
        s == "locks" || (!places.is_empty() && s == places) || LOCK_NAMES.contains(&s.as_str())
    })
}

/// A word that cannot be judged by its spellings (too many, too long, a brace that never closes) could
/// reach the engine's folder when it holds a path separator and either could spell `.bf` or climbs out
/// of the folder it runs in with `..`.
fn undecided_word_could_reach_engine(w: &str) -> bool {
    if !w.contains('/') {
        return false;
    }
    if could_spell_engine_folder(w) {
        return true;
    }
    // A climb out of the folder the word runs in (a working copy lies inside `.bf`) lands where a lock
    // may be named without the folder: the word must not be able to spell a lock or the locks' folder.
    w.split('/').any(|s| s == "..")
        && (could_spell(w, "locks", false) || LOCK_NAMES.iter().any(|n| could_spell(w, n, false)))
}

/// The refusal of a word, a folder or a line the guard cannot decide cheaply and with certainty: a
/// glob, brace group or variable that could reach the engine's folder, a folder it cannot know, a
/// program told to run in the engine's folder.
fn undecided_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.undecided.refused", &[]),
        &crate::strings::t("guard_intents.undecided.because", &[]),
        &[&crate::strings::t("guard_intents.undecided.step", &[])],
        &crate::strings::t("guard_intents.undecided.worked", &[]),
    )
}

fn lock_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.lock.refused", &[]),
        &crate::strings::t("guard_intents.lock.because", &[]),
        &[&crate::strings::t("guard_intents.lock.step", &[])],
        &crate::strings::t("guard_intents.lock.worked", &[]),
    )
}

fn transcript_denial() -> Decision {
    harness_denial()
}

/// The main checkout of a code repository (other than the project folder) that holds `abs`.
fn repo_containing(table: &Value, abs: &str) -> Option<String> {
    let root = table["root"].as_str().unwrap_or("");
    table["repos"]
        .as_array()?
        .iter()
        .filter_map(|r| r["path"].as_str())
        .find(|p| *p != root && under(abs, p).is_some())
        .map(|p| p.to_string())
}

thread_local! {
    /// The kind of session judged now: 0 a session with no agent type (the top-level one), 1 a builder
    /// agent, 2 any other agent (reviewer, verifier, auditor, judge, conductor's helpers).
    static ROLE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// Is the session judged now an agent of a type in `COPY_ROLES`?
    static GETS_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// ---------------------------------------------------------------- the work budget of one shell call

/// The time one shell command line may take to judge. The hook's own limit is 5 s and a call that runs
/// past it is let through, so the guard answers (with a refusal) before that.
const BASH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);
/// The steps (one for each command, word or variable value looked at) one call may take.
const BASH_STEPS: u64 = 20_000_000;

thread_local! {
    /// The steps taken for the call judged now, and the most it may take.
    static STEPS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, BASH_STEPS)) };
}

/// Count `n` steps of work. False when the call has spent its budget.
fn spend(n: usize) -> bool {
    STEPS.with(|s| {
        let (used, limit) = s.get();
        let used = used.saturating_add(n as u64);
        s.set((used, limit));
        used <= limit
    })
}

fn budget_spent() -> bool {
    STEPS.with(|s| s.get().0 > s.get().1)
}

fn budget_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.budget.refused", &[]),
        &crate::strings::t("guard_intents.budget.because", &[]),
        &[&crate::strings::t("guard_intents.budget.step", &[])],
        &crate::strings::t("guard_intents.budget.worked", &[]),
    )
}

/// Judge a shell command line with the step budget of the call: a line that spends it is refused.
/// (The deadline in time is held by `run_hook` for the whole call.)
fn check_bash_budgeted(table: &Value, cwd: &str, cmd: &str) -> Decision {
    STEPS.with(|s| s.set((0, s.get().1)));
    let d = check_bash(table, cwd, cmd);
    if budget_spent() {
        budget_denial()
    } else {
        d
    }
}

/// A name part that is not ASCII but folds to an ASCII letter (`ſ`, the Kelvin sign, `ß`, a ligature)
/// names the same file as its ASCII look-alike on a volume that folds case: it is never written.
fn has_lookalike(rel: &str) -> bool {
    rel.chars().any(|c| {
        !c.is_ascii()
            && (c.to_lowercase().any(|x| x.is_ascii()) || c.to_uppercase().any(|x| x.is_ascii()))
    })
}

/// Is this session a builder working in a copy? A subagent's `cwd` is always the workspace root, so a
/// builder agent is judged by its role, not its folder: it is taken for the builder of any copy at work
/// (the guard cannot tie it to one copy). Other agent types never are; a session that tells no type is
/// taken for it only at the root of the copy, where it started.
fn builder_in_copy(cwd: &str, base: &str) -> bool {
    match ROLE.with(|r| r.get()) {
        1 => true,
        0 => under(cwd, base).is_some() && cwd.trim_end_matches('/') == base.trim_end_matches('/'),
        _ => false,
    }
}

/// The places a builder may write outside the project: the system's scratch folders and the null device.
fn is_scratch(abs: &str) -> bool {
    let mut roots: Vec<String> = [
        "/tmp",
        "/private/tmp",
        "/var/folders",
        "/private/var/folders",
        "/dev/null",
        "/dev/stderr",
        "/dev/stdout",
        "/dev/tty",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Ok(t) = std::env::var("TMPDIR") {
        if !t.is_empty() && t != "/" {
            roots.push(t.trim_end_matches('/').to_string());
        }
    }
    roots.iter().any(|r| under(abs, r).is_some())
}

/// The refusal of a write into the drafts, the pages or the idea file of an intent that the session is not
/// tied to, or that a call from a working copy makes (D-53, TH-7).
fn intent_folder_denial(table: &Value, rel: &str, here: &Zone) -> Option<Decision> {
    let (e, _) = entry_of_path(table, rel)?;
    let owner = format!(
        "{}/{}",
        e["space"].as_str().unwrap_or(""),
        e["intent"].as_str().unwrap_or("")
    );
    let _ = here;
    Some(deny(
        &crate::strings::t("guard_intents.folder.refused", &[("path", rel)]),
        &crate::strings::t("guard_intents.folder.because", &[("owner", &owner)]),
        &[&crate::strings::t("guard_intents.folder.step", &[])],
        &crate::strings::t("guard_intents.folder.worked", &[]),
    ))
}

/// A session tied to an intent writes its drafts and pages in its intent's folders, not in the shared
/// `.bf/drafts/` or `.bf/pages/` of the workspace: the refusal names the folder it writes (D-53, J17).
fn shared_drafts_denial(table: &Value, rel: &str) -> Option<Decision> {
    let low = rel.to_lowercase();
    let shared = [".bf/drafts", ".bf/pages"]
        .iter()
        .any(|d| low == *d || low.starts_with(&format!("{d}/")));
    if !shared || entry_of_path(table, rel).is_some() {
        return None;
    }
    let Tie::Intent { space, intent, .. } = session_tie(table) else {
        return None;
    };
    let entry = table["intents"].as_array()?.iter().find(|e| {
        e["space"].as_str() == Some(space.as_str()) && e["intent"].as_str() == Some(intent.as_str())
    })?;
    let drafts = entry["drafts"].as_str().unwrap_or("");
    let pages = entry["pages"].as_str().unwrap_or("");
    Some(deny(
        &crate::strings::t("guard_intents.shared.refused", &[("path", rel)]),
        &crate::strings::t(
            "guard_intents.shared.because",
            &[("intent", &format!("{space}/{intent}"))],
        ),
        &[&crate::strings::t(
            "guard_intents.shared.step",
            &[("drafts", drafts), ("pages", pages)],
        )],
        &crate::strings::t("guard_intents.shared.worked", &[]),
    ))
}

/// The refusal of a write from the working copy of one intent into the working copy of another (R-12).
/// How many intents of the table have a unit at work (every intent lists its checkpoints' copies, which
/// a builder does not work in until a unit has started).
fn intents_with_copies(table: &Value) -> usize {
    table["sections"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    s["worktrees"].as_array().is_some_and(|w| {
                        w.iter().any(|r| {
                            r["kind"] == "unit"
                                // An open checkpoint fix is work too: its copy takes writes.
                                || (r["kind"] == "checkpoint"
                                    && (r["sync"].as_bool().unwrap_or(false)
                                        || r["files"].as_array().is_some_and(|f| !f.is_empty())))
                        })
                    })
                })
                .count()
        })
        .unwrap_or(0)
}

fn across_intents_denial(
    table: &Value,
    cwd: &str,
    here: &Zone,
    zone: &Zone,
    raw: &str,
) -> Option<Decision> {
    // Where the call comes from: the working copy it runs in, or, for a builder agent whose folder is the
    // workspace root, the intent its session is tied to.
    let builder = ROLE.with(|r| r.get()) == 1;
    let mine = if here.kind != "main" && here.other_intent_than(zone) {
        Some(format!("{}/{}", here.space, here.intent))
    } else if (builder || here.kind == "main") && !zone.intent.is_empty() {
        // A call from the main checkout, of any role, and a builder agent wherever it runs, are told
        // by the intent their session is tied to.
        match session_tie(table) {
            Tie::Intent { space, intent, .. } if space != zone.space || intent != zone.intent => {
                Some(format!("{space}/{intent}"))
            }
            Tie::Intent { .. } => None,
            // A session with no session id (the harness never sends one), with several intents at work,
            // writes only in the working copy it runs in: the guard cannot tell which intent it serves.
            // With one intent at work the old rule stands.
            _ if intents_with_copies(table) > 1 && under(cwd, &zone.base).is_none() => {
                Some(crate::strings::t("guard_intents.across.untied", &[]))
            }
            _ => None,
        }
    } else {
        None
    }?;
    Some(deny(
        &crate::strings::t("guard_intents.across.refused", &[("path", raw)]),
        &crate::strings::t(
            "guard_intents.across.because",
            &[
                ("base", cwd),
                ("mine", &mine),
                ("other", zone.base.as_str()),
                ("theirs", &format!("{}/{}", zone.space, zone.intent)),
            ],
        ),
        &[&crate::strings::t("guard_intents.across.step", &[])],
        &crate::strings::t("guard_intents.across.worked", &[]),
    ))
}

fn check_write(table: &Value, cwd: &str, raw: &str) -> Decision {
    // The harness's own folders: by the text as written and with `.` and `..` taken out; then by where
    // the path leads (the real path, read from the path as written). A place of the transcript folder a
    // write may land on (a project's memory folder) is judged by where it leads.
    let abs = resolve(raw, cwd);
    if harness_text(raw) && !transcript_write_ok(table, &abs) {
        return harness_denial();
    }
    if in_state(table, &abs) {
        return state_denial();
    }
    if in_transcripts(table, &abs) {
        return transcript_denial();
    }
    if let Some(d) = copy_denial(table, &abs, raw, cwd) {
        return d;
    }
    let root = table["root"].as_str().unwrap_or("");
    let zone = zone_of(table, &abs);
    let here = zone_of(table, cwd);
    if zone.kind == "main" {
        // A code repository that lies outside the workspace: nobody writes git's hooks or config there,
        // and a worker does not write into the repository's own checkout (the human edits it freely).
        if let Some(repo) = repo_containing(table, &abs) {
            let rel = under(&abs, &repo).unwrap_or("");
            let low = rel.to_lowercase();
            if low == ".git/config" || low == ".git/hooks" || low.starts_with(".git/hooks/") {
                return deny(
                    &strings::t("sweep_core.guard.check_write.1", &[("rel", rel)]),
                    &strings::t("sweep_core.guard.check_write.2", &[]),
                    &[&crate::strings::t("guard_recommended.protected.step", &[])],
                    &crate::strings::t("guard_recommended.protected.worked", &[]),
                );
            }
            if here.kind == "unit" || here.kind == "checkpoint" {
                return deny(
                    &strings::t("sweep_core.guard.check_write.3", &[("raw", raw)]),
                    &strings::t(
                        "sweep_core.guard.check_write.4",
                        &[
                            ("repo", &repo.to_string()),
                            ("base", &here.base.to_string()),
                        ],
                    ),
                    &[&strings::t("sweep_core.guard.check_write.5", &[])],
                    &strings::t("sweep_core.guard.check_write.6", &[]),
                );
            }
            return allow();
        }
        let Some(rel) = under(&abs, root) else {
            // Outside the project. A builder in a working copy writes nothing there but scratch places.
            if (here.kind == "unit" || here.kind == "checkpoint") && !is_scratch(&abs) {
                return deny(
                    &strings::t("sweep_core.guard.check_write.3", &[("raw", raw)]),
                    &crate::strings::t(
                        "guard_recommended.outside_project.because",
                        &[("base", here.base.as_str())],
                    ),
                    &[&crate::strings::t(
                        "guard_recommended.outside_project.step",
                        &[],
                    )],
                    &crate::strings::t("guard_recommended.outside_project.worked", &[]),
                );
            }
            return allow();
        };
        if has_lookalike(rel) {
            return deny(
                &strings::t("sweep_core.guard.check_write.7", &[("rel", rel)]),
                &crate::strings::t("guard_recommended.lookalike.because", &[]),
                &[&crate::strings::t("guard_recommended.lookalike.step", &[])],
                &crate::strings::t("guard_recommended.lookalike.worked", &[]),
            );
        }
        if rel.to_lowercase() == ".bf/work" || rel.to_lowercase().starts_with(".bf/work/") {
            return deny(
                &strings::t("sweep_core.guard.check_write.3", &[("raw", raw)]),
                &strings::t("sweep_core.guard.check_write.8", &[]),
                &[&strings::t("sweep_core.guard.check_write.9", &[])],
                &strings::t("sweep_core.guard.check_write.10", &[]),
            );
        }
        let from_main = here.kind == "main";
        if here.kind != "unit" && is_open_rel(table, rel, from_main) {
            return allow();
        }
        if let Some(d) = intent_folder_denial(table, rel, &here) {
            return d;
        }
        if let Some(d) = shared_drafts_denial(table, rel) {
            return d;
        }
        if is_protected_rel(table, rel) || is_protected_write_rel(table, rel) {
            return deny(
                &strings::t("sweep_core.guard.check_write.7", &[("rel", rel)]),
                &strings::t("sweep_core.guard.check_write.11", &[]),
                &[
                    &strings::t("sweep_core.guard.check_write.12", &[]),
                    &strings::t("sweep_core.guard.check_write.13", &[]),
                ],
                &strings::t("sweep_core.guard.check_write.14", &[]),
            );
        }
        if here.kind == "unit" || (here.kind == "checkpoint" && here.sync && !here.files.is_empty())
        {
            return deny(
                &strings::t("sweep_core.guard.check_write.7", &[("rel", rel)]),
                &strings::t("sweep_core.guard.check_write.15", &[("id", here.id)]),
                &[&strings::t(
                    "sweep_core.guard.check_write.16",
                    &[("base", &here.base.to_string())],
                )],
                &strings::t("sweep_core.guard.check_write.6", &[]),
            );
        }
        return allow();
    }
    let rel = under(&abs, &zone.base).unwrap_or("");
    if has_lookalike(rel) {
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.17",
                &[("rel", rel), ("id", zone.id)],
            ),
            &crate::strings::t("guard_recommended.lookalike.because", &[]),
            &[&crate::strings::t("guard_recommended.lookalike.step", &[])],
            &crate::strings::t("guard_recommended.lookalike.worked", &[]),
        );
    }
    let low_rel = rel.to_lowercase();
    if is_protected_in_wc(table, rel) || low_rel == ".git" || low_rel.starts_with(".git/") {
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.17",
                &[("rel", rel), ("id", zone.id)],
            ),
            &strings::t("sweep_core.guard.check_write.18", &[]),
            &[&crate::strings::t("guard_recommended.protected.step", &[])],
            &crate::strings::t("guard_recommended.protected.worked", &[]),
        );
    }
    if let Some(d) = across_intents_denial(table, cwd, &here, &zone, raw) {
        return d;
    }
    if zone.kind == "review" {
        // Its check runs become the checkpoint's receipts, so only the reviewer working in it writes there.
        if here.kind == "review" && here.base.eq_ignore_ascii_case(&zone.base) {
            return allow();
        }
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.17",
                &[("rel", rel), ("id", zone.id)],
            ),
            &strings::t("sweep_core.guard.check_write.19", &[]),
            &[
                &strings::t("sweep_core.guard.check_write.20", &[]),
                &strings::t("sweep_core.guard.check_write.21", &[]),
            ],
            &strings::t("sweep_core.guard.check_write.22", &[]),
        );
    }
    // The list is a recommendation only for a session that works in this very copy (D-115, D-116); a
    // session anywhere else keeps the old rule.
    let mut same_copy = builder_in_copy(cwd, &zone.base);
    if same_copy
        && ROLE.with(|r| r.get()) == 1
        && table["sections"].is_array()
        && intents_with_copies(table) > 1
    {
        // A builder agent is taken for the builder of the copy only when its session is tied to the
        // intent that copy belongs to; any other builder is held to the copy it runs in, and elsewhere
        // to the files of the list (R-12).
        let tied_here = matches!(session_tie(table),
            Tie::Intent { space, intent, .. } if space == zone.space && intent == zone.intent);
        if !tied_here {
            same_copy = under(cwd, &zone.base).is_some();
        }
    }
    if zone.kind == "checkpoint" && zone.sync && !zone.files.is_empty() && same_copy {
        // An open sync (its resolver) or an open checkpoint fix: the builder writes any file of this
        // working copy that is not protected.
        return allow();
    }
    if zone.kind == "checkpoint" {
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.23",
                &[("rel", rel), ("id", zone.id)],
            ),
            &strings::t("sweep_core.guard.check_write.24", &[]),
            &[
                &strings::t("sweep_core.guard.check_write.25", &[]),
                &strings::t("sweep_core.guard.check_write.26", &[]),
            ],
            &strings::t("sweep_core.guard.check_write.27", &[]),
        );
    }
    if here.kind == "unit" && !here.base.eq_ignore_ascii_case(&zone.base) {
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.17",
                &[("rel", rel), ("id", zone.id)],
            ),
            &strings::t("sweep_core.guard.check_write.28", &[("id", here.id)]),
            &[&strings::t(
                "sweep_core.guard.check_write.29",
                &[("base", &here.base.to_string())],
            )],
            &strings::t("sweep_core.guard.check_write.6", &[]),
        );
    }
    if !zone.at_work {
        return deny(
            &strings::t(
                "sweep_core.guard.check_write.17",
                &[("rel", rel), ("id", zone.id)],
            ),
            &crate::strings::t("guard_recommended.idle.because", &[("id", zone.id)]),
            &[&crate::strings::t("guard_recommended.idle.step", &[])],
            &crate::strings::t("guard_recommended.idle.worked", &[]),
        );
    }
    // A unit at work (the table holds only those): its list is a recommendation, not a limit, for the
    // session that works in the copy. Any other session writes only the listed files.
    if !same_copy && !zone.files.iter().any(|g| util::path_matches(g, rel)) {
        return deny(
            &strings::t("sweep_core.guard.check_write.7", &[("rel", rel)]),
            &crate::strings::t(
                "guard_recommended.foreign.because",
                &[("id", zone.id), ("base", here.base.as_str())],
            ),
            &[&crate::strings::t("guard_recommended.foreign.step", &[])],
            &crate::strings::t("guard_recommended.foreign.worked", &[]),
        );
    }
    allow()
}

// ---------------------------------------------------------------- shell commands
//
// The shell rules work on the parsed command (see `shellparse`): the programs, their arguments, the
// redirects and the working directory after each `cd`. They ask where a command would write, delete or
// run, each resolved to a path, and never whether a word occurs in the text. Heredoc bodies and quoted
// strings are data.

fn basename(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

fn git_sub(w: &[String]) -> Option<(usize, &str)> {
    let mut i = 1;
    while i < w.len() {
        match w[i].as_str() {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => i += 2,
            x if x.starts_with('-') => i += 1,
            x => return Some((i, x)),
        }
    }
    None
}

/// The main checkouts of the code repositories that are not the project folder.
fn other_repos(table: &Value) -> Vec<String> {
    let root = table["root"].as_str().unwrap_or("");
    table["repos"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r["path"].as_str())
                .filter(|p| *p != root && !p.is_empty())
                .map(|p| p.trim_end_matches('/').to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Is the path inside the git folder of a code repository (its hooks, its config and the rest of it)?
fn in_repo_git(table: &Value, abs: &str) -> bool {
    other_repos(table).iter().any(|p| {
        under(abs, p).is_some_and(|rel| {
            rel.to_lowercase() == ".git" || rel.to_lowercase().starts_with(".git/")
        })
    })
}

/// Does a path that is protected (in the project root or in any working copy) get named?
fn is_protected_abs(table: &Value, abs: &str) -> bool {
    if in_repo_git(table, abs) {
        return true;
    }
    let root = table["root"].as_str().unwrap_or("");
    if let Some(rel) = under(abs, root) {
        if rel.to_lowercase() == ".bf/work" || rel.to_lowercase().starts_with(".bf/work/") {
            // A working copy: its own factory/ copy is protected, its source is not.
        } else if !is_open_rel(table, rel, true) && is_protected_rel(table, rel) {
            return true;
        }
    }
    if let Some(ws) = table["worktrees"].as_array() {
        for w in ws {
            let Some(base) = w["path"].as_str() else {
                continue;
            };
            if let Some(rel) = under(abs, base) {
                if is_protected_in_wc(table, rel) {
                    return true;
                }
            }
        }
    }
    protected_in_copy(table, abs).is_some_and(|(_, rel)| !open_in_copy(table, &rel, ""))
}

/// `is_protected_abs`, and the `protected_write` places of the project for every reach but running a
/// script of a skill.
fn is_protected_for(table: &Value, abs: &str, reach: Option<Reach>) -> bool {
    is_protected_abs(table, abs) || in_protected_write(table, abs, reach)
}

/// The state folder or the folder above it.
fn in_state_or_base(table: &Value, abs: &str) -> bool {
    in_state(table, abs)
        || state_base(table)
            .map(|b| under(abs, b).is_some())
            .unwrap_or(false)
}

/// Programs that run code given as text: a script on standard input, after `-c` or `-e`, or a file.
fn is_interpreter(b: &str) -> bool {
    b.starts_with("python")
        || matches!(
            b,
            "node"
                | "nodejs"
                | "deno"
                | "bun"
                | "ruby"
                | "perl"
                | "php"
                | "lua"
                | "awk"
                | "gawk"
                | "mawk"
                | "Rscript"
        )
}

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

/// Programs that write or delete every path they are given.
const WRITERS: &[&str] = &[
    "rm", "tee", "chmod", "chown", "truncate", "touch", "mkdir", "rmdir", "unlink", "shred",
    "patch", "mkfifo", "mknod", "mktemp", "sponge",
];
/// The compressors write a file next to the one they are given (or replace it), unless they print to
/// standard output.
const COMPRESSORS: &[&str] = &[
    "gzip",
    "bzip2",
    "xz",
    "zstd",
    "lzma",
    "compress",
    "gunzip",
    "bunzip2",
    "unxz",
    "unzstd",
    "uncompress",
    "lz4",
    "brotli",
];
/// The line editors and full screen editors write the files they are given.
const EDITORS: &[&str] = &[
    "ed", "ex", "vi", "vim", "nvim", "view", "nano", "pico", "emacs", "red",
];
/// Programs whose last argument (or `-t dir`) is where they write.
const COPIERS: &[&str] = &["cp", "ln", "install", "rsync"];

/// The words of a text that look like a real path: absolute, from home, or climbing out of the folder.
/// Plain words, relative names and source text are not paths.
fn text_paths(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || "\"'`()<>|&;=,{}[]:".contains(c))
        .filter(|t| {
            t.starts_with('/')
                || *t == "~"
                || t.starts_with("~/")
                || t.starts_with("$HOME/")
                || (t.starts_with("../") && !t.trim_end_matches('/').ends_with(".."))
        })
        .map(|t| t.to_string())
        .collect()
}

/// Does ruby code delete a file by what it is handed (a file object a read call returned): `File.delete(f)`,
/// `File.unlink(f)`, `FileUtils.rm(f)`, `rm_f`, `rm_r`, `rm_rf`? Only as a call on those owners: a hash key
/// `'delete'` or `list.delete(x)` is not a file delete.
///
/// Quoted text is data and is not read (`puts 'use File.delete(f)'`), except the code of a `#{ }` in a
/// double quoted string. A call is a call on its owner by `.` or `::`; `File.send(:delete, f)` and
/// `File.method(:delete)` name the same call; after `include FileUtils` (or `extend`) a bare `rm(f)` is one.
fn ruby_file_delete(code: &str) -> bool {
    const FILE_CALLS: &[&str] = &["delete", "unlink", "remove_file"];
    const UTIL_CALLS: &[&str] = &[
        "rm",
        "rm_f",
        "rm_r",
        "rm_rf",
        "remove",
        "remove_file",
        "remove_dir",
        "remove_entry",
        "remove_entry_secure",
        "safe_unlink",
    ];
    const INDIRECT: &[&str] = &[
        "send",
        "public_send",
        "__send__",
        "method",
        "public_method",
        "instance_method",
    ];
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let raw: Vec<char> = code.chars().collect();
    // The same text with the content of quoted strings blanked, one character for one.
    let mut chars = raw.clone();
    let mut i = 0;
    while i < chars.len() {
        let q = chars[i];
        if q != '"' && q != '\'' {
            i += 1;
            continue;
        }
        i += 1;
        while i < chars.len() && chars[i] != q {
            if chars[i] == '\\' {
                chars[i] = ' ';
                i += 1;
                if i < chars.len() {
                    chars[i] = ' ';
                    i += 1;
                }
                continue;
            }
            if q == '"' && chars[i] == '#' && chars.get(i + 1) == Some(&'{') {
                // Code inside an interpolation stays code.
                let mut depth = 0;
                while i < chars.len() {
                    match chars[i] {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                continue;
            }
            chars[i] = ' ';
            i += 1;
        }
        i += 1;
    }
    let owner_of = |end: usize| -> String {
        chars[..end]
            .iter()
            .rev()
            .take_while(|c| is_word(**c))
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    };
    // `include FileUtils`: its methods are then called bare.
    let mut bare_utils = false;
    let mut i = 0;
    while i < chars.len() {
        if !is_word(chars[i]) || (i > 0 && is_word(chars[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_word(chars[i]) {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        if matches!(name.as_str(), "include" | "extend") {
            let mut k = i;
            while k < chars.len()
                && (chars[k].is_whitespace() || chars[k] == ':' || chars[k] == '(')
            {
                k += 1;
            }
            let w: String = chars[k..].iter().take_while(|c| is_word(**c)).collect();
            if w == "FileUtils" {
                bare_utils = true;
            }
        }
    }
    let mut i = 0;
    while i < chars.len() {
        if !is_word(chars[i]) || (i > 0 && is_word(chars[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_word(chars[i]) {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        let dot = start >= 1 && chars[start - 1] == '.';
        let colons = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
        let called = match chars.get(i) {
            Some('(') => true,
            Some(c) => c.is_whitespace(),
            None => false,
        };
        if !dot && !colons {
            // A bare call of a `FileUtils` method after it was included.
            if bare_utils && called && UTIL_CALLS.contains(&name.as_str()) {
                return true;
            }
            continue;
        }
        let owner = owner_of(start - if dot { 1 } else { 2 });
        let file = owner == "File";
        let utils = owner == "FileUtils";
        if !file && !utils {
            continue;
        }
        let names: &[&str] = if file { FILE_CALLS } else { UTIL_CALLS };
        if called && names.contains(&name.as_str()) {
            return true;
        }
        // `File.send(:delete, f)`, `File.method('delete')`: the name is read from the raw text.
        if INDIRECT.contains(&name.as_str()) {
            let mut k = i;
            while k < raw.len()
                && (raw[k].is_whitespace()
                    || raw[k] == '('
                    || raw[k] == ':'
                    || raw[k] == '"'
                    || raw[k] == '\'')
            {
                k += 1;
            }
            let w: String = raw[k..].iter().take_while(|c| is_word(**c)).collect();
            if names.contains(&w.as_str()) {
                return true;
            }
        }
    }
    false
}

/// A string literal of interpreter code that can stand for a path held in a variable: a word with no
/// space that is not a mode or a module name. It is judged as a write when the code deletes or changes a
/// file by whatever it is handed (`f = File.open('a'); File.delete(f)`, `fs.rmSync(p)`).
fn literals_for_unnamed_writes(code: &str, dir: &Option<String>) -> Vec<String> {
    // The word before the open call that the position `before` ends inside.
    fn enclosing_call(before: &str) -> Option<String> {
        let c: Vec<char> = before.chars().collect();
        let mut depth = 0i32;
        for k in (0..c.len()).rev() {
            match c[k] {
                ')' => depth += 1,
                '(' if depth > 0 => depth -= 1,
                '(' => {
                    let mut w: Vec<char> = c[..k]
                        .iter()
                        .rev()
                        .take_while(|ch| ch.is_alphanumeric() || **ch == '_')
                        .copied()
                        .collect();
                    w.reverse();
                    return Some(w.into_iter().collect());
                }
                _ => {}
            }
        }
        None
    }
    let keep = |lit: &str, before: &str| -> bool {
        // A printed word (`'done'`, `'ok.'`) is not a path: it holds a `/`, a name after a dot (a file
        // extension), or names an entry on disk.
        let ext = lit.rsplit_once('.').map_or("", |x| x.1);
        // A name after a dot counts as an extension when it holds a letter (`v1.2` and `0.2.1` are
        // version numbers), or when the literal is handed to a file call.
        const FILE_CALLS: &[&str] = &[
            "open",
            "opensync",
            "remove",
            "unlink",
            "unlinksync",
            "rename",
            "renamesync",
            "replace",
            "rmsync",
            "rmtree",
            "rmdir",
            "truncate",
            "truncatesync",
            "writefile",
            "writefilesync",
            "appendfile",
            "appendfilesync",
            "readfile",
            "readfilesync",
            "delete",
            "copy",
            "copy2",
            "copyfile",
            "copyfilesync",
            "move",
            "chmod",
            "chown",
            "file",
            "path",
            "symlink",
            "link",
        ];
        let to_file_call =
            enclosing_call(before).is_some_and(|w| FILE_CALLS.contains(&w.to_lowercase().as_str()));
        let path_like = lit.contains('/')
            || (!ext.is_empty()
                && ext.chars().all(|c| c.is_alphanumeric())
                && (ext.chars().any(|c| c.is_alphabetic()) || to_file_call))
            || target_abs(lit, dir).is_some_and(|a| std::path::Path::new(&a).exists());
        path_like && {
            let b = before.trim_end().trim_end_matches('(').trim_end();
            let loads = ["require", "require_relative", "import", "from", "load"]
                .iter()
                .any(|w| b.ends_with(w));
            !lit.is_empty()
                && lit.len() <= 512
                && !lit
                    .chars()
                    .any(|c| c.is_whitespace() || c == '#' || c == '%')
                && !lit.starts_with('/')
                && !lit.starts_with('~')
                && !lit.starts_with("$HOME")
                && !lit.starts_with("../")
                && !(lit.len() <= 3 && lit.chars().all(|c| "rwabxt+U".contains(c)))
                && !loads
        }
    };
    let mut out: Vec<String> = string_literals(code)
        .into_iter()
        .filter(|(lit, before, _)| {
            // A component of a path-joining call is not a path by itself; the joined path is judged below.
            enclosing_call(before).is_none_or(|w| w != "join") && keep(lit, before)
        })
        .map(|l| l.0)
        .collect();
    // `os.path.join('src', 'a.rs')`, `path.join(...)`, `File.join(...)`: arguments that are all literals
    // make one path.
    let mut from = 0;
    while let Some(at) = code[from..].find("join(") {
        let open = from + at + 5;
        from = open;
        let Some(len) = code[open..].find(')') else {
            break;
        };
        let parts: Vec<&str> = code[open..open + len].split(',').map(str::trim).collect();
        let lits: Vec<&str> = parts
            .iter()
            .filter_map(|p| {
                let q = p.chars().next()?;
                (p.len() >= 2 && (q == '\'' || q == '"') && p.ends_with(q))
                    .then(|| &p[1..p.len() - 1])
            })
            .collect();
        if !lits.is_empty() && lits.len() == parts.len() {
            let joined = lits.join("/");
            if keep(&joined, "") {
                out.push(joined);
            }
        }
    }
    out
}

/// The code with each delete call that is given a string literal first (`os.remove('a')`,
/// `fs.rmSync('a')`) renamed, so the call is not read as one that names no path: the literal is its path.
fn mask_literal_deletes(code: &str) -> String {
    const NAMES: &[&str] = &[
        "remove",
        "unlink",
        "unlinksync",
        "rmsync",
        "rm",
        "rmdir",
        "rmdirsync",
        "rmtree",
    ];
    let c: Vec<char> = code.chars().collect();
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if !is_word(c[i]) {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let s = i;
        while i < c.len() && is_word(c[i]) {
            i += 1;
        }
        let w: String = c[s..i].iter().collect();
        let mut k = i;
        while k < c.len() && c[k].is_whitespace() {
            k += 1;
        }
        let literal_call = c.get(k) == Some(&'(') && {
            let mut m = k + 1;
            while m < c.len() && c[m].is_whitespace() {
                m += 1;
            }
            matches!(c.get(m), Some('\'' | '"'))
        };
        if literal_call && NAMES.contains(&w.to_lowercase().as_str()) {
            out.push_str("named_literal_delete");
        } else {
            out.push_str(&w);
        }
    }
    out
}

/// A write call whose path is a variable: `open(p, 'w')`, `fs.writeFileSync(p, x)`, `File.write(p, x)`.
/// The path is a literal held elsewhere in the code, so every path-like literal is judged as written.
fn write_through_variable(code: &str) -> bool {
    const NODE: &[&str] = &[
        "writefilesync",
        "appendfilesync",
        "writefile",
        "appendfile",
        "createwritestream",
        "truncatesync",
    ];
    let c: Vec<char> = code.chars().collect();
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut i = 0;
    while i < c.len() {
        if !is_word(c[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < c.len() && is_word(c[i]) {
            i += 1;
        }
        let w: String = c[s..i].iter().collect::<String>().to_lowercase();
        if c.get(i) != Some(&'(') {
            continue;
        }
        let mut m = i + 1;
        while m < c.len() && c[m].is_whitespace() {
            m += 1;
        }
        let before: String = c[..s].iter().collect();
        // A copy or a move writes its destination: the second argument, given as a name.
        let on_shutil = before.ends_with("shutil.");
        let on_utils = before.ends_with("FileUtils.") || before.ends_with("FileUtils::");
        let copies = matches!(w.as_str(), "copyfilesync" | "copyfile" | "cpsync" | "copy2")
            || (on_shutil && matches!(w.as_str(), "copy" | "move" | "copytree"))
            || (on_utils && matches!(w.as_str(), "cp" | "mv" | "copy" | "move" | "cp_r"));
        if copies {
            let end = c[i + 1..]
                .iter()
                .position(|ch| *ch == ')')
                .map_or(c.len(), |e| i + 1 + e);
            let args: String = c[i + 1..end].iter().collect();
            let dest = args.split(',').nth(1).map(str::trim).unwrap_or("");
            if dest
                .chars()
                .next()
                .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
            {
                return true;
            }
        }
        // `os.replace(src, dst)` renames like `os.rename`: either argument given as a name is a path held
        // in a variable.
        if w == "replace" && before.ends_with("os.") {
            let end = c[i + 1..]
                .iter()
                .position(|ch| *ch == ')')
                .map_or(c.len(), |e| i + 1 + e);
            let args: String = c[i + 1..end].iter().collect();
            if args.split(',').any(|a| {
                a.trim()
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
            }) {
                return true;
            }
        }
        // The first argument is a name, not a literal.
        if !c.get(m).is_some_and(|ch| ch.is_alphabetic() || *ch == '_') {
            continue;
        }
        let owner_file = before.ends_with("File.") || before.ends_with("IO.");
        let hit = if NODE.contains(&w.as_str()) {
            true
        } else if matches!(w.as_str(), "write" | "binwrite") {
            owner_file
        } else if w == "open" || w == "opensync" {
            // A mode given as a string after the path: `open(p, 'w')`.
            let end = c[m..]
                .iter()
                .position(|ch| *ch == ')')
                .map_or(c.len(), |e| m + e);
            let args: String = c[m..end].iter().collect();
            string_literals(&args).iter().any(|(l, _, _)| {
                !l.is_empty()
                    && l.len() <= 3
                    && l.chars().all(|ch| "rwabxt+U".contains(ch))
                    && l.chars().any(|ch| matches!(ch, 'w' | 'a' | 'x' | '+'))
            })
        } else {
            false
        };
        if hit {
            return true;
        }
    }
    false
}

/// Can this code write, delete or change a file? A call that does, a mode that opens for writing, or a
/// redirect string. Code that only reads a path it names is not a write of it.
fn code_may_write(code: &str) -> bool {
    if ruby_file_delete(code) || write_through_variable(code) {
        return true;
    }
    // Names are matched as whole words: `json.dumps` reads, `json.dump` writes to a file.
    const PREFIXES: &[&str] = &[
        "write", "append", "exec", "spawn", "popen", "unlink", "rmtree", "rmdir", "rmsync",
        "mkdir", "makedirs", "truncate", "chmod", "chown", "rename", "remove", "copy", "symlink",
        "hardlink", "extract", "unpack", "sysopen", "touch", "o_wronly", "o_rdwr", "o_trunc",
        "o_creat", "o_append",
    ];
    const EXACT: &[&str] = &[
        "move",
        "link",
        "rm",
        "linksync",
        "dump",
        "system",
        "subprocess",
        "shell",
        "connect",
        "replacesync",
    ];
    // Output streams are not files: a call on them, or a dump handed one, writes nothing to disk.
    const STREAMS: &[&str] = &[
        "sys.stdout",
        "sys.stderr",
        "process.stdout",
        "process.stderr",
    ];
    let to_stream = STREAMS.iter().any(|s| code.contains(s));
    let mut prev = "";
    let mut copy_module = false;
    for tok in code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')) {
        let before = prev;
        prev = tok;
        // `os.replace` renames a file; `text.replace` does not.
        if tok == "os.replace" || tok.ends_with(".os.replace") {
            return true;
        }
        if STREAMS.iter().any(|s| tok.starts_with(s)) {
            continue;
        }
        // The `copy` module copies objects in memory; `shutil.copy` copies files.
        if (tok == "copy" && before == "import") || (copy_module && tok.starts_with("copy.")) {
            copy_module |= tok == "copy";
            continue;
        }
        for w in tok.split('.') {
            let l = w.to_lowercase();
            if l.starts_with("removeprefix") || l.starts_with("removesuffix") {
                continue;
            }
            // `import copy` names a module; a database cursor's `execute` runs a query.
            if l.starts_with("execute") {
                continue;
            }
            if l == "dump" && to_stream {
                continue;
            }
            if EXACT.contains(&l.as_str()) || PREFIXES.iter().any(|p| l.starts_with(p)) {
                return true;
            }
        }
    }
    // The quoted pieces of the code, one scan, no copies of the text around them.
    let c: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' || c[i] == '\'' {
            let q = c[i];
            if let Some(e) = c[i + 1..].iter().position(|x| *x == q) {
                let lit: String = c[i + 1..i + 1 + e].iter().take(8).collect();
                let t = lit.trim();
                // A mode follows the path, after a comma (`open(p, 'a')`), not the open parenthesis
                // (`s.replace('a', 'b')`).
                let after_comma = c[..i].iter().rev().find(|x| !x.is_whitespace()) == Some(&',');
                if t.starts_with('>')
                    || (after_comma
                        && !t.is_empty()
                        && e <= 3
                        && t.chars().all(|c| "rwabxt+U".contains(c))
                        && t.chars().any(|c| matches!(c, 'w' | 'a' | 'x' | '+')))
                {
                    return true;
                }
                i += e + 2;
                continue;
            }
        }
        i += 1;
    }
    false
}

/// Can the code change a file by a means that names no path literal: a call that deletes, renames or
/// changes a file by whatever it is handed (it may be the object an `open` returned, `f.name`), a shell-out,
/// or a path taken from an object? Such code keeps every path it mentions judged as a write.
fn writes_without_literal(code: &str) -> bool {
    if ruby_file_delete(code) || write_through_variable(code) {
        return true;
    }
    const RISKY: &[&str] = &[
        "unlink",
        "unlinksync",
        "remove",
        "rm",
        "rmtree",
        "rmdir",
        "rmdirsync",
        "rmsync",
        "chmod",
        "chown",
        "chgrp",
        "lchmod",
        "fchmod",
        "rename",
        "renamesync",
        "truncate",
        "ftruncate",
        "utime",
        "symlink",
        "link",
        "hardlink",
        "move",
        "system",
        "popen",
        "subprocess",
        "shell",
        "spawn",
        "spawnsync",
        "run",
        "call",
        "check_call",
        "check_output",
        "name",
        "sysopen",
        "fdopen",
        "fileno",
    ];
    // An attribute `.path` of an opened object (a node stream, a ruby file) returns the path it was
    // opened with, like `.name`. `os.path.x`, `sys.path` and the `path` module are not that.
    let mut from = 0;
    while let Some(k) = code[from..].find(".path") {
        let at = from + k;
        let end = at + 5;
        from = end;
        let next = code[end..].chars().next();
        if next.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let owner: String = code[..at]
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if matches!(
            owner.as_str(),
            "os" | "sys" | "posixpath" | "ntpath" | "process"
        ) {
            continue;
        }
        return true;
    }
    // Names that are also everyday data keys or list methods: they count only as a call, and
    // `name` and `fileno` only as an attribute (`f.name`), never as a dict key or a bare word.
    const AMBIGUOUS: &[&str] = &[
        "remove", "rm", "move", "link", "call", "run", "shell", "rename", "truncate",
    ];
    // Owners whose `remove(` deletes a file; any other owner is a list or a set.
    const FILE_OWNERS: &[&str] = &[
        "os",
        "shutil",
        "fs",
        "fsp",
        "promises",
        "file",
        "fileutils",
        "dir",
        "io",
        "kernel",
        "pathlib",
        "path",
        "unlink",
    ];
    let chars: Vec<char> = code.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i < chars.len() {
        if !is_word(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_word(chars[i]) {
            i += 1;
        }
        let l: String = chars[start..i].iter().collect::<String>().to_lowercase();
        let prev = chars[..start].iter().rev().find(|c| !c.is_whitespace());
        let prev_adjacent = if start > 0 {
            Some(chars[start - 1])
        } else {
            None
        };
        let next = chars[i..].iter().find(|c| !c.is_whitespace()).copied();
        let next_adjacent = chars.get(i).copied();
        let is_call = next == Some('(');
        let is_attr = prev_adjacent == Some('.');
        if l == "name" || l == "fileno" {
            if is_attr {
                return true;
            }
            continue;
        }
        if matches!(prev_adjacent, Some('\'' | '"' | '[')) {
            continue;
        }
        if l.starts_with("exec") && !l.starts_with("execute") {
            return true;
        }
        if !RISKY.contains(&l.as_str()) {
            continue;
        }
        if AMBIGUOUS.contains(&l.as_str()) {
            if !is_call || (l == "rm" && !is_attr) {
                continue;
            }
            if (l == "remove" || l == "rm") && is_attr {
                let owner: String = chars[..start - 1]
                    .iter()
                    .rev()
                    .take_while(|c| is_word(**c))
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect::<String>()
                    .to_lowercase();
                let after_call = chars[..start - 1].last().is_some_and(|c| *c == ')');
                if !owner.is_empty() && !FILE_OWNERS.contains(&owner.as_str()) && !after_call {
                    continue;
                }
            }
            return true;
        }
        // Not ambiguous: a call, an attribute, or a ruby style call with no parenthesis. A word
        // followed by `=`, `:`, a closing bracket or a quote is a key or an argument name.
        let _ = prev;
        if is_call
            || is_attr
            || next_adjacent.is_none()
            || next_adjacent.is_some_and(|c| c.is_whitespace() || matches!(c, ';' | ',' | '.'))
        {
            return true;
        }
    }
    false
}

/// Can the code that a shell or an interpreter is handed in these arguments write? Code with a call or
/// flag that writes, a shell string with a redirect or a program that writes, an awk program with a
/// redirect. A formatter, a compile check or a reader is not.
fn handed_code_may_write(prog: &str, rest: &[String]) -> bool {
    let joined = rest.join(" ");
    if code_may_write(&joined) {
        return true;
    }
    let shell = SHELLS.contains(&prog) || prog == "eval";
    if (shell || matches!(prog, "awk" | "gawk" | "mawk")) && joined.contains('>') {
        return true;
    }
    if shell {
        let toks: Vec<&str> = joined
            .split(|c: char| c.is_whitespace() || "\"'`;|&(){}$".contains(c))
            .filter(|t| !t.is_empty())
            .collect();
        return toks.iter().any(|t| {
            let b = basename(t);
            WRITERS.contains(&b)
                || COPIERS.contains(&b)
                || matches!(b, "mv" | "dd" | "tar" | "unzip" | "tee")
                || COMPRESSORS.contains(&b)
                || EDITORS.contains(&b)
                || (b == "sed"
                    && toks
                        .iter()
                        .any(|x| x.starts_with("-i") || *x == "--in-place"))
        });
    }
    false
}

/// The paths an interpreter's command holds as text: its arguments and the script fed to it.
/// Only real paths count (absolute, from home, or climbing out of the folder). A relative word such as
/// a record's name is a file a tool only reads or a string of data; code that writes one is caught by
/// `written_literals`, which resolves the path against the working directory.
fn interpreter_paths(p: &crate::shellparse::Parsed, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut texts: Vec<&String> = args.iter().collect();
    if let Some(h) = &p.input {
        texts.push(h);
    }
    for a in texts {
        out.extend(text_paths(a));
    }
    out
}

/// Does code given to an interpreter call the command that records a human message? A call is a
/// system call, a process start or a shell-out that holds the engine's name and `human-turn`; the
/// phrase in a string that is only printed is not.
fn code_calls_human_turn(code: &str) -> bool {
    let code = without_comment_lines(code);
    // The engine's name in any case (`BF` opens the same file on a volume that ignores case).
    if !code.contains("human-turn") || !code.to_ascii_lowercase().contains("bf") {
        return false;
    }
    code_has_call(&code)
}

/// Code without its comment lines: a comment line is not code.
fn without_comment_lines(code: &str) -> String {
    code.lines()
        .filter(|l| {
            let l = l.trim_start();
            !(l.starts_with('#') || l.starts_with("//"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Does code hold a system call, a process start or a shell-out?
fn code_has_call(code: &str) -> bool {
    const CALLS: &[&str] = &[
        "system",
        "popen",
        "exec",
        "spawn",
        "subprocess",
        "check_call",
        "check_output",
        "qx",
        "shell_exec",
        "passthru",
        "Open3",
        "`",
        "%x",
        "Deno.run",
        "Deno.Command",
        "child_process",
        "Process",
        "getoutput",
        "getstatusoutput",
        "pty.",
    ];
    if CALLS.iter().any(|c| code.contains(c)) || code.contains("proc_open") {
        return true;
    }
    pipe_open_calls(code)
}

/// The string literals of code as (text, index of the opening quote, index just past the closing
/// quote), counted in characters.
fn literal_spans(c: &[char]) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' || c[i] == '\'' {
            let q = c[i];
            if let Some(e) = c[i + 1..].iter().position(|x| *x == q) {
                let lit: String = c[i + 1..i + 1 + e].iter().collect();
                out.push((lit, i, i + 2 + e));
                i += e + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The string literals of code, without their quotes, with the text just before and after each.
fn string_literals(code: &str) -> Vec<(String, String, String)> {
    let c: Vec<char> = code.chars().collect();
    literal_spans(&c)
        .into_iter()
        .map(|(lit, s, e)| (lit, c[..s].iter().collect(), c[e..].iter().collect()))
        .collect()
}

/// The first string literal inside the call that ends just before `.method`: `Path('a')` in
/// `Path('a').write_text('x')`. `before` ends with the closing parenthesis.
fn receiver_literal(before: &[char]) -> Option<String> {
    let mut depth = 0i32;
    let mut start = None;
    for k in (0..before.len()).rev() {
        match before[k] {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    start = Some(k);
                    break;
                }
            }
            _ => {}
        }
    }
    let s: String = before[start? + 1..before.len() - 1].iter().collect();
    string_literals(&s).into_iter().map(|l| l.0).next()
}

/// What an extra call does with the paths it is given.
#[derive(Clone, Copy)]
enum Extra {
    /// Writes the destination, deletes the source: both are judged.
    Move,
    /// Makes a link: the path it names and the one it points at are both judged.
    Link,
    /// Writes only its destination.
    Copy,
    /// Writes its first path.
    Write,
    /// A path object opened with a write mode: the receiver is the path.
    OpenMode,
}

fn is_fs_module(r: &str) -> bool {
    matches!(
        r,
        "fs" | "node:fs" | "fs/promises" | "node:fs/promises" | "fs-extra" | "os" | "shutil"
    )
}

/// The word before the dot that precedes the name at `i`: `os` in `os.replace`.
fn qualifier(b: &[char], i: usize) -> Option<String> {
    if i < 2 || b[i - 1] != '.' {
        return None;
    }
    let mut s = i - 1;
    while s > 0 && (b[s - 1].is_alphanumeric() || b[s - 1] == '_') {
        s -= 1;
    }
    let q: String = b[s..i - 1].iter().collect();
    (!q.is_empty()).then_some(q)
}

/// Is the receiver (ending with its closing parenthesis) a path object: `Path('a')`, `Pathname.new(...)`?
fn receiver_is_path(before: &[char]) -> bool {
    let mut depth = 0i32;
    let mut open = None;
    for k in (0..before.len()).rev() {
        match before[k] {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    open = Some(k);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(o) = open else { return false };
    let mut s = o;
    while s > 0 && (before[s - 1].is_alphanumeric() || before[s - 1] == '_') {
        s -= 1;
    }
    let ctor: String = before[s..o].iter().collect();
    matches!(
        ctor.as_str(),
        "Path" | "PurePath" | "PosixPath" | "WindowsPath" | "new" | "Pathname"
    )
}

/// Calls beside the plain ones: a move, copy or link of a module, a path object's method, and a path
/// object opened with a mode. The ambiguous names (`replace`, `move`, `copy`, `link`) count only on a
/// module or a path object, so `'abc'.replace('a','b')` is not a write.
fn extra_kind(name: &str, qual: &str, recv_mod: bool, recv_path: bool) -> Option<Extra> {
    let fs = recv_mod || matches!(qual, "os" | "shutil" | "fs" | "fse" | "fsp" | "promises");
    let ruby_file = matches!(qual, "File" | "IO");
    let utils = qual == "FileUtils";
    match name {
        "open" if recv_path => Some(Extra::OpenMode),
        "replace" | "move" if fs || recv_path => Some(Extra::Move),
        "copy" if fs => Some(Extra::Copy),
        "copy" if recv_path => Some(Extra::Copy),
        "cpSync" | "cp" if fs => Some(Extra::Copy),
        "symlink" | "link" | "symlinkSync" | "linkSync" if fs => Some(Extra::Link),
        "symlink_to" | "hardlink_to" | "link_to" if recv_path => Some(Extra::Link),
        "write" | "binwrite" | "delete" | "unlink" if ruby_file => Some(Extra::Write),
        "cp" | "cp_r" | "copy" if utils => Some(Extra::Copy),
        "mv" | "move" if utils => Some(Extra::Move),
        "ln" | "ln_s" | "ln_sf" if utils => Some(Extra::Link),
        "rm" | "rm_f" | "rm_r" | "rm_rf" | "remove" | "touch" | "mkdir" | "mkdir_p" if utils => {
            Some(Extra::Write)
        }
        _ => None,
    }
}

/// The text of a call's arguments, up to the parenthesis that closes it: inner parentheses (`open(('a'),
/// 'w')`) are part of it and quoted text is skipped over.
fn call_args(rest: &str) -> String {
    let mut depth = 1i32;
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for ch in rest.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            },
        }
        out.push(ch);
    }
    out
}

/// The paths that code written for an interpreter opens for writing or deletes, where the path is a
/// string literal in the call (`open('a', 'w')`, `Path('a').write_text`, `writeFileSync('a', ...)`,
/// `os.remove('a')`, perl's `open(F, '>a')` and `open(F, '>', 'a')`). Only these calls count: a path that
/// is read, or that is only text, is not a write.
fn written_literals(code: &str) -> Vec<String> {
    const CALLS: &[&str] = &[
        "write_text",
        "write_bytes",
        "writeFileSync",
        "writeFile",
        "appendFileSync",
        "appendFile",
        "createWriteStream",
        "unlinkSync",
        "rmSync",
        "mkdirSync",
        "renameSync",
        "copyFileSync",
        "unlink",
        "remove",
        "rmtree",
        "rename",
        "copyfile",
        "copy2",
        "copytree",
        "truncate",
        "mkdir",
        "makedirs",
        "mkdir_p",
        "touch",
        "rmdir",
    ];
    let mut out = Vec::new();
    let b: Vec<char> = code.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i < b.len() {
        if !is_word(b[i]) || (i > 0 && is_word(b[i - 1])) {
            i += 1;
            continue;
        }
        let mut e = i;
        while e < b.len() && is_word(b[e]) {
            e += 1;
        }
        let name: String = b[i..e].iter().collect();
        let mut j = e;
        while j < b.len() && b[j] == ' ' {
            j += 1;
        }
        let has_recv = i >= 2 && b[i - 1] == '.' && b[i - 2] == ')';
        let qual = qualifier(&b, i);
        let recv_lit = if has_recv {
            receiver_literal(&b[..i - 1])
        } else {
            None
        };
        let recv_mod = recv_lit.as_deref().is_some_and(is_fs_module);
        let recv_path = has_recv && !recv_mod && receiver_is_path(&b[..i - 1]);
        let extra = extra_kind(&name, qual.as_deref().unwrap_or(""), recv_mod, recv_path);
        // A name that lists, sets and files all use (`remove`, `rename`, `unlink`, `truncate`, `mkdir`,
        // `touch`, `rmdir`) is a file write only on a file module, a path object or by itself, never
        // on any other receiver (`items.remove('a')`, `classList.remove('hidden')`).
        let ambiguous = matches!(
            name.as_str(),
            "remove" | "rename" | "unlink" | "truncate" | "mkdir" | "touch" | "rmdir"
        );
        let on_file = recv_mod
            || recv_path
            || !(i > 0 && b[i - 1] == '.')
            || matches!(
                qual.as_deref().unwrap_or(""),
                "os" | "shutil"
                    | "fs"
                    | "fse"
                    | "fsp"
                    | "promises"
                    | "File"
                    | "FileUtils"
                    | "IO"
                    | "Dir"
            );
        if j < b.len()
            && b[j] == '('
            && (!ambiguous || extra.is_some() || on_file)
            && (name == "open" || extra.is_some() || CALLS.contains(&name.as_str()))
        {
            let rest: String = b[j + 1..].iter().collect();
            let args = call_args(&rest);
            let lits: Vec<String> = string_literals(&args).into_iter().map(|l| l.0).collect();
            if let Some(kind) = extra {
                let recv = if recv_path { recv_lit.clone() } else { None };
                match kind {
                    Extra::Move | Extra::Link => {
                        let n = if recv.is_some() { 1 } else { 2 };
                        out.extend(recv);
                        out.extend(lits.iter().take(n).cloned());
                    }
                    Extra::Copy => {
                        // Only the destination is written; a source is read.
                        if recv.is_some() {
                            out.extend(lits.first().cloned());
                        } else {
                            out.extend(lits.get(1).cloned());
                        }
                    }
                    Extra::Write => match recv {
                        Some(r) => out.push(r),
                        None => out.extend(lits.first().cloned()),
                    },
                    Extra::OpenMode => {
                        let writes =
                            |m: &str| m.chars().any(|c| matches!(c, 'w' | 'a' | 'x' | '+'));
                        if lits.first().is_some_and(|m| writes(m)) {
                            out.extend(recv);
                        }
                    }
                }
            } else if name == "open" {
                let writes = |m: &str| m.chars().any(|c| matches!(c, 'w' | 'a' | 'x' | '+'));
                match lits.as_slice() {
                    [m, p, ..] if m.trim_start().starts_with('>') || m.starts_with("+<") => {
                        if m.trim_start_matches(['>', '+', '<']).trim().is_empty() {
                            out.push(p.clone());
                        }
                    }
                    [p] if p.trim_start().starts_with('>') => {
                        out.push(p.trim_start_matches(['>', '+']).trim().to_string())
                    }
                    [p, m, ..]
                        if m.len() <= 3
                            && m.chars().all(|c| "rwabxt+U".contains(c))
                            && writes(m) =>
                    {
                        out.push(p.clone())
                    }
                    _ => {}
                }
            } else {
                // A method on a path object (`Path('a').write_text('x')`) names its path in the
                // receiver, not in the arguments.
                // A module (`require('fs').writeFileSync('a', x)`) is not a path: the arguments are.
                let receiver = if i >= 2 && b[i - 1] == '.' && b[i - 2] == ')' {
                    receiver_literal(&b[..i - 1]).filter(|r| {
                        !matches!(
                            r.as_str(),
                            "fs" | "node:fs"
                                | "fs/promises"
                                | "node:fs/promises"
                                | "fs-extra"
                                | "os"
                                | "shutil"
                        )
                    })
                } else {
                    None
                };
                let method_only = matches!(name.as_str(), "write_text" | "write_bytes");
                // A rename writes the destination and deletes the source; a copy only writes the
                // destination, so reading a file by copying it is not a write of the source.
                let moves = matches!(name.as_str(), "rename" | "renameSync");
                let copies = matches!(
                    name.as_str(),
                    "copyfile" | "copy2" | "copytree" | "copyFileSync"
                );
                if let Some(r) = receiver {
                    // `Path('a').rename('b')` also writes `b`; a copy leaves its receiver alone.
                    if !copies {
                        out.push(r);
                    }
                    if moves {
                        out.extend(lits.iter().take(2).cloned());
                    } else if copies {
                        // `require('fs').copyFileSync(a, b)` has a module as its receiver and
                        // names both paths; `Path('a').copy('b')` names the destination only.
                        if let Some(p) = lits.get(1).or(lits.first()) {
                            out.push(p.clone());
                        }
                    }
                } else if !method_only {
                    if moves {
                        out.extend(lits.iter().take(2).cloned());
                    } else if copies {
                        if let Some(p) = lits.get(1) {
                            out.push(p.clone());
                        }
                    } else if let Some(p) = lits.first() {
                        out.push(p.clone());
                    }
                }
            }
        }
        i = e;
    }
    out.retain(|p| !p.is_empty() && !p.starts_with("/dev/"));
    out
}

/// The path literals that code only reads: the first path of a call that opens for reading (`open('a')`,
/// `open('a', 'rb')`, `readFileSync('a')`, `read_text`), and the source of a copy. Each comes with the
/// number of times it is read that way.
fn read_literals(code: &str) -> HashMap<String, usize> {
    const READS: &[&str] = &[
        "read",
        "binread",
        "readlines",
        "foreach",
        "readFileSync",
        "readFile",
        "readdirSync",
        "readdir",
        "createReadStream",
        "statSync",
        "existsSync",
        "read_text",
        "read_bytes",
        "listdir",
        "isfile",
        "isdir",
        "exists",
        "stat",
        "load",
        "copyfile",
        "copy2",
        "copytree",
        "copy",
        "copyFileSync",
        "cpSync",
        "cp",
    ];
    let mut out: HashMap<String, usize> = HashMap::new();
    let b: Vec<char> = code.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i < b.len() {
        if !is_word(b[i]) || (i > 0 && is_word(b[i - 1])) {
            i += 1;
            continue;
        }
        let mut e = i;
        while e < b.len() && is_word(b[e]) {
            e += 1;
        }
        let name: String = b[i..e].iter().collect();
        let mut j = e;
        while j < b.len() && b[j] == ' ' {
            j += 1;
        }
        if j < b.len() && b[j] == '(' && (name == "open" || READS.contains(&name.as_str())) {
            let rest: String = b[j + 1..].iter().collect();
            let args_text = call_args(&rest);
            let lits: Vec<String> = string_literals(&args_text)
                .into_iter()
                .map(|l| l.0)
                .collect();
            let reads =
                |m: &str| m.len() <= 3 && m.chars().all(|c| "rbtU".contains(c)) && !m.is_empty();
            let first_is_read = if name == "open" {
                match lits.as_slice() {
                    // `os.open(p, os.O_WRONLY)` has one literal and a flag: only a bare path is a read.
                    [_] => !args_text.contains(','),
                    [_, m, ..] => reads(m),
                    _ => false,
                }
            } else {
                true
            };
            if first_is_read {
                if let Some(p) = lits.first() {
                    *out.entry(p.clone()).or_insert(0) += 1;
                }
            }
        }
        i = e;
    }
    out
}

/// The files an awk program prints to: `print > "a"`, `print >> "a"` and `printf(...) > "a"`, where the
/// path is a string literal. A `>` that is a comparison (no `print` before it in its statement) is not a
/// redirect.
fn awk_written(code: &str) -> Vec<String> {
    let c: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    for (i, ch) in c.iter().enumerate() {
        if *ch != '>' {
            continue;
        }
        let stmt_start = c[..i]
            .iter()
            .rposition(|x| matches!(x, '{' | ';' | '\n'))
            .map(|k| k + 1)
            .unwrap_or(0);
        let stmt: String = c[stmt_start..i].iter().collect();
        if !stmt.contains("print") {
            continue;
        }
        let mut j = i + 1;
        if c.get(j) == Some(&'>') {
            j += 1;
        }
        while c.get(j).is_some_and(|x| x.is_whitespace()) {
            j += 1;
        }
        if c.get(j) == Some(&'"') {
            let lit: String = c[j + 1..].iter().take_while(|x| **x != '"').collect();
            if !lit.is_empty() {
                out.push(lit);
            }
        }
    }
    out
}

/// The folders that code makes with a call such as `os.makedirs('a')` or `fs.mkdirSync('a')`.
fn made_literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["makedirs", "mkdirSync", "mkdir", "mkdir_p"] {
        let mut from = 0;
        while let Some(k) = code[from..].find(&format!("{name}(")).map(|k| k + from) {
            let after = &code[k + name.len() + 1..];
            let args = after.split(')').next().unwrap_or("");
            // A path object names its folder in the receiver: `Path('a').mkdir(parents=True)`.
            let before: Vec<char> = code[..k].chars().collect();
            let recv =
                if before.ends_with(&['.']) && before.len() >= 2 && before[before.len() - 2] == ')'
                {
                    receiver_literal(&before[..before.len() - 1])
                } else {
                    None
                };
            // A folder is made only by a file module, a path object or a bare call, not by any other
            // receiver (`dirs.mkdir('a')` on an object of the code's own).
            if recv.is_none() && before.last() == Some(&'.') {
                let q = qualifier(&before, before.len()).unwrap_or_default();
                if !matches!(
                    q.as_str(),
                    "os" | "shutil" | "fs" | "fse" | "fsp" | "promises" | "FileUtils" | "Dir"
                ) {
                    from = k + name.len() + 1;
                    continue;
                }
            }
            if let Some(r) = recv {
                out.push(r);
            } else if let Some(l) = string_literals(args).into_iter().map(|l| l.0).next() {
                out.push(l);
            }
            from = k + name.len() + 1;
        }
    }
    out
}

/// A program started without a call word: a pipe open (a string that starts or ends with `|` given
/// to `open`, the `-|` and `|-` modes) and the pipe forms of awk (`"cmd" | getline`, `print | "cmd"`).
fn pipe_open_calls(code: &str) -> bool {
    let c: Vec<char> = code.chars().collect();
    let lits = literal_spans(&c);
    if code.contains("open")
        && lits
            .iter()
            .any(|(l, _, _)| l.trim() == "-|" || l.trim() == "|-")
    {
        return true;
    }
    lits.iter().any(|(l, s, e)| {
        let t = l.trim();
        if !(l.contains("human-turn") && l.to_ascii_lowercase().contains("bf")) {
            return false;
        }
        t.starts_with('|')
            || t.ends_with('|')
            || c[..*s]
                .iter()
                .rev()
                .find(|x| !x.is_whitespace())
                .is_some_and(|x| *x == '|')
            || c[*e..]
                .iter()
                .find(|x| !x.is_whitespace())
                .is_some_and(|x| *x == '|')
    })
}

/// Does this word name the state folder or the variables that locate it?
fn names_state(table: &Value, w: &str) -> bool {
    if w.contains("$BF_STATE_HOME")
        || w.contains("${BF_STATE_HOME")
        || w.contains("$XDG_STATE_HOME")
        || w.contains("${XDG_STATE_HOME")
        || w.starts_with("BF_STATE_HOME=")
        || w.starts_with("XDG_STATE_HOME=")
    {
        return true;
    }
    let sd = state_dir(table);
    let pid = table["project_id"].as_str().unwrap_or("");
    !sd.is_empty()
        && (w.contains(sd)
            || (pid.len() >= 8 && w.contains(pid))
            || state_base(table)
                .map(|b| b.len() > 8 && w.contains(b))
                .unwrap_or(false))
}

fn is_home_form(t: &str) -> bool {
    t == "~" || t.starts_with("~/") || t == "$HOME" || t.starts_with("$HOME/")
}

/// A path as a command gives it, resolved from the folder it runs in. `None` when it cannot be known:
/// the path or the folder is built at run time.
fn target_abs(t: &str, dir: &Option<String>) -> Option<String> {
    let dynamic = (t.contains('$') && !is_home_form(t)) || t.contains('`');
    if dynamic {
        return None;
    }
    let relative = !(t.starts_with('/') || is_home_form(t));
    match dir {
        Some(d) => Some(resolve(t, d)),
        None if !relative => Some(resolve(t, "/")),
        None => None,
    }
}

/// Does the text of a path that cannot be resolved still name a protected folder as a segment?
fn names_protected_segment(t: &str) -> bool {
    t.split('/')
        .any(|s| matches!(s, "factory" | ".bf" | ".claude"))
}

fn is_flag(a: &str) -> bool {
    a.starts_with('-') && a.len() > 1
}

/// Options of the copiers and movers that take the next word as their value.
fn takes_value(prog: &str, a: &str) -> bool {
    match prog {
        "cp" | "mv" | "ln" => matches!(a, "-S" | "--suffix"),
        "install" => matches!(
            a,
            "-m" | "-o" | "-g" | "-S" | "--mode" | "--owner" | "--group" | "--suffix"
        ),
        "rsync" => matches!(
            a,
            "-e" | "--rsh"
                | "--exclude"
                | "--include"
                | "--filter"
                | "-f"
                | "--exclude-from"
                | "--include-from"
                | "--files-from"
                | "--rsync-path"
                | "--chmod"
                | "--log-file"
                | "--partial-dir"
                | "--backup-dir"
                | "--suffix"
                | "--compare-dest"
                | "--copy-dest"
                | "--link-dest"
                | "-T"
                | "--temp-dir"
                | "--port"
                | "--bwlimit"
                | "--timeout"
                | "--max-size"
                | "--min-size"
                | "--password-file"
                | "--usermap"
                | "--groupmap"
                | "--chown"
        ),
        _ => false,
    }
}

/// The parts of a copy, move, link, install or sync: what it reads, and where it puts it.
struct Transfer {
    sources: Vec<String>,
    /// The last word, or the folder given with `-t` / `--target-directory`.
    dest: Option<String>,
    /// The destination is a folder because `-t` said so.
    by_option: bool,
    /// `-T` / `--no-target-directory`: the destination is the thing itself, never a folder to go into.
    plain: bool,
}

fn transfer_parts(prog: &str, args: &[String]) -> Transfer {
    let mut pos: Vec<String> = Vec::new();
    let mut tdir: Option<String> = None;
    let mut plain = false;
    let mut rest_are_words = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if rest_are_words {
            pos.push(a.clone());
        } else if a == "--" {
            rest_are_words = true;
        } else if a == "-t" || a == "--target-directory" {
            tdir = it.next().cloned();
        } else if let Some(d) = a.strip_prefix("--target-directory=") {
            tdir = Some(d.to_string());
        } else if a == "--no-target-directory" || (prog != "rsync" && a == "-T") {
            plain = true;
        } else if takes_value(prog, a) {
            it.next();
        } else if is_flag(a) {
            // A bundle of short options ends with `t` when the folder follows (`cp -at dir file`), and
            // holds `T` for the no-target-folder form (`cp -rT a b`). Not for rsync, where `-t` keeps times.
            let short = a.starts_with('-') && !a.starts_with("--");
            if prog != "rsync" && short && a.len() > 2 {
                if a.ends_with('t') {
                    tdir = it.next().cloned();
                } else if a[1..].contains('T') {
                    plain = true;
                }
            }
            // `ln -n` treats a link to a folder as a file: the link itself is replaced.
            if prog == "ln" && (a == "--no-dereference" || (short && a[1..].contains('n'))) {
                plain = true;
            }
        } else {
            pos.push(a.clone());
        }
    }
    match tdir {
        Some(d) => Transfer {
            sources: pos,
            dest: Some(d),
            by_option: true,
            plain,
        },
        None => {
            // `ln` with one word makes the link `./<name>` in the working directory.
            let dest = if pos.len() > 1 || prog != "ln" {
                pos.pop()
            } else if pos.len() == 1 {
                Some(".".to_string())
            } else {
                None
            };
            Transfer {
                sources: pos,
                dest,
                by_option: false,
                plain,
            }
        }
    }
}

/// Is the destination of a transfer a folder the sources go into? By option, by a trailing slash or a
/// dot, because several sources need one, or because it is one on disk.
fn goes_into_folder(tp: &Transfer, dest: &str, dir: &Option<String>) -> bool {
    if tp.by_option {
        return true;
    }
    if tp.plain {
        return false;
    }
    let dot = dest == "." || dest == ".." || dest.ends_with("/.") || dest.ends_with("/..");
    dest.ends_with('/')
        || dot
        || tp.sources.len() > 1
        || target_abs(dest, dir).is_some_and(|a| Path::new(&a).is_dir())
}

/// Where a source ends up when it goes into a folder: the folder with the source's own name. A source
/// that stands for its contents (a trailing slash, `.`, a variable) or for several names lands as a
/// wildcard.
fn landing(dest: &str, src: &str) -> String {
    let trimmed = src.trim_end_matches('/');
    let base = trimmed.rsplit('/').next().unwrap_or("");
    let contents = src.ends_with('/')
        || base.is_empty()
        || base == "."
        || base == ".."
        || base.contains('$')
        || base.contains('`')
        // Input that `xargs` hands over and the guard cannot read.
        || base.contains('\u{1}');
    format!(
        "{}/{}",
        dest.trim_end_matches('/'),
        if contents { "*" } else { base }
    )
}

/// The paths a transfer writes: where each source lands, or the destination itself when it is a file.
/// A mover also deletes its sources, and a linker names the path it points at, so those count too.
fn transfer_targets(prog: &str, args: &[String], dir: &Option<String>) -> Vec<String> {
    let tp = transfer_parts(prog, args);
    let mut out = Vec::new();
    if prog == "mv" {
        out.extend(tp.sources.iter().cloned());
    } else if prog == "ln" {
        // The target of a symbolic link, when it is relative, is read from the folder the link is made
        // in, not from the working directory.
        let symbolic = args.iter().any(|a| {
            a == "--symbolic"
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('s'))
        });
        // With `-r` GNU ln reads the target from the working directory and writes the relative link
        // itself, so the target is judged from there.
        let from_cwd = args.iter().any(|a| {
            a == "--relative"
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('r'))
        });
        let link_dir = tp.dest.as_ref().map(|d| {
            if goes_into_folder(&tp, d, dir) {
                d.trim_end_matches('/').to_string()
            } else {
                match d.trim_end_matches('/').rsplit_once('/') {
                    Some(("", _)) => "/".to_string(),
                    Some((parent, _)) => parent.to_string(),
                    None => ".".to_string(),
                }
            }
        });
        for s in &tp.sources {
            let relative =
                !(s.starts_with('/') || is_home_form(s) || s.contains('$') || s.contains('`'));
            match (&link_dir, symbolic && relative && !from_cwd) {
                (Some(l), true) if !l.is_empty() => out.push(format!("{l}/{s}")),
                _ => out.push(s.clone()),
            }
        }
    }
    if let Some(d) = &tp.dest {
        if goes_into_folder(&tp, d, dir) {
            out.extend(tp.sources.iter().map(|s| landing(d, s)));
        } else {
            out.push(d.clone());
        }
    }
    out
}

/// The paths of the arguments of `chmod`, `chown` and the like, without the words that are not paths: the
/// mode or owner, and the values of options.
fn writer_paths(prog: &str, args: &[String]) -> Vec<String> {
    if prog == "mktemp" {
        return mktemp_targets(args);
    }
    let by_reference = args
        .iter()
        .any(|a| a == "--reference" || a.starts_with("--reference="));
    let valued: &[&str] = match prog {
        "truncate" => &["-s", "--size", "-r", "--reference"],
        "mkdir" => &["-m", "--mode"],
        "touch" => &["-t", "-d", "--date", "-r", "--reference"],
        _ => &[],
    };
    let mut out = Vec::new();
    // The first word of `chmod` and `chown` is the mode or the owner, not a path.
    let mut mode_given = !matches!(prog, "chmod" | "chown") || by_reference;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if valued.contains(&a.as_str()) {
            it.next();
        } else if is_flag(a) {
            // A mode that removes permission (`-w`, `-x`) looks like an option; no option of `chmod`
            // is spelled with only these letters.
            if prog == "chmod" && !mode_given && a[1..].chars().all(|c| "rwxXstugoa".contains(c)) {
                mode_given = true;
            }
        } else if !mode_given {
            mode_given = true;
        } else {
            out.push(a.clone());
        }
    }
    out
}

/// The long options of `mktemp` (GNU, and the newer BSD).
const MKTEMP_LONG: &[&str] = &[
    "--directory",
    "--dry-run",
    "--quiet",
    "--suffix",
    "--tmpdir",
    "--help",
    "--version",
];

/// The temporary folder as a word the guard reads: the value of `TMPDIR` when the command line assigns
/// it, else the session's own temporary folder.
fn mktemp_tmp_word() -> String {
    let own = std::env::var("TMPDIR")
        .ok()
        .map(|t| t.trim_end_matches('/').to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "/tmp".to_string());
    format!("${{TMPDIR:-{own}}}")
}

/// One reading of the words of `mktemp`: the paths it makes (the folder joined with the template), and
/// the first thing in the line that cannot be read, as a key of the strings and the word. GNU reads `-t`
/// as a flag; BSD reads it with a value, the prefix of a name.
fn mktemp_reading(args: &[String], bsd_t: bool) -> (Vec<String>, Option<(&'static str, String)>) {
    let mut dirs: Vec<String> = Vec::new();
    let mut use_tmp = false;
    let mut suffix = String::new();
    let mut prefix: Option<String> = None;
    let mut templates: Vec<String> = Vec::new();
    let mut ended = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if ended || a == "-" || !a.starts_with('-') {
            templates.push(a.clone());
            continue;
        }
        if !templates.is_empty() {
            return (Vec::new(), Some(("guard.mktemp.late", a.clone())));
        }
        if a == "--" {
            ended = true;
            continue;
        }
        if a.starts_with("--") {
            let (name, val) = match a.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (a.as_str(), None),
            };
            let exact = MKTEMP_LONG.iter().copied().find(|f| *f == name);
            let hits: Vec<&str> = MKTEMP_LONG
                .iter()
                .copied()
                .filter(|f| long_option(name, f, 3))
                .collect();
            let one = match (exact, hits.as_slice()) {
                (Some(e), _) => e,
                (None, [h]) => h,
                (None, []) => return (Vec::new(), Some(("guard.mktemp.unknown", a.clone()))),
                _ => return (Vec::new(), Some(("guard.mktemp.ambiguous", a.clone()))),
            };
            match one {
                "--suffix" => {
                    let v = match val {
                        Some(v) => v.to_string(),
                        None => {
                            i += 1;
                            match args.get(i - 1) {
                                Some(v) => v.clone(),
                                None => {
                                    return (Vec::new(), Some(("guard.mktemp.value", a.clone())))
                                }
                            }
                        }
                    };
                    suffix = v;
                }
                "--tmpdir" => match val {
                    None | Some("") => use_tmp = true,
                    Some(d) => dirs.push(d.to_string()),
                },
                _ => {
                    if val.is_some() {
                        return (Vec::new(), Some(("guard.mktemp.unknown", a.clone())));
                    }
                }
            }
            continue;
        }
        let body = &a[1..];
        for (k, c) in body.char_indices() {
            let rest = &body[k + c.len_utf8()..];
            match c {
                'd' | 'u' | 'q' => {}
                'p' | 't' if c == 'p' || bsd_t => {
                    let v = if rest.is_empty() {
                        i += 1;
                        match args.get(i - 1) {
                            Some(v) => v.clone(),
                            None => return (Vec::new(), Some(("guard.mktemp.value", a.clone()))),
                        }
                    } else {
                        rest.to_string()
                    };
                    if c == 'p' {
                        if v.is_empty() {
                            use_tmp = true;
                        } else {
                            dirs.push(v);
                        }
                    } else {
                        use_tmp = true;
                        prefix = Some(v);
                    }
                    break;
                }
                't' => use_tmp = true,
                _ => return (Vec::new(), Some(("guard.mktemp.unknown", a.clone()))),
            }
        }
    }
    let mut err = None;
    if templates.len() > 1 {
        err = Some(("guard.mktemp.two", templates.join(" ")));
    }
    if suffix.contains('/') {
        err = Some(("guard.mktemp.suffix", suffix.clone()));
    }
    if templates.iter().any(|t| t.is_empty()) {
        err = Some(("guard.mktemp.empty", String::new()));
    }
    // BSD with `-t prefix`: the prefix file is made in the temporary folder (and in DIR), but the template
    // words are made in the current folder, as typed.
    let mut here: Vec<String> = Vec::new();
    let mut names: Vec<String> = templates.clone();
    if let Some(pf) = &prefix {
        here = std::mem::take(&mut names);
        names.push(format!("{pf}.XXXXXXXX"));
    }
    if names.is_empty() && here.is_empty() {
        names.push("tmp.XXXXXXXXXX".to_string());
    }
    let mut places: Vec<String> = dirs;
    if use_tmp {
        places.push(mktemp_tmp_word());
    } else if places.is_empty() {
        places.push(if templates.is_empty() {
            mktemp_tmp_word()
        } else {
            String::new()
        });
    }
    let mut out: Vec<String> = Vec::new();
    for n in &here {
        let t = format!("{n}{suffix}");
        if !out.contains(&t) {
            out.push(t);
        }
    }
    for place in &places {
        for n in &names {
            let n = format!("{n}{suffix}");
            let t = if n.starts_with('/') || place.is_empty() {
                n
            } else {
                format!("{}/{n}", place.trim_end_matches('/'))
            };
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    (out, err)
}

/// Both readings of `mktemp` (GNU and BSD): the paths it makes in either, and the first fault of either.
fn mktemp_both(args: &[String]) -> (Vec<String>, Option<(&'static str, String)>) {
    let (mut out, mut err) = mktemp_reading(args, false);
    let (more, err2) = mktemp_reading(args, true);
    for t in more {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if err.is_none() {
        err = err2;
    }
    (out, err)
}

/// The new files `mktemp` makes, each judged by where it lands, never the folder it makes them in.
fn mktemp_targets(args: &[String]) -> Vec<String> {
    mktemp_both(args).0
}

/// The refusal of a `mktemp` line the guard cannot read the same way as both of its programs.
fn mktemp_refusal(args: &[String]) -> Option<Decision> {
    let (key, word) = mktemp_both(args).1?;
    Some(deny(
        &crate::strings::t("guard.mktemp.refused", &[]),
        &crate::strings::t(&format!("{key}.because"), &[("word", word.as_str())]),
        &[&crate::strings::t("guard.mktemp.step", &[])],
        &crate::strings::t("guard.mktemp.worked", &[]),
    ))
}

/// Is the mode word of `chmod` one that only takes permissions away (`go-w`, `a-x,o-r`)?
fn chmod_only_removes(args: &[String]) -> bool {
    let Some(mode) = args.iter().find(|a| !is_flag(a)) else {
        return false;
    };
    !mode.is_empty()
        && mode.split(',').all(|clause| {
            clause.split_once('-').is_some_and(|(who, what)| {
                who.chars().all(|c| "ugoa".contains(c))
                    && !what.is_empty()
                    && what.chars().all(|c| "rwxXst".contains(c))
            })
        })
}

/// Is `arg` (without a value after `=`) the long option `full`, written whole or shortened to at least
/// `min` characters? Git accepts a shortened long option when it is unambiguous.
fn long_option(arg: &str, full: &str, min: usize) -> bool {
    let name = arg.split('=').next().unwrap_or(arg);
    name.len() >= min && full.starts_with(name)
}

/// The `(mode, path)` entries `git update-index --cacheinfo` is given: `mode,object,path` or three words.
fn cacheinfo_entries(rest: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if long_option(&rest[i], "--cacheinfo", 4) {
            if let Some(v) = rest.get(i + 1) {
                if v.contains(',') {
                    let mut it = v.splitn(3, ',');
                    let mode = it.next().unwrap_or("").to_string();
                    let _object = it.next();
                    out.push((mode, it.next().unwrap_or("").to_string()));
                    i += 2;
                    continue;
                }
                if let (Some(_), Some(p)) = (rest.get(i + 2), rest.get(i + 3)) {
                    out.push((v.clone(), p.clone()));
                    i += 4;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Does `git` with these arguments only change the index? `restore --staged` without `--worktree`, and
/// `rm --cached`, leave the files in the working tree alone.
fn git_index_only(sub: &str, rest: &[String]) -> bool {
    let has = |long: &str, short: &str| {
        rest.iter().any(|a| {
            a == long
                || (!short.is_empty()
                    && a.starts_with('-')
                    && !a.starts_with("--")
                    && a[1..].contains(short))
        })
    };
    match sub {
        "restore" => has("--staged", "S") && !has("--worktree", "W"),
        "rm" => has("--cached", ""),
        _ => false,
    }
}

/// The paths a program writes or deletes, from its arguments. Programs that only read give none. `dir` is
/// the folder the command runs in: a copy into a folder lands on the file inside it, so whether the
/// destination is a folder is read from disk.
fn writer_args(prog: &str, args: &[String], dir: &Option<String>) -> Vec<String> {
    let mut out = Vec::new();
    if prog == "mv" || COPIERS.contains(&prog) {
        if prog == "install" && args.iter().any(|a| a == "-d" || a == "--directory") {
            out.extend(args.iter().filter(|a| !is_flag(a)).cloned());
        } else {
            out.extend(transfer_targets(prog, args, dir));
        }
    } else if WRITERS.contains(&prog) {
        out.extend(writer_paths(prog, args));
    } else if prog == "dd" {
        out.extend(
            args.iter()
                .filter_map(|a| a.strip_prefix("of=").map(|s| s.to_string())),
        );
    } else if prog == "sed" || prog == "perl" || prog == "ruby" {
        let in_place = args.iter().any(|a| {
            a == "--in-place"
                || a.starts_with("--in-place=")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('i'))
        });
        if in_place {
            let mut script_given = false;
            let mut skip = false;
            let mut it = args.iter().peekable();
            while let Some(a) = it.next() {
                if skip {
                    skip = false;
                    script_given = true;
                    continue;
                }
                if a.starts_with("--") {
                    if a == "--expression" || a == "--file" {
                        skip = true;
                    }
                    continue;
                }
                if is_flag(a) {
                    // This machine's sed takes the backup suffix as the next word, and an empty one
                    // (`-i ''`) is not the script.
                    if prog == "sed"
                        && a.ends_with('i')
                        && it.peek().map(|n| n.is_empty()) == Some(true)
                    {
                        it.next();
                        continue;
                    }
                    if a.ends_with('e')
                        || (prog == "sed" && a.ends_with('f'))
                        || (prog == "perl" && a.ends_with('E'))
                    {
                        skip = true;
                    }
                    continue;
                }
                if !script_given {
                    // The first word that is not an option is the script.
                    script_given = true;
                    continue;
                }
                out.push(a.clone());
            }
        }
    } else if prog == "find" {
        // Only `-delete` removes what the starting point holds; the command after `-exec` is judged
        // by itself, with `{}` read as each starting point.
        // A shell or an interpreter given `{}` as an argument (`-exec sh -c 'rm -f $1' _ {} \;`,
        // `-exec python3 -c '...argv[1]...' {} \;`) reaches it only as `$1`, `$@` or `argv`, which the
        // inner code is not read for, so the starting points stay write targets there.
        let mut hands_start_to_code = false;
        // The handed code can write what it is given (an `os.remove`, a redirect, an `rm`).
        let mut code_writes = false;
        let mut k = 0;
        while k < args.len() {
            if matches!(args[k].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
                let mut j = k + 1;
                let mut words: Vec<&String> = Vec::new();
                while j < args.len() && args[j] != ";" && args[j] != "+" {
                    words.push(&args[j]);
                    j += 1;
                }
                // A wrapper (`env`, `nice`, `timeout`, ...) before the program is read through.
                let owned: Vec<String> = words.iter().map(|w| (*w).clone()).collect();
                if let Some(pi) = crate::shellparse::program_index(&owned) {
                    let b = basename(&owned[pi]);
                    if (SHELLS.contains(&b) || b == "eval" || is_interpreter(b))
                        && owned.iter().skip(pi + 1).any(|w| w.contains("{}"))
                    {
                        hands_start_to_code = true;
                        if handed_code_may_write(b, &owned[pi + 1..]) {
                            code_writes = true;
                        }
                    }
                }
                k = j;
            }
            k += 1;
        }
        // A name filter binds what is deleted or handed to the code: the matches are named files below the
        // starting point, not the starting point. The code of the command is judged with `{}` read as those
        // matches (see `shellparse`), and a delete against the protected places by `find_filter_hit`.
        let filters = crate::shellparse::find_filters(args);
        let names: Vec<&String> = filters
            .iter()
            .filter(|f| !f.path)
            .map(|f| &f.pattern)
            .collect();
        let delete = args.iter().any(|x| x == "-delete");
        let mut starts = crate::shellparse::find_starts(args);
        if starts.is_empty() {
            starts.push(".".to_string());
        }
        if (delete || code_writes) && !names.is_empty() {
            // Known gap (named in docs/engine.md): a match deeper than the starting point's own folder
            // is judged as if it were in it; the landing step holds the whole branch to the unit's list.
            for s in &starts {
                for n in &names {
                    out.push(format!("{}/{}", s.trim_end_matches('/'), n));
                }
            }
        } else if (hands_start_to_code && (filters.is_empty() || code_writes)) || delete {
            out.extend(starts);
        }
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if matches!(a.as_str(), "-fprint" | "-fprintf" | "-fprint0" | "-fls") {
                out.extend(it.next().cloned());
            }
        }
    } else if prog == "git" {
        let mut full = vec!["git".to_string()];
        full.extend(args.iter().cloned());
        if let Some((i, sub)) = git_sub(&full) {
            if matches!(sub, "checkout" | "restore" | "rm" | "mv" | "clean")
                && !git_index_only(sub, &full[i + 1..])
            {
                out.extend(full[i + 1..].iter().filter(|a| !is_flag(a)).cloned());
            }
            if sub == "checkout-index" {
                out.extend(full[i + 1..].iter().filter(|a| !is_flag(a)).cloned());
            }
            if sub == "update-index" {
                out.extend(
                    cacheinfo_entries(&full[i + 1..])
                        .into_iter()
                        .map(|(_, p)| p),
                );
            }
        }
    } else if prog == "curl" || prog == "wget" {
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if matches!(
                a.as_str(),
                "-o" | "--output" | "-P" | "--directory-prefix" | "--output-dir"
            ) || (prog == "wget" && a == "-O")
            {
                out.extend(it.next().cloned());
            } else if let Some(f) = a.strip_prefix("--output=") {
                out.push(f.to_string());
            } else if (prog == "curl" && matches!(a.as_str(), "-O" | "--remote-name"))
                || prog == "wget"
            {
                // Saved under the name the server gives, in the working directory.
                out.push(".".to_string());
            }
        }
    } else if prog == "tar" {
        out.extend(tar_targets(args));
    } else if prog == "unzip" || prog == "7z" || prog == "7za" {
        out.extend(unzip_targets(prog, args));
    } else if COMPRESSORS.contains(&prog) {
        // `-c`, `--stdout`, `-t`, `-l`: nothing is written.
        let quiet = args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--stdout" | "--to-stdout" | "--test" | "--list" | "--help" | "--version"
            ) || (a.starts_with('-')
                && !a.starts_with("--")
                && a[1..]
                    .chars()
                    .any(|c| matches!(c, 'c' | 't' | 'l' | 'h' | 'V')))
        });
        if !quiet {
            // The value of an option that takes one (`-T 4`, `-b 9`) is not a file; `-o out` names one.
            let mut it = args.iter();
            while let Some(a) = it.next() {
                if matches!(
                    a.as_str(),
                    "-T" | "--threads"
                        | "-b"
                        | "-B"
                        | "-M"
                        | "--memory"
                        | "-S"
                        | "--suffix"
                        | "-j"
                        | "-p"
                        | "--block-size"
                        | "-w"
                        | "--window"
                ) {
                    it.next();
                } else if matches!(a.as_str(), "-o" | "--output") {
                    out.extend(it.next().cloned());
                } else if !is_flag(a) {
                    out.push(a.clone());
                }
            }
        }
    } else if EDITORS.contains(&prog) {
        out.extend(
            args.iter()
                .filter(|a| !is_flag(a) && !a.starts_with('+'))
                .cloned(),
        );
    } else if prog == "split" || prog == "csplit" {
        // `split [options] [input [prefix]]` writes `prefix` followed by a suffix, `x` by default, in the
        // working directory.
        let mut positional: Vec<&String> = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if matches!(
                a.as_str(),
                "-l" | "-b"
                    | "-n"
                    | "-a"
                    | "-C"
                    | "--lines"
                    | "--bytes"
                    | "--number"
                    | "--suffix-length"
                    | "--line-bytes"
                    | "--additional-suffix"
                    | "-f"
                    | "--filter"
                    | "-t"
                    | "--separator"
            ) {
                it.next();
            } else if !is_flag(a) {
                positional.push(a);
            }
        }
        if prog == "csplit" {
            out.push("xx".to_string());
        } else {
            out.push(
                positional
                    .get(1)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "x".to_string()),
            );
        }
    } else if prog == "sort" {
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a == "-o" || a == "--output" {
                out.extend(it.next().cloned());
            } else if let Some(f) = a.strip_prefix("--output=") {
                out.push(f.to_string());
            } else if a.starts_with("-o") && !a.starts_with("--") && a.len() > 2 {
                out.push(a[2..].to_string());
            }
        }
    } else if matches!(
        prog,
        "uniq" | "xxd" | "zip" | "ditto" | "iconv" | "base64" | "openssl" | "gpg"
    ) {
        out.extend(filter_output(prog, args));
    }
    out
}

/// Does this program, with these arguments, delete files or edit them in place?
fn deletes_or_edits(prog: &str, args: &[String]) -> bool {
    if matches!(
        prog,
        "rm" | "rmdir" | "unlink" | "shred" | "truncate" | "mv" | "chmod" | "chown" | "tee"
    ) {
        return true;
    }
    if prog == "find" {
        return args.iter().any(|a| a == "-delete");
    }
    if prog == "sed" || prog == "perl" || prog == "ruby" {
        return args.iter().any(|a| {
            a == "--in-place"
                || a.starts_with("--in-place=")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('i'))
        });
    }
    if prog == "git" {
        let mut full = vec!["git".to_string()];
        full.extend(args.iter().cloned());
        return matches!(
            git_sub(&full),
            Some((_, "rm" | "clean" | "checkout" | "restore"))
        );
    }
    false
}

/// The file a filter writes besides standard output: the second file of `uniq` and `xxd`, the output
/// option of `base64`, `openssl`, `gpg` and `iconv`, the archive of `zip`, the destination of `ditto`.
fn filter_output(prog: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let valued: &[&str] = match prog {
        "uniq" => &[
            "-f",
            "-s",
            "-w",
            "--skip-fields",
            "--skip-chars",
            "--check-chars",
        ],
        "xxd" => &["-c", "-g", "-l", "-s", "-o", "-n", "-i"],
        _ => &[],
    };
    let mut positional: Vec<&String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if valued.contains(&a.as_str()) {
            it.next();
            continue;
        }
        match prog {
            "base64" | "gpg" | "iconv" | "openssl" => {
                if matches!(a.as_str(), "-o" | "--output" | "-out" | "--out") {
                    out.extend(it.next().cloned());
                    continue;
                }
                if let Some(f) = a.strip_prefix("--output=") {
                    out.push(f.to_string());
                    continue;
                }
            }
            _ => {}
        }
        if !is_flag(a) {
            positional.push(a);
        }
    }
    match prog {
        "uniq" | "xxd" => out.extend(positional.get(1).map(|s| s.to_string())),
        "zip" => out.extend(positional.first().map(|s| s.to_string())),
        "ditto" => out.extend(
            positional
                .last()
                .filter(|_| positional.len() > 1)
                .map(|s| s.to_string()),
        ),
        _ => {}
    }
    out
}

/// The paths `tar` writes: the folder an archive is unpacked into (the working directory unless `-C`
/// says otherwise) and each member named, or the archive it creates.
fn tar_targets(args: &[String]) -> Vec<String> {
    let (mode, dir, archive, members) = tar_parse(args);
    let mut out = Vec::new();
    match mode {
        Some('x') => {
            let base = dir.unwrap_or_else(|| ".".to_string());
            for m in members {
                out.push(format!("{}/{}", base.trim_end_matches('/'), m));
            }
            out.push(base);
        }
        Some(_) => {
            if let Some(a) = archive.filter(|a| a != "-") {
                out.push(a);
            }
        }
        None => out.extend(dir),
    }
    out
}

/// Does this command unpack an archive and name no member? Then what lands is whatever the archive
/// holds, and the guard cannot judge it against a unit's file scope.
fn unpacks_unnamed(prog: &str, args: &[String]) -> bool {
    match prog {
        "tar" | "bsdtar" | "gtar" => {
            let (mode, _, _, members) = tar_parse(args);
            mode == Some('x') && members.is_empty()
        }
        "unzip" => {
            let listing = args.iter().any(|a| {
                is_flag(a)
                    && a[1..]
                        .chars()
                        .all(|c| matches!(c, 'l' | 'p' | 't' | 'v' | 'z'))
            });
            let mut positional = 0;
            let mut skip = false;
            for a in args {
                if skip {
                    skip = false;
                } else if a == "-d" {
                    skip = true;
                } else if a == "-x" {
                    break;
                } else if !is_flag(a) {
                    positional += 1;
                }
            }
            !listing && positional <= 1
        }
        _ => false,
    }
}

/// The folder an unpack names for itself (`-C`, `-d`); `None` when it unpacks where it stands.
fn unpack_dir(prog: &str, args: &[String]) -> Option<String> {
    match prog {
        "unzip" => args.windows(2).find(|w| w[0] == "-d").map(|w| w[1].clone()),
        _ => tar_parse(args).1,
    }
}

/// `glob_match` on text.
pub(crate) fn pattern_matches(p: &str, s: &str) -> bool {
    let p: Vec<char> = p.chars().collect();
    let s: Vec<char> = s.chars().collect();
    glob_match(&p, &s)
}

/// Does the pattern match the whole text? `*` is any run of characters (a slash too), `?` is one
/// character, `[...]` is a class, a backslash quotes the next character.
fn glob_match(p: &[char], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|k| glob_match(rest, &s[k..])),
        Some(('?', rest)) => !s.is_empty() && glob_match(rest, &s[1..]),
        Some(('\\', rest)) if !rest.is_empty() => {
            s.first() == Some(&rest[0]) && glob_match(&rest[1..], &s[1..])
        }
        Some(('[', rest)) => match rest.iter().skip(1).position(|c| *c == ']') {
            Some(e) => {
                let class = &rest[..e + 1];
                let Some(c) = s.first() else { return false };
                let (neg, class) = match class.first() {
                    Some('!') | Some('^') => (true, &class[1..]),
                    _ => (false, class),
                };
                let mut hit = false;
                let mut k = 0;
                while k < class.len() {
                    if k + 2 < class.len() && class[k + 1] == '-' {
                        hit |= class[k] <= *c && *c <= class[k + 2];
                        k += 3;
                    } else {
                        hit |= class[k] == *c;
                        k += 1;
                    }
                }
                hit != neg && glob_match(&rest[e + 2..], &s[1..])
            }
            None => s.first() == Some(&'[') && glob_match(rest, &s[1..]),
        },
        Some((c, rest)) => s.first() == Some(c) && glob_match(rest, &s[1..]),
    }
}

fn filter_holds(f: &crate::shellparse::FindFilter, text: &str) -> bool {
    let (p, s) = if f.fold {
        (f.pattern.to_lowercase(), text.to_lowercase())
    } else {
        (f.pattern.clone(), text.to_string())
    };
    glob_match(
        &p.chars().collect::<Vec<_>>(),
        &s.chars().collect::<Vec<_>>(),
    )
}

/// The first entry at or below `path` that every filter lets through. `shown` is how `find` would print
/// it. Open folders and the working copies are not walked. A walk that grows too large counts as a hit.
fn walk_for_match(
    table: &Value,
    path: &Path,
    shown: &str,
    filters: &[crate::shellparse::FindFilter],
    budget: &mut usize,
) -> Option<String> {
    let text = path.to_string_lossy().to_string();
    let root = table["root"].as_str().unwrap_or("");
    if let Some(rel) = under(&text, root) {
        if rel == ".bf/work" || rel.starts_with(".bf/work/") || is_intent_folder_rel(table, rel) {
            return None;
        }
    }
    if *budget == 0 {
        return Some(text);
    }
    *budget -= 1;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if filters
        .iter()
        .all(|f| filter_holds(f, if f.path { shown } else { &name }))
    {
        return Some(text);
    }
    let md = fs::symlink_metadata(path).ok()?;
    if md.is_dir() {
        for e in fs::read_dir(path).ok()?.flatten() {
            let child = format!(
                "{}/{}",
                shown.trim_end_matches('/'),
                e.file_name().to_string_lossy()
            );
            if let Some(h) = walk_for_match(table, &e.path(), &child, filters, budget) {
                return Some(h);
            }
        }
    }
    None
}

/// A `find` whose name filter lets a protected file through, and that deletes it or hands it to a
/// program that writes. A starting point that is only a folder above the protected places is not a
/// target: what the filters can match is.
fn find_filter_denial(table: &Value, args: &[String], dir: &Option<String>) -> Option<Decision> {
    let filters = crate::shellparse::find_filters(args);
    if filters.is_empty() {
        return None;
    }
    // Matches handed to code that only reads them are not a write, at the folder or below it.
    if !find_writes(args, dir) {
        return None;
    }
    let mut starts = crate::shellparse::find_starts(args);
    if starts.is_empty() {
        starts.push(".".to_string());
    }
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let places: Vec<String> = table["protected"]
        .as_array()?
        .iter()
        .chain(table["protected_write"].as_array().into_iter().flatten())
        .filter_map(|x| x.as_str())
        .map(|e| format!("{root}/{}", e.trim_end_matches('/')))
        .collect();
    for s in &starts {
        let Some(abs) = target_abs(s, dir) else {
            continue;
        };
        for place in &places {
            let (walk, shown) = if let Some(rel) = under(place, &abs) {
                let shown = if rel.is_empty() {
                    s.clone()
                } else {
                    format!("{}/{rel}", s.trim_end_matches('/'))
                };
                (place.clone(), shown)
            } else if under(&abs, place).is_some() {
                (abs.clone(), s.clone())
            } else {
                continue;
            };
            let mut budget = 50_000usize;
            if let Some(hit) =
                walk_for_match(table, Path::new(&walk), &shown, &filters, &mut budget)
            {
                let f = &filters[0];
                return Some(path_denial(
                    &hit,
                    &strings::t(
                        "sweep_core.guard.find_filter_denial.1",
                        &[("pattern", &f.pattern.to_string())],
                    ),
                    Reach::Delete,
                ));
            }
        }
    }
    None
}

/// A `find` that deletes or edits, started where it walks into working copies (the project folder,
/// the state folder, the work folder or a folder between): it would reach files of every intent. It
/// has to start inside the copy.
fn find_over_copies_denial(
    table: &Value,
    args: &[String],
    dir: &Option<String>,
) -> Option<Decision> {
    // Above the copies every `-exec` is a write unless its program is known to only read.
    let writes = args.iter().any(|a| a == "-delete")
        || crate::shellparse::exec_commands(args).iter().any(|words| {
            crate::shellparse::program_index(words)
                .map(|pi| !READ_ONLY_PROGS.contains(&basename(&words[pi])))
                .unwrap_or(true)
        });
    if !writes {
        return None;
    }
    let mut starts = crate::shellparse::find_starts(args);
    if starts.is_empty() {
        starts.push(".".to_string());
    }
    starts_over_copies_denial(table, &starts, dir)
}

/// Programs that only read what they are handed: a `find -exec` of one is not a write.
const READ_ONLY_PROGS: &[&str] = &[
    "cat",
    "head",
    "tail",
    "wc",
    "grep",
    "rg",
    "ls",
    "stat",
    "file",
    "sha256sum",
    "shasum",
    "md5",
    "diff",
    "cmp",
    "test",
    "[",
    "echo",
    "printf",
    "realpath",
    "basename",
    "dirname",
    "readlink",
    "du",
];

/// The refusal when a walk starts where it reaches into working copies: the project folder, the state
/// folder, the work folder or a folder between.
fn starts_over_copies_denial(
    table: &Value,
    starts: &[String],
    dir: &Option<String>,
) -> Option<Decision> {
    for wp in work_prefixes(table) {
        if let Some(d) = starts_over_one(table, starts, dir, wp.trim_end_matches('/')) {
            return Some(d);
        }
    }
    None
}

/// `starts_over_copies_denial` for one work folder `wp`.
fn starts_over_one(
    table: &Value,
    starts: &[String],
    dir: &Option<String>,
    wp: &str,
) -> Option<Decision> {
    for s in starts {
        let Some(abs) = target_abs(s, dir) else {
            continue;
        };
        let above = under(wp, &abs).is_some();
        let between = under(&abs, wp).is_some() && {
            let z = zone_of(table, &abs);
            // Only a copy the table names counts as inside one; a folder of the work tree that no row
            // names (the folder of an intent's copies) is between.
            !(z.at_work && z.kind != "main" && under(&abs, &z.base).is_some())
        };
        if above || between {
            return Some(deny(
                &crate::strings::t("guard_intents.find.refused", &[("start", s)]),
                &crate::strings::t("guard_intents.find.because", &[]),
                &[&crate::strings::t("guard_intents.find.step", &[])],
                &crate::strings::t("guard_intents.find.worked", &[]),
            ));
        }
    }
    None
}

/// The folders a command that lists files by walking folders starts from: `find`, `grep -r`, `rg`,
/// `fd`, `ag`, `ack`. `None` for any other command.
fn walk_starts(prog: &str, args: &[String]) -> Option<Vec<String>> {
    let positional = |value_flags: &[&str], pattern_flags: &[&str]| -> Vec<String> {
        let mut out = Vec::new();
        let mut has_pattern_flag = false;
        let mut k = 0;
        while k < args.len() {
            let a = args[k].as_str();
            if a == "--" {
                out.extend(args[k + 1..].iter().cloned());
                break;
            }
            if pattern_flags.contains(&a) {
                has_pattern_flag = true;
                k += 2;
            } else if value_flags.contains(&a) {
                k += 2;
            } else if a.starts_with('-') && a.len() > 1 {
                k += 1;
            } else {
                out.push(a.to_string());
                k += 1;
            }
        }
        if !has_pattern_flag && !out.is_empty() {
            out.remove(0);
        }
        if out.is_empty() {
            out.push(".".to_string());
        }
        out
    };
    match prog {
        "find" => {
            let mut s = crate::shellparse::find_starts(args);
            if s.is_empty() {
                s.push(".".to_string());
            }
            Some(s)
        }
        "grep" | "egrep" | "fgrep" => {
            let recursive = args.iter().any(|a| {
                a == "--recursive"
                    || a == "--dereference-recursive"
                    || (a.starts_with('-')
                        && !a.starts_with("--")
                        && a[1..].chars().any(|c| c == 'r' || c == 'R'))
            });
            recursive.then(|| {
                positional(
                    &[
                        "-m",
                        "-A",
                        "-B",
                        "-C",
                        "--include",
                        "--exclude",
                        "--exclude-dir",
                    ],
                    &["-e", "-f", "--regexp", "--file"],
                )
            })
        }
        "rg" | "ag" | "ack" => Some(positional(
            &[
                "-g", "--glob", "-t", "-T", "--type", "-m", "-A", "-B", "-C", "-j",
            ],
            &["-e", "-f", "--regexp", "--file"],
        )),
        "fd" | "fdfind" => Some(positional(
            &[
                "-e",
                "--extension",
                "-E",
                "--exclude",
                "-t",
                "--type",
                "-d",
                "--max-depth",
                "-j",
            ],
            &[],
        )),
        _ => None,
    }
}

/// Programs and shell words that do not write: an outer command of one does not make a substitution's
/// file list a write.
fn outer_reads(prog: &str) -> bool {
    READ_ONLY_PROGS.contains(&prog)
        || matches!(
            prog,
            "find"
                | "fd"
                | "fdfind"
                | "ag"
                | "ack"
                | "egrep"
                | "fgrep"
                | "sort"
                | "uniq"
                | "cut"
                | "tr"
                | "cd"
                | "pushd"
                | "popd"
                | "true"
                | "false"
                | ":"
                | "read"
                | "export"
                | "declare"
                | "local"
                | "set"
                | "unset"
                | "for"
                | "while"
                | "until"
                | "if"
                | "then"
                | "else"
                | "elif"
                | "fi"
                | "do"
                | "done"
                | "case"
                | "esac"
                | "in"
                | "select"
                | "{"
                | "}"
                | "!"
                | "time"
                | "("
                | ")"
                | "xargs"
                | "env"
        )
}

/// Does a `find` delete what it finds, or hand it to a program that writes?
fn find_writes(args: &[String], dir: &Option<String>) -> bool {
    const MATCH: &str = "\u{1}match";
    let deletes = args.iter().any(|a| a == "-delete");
    let exec_writes = crate::shellparse::exec_commands(args).iter().any(|words| {
        let owned: Vec<String> = words.iter().map(|w| w.replace("{}", MATCH)).collect();
        let Some(pi) = crate::shellparse::program_index(&owned) else {
            return false;
        };
        let prog = basename(&owned[pi]);
        let rest = &owned[pi + 1..];
        // A shell or an interpreter given the match may write it, and the guard cannot read how. That
        // counts only for a starting point that is itself in a protected place.
        let mut handed_writes = false;
        if (SHELLS.contains(&prog) || prog == "eval" || is_interpreter(prog))
            && rest.iter().any(|w| w.contains(MATCH))
        {
            // Code that can write what it is handed is a delete of the matches.
            handed_writes = handed_code_may_write(prog, rest);
        }
        handed_writes
            || writer_args(prog, rest, dir)
                .iter()
                .any(|t| t.contains(MATCH))
            || (deletes_or_edits(prog, rest) && rest.iter().any(|w| w.contains(MATCH)))
    });
    deletes || exec_writes
}

fn tar_parse(args: &[String]) -> (Option<char>, Option<String>, Option<String>, Vec<String>) {
    let mut dir: Option<String> = None;
    let mut archive: Option<String> = None;
    let mut mode: Option<char> = None;
    let mut members: Vec<String> = Vec::new();
    let mut i = 0;
    let mut first = true;
    let set_mode = |m: &mut Option<char>, letters: &str| {
        for c in letters.chars() {
            if m.is_none() && matches!(c, 'x' | 'c' | 'r' | 'u') {
                *m = Some(c);
            }
        }
    };
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-C" || a == "--directory" {
            dir = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(d) = a.strip_prefix("--directory=") {
            dir = Some(d.to_string());
            i += 1;
        } else if a == "--file" {
            archive = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(f) = a.strip_prefix("--file=") {
            archive = Some(f.to_string());
            i += 1;
        } else if a.starts_with("--") {
            match a {
                "--extract" | "--get" => set_mode(&mut mode, "x"),
                "--create" => set_mode(&mut mode, "c"),
                "--append" | "--update" => set_mode(&mut mode, "r"),
                _ => {}
            }
            i += 1;
        } else if (a.starts_with('-') && a.len() > 1) || (first && !a.is_empty()) {
            // A bundle of letters (`-xzf`, or `xzf` without the dash as the first word).
            let letters = a.trim_start_matches('-');
            set_mode(&mut mode, letters);
            if letters.contains('f') {
                archive = args.get(i + 1).cloned();
                i += 2;
            } else if letters.ends_with('C') {
                dir = args.get(i + 1).cloned();
                i += 2;
            } else {
                i += 1;
            }
        } else {
            members.push(a.to_string());
            i += 1;
        }
        first = false;
    }
    (mode, dir, archive, members)
}

/// The paths `unzip` writes: the folder given with `-d`, or the working directory, and each member named.
fn unzip_targets(prog: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut dir: Option<String> = None;
    let mut positional: Vec<&String> = Vec::new();
    let mut listing = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if prog == "unzip" && a == "-d" {
            dir = it.next().cloned();
        } else if let Some(d) = a
            .strip_prefix("-o")
            .filter(|_| prog != "unzip" && a.len() > 2)
        {
            dir = Some(d.to_string());
        } else if prog == "unzip" && a == "-x" {
            break;
        } else if is_flag(a) {
            if a[1..]
                .chars()
                .all(|c| matches!(c, 'l' | 'p' | 't' | 'v' | 'z'))
            {
                listing = true;
            }
        } else {
            positional.push(a);
        }
    }
    if listing || (prog != "unzip" && positional.first().map(|s| s.as_str()) != Some("x")) {
        return out;
    }
    let base = dir.unwrap_or_else(|| ".".to_string());
    if prog == "unzip" {
        for m in positional.iter().skip(1) {
            out.push(format!("{}/{}", base.trim_end_matches('/'), m));
        }
    }
    out.push(base);
    out
}

/// Does a folder lead to a path the unit may write? True when the folder is the directory part of a
/// file entry, a prefix of the literal part of a pattern, or an entry that is a folder. A folder that
/// is the entry's own file name does not count.
fn leads_to_scope(files: &[String], rel: &str) -> bool {
    let r: Vec<&str> = rel
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if r.is_empty() {
        return false;
    }
    files.iter().any(|g| {
        let g = g.trim_start_matches("./");
        let is_dir = g.ends_with('/');
        let s: Vec<&str> = g.split('/').filter(|x| !x.is_empty()).collect();
        for (k, seg) in r.iter().enumerate() {
            let Some(want) = s.get(k) else {
                return false;
            };
            if want.contains('*') {
                return true;
            }
            if want != seg {
                return false;
            }
        }
        r.len() < s.len() || is_dir
    })
}

/// How a command reached a path.
#[derive(Clone, Copy)]
enum Reach {
    /// Making a folder: refused like a write, except where it leads to a file the unit may write.
    Make,
    Write,
    /// A recursive change of permissions or owner: judged like a write, and like a delete of the whole
    /// working copy when it names the copy's root.
    Perm,
    Delete,
    Run,
    Text,
}

fn path_denial(abs: &str, part: &str, reach: Reach) -> Decision {
    let (verb, steps): (&str, Vec<String>) = match reach {
        Reach::Write | Reach::Make | Reach::Perm => (
            "write",
            vec![
                strings::t("sweep_core.guard.path_denial.1", &[]),
                strings::t("sweep_core.guard.path_denial.2", &[]),
                strings::t("sweep_core.guard.path_denial.3", &[]),
            ],
        ),
        Reach::Delete => (
            "delete",
            vec![
                strings::t("sweep_core.guard.path_denial.4", &[]),
                strings::t("sweep_core.guard.path_denial.5", &[]),
            ],
        ),
        Reach::Run => (
            "run",
            vec![
                strings::t("sweep_core.guard.path_denial.6", &[]),
                strings::t("sweep_core.guard.path_denial.7", &[]),
            ],
        ),
        Reach::Text => (
            "open",
            vec![
                strings::t("sweep_core.guard.path_denial.8", &[]),
                strings::t("sweep_core.guard.path_denial.9", &[]),
            ],
        ),
    };
    deny(
        &format!("{verb} {abs}"),
        &strings::t(
            "sweep_core.guard.path_denial.10",
            &[("part", part), ("verb", verb), ("abs", abs)],
        ),
        &steps.iter().map(|x| x.as_str()).collect::<Vec<_>>(),
        &strings::t("sweep_core.guard.path_denial.11", &[]),
    )
}

/// The protected place of the project that lies below `abs`, when `abs` is a folder above it. A target
/// that is such a folder takes the protected place with it.
fn covers_protected(table: &Value, abs: &str) -> Option<String> {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    if root.is_empty() {
        return None;
    }
    let base = abs.trim_end_matches('/');
    // A name below the project that only looks like an ASCII one can be a protected folder on a volume
    // that folds case: it covers one as well.
    if under(base, root).is_some_and(has_lookalike) {
        return Some(format!("{root}/.claude"));
    }
    let mut places = vec![root.to_string()];
    places.extend(other_repos(table).into_iter().map(|r| format!("{r}/.git")));
    // A worktree's copy of the workspace holds the same places. They are covers for a target inside the
    // copy only: removing a whole worktree folder takes nothing the engine reads.
    let copies: Vec<String> = worktree_copies(table)
        .into_iter()
        .filter(|c| under(base, c).is_some_and(|r| !r.is_empty()))
        .collect();
    for e in table["protected"]
        .as_array()?
        .iter()
        .chain(table["protected_write"].as_array().into_iter().flatten())
        .filter_map(|x| x.as_str())
    {
        places.push(format!("{root}/{}", e.trim_end_matches('/')));
        for c in &copies {
            places.push(format!("{c}/{}", e.trim_end_matches('/')));
        }
    }
    // The same places inside each working copy: a folder that holds one of them takes it along, and a
    // move or a copy onto such a folder replaces it. In a workspace the copy's own protected places are
    // the same three folders and `.git`.
    let workspace = table["workspace"].as_bool() == Some(true);
    if let Some(ws) = table["worktrees"].as_array() {
        for w in ws.iter().filter_map(|w| w["path"].as_str()) {
            let w = w.trim_end_matches('/');
            // The copy's own root is judged by the whole-copy rule, not as a cover.
            if w == base {
                continue;
            }
            places.push(format!("{w}/.git"));
            if workspace {
                for e in WORKSPACE_PROTECTED {
                    places.push(format!("{w}/{e}"));
                }
            } else if let Some(a) = table["protected"].as_array() {
                for e in a.iter().filter_map(|x| x.as_str()) {
                    places.push(format!("{w}/{}", e.trim_end_matches('/')));
                }
            }
        }
    }
    // A place strictly below the target (the root itself counts as a place, for targets above it).
    places
        .into_iter()
        .find(|p| p.len() > base.len() && under(p, base).is_some_and(|r| !r.is_empty()))
}

fn cover_denial(abs: &str, hit: &str, prog: &str, t: &str) -> Decision {
    deny(
        &strings::t(
            "sweep_core.guard.cover_denial.1",
            &[("prog", prog), ("abs", abs)],
        ),
        &strings::t(
            "sweep_core.guard.cover_denial.2",
            &[("prog", prog), ("t", t), ("abs", abs), ("hit", hit)],
        ),
        &[
            &strings::t("sweep_core.guard.cover_denial.3", &[]),
            &strings::t("sweep_core.guard.cover_denial.4", &[]),
            &strings::t("sweep_core.guard.cover_denial.5", &[]),
        ],
        &strings::t("sweep_core.guard.cover_denial.6", &[]),
    )
}

fn unresolved_denial(t: &str, part: &str, why: &str) -> Decision {
    deny(
        &strings::t("sweep_core.guard.unresolved_denial.1", &[("t", t)]),
        &strings::t(
            "sweep_core.guard.unresolved_denial.2",
            &[("part", part), ("why", why)],
        ),
        &[
            &strings::t("sweep_core.guard.unresolved_denial.3", &[]),
            &strings::t("sweep_core.guard.unresolved_denial.4", &[]),
            &strings::t("sweep_core.guard.unresolved_denial.5", &[]),
        ],
        &strings::t("sweep_core.guard.unresolved_denial.6", &[]),
    )
}

/// Judge a path a command writes or deletes: where it lands decides, never the words. Gives the
/// resolved path when it is allowed and known.
///
/// A target that holds a variable assigned in the same line is read with the value; one that holds a
/// brace is read as each of its alternatives; one that holds a glob or a command substitution is read
/// as a pattern and refused when it could land in a protected place. Each path that is allowed comes
/// back with `None` when it is exact, or with the whole pattern when it is one (the path then is the
/// folder before its first wildcard).
fn judge_target(
    table: &Value,
    t: &str,
    dir: &Option<String>,
    part: &str,
    reach: Reach,
    vars: &[HashMap<String, String>],
) -> Result<Vec<(String, Option<String>)>, Decision> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for v in vars {
        let t = subst_vars(t, v);
        if seen.contains(&t) {
            continue;
        }
        for alt in brace_expand(&t) {
            out.extend(judge_alt(table, &alt, dir, part, reach)?);
        }
        seen.push(t);
    }
    Ok(out)
}

fn judge_alt(
    table: &Value,
    t: &str,
    dir: &Option<String>,
    part: &str,
    reach: Reach,
) -> Result<Vec<(String, Option<String>)>, Decision> {
    let t = &expand_home(t);
    // A folder reached by `cd fac*` is a pattern too: what is written relative to it is a pattern.
    let dir_glob = !t.starts_with('/')
        && dir
            .as_deref()
            .is_some_and(|d| d.chars().any(|c| matches!(c, '*' | '?' | '[')));
    let has_glob = dir_glob || t.chars().any(|c| matches!(c, '*' | '?' | '['));
    let has_subst = t.contains("$(..)") || t.contains("`..`");
    if has_glob || has_subst {
        let relative = !t.starts_with('/');
        let abs_pattern = match (relative, dir) {
            (false, _) => t.to_string(),
            (true, Some(d)) => format!("{d}/{t}"),
            (true, None) => {
                return Err(unresolved_denial(
                    t,
                    part,
                    &strings::t("sweep_core.guard.judge_alt.1", &[]),
                ))
            }
        };
        let segs = pattern_segments(&abs_pattern);
        // A word that is nothing but a substitution or a variable is a path built at run time; it
        // passes unless it names a protected folder, as before.
        if !t.contains('/') && !has_glob && seg_tokens(t).iter().all(|k| matches!(k, Tok::Dyn)) {
            return Ok(vec![]);
        }
        // A command substitution that is the whole first segment stands for a path of its own.
        let first_free = relative
            && t.split('/')
                .next()
                .map(|s| seg_tokens(s).iter().all(|k| matches!(k, Tok::Dyn)) && !s.is_empty())
                .unwrap_or(false);
        let segs_for_match: Vec<String> = if first_free {
            let d_len = pattern_segments(dir.as_deref().unwrap_or("")).len();
            segs[d_len..].to_vec()
        } else {
            segs.clone()
        };
        // A substitution can also stand for one folder name under the working directory; a variable the
        // line does not assign is the environment's and is taken for an absolute path.
        let first_is_subst = first_free
            && t.contains('/')
            && t.split('/')
                .next()
                .map(|s| s.contains("$(..)") || s.contains("`..`"))
                .unwrap_or(false);
        let hit = could_land(table, &segs_for_match, first_free).or_else(|| {
            if first_is_subst {
                could_land(table, &segs, false)
            } else {
                None
            }
        });
        if let Some(hit) = hit {
            return Err(pattern_denial(t, part, &hit));
        }
        let mut prefix = String::new();
        for s in &segs {
            if seg_tokens(s).iter().any(|k| !matches!(k, Tok::Lit(_))) {
                break;
            }
            prefix.push('/');
            prefix.push_str(s);
        }
        let prefix = if first_free { String::new() } else { prefix };
        return Ok(if prefix.is_empty() {
            vec![]
        } else {
            vec![(resolve(&prefix, "/"), Some(abs_pattern.clone()))]
        });
    }
    match target_abs(t, dir) {
        Some(abs) => {
            if in_state_or_base(table, &abs) {
                return Err(state_denial());
            }
            if in_transcripts(table, &abs) {
                return Err(transcript_denial());
            }
            if is_protected_for(table, &abs, Some(reach)) {
                return Err(path_denial(&abs, part, reach));
            }
            Ok(vec![(abs, None)])
        }
        None => {
            if names_protected_segment(t) {
                return Err(unresolved_denial(
                    t,
                    part,
                    &strings::t("sweep_core.guard.judge_alt.2", &[]),
                ));
            }
            if !(t.contains('$') || t.contains('`')) {
                return Err(unresolved_denial(
                    t,
                    part,
                    &strings::t("sweep_core.guard.judge_alt.1", &[]),
                ));
            }
            // A path that starts with a variable the command line does not assign (`$OUT`, `$TMPDIR/x`)
            // is whatever the environment holds, and that can be any path, a protected one included.
            // The same holds one step later (`./$X/p`, `src/../$X/p`, `a$X/p`): a variable in the first
            // segment or in any folder segment can be `..` or an absolute path. A variable only in
            // the last segment after known folders (`src/out-$N.txt`) is not judged.
            let segs: Vec<&str> = t.split('/').collect();
            // A last segment that is nothing but a variable (`./$OUT`, `src/$OUT`) is judged like a
            // folder segment: its value can hold slashes or `..`.
            let starts_with_var = segs.iter().enumerate().any(|(k, s)| {
                (k == 0 || k + 1 < segs.len() || is_whole_variable(s)) && holds_variable(s)
            });
            if starts_with_var {
                return Err(unresolved_denial(
                    t,
                    part,
                    &strings::t("sweep_core.guard.judge_alt.3", &[]),
                ));
            }
            Ok(vec![])
        }
    }
}

/// The paths a write target stands for when `$0`, `$1`, `$@` and `$*` are bound to `args`
/// (`$0` is `args[0]`, `$1` is `args[1]`). A parameter with no word is replaced by a plain word.
fn bind_positional(t: &str, args: &[String]) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    let all = |out: &mut Vec<String>| {
        let mut o = Vec::new();
        for a in args.iter().skip(1) {
            o.push(a.clone());
        }
        if o.is_empty() {
            o.push("_".to_string());
        }
        *out = o;
    };
    let mut variants: Vec<String> = vec![String::new()];
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$'
            && i + 1 < c.len()
            && (c[i + 1].is_ascii_digit() || matches!(c[i + 1], '@' | '*'))
        {
            let vals: Vec<String> = if c[i + 1].is_ascii_digit() {
                let n = c[i + 1].to_digit(10).unwrap_or(0) as usize;
                vec![args.get(n).cloned().unwrap_or_else(|| "_".to_string())]
            } else {
                let mut v = Vec::new();
                all(&mut v);
                v
            };
            let mut next = Vec::new();
            for base in &variants {
                for v in &vals {
                    next.push(format!("{base}{v}"));
                }
            }
            variants = next;
            i += 2;
        } else {
            for v in variants.iter_mut() {
                v.push(c[i]);
            }
            i += 1;
        }
    }
    variants
}

/// A path with each positional parameter (`$1`, `$@`, `$*`) replaced by a plain word.
fn neutral_positional(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$'
            && i + 1 < c.len()
            && (c[i + 1].is_ascii_digit() || matches!(c[i + 1], '@' | '*'))
        {
            out.push('_');
            i += 2;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Is a path segment nothing but one variable (`$X`, `${X}`)?
fn is_whole_variable(seg: &str) -> bool {
    let name = match seg.strip_prefix("${").and_then(|r| r.strip_suffix('}')) {
        Some(n) => n,
        None => match seg.strip_prefix('$') {
            Some(n) => n,
            None => return false,
        },
    };
    matches!(name, "@" | "*")
        || (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

/// Does a path segment hold a named variable (`$X`, `${X}`)?
fn holds_variable(seg: &str) -> bool {
    let c: Vec<char> = seg.chars().collect();
    c.windows(2).any(|w| {
        // Positional parameters (`$1`, `$@`, `$*`) are set by `set --` or the caller, which the
        // guard does not follow, so they count as variables the line does not assign.
        w[0] == '$' && (w[1] == '{' || w[1].is_alphanumeric() || matches!(w[1], '_' | '@' | '*'))
    })
}

fn pattern_denial(t: &str, part: &str, hit: &str) -> Decision {
    deny(
        &strings::t("sweep_core.guard.pattern_denial.1", &[("t", t)]),
        &strings::t(
            "sweep_core.guard.pattern_denial.2",
            &[("part", part), ("hit", hit)],
        ),
        &[
            &strings::t("sweep_core.guard.pattern_denial.3", &[]),
            &strings::t("sweep_core.guard.pattern_denial.4", &[]),
        ],
        &strings::t("sweep_core.guard.pattern_denial.5", &[]),
    )
}

/// One character of a path segment that may stand for more than itself.
enum Tok {
    Lit(char),
    /// `*`, `?`, `[...]`: a glob.
    Glob(bool),
    /// A command substitution, a variable or a brace group: unknown text without a slash.
    Dyn,
}

fn seg_tokens(seg: &str) -> Vec<Tok> {
    let c: Vec<char> = seg.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '*' => out.push(Tok::Glob(true)),
            '?' => out.push(Tok::Glob(false)),
            '[' => {
                while i < c.len() && c[i] != ']' {
                    i += 1;
                }
                out.push(Tok::Glob(false));
            }
            '$' => {
                if i + 1 < c.len() && c[i + 1] == '(' {
                    // `$(..)`
                    i += 4;
                } else if i + 1 < c.len() && c[i + 1] == '{' {
                    while i < c.len() && c[i] != '}' {
                        i += 1;
                    }
                } else {
                    while i + 1 < c.len() && (c[i + 1].is_ascii_alphanumeric() || c[i + 1] == '_') {
                        i += 1;
                    }
                }
                out.push(Tok::Dyn);
            }
            '`' => {
                // "`..`"
                i += 3;
                out.push(Tok::Dyn);
            }
            ch => out.push(Tok::Lit(ch)),
        }
        i += 1;
    }
    out
}

/// Whether the tokens can stand for the whole of `s`. One row of a table for each token, so the work is
/// the product of the two lengths whatever the stars (a word of many stars is not a way to stall).
fn tok_match(toks: &[Tok], s: &[char]) -> bool {
    let mut cur = vec![false; s.len() + 1];
    cur[0] = true;
    for t in toks {
        let mut next = vec![false; s.len() + 1];
        match t {
            Tok::Lit(c) => {
                for j in 0..s.len() {
                    next[j + 1] = cur[j] && s[j] == *c;
                }
            }
            Tok::Glob(false) => {
                next[1..(s.len() + 1)].copy_from_slice(&cur[..s.len()]);
            }
            _ => {
                let mut seen = false;
                for j in 0..=s.len() {
                    seen |= cur[j];
                    next[j] = seen;
                }
            }
        }
        cur = next;
    }
    cur[s.len()]
}

fn seg_matches(pat: &str, lit: &str) -> bool {
    let chars: Vec<char> = lit.chars().collect();
    tok_match(&seg_tokens(pat), &chars)
}

/// What a segment would be if every wildcard were an `x`.
fn literalize(seg: &str) -> String {
    seg_tokens(seg)
        .iter()
        .map(|k| match k {
            Tok::Lit(c) => *c,
            _ => 'x',
        })
        .collect()
}

/// The segments of an absolute pattern, with the `.` and `..` that are written out folded away.
fn pattern_segments(p: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s.to_string()),
        }
    }
    out
}

/// Every place the guard protects, as absolute paths: the protected paths of the project and of each
/// working copy, the state folder and its parent, and the transcript root.
fn protected_roots(table: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let entries: Vec<String> = table["protected"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|p| p.trim_end_matches('/').to_string())
                .collect()
        })
        .unwrap_or_default();
    let root = table["root"].as_str().unwrap_or("");
    if !root.is_empty() {
        for e in &entries {
            out.push(format!("{}/{e}", root.trim_end_matches('/')));
        }
        for e in table["protected_write"].as_array().into_iter().flatten() {
            if let Some(e) = e.as_str() {
                out.push(format!(
                    "{}/{}",
                    root.trim_end_matches('/'),
                    e.trim_end_matches('/')
                ));
            }
        }
    }
    if table["workspace"].as_bool() != Some(true) {
        if let Some(ws) = table["worktrees"].as_array() {
            for w in ws {
                if let Some(base) = w["path"].as_str() {
                    for e in &entries {
                        out.push(format!("{}/{e}", base.trim_end_matches('/')));
                    }
                }
            }
        }
    }
    for r in other_repos(table) {
        out.push(format!("{r}/.git"));
    }
    let sd = state_dir(table);
    if !sd.is_empty() {
        out.push(sd.to_string());
    }
    if let Some(b) = state_base(table) {
        out.push(b.to_string());
    }
    let tr = transcript_root(table);
    if !tr.is_empty() {
        out.push(tr.to_string());
    }
    for f in table["harness"]["folders"].as_array().into_iter().flatten() {
        if let Some(a) = f["abs"].as_str().filter(|a| a.starts_with('/')) {
            out.push(a.trim_end_matches('/').to_string());
        }
    }
    out
}

fn forbidden_abs(table: &Value, abs: &str) -> bool {
    in_state_or_base(table, abs) || in_transcripts(table, abs) || is_protected_for(table, abs, None)
}

/// Could the pattern (the segments of an absolute path, or of a path that starts with an unknown
/// absolute prefix) name a path in a protected place? Gives the protected place.
fn could_land(table: &Value, segs: &[String], free_prefix: bool) -> Option<String> {
    for root in protected_roots(table) {
        let r = pattern_segments(&root);
        let n = r.len();
        if n == 0 {
            continue;
        }
        if free_prefix {
            // The first segment stands for any absolute prefix; the literal segments after it must
            // meet the protected path.
            let rest = &segs[1.min(segs.len())..];
            for j in 0..n {
                let overlap = rest.len().min(n - j);
                if overlap == 0 || j + rest.len() < n {
                    continue;
                }
                if (0..overlap).all(|k| seg_matches(&rest[k], &r[j + k])) {
                    let mut concrete = r.clone();
                    concrete.extend(rest[overlap..].iter().map(|s| literalize(s)));
                    if forbidden_abs(table, &format!("/{}", concrete.join("/"))) {
                        return Some(root);
                    }
                }
            }
        } else if segs.len() >= n && (0..n).all(|k| seg_matches(&segs[k], &r[k])) {
            let mut concrete = r.clone();
            concrete.extend(segs[n..].iter().map(|s| literalize(s)));
            if forbidden_abs(table, &format!("/{}", concrete.join("/"))) {
                return Some(root);
            }
        }
    }
    None
}

/// The most alternatives a word's brace groups are expanded to.
const BRACE_CAP: usize = 64;

/// The alternatives inside one brace group: a comma list, or a numeric or single-letter range
/// (`j..l`, `1..3`). A range is cut at one more than the cap. `None` for text (`{}`, `{x}`).
fn brace_alts(inner: &str) -> Option<Vec<String>> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut d = 0;
    for ch in inner.chars() {
        match ch {
            '{' => {
                d += 1;
                cur.push(ch);
            }
            '}' => {
                d -= 1;
                cur.push(ch);
            }
            ',' if d == 0 => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    if parts.len() >= 2 {
        return Some(parts);
    }
    range_alts(inner)
}

/// A numeric or single-letter range, with or without a step (`j..l`, `1..9..2`, `a..e..2`), as its
/// words, cut at one more than the cap. A step of 0 counts as 1, as in bash; a step that is no number
/// leaves the group as text.
fn range_alts(inner: &str) -> Option<Vec<String>> {
    let mut it = inner.splitn(3, "..");
    let (a, b) = (it.next()?, it.next()?);
    let step = match it.next() {
        None => 1,
        Some(s) => s.parse::<i64>().ok()?.unsigned_abs().max(1),
    };
    let cap = BRACE_CAP as u64 + 1;
    if let (Ok(x), Ok(y)) = (a.parse::<i64>(), b.parse::<i64>()) {
        let n = (x.abs_diff(y) / step).saturating_add(1).min(cap);
        let sign = if y >= x { 1i128 } else { -1 };
        return Some(
            (0..n as i128)
                .map(|k| (x as i128 + sign * k * step as i128).to_string())
                .collect(),
        );
    }
    let (mut ca, mut cb) = (a.chars(), b.chars());
    if let (Some(x), Some(y), None, None) = (ca.next(), cb.next(), ca.next(), cb.next()) {
        if x.is_ascii_alphabetic() && y.is_ascii_alphabetic() {
            let (x, y) = (x as i64, y as i64);
            let n = ((x.abs_diff(y)) / step).saturating_add(1).min(cap);
            let sign = if y >= x { 1i64 } else { -1 };
            return Some(
                (0..n as i64)
                    .map(|k| ((x + sign * k * step as i64) as u8 as char).to_string())
                    .collect(),
            );
        }
    }
    None
}

/// The first top-level brace group of a word that has alternatives: what comes before it, the
/// alternatives, and what follows.
fn first_group(t: &str) -> Option<(String, Vec<String>, String)> {
    let c: Vec<char> = t.chars().collect();
    let mut depth = 0;
    let mut start = 0;
    for (i, ch) in c.iter().enumerate() {
        match ch {
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner: String = c[start + 1..i].iter().collect();
                    if let Some(alts) = brace_alts(&inner) {
                        return Some((
                            c[..start].iter().collect(),
                            alts,
                            c[i + 1..].iter().collect(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// How many words a word's brace groups make, counted without making them (saturating at one more
/// than the cap).
/// One pass, no recursion: the work and the stack grow with the length of the word and no faster.
/// Gives the words made and the groups with alternatives that make them.
fn brace_shape(t: &str) -> (usize, usize, bool) {
    struct Frame {
        start: usize,
        seq: usize,
        sum: usize,
        groups: usize,
        comma: bool,
        nested: bool,
    }
    let cap = BRACE_CAP + 1;
    let new = |start| Frame {
        start,
        seq: 1,
        sum: 0,
        groups: 0,
        comma: false,
        nested: false,
    };
    let mut stack = vec![new(0)];
    for (i, b) in t.bytes().enumerate() {
        match b {
            b'{' => stack.push(new(i)),
            b',' if stack.len() > 1 => {
                let f = stack.last_mut().unwrap();
                f.sum = f.sum.saturating_add(f.seq).min(cap);
                f.seq = 1;
                f.comma = true;
            }
            b'}' if stack.len() > 1 => {
                let f = stack.pop().unwrap();
                let inner = &t[f.start + 1..i];
                // The same rule as `brace_alts`: a group that expands is a group that is counted.
                let range = if !f.comma && !f.nested {
                    range_alts(inner)
                } else {
                    None
                };
                let (factor, eff) = match range {
                    _ if f.comma => (f.sum.saturating_add(f.seq).min(cap), 1),
                    Some(r) => (r.len(), 1),
                    None => (f.seq, 0),
                };
                let p = stack.last_mut().unwrap();
                p.seq = p.seq.saturating_mul(factor).min(cap);
                p.groups = p.groups.saturating_add(f.groups + eff).min(cap);
                p.nested = true;
            }
            _ => {}
        }
    }
    // A brace that never closed is text to the shell, and it may hide a group after it from a reader
    // that stops at it: such a word is not judged by its spellings (see `brace_expand_bounded`).
    let unmatched = stack.len() > 1;
    while stack.len() > 1 {
        let f = stack.pop().unwrap();
        let p = stack.last_mut().unwrap();
        p.seq = p
            .seq
            .saturating_mul(f.sum.saturating_add(f.seq).min(cap))
            .min(cap);
        p.groups = p.groups.saturating_add(f.groups).min(cap);
    }
    let base = &stack[0];
    (base.seq, base.groups, unmatched)
}

/// The most groups with alternatives, and the longest word, that are expanded.
const BRACE_GROUPS: usize = 8;
const BRACE_LONGEST: usize = 4096;

/// The words a word's brace groups make (`{a,b}/x` gives `a/x` and `b/x`; `{j..l}` gives `j`, `k`, `l`),
/// or `None` when they are more than the cap, or the word is long, or has many groups: the work is
/// counted first in one pass, so it stays small whatever the word.
fn brace_expand_bounded(t: &str) -> Option<Vec<String>> {
    if t.len() > BRACE_LONGEST {
        return None;
    }
    let (n, groups, unmatched) = brace_shape(t);
    if unmatched || n > BRACE_CAP || groups > BRACE_GROUPS {
        return None;
    }
    Some(expand_counted(t))
}

fn expand_counted(t: &str) -> Vec<String> {
    match first_group(t) {
        None => vec![t.to_string()],
        Some((pre, alts, post)) => alts
            .into_iter()
            .flat_map(|a| expand_counted(&format!("{pre}{a}{post}")))
            .collect(),
    }
}

/// `brace_expand_bounded`, with a word over the cap read as a wildcard in place of each group.
fn brace_expand(t: &str) -> Vec<String> {
    brace_expand_bounded(t).unwrap_or_else(|| vec![braces_to_star(t)])
}

/// A word with every brace group read as a wildcard.
fn braces_to_star(t: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in t.chars() {
        match ch {
            '{' => {
                if depth == 0 {
                    out.push('*');
                }
                depth += 1;
            }
            '}' if depth > 0 => depth -= 1,
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// A word with the variables that the same command line assigned replaced by their values.
fn subst_vars(t: &str, vars: &HashMap<String, String>) -> String {
    if !t.contains('$') {
        return t.to_string();
    }
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$' && i + 1 < c.len() {
            let mut default: Option<String> = None;
            let (name, next) = if c[i + 1] == '{' {
                match c[i + 2..].iter().position(|x| *x == '}') {
                    Some(e) => {
                        let inner: String = c[i + 2..i + 2 + e].iter().collect();
                        // `${NAME:-value}`, `${NAME-value}`, `${NAME:=value}`, `${NAME=value}`: the
                        // value stands in when the name is not set.
                        let n = inner
                            .chars()
                            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                            .count();
                        let (nm, rest) = inner.split_at(n);
                        for op in [":-", ":=", "-", "="] {
                            if n > 0 {
                                if let Some(d) = rest.strip_prefix(op) {
                                    default = Some(d.to_string());
                                    break;
                                }
                            }
                        }
                        let name = if default.is_some() {
                            nm.to_string()
                        } else {
                            inner
                        };
                        (name, i + 3 + e)
                    }
                    None => (String::new(), i + 1),
                }
            } else {
                let mut j = i + 1;
                while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '_') {
                    j += 1;
                }
                (c[i + 1..j].iter().collect::<String>(), j)
            };
            if let Some(v) = vars.get(&name) {
                out.push_str(v);
                i = next;
                continue;
            }
            if let Some(d) = default {
                out.push_str(&d);
                i = next;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

fn is_assign_word(w: &str) -> bool {
    match w.split_once('=') {
        Some((k, _)) => {
            !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !k.chars().next().unwrap().is_ascii_digit()
        }
        None => false,
    }
}

/// The names a `read` command sets.
fn read_names(rest: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut it = rest[1..].iter();
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "-p" | "-n" | "-N" | "-t" | "-u" | "-d") {
            it.next();
        } else if a == "-a" {
            names.extend(it.next().cloned());
        } else if !is_flag(a) {
            names.push(a.clone());
        }
    }
    if names.is_empty() {
        names.push("REPLY".to_string());
    }
    names
}

/// The names `read` sets from input the guard cannot see, and that the line gives no value.
fn unread_vars(
    parsed: &[crate::shellparse::Parsed],
    known: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for p in parsed {
        let rest: Vec<String> = p
            .words
            .iter()
            .skip_while(|w| {
                [
                    "do", "then", "else", "elif", "if", "while", "until", "{", "!", "time",
                ]
                .contains(&w.as_str())
            })
            .cloned()
            .collect();
        if rest.first().map(|w| w.as_str()) == Some("read") && p.input.is_none() {
            for n in read_names(&rest) {
                if !known.contains_key(&n) {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// The first of these names a word reads (`$f`, `${f}`, `${f:-x}`).
fn mentions_var(w: &str, names: &[String]) -> Option<String> {
    names
        .iter()
        .find(|n| {
            let plain = format!("${n}");
            let braced = format!("${{{n}");
            w.match_indices(&plain).any(|(i, _)| {
                !w[i + plain.len()..]
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphanumeric() || c == '_')
                    .unwrap_or(false)
            }) || w.contains(&braced)
        })
        .cloned()
}

/// The variables a command line assigns (`D=factory`, `export D=factory`), every value of each, in order.
fn assigned_vars(parsed: &[crate::shellparse::Parsed]) -> HashMap<String, Vec<String>> {
    let mut vars: HashMap<String, Vec<String>> = HashMap::new();
    const LEAD: &[&str] = &[
        "do", "then", "else", "elif", "if", "while", "until", "{", "!", "time",
    ];
    for p in parsed {
        let lead = p
            .words
            .iter()
            .take_while(|w| LEAD.contains(&w.as_str()))
            .count();
        let rest = &p.words[lead..];
        // `for d in a b c`: the variable takes each word in turn.
        if rest.first().map(|w| w.as_str()) == Some("for")
            && rest.get(2).map(|w| w.as_str()) == Some("in")
        {
            if let Some(name) = rest.get(1).filter(|n| is_assign_word(&format!("{n}="))) {
                for v in &rest[3..] {
                    vars.entry(name.to_string()).or_default().push(v.clone());
                }
            }
        }
        // `read d`: the variable takes the words of each line the command is given.
        if rest.first().map(|w| w.as_str()) == Some("read") {
            let names = read_names(rest);
            if let Some(text) = &p.input {
                for line in text.lines() {
                    let mut toks = line.split_whitespace();
                    for (n, name) in names.iter().enumerate() {
                        let v = if n + 1 == names.len() {
                            toks.by_ref().collect::<Vec<_>>().join(" ")
                        } else {
                            toks.next().unwrap_or("").to_string()
                        };
                        vars.entry(name.to_string()).or_default().push(v);
                    }
                }
            }
        }
        // `${D:=value}` and `${D=value}` assign D for the commands that follow.
        for w in &p.words {
            let mut from = 0;
            while let Some(o) = w[from..].find("${") {
                let start = from + o + 2;
                let Some(e) = w[start..].find('}') else { break };
                let inner = &w[start..start + e];
                let n = inner
                    .chars()
                    .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                    .count();
                let (nm, rest2) = inner.split_at(n);
                if n > 0 {
                    if let Some(v) = rest2.strip_prefix(":=").or_else(|| rest2.strip_prefix('=')) {
                        vars.entry(nm.to_string()).or_default().push(v.to_string());
                    }
                }
                from = start + e;
            }
        }
        let mut declared = false;
        for (k, w) in p.words.iter().enumerate() {
            if matches!(
                w.as_str(),
                "export" | "declare" | "typeset" | "readonly" | "local" | "set" | "env"
            ) {
                declared = true;
                continue;
            }
            if is_assign_word(w) && (declared || p.words[..k].iter().all(|x| is_assign_word(x))) {
                if let Some((n, v)) = w.split_once('=') {
                    vars.entry(n.to_string()).or_default().push(v.to_string());
                }
            } else if !declared {
                break;
            }
        }
    }
    vars
}

/// Does the line really change what a glob matches: `shopt -s dotglob`, a `GLOBIGNORE=` assignment, or
/// a shell started with `-O dotglob` (or given such a script)? The word in a quoted text, a pattern
/// or a commit message does not.
fn changes_dot_globs(
    parsed: &[crate::shellparse::Parsed],
    all_vars: &HashMap<String, Vec<String>>,
) -> bool {
    if all_vars.contains_key("GLOBIGNORE") {
        return true;
    }
    parsed.iter().any(|p| {
        let Some(i) = crate::shellparse::program_index(&p.words) else {
            return false;
        };
        let prog = basename(&p.words[i]);
        let args = &p.words[i + 1..];
        if prog == "shopt" {
            let sets = args
                .iter()
                .any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('s'));
            return sets && args.iter().any(|a| a == "dotglob");
        }
        if SHELLS.contains(&prog) {
            // `bash -O dotglob`, `bash -c 'shopt -s dotglob; ...'`, `bash -c 'GLOBIGNORE=...'`.
            return args.iter().enumerate().any(|(k, a)| {
                (a == "dotglob" && k > 0 && args[k - 1].starts_with("-O"))
                    || a.contains("shopt -s dotglob")
                    || a.contains("shopt -s -- dotglob")
                    || (a.contains("shopt") && a.contains("dotglob") && a.contains(" -s"))
                    || a.contains("GLOBIGNORE=")
            });
        }
        false
    })
}

/// The readings of the line's variables a target is judged under: the last value of each, each
/// position of the assignments for all names together, and each value of one name with the others at
/// their last. A name assigned again later cannot hide an earlier value.
fn var_readings(vars: &HashMap<String, Vec<String>>) -> Vec<HashMap<String, String>> {
    let last: HashMap<String, String> = vars
        .iter()
        .filter_map(|(k, v)| v.last().map(|x| (k.clone(), x.clone())))
        .collect();
    // Each reading is a copy of every name, so their memory grows with the square of the assignments: a
    // line with more than a few hundred is not judged, and the call is refused (the budget is spent).
    let total: usize = vars.values().map(|v| v.len()).sum();
    if total > 256 {
        spend(usize::MAX);
        return vec![last];
    }
    let mut out = vec![last.clone()];
    let longest = vars.values().map(|v| v.len()).max().unwrap_or(0);
    for i in 0..longest {
        out.push(
            vars.iter()
                .filter_map(|(k, v)| v.get(i.min(v.len() - 1)).map(|x| (k.clone(), x.clone())))
                .collect(),
        );
    }
    for (k, v) in vars {
        for x in v {
            // Each reading is a copy of every name: the work grows with the square of the names.
            if !spend(last.len() + 1) {
                return out;
            }
            let mut m = last.clone();
            m.insert(k.clone(), x.clone());
            out.push(m);
        }
    }
    out
}

/// Judge what a path in an interpreter's text or a script name would open or run.
fn judge_text_path(
    table: &Value,
    t: &str,
    dir: &Option<String>,
    part: &str,
    reach: Reach,
) -> Option<Decision> {
    let abs = target_abs(t, dir)?;
    if in_state_or_base(table, &abs) {
        return Some(state_denial());
    }
    if is_protected_for(table, &abs, Some(reach)) {
        return Some(path_denial(&abs, part, reach));
    }
    None
}

/// The refusal of a git command, or `allow()`.
/// An assignment of any `GIT_*` variable: they point git at another repository, index, object store or
/// config (aliases and hooks included), so none is set on a command line, by `env` or by `export`.
fn git_env_assignment(w: &str) -> bool {
    let w = w.trim_start_matches(['"', '\'']);
    // The programs git starts for an editor, a pager or a browser come from these as well.
    for n in ["EDITOR", "VISUAL", "PAGER", "BROWSER"] {
        if w.strip_prefix(n).is_some_and(|r| r.starts_with('=')) {
            return true;
        }
    }
    let Some(rest) = w.strip_prefix("GIT_") else {
        return false;
    };
    let name_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let after = &rest[name_len..];
    name_len > 0 && (after.starts_with('=') || after.starts_with("+="))
}

/// A path word that git would read as more than one literal name: pathspec magic, a glob, the copy's
/// root or a folder.
fn git_path_is_not_literal(dir: &str, word: &str) -> bool {
    word.is_empty()
        || word.starts_with(':')
        || word.contains(['*', '?', '[', '\\'])
        || word == "."
        || word == ".."
        || word.ends_with('/')
        || word.split('/').any(|c| c == "..")
        || Path::new(dir).join(word).is_dir()
}

/// Long options a read-only, `add`, `commit`, `rm` or `mv` call may carry, named in full (a value comes
/// after `=`). None writes a file, runs a program, reads paths from a file or reaches another tree.
const GIT_LONG_OK: &[&str] = &[
    "--oneline",
    "--stat",
    "--numstat",
    "--shortstat",
    "--name-only",
    "--name-status",
    "--no-color",
    "--color",
    "--short",
    "--branch",
    "--porcelain",
    "--cached",
    "--staged",
    "--all",
    "--graph",
    "--decorate",
    "--abbrev-commit",
    "--no-abbrev-commit",
    "--pretty",
    "--format",
    "--abbrev",
    "--max-count",
    "--since",
    "--until",
    "--author",
    "--follow",
    "--merges",
    "--no-merges",
    "--first-parent",
    "--reverse",
    "--date",
    "--relative",
    "--no-renames",
    "--summary",
    "--patch",
    "--no-patch",
    "--unified",
    "--verify",
    "--show-toplevel",
    "--abbrev-ref",
    "--is-inside-work-tree",
    "--list",
    "--dry-run",
    "--verbose",
    "--quiet",
    "--update",
    "--intent-to-add",
    "--message",
    "--amend",
    "--no-edit",
    "--allow-empty",
    "--no-verify",
    "--recursive",
    "--force",
    "--stdin",
    "--no-filters",
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-space-change",
    "--check",
    "--untracked-files",
];

/// Short options, bundled or not, that take no program, file or tree: only these letters may appear.
const GIT_SHORT_OK: &str = "aAunvqsmplrfkUwbz0123456789";

/// What a read-only form takes beyond the plain options: short letters, the letters among them whose
/// value may follow in the same word (`-Sname`, `-C50`), and long names. None of them writes a file or
/// runs a program.
struct GitReads {
    short: &'static str,
    valued: &'static str,
    long: &'static [&'static str],
}

/// The plain options alone.
const GIT_PLAIN: GitReads = GitReads {
    short: "",
    valued: "",
    long: &[],
};

/// `git log`, `git diff`, `git show`, `git blame` and their plumbing: searching the history (`-S`, `-G`,
/// `--grep`) and finding copies and renames (`-C`, `-M`, `-B`).
const GIT_LOG_READS: GitReads = GitReads {
    short: "SGCMBiEFPW",
    valued: "SGCMB",
    long: &[
        "--pickaxe-regex",
        "--pickaxe-all",
        "--find-renames",
        "--find-copies",
        "--find-copies-harder",
        "--break-rewrites",
        "--grep",
        "--all-match",
        "--invert-grep",
        "--regexp-ignore-case",
        "--extended-regexp",
        "--fixed-strings",
        "--perl-regexp",
        "--word-diff",
        "--color-words",
        "--ignore-all-space",
        "--ignore-blank-lines",
        "--diff-filter",
        "--function-context",
        "--text",
    ],
};

/// `git grep`: matching and context options. `-O` (`--open-files-in-pager`) runs a program and is not
/// here, and neither is `--no-index`, which searches outside the repository.
const GIT_GREP_READS: GitReads = GitReads {
    short: "iEFPeHhoxIcLWABCm",
    valued: "eABCm",
    long: &[
        "--line-number",
        "--ignore-case",
        "--word-regexp",
        "--invert-match",
        "--count",
        "--files-with-matches",
        "--files-without-match",
        "--extended-regexp",
        "--basic-regexp",
        "--fixed-strings",
        "--perl-regexp",
        "--heading",
        "--break",
        "--show-function",
        "--function-context",
        "--only-matching",
        "--max-depth",
        "--max-count",
        "--context",
        "--before-context",
        "--after-context",
        "--untracked",
        "--and",
        "--or",
        "--not",
        "--all-match",
        "--full-name",
        "--null",
        "--column",
        "--text",
        "--exclude-standard",
        "--no-exclude-standard",
    ],
};

/// Are the options before `--` all named in full from `GIT_LONG_OK` or the form's own list, and every
/// short bundle made of letters from `GIT_SHORT_OK` or the form's own letters? A word that is not an
/// option is a value or a path, judged elsewhere.
fn options_are_plain(rest: &[&str], extra: &GitReads) -> bool {
    rest.iter().take_while(|a| **a != "--").all(|a| {
        if let Some(long) = a.strip_prefix("--") {
            let name = format!("--{}", long.split('=').next().unwrap_or(""));
            GIT_LONG_OK.contains(&name.as_str()) || extra.long.contains(&name.as_str())
        } else if let Some(short) = a.strip_prefix('-') {
            for c in short.chars() {
                // The rest of the word is the value of this letter.
                if extra.valued.contains(c) {
                    return true;
                }
                if !GIT_SHORT_OK.contains(c) && !extra.short.contains(c) {
                    return false;
                }
            }
            true
        } else {
            true
        }
    })
}

/// What a git command run from a working copy may be. An allow-list: the read-only forms, `add`,
/// `commit`, and `checkout`, `restore` and `reset` on literal paths of the copy. Everything else is
/// refused, because the guard does not follow what it would change in the tree, the index or the config.
fn wc_git_gate(dir: &str, w: &[String], i: usize, sub: &str, rest: &[&str]) -> Option<String> {
    let refuse = |key: &str| Some(crate::strings::t(key, &[("sub", sub)]));
    // Options before the subcommand: only `-C` to the folder the command already runs in, and the pager.
    let mut j = 1;
    while j < i {
        match w[j].as_str() {
            "--no-pager" | "-P" | "--paginate" | "-p" | "--no-optional-locks" => j += 1,
            "-C" => {
                let to = w.get(j + 1).map(|d| resolve(d, dir));
                if to.as_deref() != Some(resolve(".", dir).as_str()) {
                    return refuse("guard_recommended.git.option");
                }
                j += 2;
            }
            _ => return refuse("guard_recommended.git.option"),
        }
    }
    let dashdash = rest.iter().position(|a| *a == "--");
    let paths_after = |from: usize| -> Option<String> {
        rest[from..]
            .iter()
            .filter(|a| **a != "--")
            .find(|a| git_path_is_not_literal(dir, a))
            .and_then(|_| refuse("guard_recommended.git.pathspec"))
    };
    match sub {
        "status" | "diff" | "log" | "show" | "rev-parse" | "ls-files" | "ls-tree" | "blame"
        | "describe" | "shortlog" | "cat-file" | "merge-base" | "rev-list" | "diff-tree"
        | "show-ref" | "for-each-ref" | "name-rev" | "diff-files" | "diff-index"
        | "check-ignore" | "version" | "hash-object" | "update-index" | "checkout-index"
        | "add" | "commit" | "grep" => {
            // Index plumbing keeps its own judge below; every other form takes only options named in
            // full from a short list: git accepts abbreviated long options and bundled short ones, so
            // a block-list of the dangerous names (`--output`, `--ext-diff`, `-O`) would miss `--out`.
            let extra = match sub {
                "diff" | "log" | "show" | "blame" | "shortlog" | "rev-list" | "diff-tree"
                | "diff-files" | "diff-index" => &GIT_LOG_READS,
                "grep" => &GIT_GREP_READS,
                _ => &GIT_PLAIN,
            };
            if !matches!(sub, "update-index" | "checkout-index") && !options_are_plain(rest, extra)
            {
                return refuse("guard_recommended.git.option");
            }
            None
        }
        "branch" => {
            let read = rest.iter().all(|a| {
                matches!(
                    *a,
                    "--show-current"
                        | "-a"
                        | "-r"
                        | "-l"
                        | "--list"
                        | "-v"
                        | "-vv"
                        | "--all"
                        | "--remotes"
                )
            });
            if read {
                None
            } else {
                refuse("guard_recommended.git.sub")
            }
        }
        "rm" | "mv" => {
            if !options_are_plain(rest, &GIT_PLAIN) || rest.iter().any(|a| a.starts_with(':')) {
                refuse("guard_recommended.git.pathspec")
            } else {
                None
            }
        }
        "stash" => {
            if matches!(rest.first(), Some(&"list") | Some(&"show"))
                && options_are_plain(&rest[1..], &GIT_PLAIN)
            {
                None
            } else {
                refuse("guard_recommended.git.sub")
            }
        }
        "apply" => None, // judged by its own rule below
        "checkout" => {
            const SAFE: [&str; 11] = [
                "-f",
                "--force",
                "-q",
                "--quiet",
                "--ours",
                "--theirs",
                "--overlay",
                "--no-overlay",
                "--progress",
                "--no-progress",
                "--ignore-skip-worktree-bits",
            ];
            let Some(k) = dashdash else {
                return refuse("guard_recommended.checkout.because_plain");
            };
            if !rest[..k].iter().all(|a| SAFE.contains(a) || *a == "HEAD") || rest.len() == k + 1 {
                return refuse("guard_recommended.checkout.because_plain");
            }
            paths_after(k + 1)
        }
        "restore" => {
            let mut k = 0;
            let mut paths: Vec<&str> = Vec::new();
            while k < rest.len() {
                let a = rest[k];
                match a {
                    "--" => {
                        paths.extend(rest[k + 1..].iter().copied());
                        break;
                    }
                    "--staged"
                    | "-S"
                    | "--worktree"
                    | "-W"
                    | "-q"
                    | "--quiet"
                    | "--ours"
                    | "--theirs"
                    | "--overlay"
                    | "--no-overlay"
                    | "--progress"
                    | "--no-progress"
                    | "--ignore-skip-worktree-bits" => {}
                    "--source=HEAD" => {}
                    "--source" | "-s" if rest.get(k + 1) == Some(&"HEAD") => k += 1,
                    _ if a.starts_with('-') => return refuse("guard_recommended.git.option"),
                    _ => paths.push(a),
                }
                k += 1;
            }
            if paths.is_empty() || paths.iter().any(|a| git_path_is_not_literal(dir, a)) {
                return refuse("guard_recommended.git.pathspec");
            }
            None
        }
        "reset" => {
            let before: Vec<&str> = rest.iter().copied().take_while(|a| *a != "--").collect();
            let flags_ok = before
                .iter()
                .filter(|a| a.starts_with('-'))
                .all(|a| matches!(*a, "--soft" | "--mixed" | "--hard" | "-q" | "--quiet"));
            let words: Vec<&&str> = before.iter().filter(|a| !a.starts_with('-')).collect();
            let rev_ok = words.first().is_none_or(|a| **a == "HEAD");
            if !flags_ok || !rev_ok {
                return refuse("guard_recommended.git.reset");
            }
            let from = dashdash.map_or(0, |d| d + 1);
            let tail: Vec<&str> = if dashdash.is_some() {
                rest[from..].to_vec()
            } else {
                words.iter().skip(1).map(|a| **a).collect()
            };
            if tail.iter().any(|a| git_path_is_not_literal(dir, a)) {
                return refuse("guard_recommended.git.pathspec");
            }
            None
        }
        _ => refuse("guard_recommended.git.sub"),
    }
}

/// The branch rule of a working copy (TH-8, D-54): a git command that makes, moves, renames or deletes a
/// branch passes only when every branch it names is the copy's own, by its full name, which carries the
/// space and the intent; and `git stash` is denied, because its list is shared by every working copy of a
/// repository.
fn branch_rule(sub: &str, rest: &[&str], own: &str) -> Option<Decision> {
    let refuse = |what: &str, name: &str| {
        Some(deny(
            &crate::strings::t(
                "guard_intents.branch.refused",
                &[("what", what), ("name", name)],
            ),
            &crate::strings::t("guard_intents.branch.because", &[("own", own)]),
            &[&crate::strings::t("guard_intents.branch.step", &[])],
            &crate::strings::t("guard_intents.branch.worked", &[]),
        ))
    };
    if sub == "stash" {
        return Some(deny(
            &crate::strings::t("guard_intents.stash.refused", &[]),
            &crate::strings::t("guard_intents.stash.because", &[]),
            &[&crate::strings::t("guard_intents.stash.step", &[])],
            &crate::strings::t("guard_intents.stash.worked", &[]),
        ));
    }
    let own_only = |names: Vec<&str>, what: &str| -> Option<Decision> {
        names
            .into_iter()
            .find(|n| *n != own)
            .and_then(|n| refuse(what, n))
    };
    match sub {
        "branch" => {
            const MAKES: &[&str] = &[
                "-d",
                "-D",
                "-m",
                "-M",
                "-c",
                "-C",
                "-f",
                "--force",
                "--delete",
                "--move",
                "--copy",
                "--set-upstream-to",
                "-u",
                "--unset-upstream",
                "--edit-description",
            ];
            const LISTS: &[&str] = &[
                "-l",
                "--list",
                "-a",
                "--all",
                "-r",
                "--remotes",
                "-v",
                "-vv",
                "--verbose",
                "--show-current",
                "--contains",
                "--no-contains",
                "--merged",
                "--no-merged",
                "--points-at",
                "--sort",
                "--format",
                "--column",
                "--no-column",
                "-i",
                "--ignore-case",
                "--abbrev",
            ];
            let flags_make = rest.iter().any(|a| {
                MAKES.contains(a)
                    || a.starts_with("--set-upstream-to=")
                    || a.starts_with("--delete")
                    || a.starts_with("--move")
                    || a.starts_with("--copy")
            });
            let lists = rest.iter().any(|a| {
                LISTS.contains(a)
                    || a.starts_with("--contains=")
                    || a.starts_with("--merged=")
                    || a.starts_with("--no-merged=")
                    || a.starts_with("--points-at=")
                    || a.starts_with("--sort=")
                    || a.starts_with("--format=")
            });
            if flags_make || !lists {
                return own_only(
                    rest.iter()
                        .copied()
                        .filter(|a| !a.starts_with('-'))
                        .collect(),
                    "branch",
                );
            }
            None
        }
        "checkout" | "switch" => {
            // The name after a flag that makes a branch, and the start point after it, which is a
            // revision and not a branch made.
            let makes: &[&str] = &[
                "-b",
                "-B",
                "--orphan",
                "-c",
                "-C",
                "--create",
                "--force-create",
            ];
            let mut names: Vec<&str> = Vec::new();
            let mut it = rest.iter().copied();
            while let Some(a) = it.next() {
                if makes.contains(&a) {
                    if let Some(n) = it.next() {
                        names.push(n);
                    }
                } else if let Some(n) = a
                    .strip_prefix("--orphan=")
                    .or_else(|| a.strip_prefix("--create="))
                    .or_else(|| a.strip_prefix("--force-create="))
                {
                    names.push(n);
                } else if a.len() > 2
                    && (a.starts_with("-b") || a.starts_with("-B"))
                    && !a.starts_with("--")
                {
                    names.push(&a[2..]);
                }
            }
            own_only(names, sub)
        }
        "fetch" => {
            // A fetch into a branch names it as the right side of a refspec.
            let into: Vec<&str> = rest
                .iter()
                .copied()
                .filter(|a| !a.starts_with('-'))
                .filter_map(|a| a.trim_start_matches('+').split_once(':').map(|(_, r)| r))
                .collect();
            own_only(into, "fetch")
        }
        _ => None,
    }
}

fn judge_git(table: &Value, dir: &str, w: &[String]) -> Decision {
    let main_branch = table["main_branch"].as_str().unwrap_or("main");
    let prefix = table["branch_prefix"].as_str().unwrap_or("bf/");
    let Some((i, sub)) = git_sub(w) else {
        return allow();
    };
    let (target, own_branch, own_id) = {
        let mut d = dir.to_string();
        let mut j = 1;
        while j + 1 < w.len() && j < i {
            if w[j] == "-C" {
                d = resolve(&w[j + 1], dir);
            }
            j += 1;
        }
        let z = zone_of(table, &d);
        (z.kind.to_string(), z.branch.clone(), z.id.to_string())
    };
    // A row of a table in today's form names no branch: the flat first intent's name is the prefix and
    // the ID.
    let own_branch = if own_branch.is_empty() {
        format!("{prefix}{own_id}")
    } else {
        own_branch
    };
    let in_unit = target == "unit";
    let in_wc = in_unit || target == "checkpoint";
    let rest: Vec<&str> = w[i + 1..].iter().map(|s| s.as_str()).collect();
    let why = |s: &str| {
        deny(
            &strings::t("sweep_core.guard.judge_git.1", &[("sub", sub)]),
            s,
            &[
                &strings::t("sweep_core.guard.judge_git.2", &[]),
                &strings::t("sweep_core.guard.judge_git.3", &[]),
            ],
            &strings::t("sweep_core.guard.judge_git.4", &[]),
        )
    };
    if w.iter().any(|x| {
        matches!(
            x.as_str(),
            "--git-dir" | "--work-tree" | "--exec-path" | "--namespace" | "--super-prefix"
        )
    }) || w.iter().any(|x| {
        x.starts_with("--git-dir=")
            || x.starts_with("--work-tree=")
            || x.starts_with("--exec-path=")
            || x.starts_with("--namespace=")
    }) {
        return why(&strings::t("sweep_core.guard.judge_git.5", &[]));
    }
    // Config given on the command line, by `-c` or `--config-env`, with the key compared in any case.
    let bad_key = |k: &str| {
        let k = k.to_lowercase();
        [
            "core.",
            "alias.",
            "filter.",
            "include.",
            "includeif.",
            "url.",
            "credential.",
            "diff.",
            "merge.",
            "gpg.",
            "http.",
            "protocol.",
            "sendemail.",
            "pager.",
            "sequence.",
            "uploadpack.",
            "receive.",
            "safe.",
            "init.",
            "gc.",
            "fetch.",
            "push.",
            "pull.",
        ]
        .iter()
        .any(|p| k.starts_with(p))
    };
    let before_sub = &w[1..i];
    if before_sub
        .windows(2)
        .any(|p| p[0] == "-c" && bad_key(&p[1]))
        || before_sub.iter().any(|x| {
            x.strip_prefix("--config-env=").is_some_and(bad_key)
                || (x.len() > 2 && x.starts_with("-c") && !x.starts_with("--") && bad_key(&x[2..]))
        })
        || before_sub
            .windows(2)
            .any(|p| p[0] == "--config-env" && bad_key(&p[1]))
    {
        return why(&strings::t("sweep_core.guard.judge_git.6", &[]));
    }
    let session_wc = matches!(zone_of(table, dir).kind, "unit" | "checkpoint");
    if session_wc {
        if let Some(m) = wc_git_gate(dir, w, i, sub, &rest) {
            return why(&m);
        }
    }
    // In a working copy a branch is made, moved, renamed or deleted only if it is the copy's own, by its
    // full name, and the stash, whose list all working copies of a repository share, is not used (TH-8).
    if in_wc || target == "review" {
        if let Some(d) = branch_rule(sub, &rest, &own_branch) {
            return d;
        }
    }
    // An unknown subcommand is usually the user's own alias; setting one up is refused below
    // (`git config alias.*`, `git -c alias.*`), and moving a ref is refused by name.
    if sub == "config"
        && rest.iter().any(|a| {
            let a = a.to_lowercase();
            a.starts_with("alias.")
                || a.starts_with("filter.")
                || a.starts_with("core.")
                || a.starts_with("include")
                || a.starts_with("url.")
        })
    {
        return why(&strings::t("sweep_core.guard.judge_git.7", &[]));
    }
    match sub {
        "stash" if !in_unit && matches!(rest.first(), Some(&"list") | Some(&"show")) => {}
        "push" => return why(&strings::t("sweep_core.guard.judge_git.8", &[])),
        "update-ref" | "pull" | "worktree" | "reflog" | "gc" | "replace" | "filter-branch"
        | "symbolic-ref" => return why(&strings::t("sweep_core.guard.judge_git.9", &[])),
        "fetch" if rest.iter().any(|a| a.contains(':') || a.starts_with('+')) => {
            return why(&strings::t("sweep_core.guard.judge_git.10", &[]))
        }
        // Taking in another branch's commits is the engine's step even in a unit's own working copy: it
        // would bring in files that the unit's scope never covered, and the guard cannot judge them.
        "merge" | "rebase" | "cherry-pick" | "am" if in_unit => {
            return why(&strings::t("sweep_core.guard.judge_git.11", &[]));
        }
        // Moving the working tree onto another branch's files brings in what the unit's scope never
        // covered: `git switch`, `git read-tree`, and a reset that names the main branch or an engine
        // branch, or a hard reset onto a revision.
        "switch" | "read-tree" if in_unit => {
            return why(&strings::t("sweep_core.guard.judge_git.12", &[]));
        }
        "reset" if in_unit => {
            let before_paths: Vec<&str> = rest.iter().copied().take_while(|a| *a != "--").collect();
            let hard = before_paths
                .iter()
                .any(|a| matches!(*a, "--hard" | "--merge" | "--keep"));
            let revs: Vec<&str> = before_paths
                .iter()
                .copied()
                .filter(|a| !a.starts_with('-') && !a.starts_with("HEAD"))
                .collect();
            let names_branch = revs
                .iter()
                .any(|a| *a == main_branch || a.starts_with(prefix) || a.starts_with("origin/"));
            if names_branch || (hard && !revs.is_empty()) {
                return why(&strings::t("sweep_core.guard.judge_git.13", &[]));
            }
        }
        // A patch writes the files it names, links and other modes too, and the guard does not read
        // it: in a working copy only the forms that write nothing pass.
        "apply" if in_wc => {
            let reads_only = rest
                .iter()
                .any(|a| matches!(*a, "--check" | "--stat" | "--numstat" | "--summary"))
                && !rest
                    .iter()
                    .any(|a| matches!(*a, "--apply" | "--index" | "--cached" | "--3way" | "-3"));
            if !reads_only {
                return why(&crate::strings::t("guard_recommended.apply.because", &[]));
            }
        }
        "merge" | "rebase" | "cherry-pick" | "revert" | "am" | "stash" | "clean" | "apply"
            if !in_unit =>
        {
            return why(&strings::t("sweep_core.guard.judge_git.14", &[]));
        }
        "reset"
            if !in_unit
                && rest
                    .iter()
                    .any(|a| matches!(*a, "--hard" | "--merge" | "--keep")) =>
        {
            return why(&strings::t("sweep_core.guard.judge_git.15", &[]))
        }
        "checkout" | "switch" | "restore" | "commit"
            if !in_unit
                && !rest.contains(&"--")
                && rest
                    .iter()
                    .any(|a| a.starts_with(prefix) || a.contains(&format!(":{main_branch}"))) =>
        {
            return why(&strings::t("sweep_core.guard.judge_git.16", &[]))
        }
        // Git plumbing that writes the index or the working tree without a name the scope can judge, or
        // that turns a file into a symbolic link.
        "update-index" | "checkout-index" if in_wc => {
            let owned: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let link = |s: &str| {
                deny(
                    &strings::t("sweep_core.guard.judge_git.17", &[("sub", sub), ("s", s)]),
                    &strings::t("sweep_core.guard.judge_git.18", &[]),
                    &[
                        &crate::strings::t("guard_recommended.link.step1", &[]),
                        &crate::strings::t("guard_recommended.link.step2", &[]),
                    ],
                    &crate::strings::t("guard_recommended.link.worked", &[]),
                )
            };
            if sub == "update-index" {
                if owned.iter().any(|a| long_option(a, "--index-info", 5)) {
                    return link(&strings::t("sweep_core.guard.judge_git.19", &[]));
                }
                for (mode, _) in cacheinfo_entries(&owned) {
                    if u32::from_str_radix(mode.trim(), 8)
                        .map_or(true, |m| m & 0o170000 == 0o120000)
                    {
                        return link(&strings::t("sweep_core.guard.judge_git.20", &[]));
                    }
                }
            } else if owned.iter().any(|a| {
                (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('a'))
                    || long_option(a, "--all", 4)
                    || long_option(a, "--stdin", 5)
                    || long_option(a, "--prefix", 4)
                    || long_option(a, "--temp", 4)
            }) {
                return link(&strings::t("sweep_core.guard.judge_git.21", &[]));
            }
        }
        "branch" => {
            let force = rest.iter().any(|x| {
                matches!(
                    *x,
                    "-d" | "-D"
                        | "-f"
                        | "--force"
                        | "-m"
                        | "-M"
                        | "--delete"
                        | "-c"
                        | "-C"
                        | "--move"
                        | "--copy"
                )
            });
            let names = rest
                .iter()
                .any(|x| *x == main_branch || x.starts_with(prefix));
            if force && names {
                return why(&strings::t("sweep_core.guard.judge_git.22", &[]));
            }
        }
        _ => {}
    }
    allow()
}

/// Every subcommand of `bf`. A call whose subcommand is not one of these, written literally, is denied.
const BF_KNOWN: &[&str] = &[
    "init",
    "record",
    "id",
    "ledger",
    "plan",
    "run",
    "status",
    "log",
    "next",
    "report",
    "brief",
    "unit",
    "evidence",
    "checkpoint",
    "gate",
    "test-mode",
    "view",
    "render",
    "ask",
    "answer",
    "questions",
    "amend",
    "cost",
    "stuck",
    "doctor",
    "guard",
    "head",
    "policy",
    "repo",
    "repair",
    "page",
    "hand-in",
    "map",
    "version",
    "help",
    "human-turn",
    "roles",
    "checks",
    "progress",
    "scan",
    "legal",
    "preset",
    "uiux",
    "review",
    "intent",
    "space",
    "knowledge",
    "mockup",
    "rules",
    "waiting",
    "audit",
    "absent",
    "clean",
    "hook",
];

/// What a working copy may run: (subcommand, the second words allowed; empty = any). A unit's
/// working copy also reports and files findings; a checkpoint's only runs checks and reads.
const UNIT_BF: &[(&str, &[&str])] = &[
    ("report", &[]),
    ("ask", &[]),
    ("status", &[]),
    (
        "evidence",
        &["run", "verify", "fail", "unreachable", "attach"],
    ),
    ("record", &["get", "list", "put"]),
    ("unit", &["restore", "owns"]),
    ("scan", &["secrets", "licences", "licenses"]),
    // The writer of a note of code knowledge hands it in from its copy (C-14). Reading a note is not
    // for a working copy: nothing in the build reads it (R-24, D-22).
    ("knowledge", &["put"]),
];
/// The record kinds a working copy may put: a finding (builders' reviewers and the security and legal
/// auditors), a threat (the security expert) and a legal record (the lawyer and the legal auditor).
const PUT_KINDS: &[&str] = &["finding", "threat", "legal"];
/// Whether `w` (from `report` on) is `report <K> ... --role <R> --check <X> ... --token <T>` for this
/// checkpoint's working copy and one of its audits `(X, R)`. The engine still checks the token and the role.
fn audit_report(here: &Zone, w: &[String]) -> bool {
    let flag = |name: &str| {
        let found: Vec<&str> = w
            .windows(2)
            .filter(|x| x[0] == name)
            .map(|x| x[1].as_str())
            .collect();
        // A flag given twice is not the directive's command.
        match found.as_slice() {
            [one] if !one.is_empty() && !one.starts_with('-') => Some(*one),
            _ => None,
        }
    };
    let (Some(role), Some(check), Some(_token)) =
        (flag("--role"), flag("--check"), flag("--token"))
    else {
        return false;
    };
    w.get(1).map(|k| k.as_str()) == Some(here.id)
        && here.audits.iter().any(|(c, r)| c == check && r == role)
}

const CP_BF: &[(&str, &[&str])] = &[
    ("ask", &[]),
    ("status", &[]),
    (
        "evidence",
        &["run", "verify", "fail", "unreachable", "attach"],
    ),
    ("record", &["get", "list", "put"]),
    ("unit", &["owns"]),
    ("scan", &["secrets", "licences", "licenses"]),
];

fn human_turn_denial() -> Decision {
    deny(
        &strings::t("sweep_core.guard.human_turn_denial.1", &[]),
        &strings::t("sweep_core.guard.human_turn_denial.2", &[]),
        &[
            &strings::t("sweep_core.guard.human_turn_denial.3", &[]),
            &strings::t("sweep_core.guard.human_turn_denial.4", &[]),
        ],
        &strings::t("sweep_core.guard.human_turn_denial.5", &[]),
    )
}

/// Programs whose arguments are text to print, search or list, never a command to run. `bf human-turn`
/// as separate words after one of these is data.
const DATA_PROGRAMS: &[&str] = &[
    "echo", "printf", "grep", "egrep", "fgrep", "rg", "ag", "cat", "head", "tail", "less", "more",
    "ls", "wc", "which", "type", "whereis", "man", "stat", "diff", "test", "[", "true", "false",
    "cd", "git", "sed", "awk", "gawk", "mawk",
];

/// Does a command hold the engine's name followed later by the word `human-turn`, as separate words,
/// where the program is not one that only prints text? The engine's name may be a variable.
fn names_human_turn_call(words: &[String]) -> bool {
    names_bf_word_call(words, "human-turn")
}

/// The same for any word of the engine's command line: the engine's name followed later by `word`.
fn names_bf_word_call(words: &[String], word: &str) -> bool {
    let Some(i) = crate::shellparse::program_index(words) else {
        return false;
    };
    if DATA_PROGRAMS.contains(&basename(&words[i])) {
        return false;
    }
    let Some(h) = words.iter().rposition(|w| w == word) else {
        return false;
    };
    words[i..h]
        .iter()
        .any(|w| crate::shellparse::is_engine(w) || w.contains('$') || w.contains('`'))
}

/// A call of `bf` that cannot be read, or that only the harness may make.
fn judge_call(c: &crate::shellparse::Call) -> Option<Decision> {
    let misuse = |why: String| {
        Some(deny(
            &strings::t("sweep_core.guard.judge_call.1", &[]),
            &strings::t(
                "sweep_core.guard.judge_call.2",
                &[("why", &why.to_string())],
            ),
            &[&strings::t("sweep_core.guard.judge_call.3", &[])],
            &strings::t("sweep_core.guard.judge_call.4", &[]),
        ))
    };
    if let Some(v) = &c.via {
        return misuse(strings::t(
            "sweep_core.guard.judge_call.5",
            &[("v", &v.to_string())],
        ));
    }
    if c.group {
        return misuse(crate::strings::t("guard.group.because", &[]));
    }
    let w = &c.words;
    let mut j = 1;
    while j < w.len() && w[j].starts_with('-') {
        j += if w[j] == "-C" { 2 } else { 1 };
    }
    let sub = w.get(j)?;
    if sub == "human-turn" {
        return Some(human_turn_denial());
    }
    if sub.contains('$') || sub.contains('`') {
        return misuse(strings::t("sweep_core.guard.judge_call.6", &[]));
    }
    if !sub.chars().all(|c| c.is_ascii_lowercase() || c == '-') || !BF_KNOWN.contains(&sub.as_str())
    {
        return misuse(strings::t(
            "sweep_core.guard.judge_call.7",
            &[("sub", &sub.to_string())],
        ));
    }
    None
}

/// Does a word the shell expands at run time (`$E`, `${E}x`, a backtick, `$(..)`, a brace group or a glob) stand in a `bf` call
/// before its subcommand, flags and flag values included? It may vanish or join its neighbours and change
/// what the parser reads, so it cannot be judged. `words` are the words after the program; the part read
/// is the shortest prefix that holds two plain words (the subcommand and the word after it), or all.
fn run_time_before_subcommand(words: &[String]) -> bool {
    let end = (1..=words.len())
        .find(|&k| crate::cli::Args::parse(&words[..k]).pos.len() >= 2)
        .unwrap_or(words.len());
    words[..end]
        .iter()
        .take_while(|x| x.as_str() != "--")
        .any(|x| run_time_word(x))
}

/// Is `x` a word the shell may change at run time? A variable, a substitution, a glob (zsh's extended
/// ones too: `^x`, `x#`, `a~b`, `(a|b)`), a brace group (`{a,b}`, `{a..b}`, zsh's `{c}heck` under
/// `brace_ccl`, bash's `{fd}`) or zsh's `=cmd`. The parse keeps no quotes, so a quoted one is refused
/// with the rest.
fn run_time_word(x: &str) -> bool {
    x.contains([
        '$', '`', '*', '?', '[', ']', '(', ')', '|', '{', '}', '#', '^',
    ]) || x.starts_with('=')
        || x.get(1..).is_some_and(|r| r.contains('~'))
}

/// The words of a `bf` call after its program and its flags (`-C <dir>` takes a value).
fn bf_rest(w: &[String]) -> &[String] {
    let mut j = 1;
    while j < w.len() && w[j].starts_with('-') {
        j += if w[j] == "-C" { 2 } else { 1 };
    }
    w.get(j..).unwrap_or(&[])
}

/// The agent type the harness put in the hook payload, if any.
/// The agent types the conductor starts with a working copy path in the prompt. They enter it from
/// outside as their first step; the main session (no agent type) and every other agent do not.
const COPY_ROLES: &[&str] = &[
    "builder",
    "reviewer",
    "verifier",
    "security-auditor",
    "legal-auditor",
    "uiux-verifier",
    "knowledge-writer",
];

/// `bf unit unblock` is the conductor's own step (R-74 acceptance 21): a call whose payload names an
/// agent type (every subagent, in a working copy or in the workspace) is refused. A stated limit: the
/// guard trusts the harness's agent type as R-69 does, so a second top-level session that the harness
/// does not mark as a subagent cannot be told from the conductor.
fn unblock_denial(agent: &str, cmd: &str) -> Option<Decision> {
    let t = |k: &str| crate::strings::t(k, &[("agent", agent)]);
    match unblock_reading(cmd) {
        None => None,
        Some(false) => Some(deny(
            &t("unblock.guard.refused"),
            &t("unblock.guard.because"),
            &[&t("unblock.guard.step")],
            &t("unblock.guard.worked"),
        )),
        Some(true) => Some(deny(
            &t("unblock.guard.opaque.refused"),
            &t("unblock.guard.opaque.because"),
            &[&t("unblock.guard.opaque.step")],
            &t("unblock.guard.opaque.worked"),
        )),
    }
}

/// Does a cargo alias that the line sets (`CARGO_ALIAS_X=...`, `export CARGO_ALIAS_X=...`,
/// `env CARGO_ALIAS_X=...`, `readonly -x` and `local -x` too, `--config alias.x=...`) hold `--human` or
/// `checkpoint finding`, or is its value unreadable? A variable whose name is read at run time
/// (`export $N=...`, `env "$N=..."`, `printf -v $N ...`) may be an alias too: the line is then read whole.
fn alias_value_hides_filing(cmd: &str) -> bool {
    let hides = |v: &str| {
        let v = v.to_ascii_lowercase();
        v.contains("--human")
            || v.contains('$')
            || v.contains('`')
            || (v.contains("checkpoint") && v.contains("finding"))
    };
    let parsed = crate::shellparse::commands(cmd);
    // `read` and `printf -v` give a variable a value the line does not show as `NAME=value`.
    let fills_alias = |w: &[String]| {
        let Some(i) = crate::shellparse::program_index(w) else {
            return false;
        };
        matches!(basename(&w[i]), "read" | "printf" | "mapfile" | "readarray")
            && w[i + 1..]
                .iter()
                .any(|a| a.to_ascii_uppercase().starts_with("CARGO_ALIAS_"))
    };
    if parsed
        .iter()
        .any(|p| crate::shellparse::sets_run_time_name(&p.words) || fills_alias(&p.words))
    {
        let low = cmd.to_ascii_lowercase();
        if low.contains("--human") || (low.contains("checkpoint") && low.contains("finding")) {
            return true;
        }
    }
    parsed.iter().any(|p| {
        let mut k = 0;
        while k < p.words.len() {
            let w = p.words[k].as_str();
            if w.to_ascii_uppercase().starts_with("CARGO_ALIAS_") {
                if let Some((_, v)) = w.split_once('=') {
                    if hides(v) {
                        return true;
                    }
                }
            } else if w == "--config" {
                if let Some(v) = p.words.get(k + 1) {
                    if (v.contains("alias") && hides(v)) || !v.contains('=') {
                        return true;
                    }
                }
            } else if let Some(v) = w.strip_prefix("--config=") {
                if (v.contains("alias") && hides(v)) || !v.contains('=') {
                    return true;
                }
            }
            k += 1;
        }
        false
    })
}

/// Is an absolute path inside the drafts folder of an intent?
fn in_drafts_folder(abs: &str, table: &Value) -> bool {
    let root = table["root"].as_str().unwrap_or("");
    // A worktree session's drafts lie at the same place in its copy of the workspace (J17).
    // A copy may lie below the root (`.claude/worktrees/<name>`): the copy is asked first.
    let rel = in_copy(table, abs)
        .map(|(_, r)| r)
        .or_else(|| under(abs, root));
    rel.is_some_and(|rel| {
        let low = rel.to_lowercase();
        table["intents"].as_array().is_some_and(|es| {
            es.iter().any(|e| {
                let d = e["drafts"]
                    .as_str()
                    .unwrap_or("")
                    .trim_end_matches('/')
                    .to_lowercase();
                !d.is_empty() && low.starts_with(&format!("{d}/")) && !low.contains("/../")
            })
        })
    })
}

/// The git subcommands that only read: the writer of a note may run these and no other.
const GIT_READS: &[&str] = &[
    "status",
    "log",
    "show",
    "diff",
    "ls-files",
    "ls-tree",
    "cat-file",
    "rev-parse",
    "rev-list",
    "blame",
    "grep",
    "describe",
    "shortlog",
    "name-rev",
    "version",
];

/// The programs the writer of a note may run besides the engine, git readers and the programs judged by
/// the paths they write: they print and write nothing (a `find` or `rg` that runs or writes is refused apart).
const WRITER_READS: &[&str] = &[
    "cat", "ls", "head", "tail", "wc", "grep", "egrep", "fgrep", "rg", "find", "file", "stat",
    "tree", "diff", "cmp", "pwd", "echo", "printf", "true", "false", "test", "[", "basename",
    "dirname", "realpath", "readlink", "which", "date", "du",
];

/// Is a git command one that only reads and runs no program? Refused are a subcommand that is not a
/// reader, a global `-c` or `--config-env` (a pager or a diff tool set on the line), `--exec-path`, and
/// the options of a reader that write a file or run a program: `--output`, `--ext-diff`, `-O` (also inside
/// a cluster of short options), `--open-files-in-pager`, `--textconv`, `--upload-pack`, `--exec`.
fn writer_git_reads(w: &[String], cwd: &str, table: &Value) -> bool {
    let Some((sub_at, sub)) = git_sub(w) else {
        return true;
    };
    if !GIT_READS.contains(&sub) {
        return false;
    }
    // `status` and `describe --dirty` refresh and write the index unless `--no-optional-locks` is given.
    if matches!(sub, "status" | "describe")
        && !w[1..sub_at].iter().any(|x| x == "--no-optional-locks")
    {
        return false;
    }
    // Git runs only on the detached copy: a git folder of the writer's own (in its drafts) may name a
    // program (`core.fsmonitor`, a `textconv`), so `--git-dir`, `--work-tree`, `--namespace` and a `-C`
    // into the drafts, or a second `-C`, are refused, and so is a plain git run from inside the drafts.
    let dir = Some(cwd.to_string());
    let in_drafts = |t: &str| match target_abs(t, &dir) {
        Some(abs) => in_drafts_folder(&resolve(&abs, cwd), table),
        None => true,
    };
    let mut changes = 0;
    let mut k = 1;
    while k < sub_at {
        let x = w[k].as_str();
        if x.starts_with("--git-dir")
            || x.starts_with("--work-tree")
            || x.starts_with("--namespace")
        {
            return false;
        }
        if x == "-C" || (x.starts_with("-C") && !x.starts_with("--")) {
            changes += 1;
            let target = if x == "-C" {
                k += 1;
                w.get(k).map(|s| s.as_str()).unwrap_or("")
            } else {
                &x[2..]
            };
            if changes > 1 || in_drafts(target) {
                return false;
            }
        }
        k += 1;
    }
    if changes == 0 && in_drafts("x") {
        return false;
    }
    let global_bad = w[1..sub_at].iter().any(|x| {
        x == "-c"
            || x.starts_with("-c")
            || x.starts_with("--config-env")
            || x.starts_with("--exec-path")
            || x.starts_with("--paginate")
            || x == "-p"
    });
    let sub_bad = w[sub_at + 1..].iter().any(|x| {
        if let Some(long) = x.strip_prefix("--") {
            [
                "output",
                "ext-diff",
                "open-files-in-pager",
                "textconv",
                "upload-pack",
                "exec",
                "pager",
            ]
            .iter()
            .any(|b| long == *b || long.starts_with(&format!("{b}=")))
        } else {
            x.starts_with('-') && x.contains('O')
        }
    });
    !global_bad && !sub_bad
}

/// Is a word a cluster of short options (`-abc`) that holds this one?
fn writer_short_flag(a: &str, flag: char) -> bool {
    a.starts_with('-') && !a.starts_with("--") && a.contains(flag)
}

/// The first command of a line that may write outside the drafts folder, as the text of the command:
/// a redirect, a program that writes or deletes, any shell, interpreter or awk (the writer only reads, so
/// code it drafted or loaded would run unread), a change of folder (`cd`, `pushd`, `popd`, `env -C`, so
/// every relative path is judged against the hook's folder), a hard link, and any git command that is
/// not a reader on the detached copy. A path built at run time counts as outside.
fn writer_shell_write(cmd: &str, cwd: &str, table: &Value) -> Option<String> {
    let dir = Some(cwd.to_string());
    let outside = |t: &str| match target_abs(t, &dir) {
        Some(abs) => !in_drafts_folder(&resolve(&abs, cwd), table),
        None => true,
    };
    for p in crate::shellparse::commands(cmd) {
        let shown = p.words.join(" ");
        if p.redirects
            .iter()
            .any(|t| !t.starts_with("/dev/") && outside(t))
        {
            return Some(shown);
        }
        let Some(i) = crate::shellparse::program_index(&p.words) else {
            // A line that is only an assignment (`PATH=<drafts>:$PATH`) changes how the next program is
            // found, so the writer may not make one.
            if !p.words.is_empty() && p.words.iter().all(|x| x.contains('=')) {
                return Some(shown);
            }
            continue;
        };
        // Only the plain word `bf`, resolved on the path, is the engine: a program of that name at any
        // path (a script the writer drafted) is no engine and is refused below as an unknown program.
        if p.words[i] == "bf" {
            continue;
        }
        // A variable set before the program (GIT_PAGER, GIT_EXTERNAL_DIFF, LD_PRELOAD, ...) can run code.
        // (`GIT_OPTIONAL_LOCKS=0` is no way round it: the writer must give `--no-optional-locks`.)
        if p.words[..i].iter().any(|x| x.contains('=')) {
            return Some(shown);
        }
        // A change of folder by a wrapper (`env -C <folder>`, `env --chdir`) moves every relative path.
        if p.words[..i]
            .iter()
            .any(|x| x.starts_with("-C") || x.starts_with("--chdir"))
        {
            return Some(shown);
        }
        // Shell keywords: a loop or a test only names words (the commands inside it are read on their own),
        // and a keyword that opens a command (`do`, `then`, `else`, `!`, ...) is read as the command after it.
        let mut at = i;
        while at < p.words.len()
            && matches!(
                p.words[at].as_str(),
                "do" | "then" | "else" | "elif" | "if" | "while" | "until" | "!" | "{" | "time"
            )
        {
            at += 1;
        }
        if at >= p.words.len() {
            continue;
        }
        if matches!(
            p.words[at].as_str(),
            "for" | "in" | "done" | "fi" | "esac" | "case" | "select" | "}"
        ) {
            continue;
        }
        let w = &p.words[at..];
        // A program word with a `/` names a path: a file the writer copied or drafted would run under a
        // reader's name. The writer uses plain program names, found on the path.
        if w[0].contains('/') {
            return Some(shown);
        }
        let prog = basename(&w[0]);
        let args = &p.words[at + 1..];
        if prog == "git" {
            if !writer_git_reads(w, cwd, table) {
                return Some(shown);
            }
            continue;
        }
        if writer_args(prog, args, &dir).iter().any(|t| outside(t)) {
            return Some(shown);
        }
        // The writer only reads: a program that is neither a reader nor one judged by the paths it writes
        // is treated as a write, since it may build, install or generate files in the copy.
        let judged = prog == "mv" || COPIERS.contains(&prog) || WRITERS.contains(&prog);
        let code_prog = SHELLS.contains(&prog) || prog == "eval" || is_interpreter(prog);
        if !judged && !code_prog && !WRITER_READS.contains(&prog) {
            return Some(shown);
        }
        if prog == "find"
            && (find_writes(args, &dir)
                || args.iter().any(|a| {
                    a.starts_with("-ok")
                        || a.starts_with("-execdir")
                        || a.starts_with("-fprint")
                        || a == "-fls"
                })
                // Only a reader may be run on the matches.
                || crate::shellparse::exec_commands(args).iter().any(|words| {
                    crate::shellparse::program_index(words)
                        .map(|k| {
                            let pr = basename(&words[k]);
                            words[k].contains('/')
                                || !WRITER_READS.contains(&pr)
                                || pr == "find"
                                || pr == "cd"
                        })
                        .unwrap_or(true)
                }))
        {
            return Some(shown);
        }
        if prog == "rg"
            && args
                .iter()
                .any(|a| a.starts_with("--pre") || a.starts_with("--hostname-bin"))
        {
            return Some(shown);
        }
        // `tree -o <file>` writes a file, and `tree -R` runs tree again in every folder with `-o`.
        if prog == "tree"
            && args.iter().any(|a| {
                a.starts_with("--o") || writer_short_flag(a, 'o') || writer_short_flag(a, 'R')
            })
        {
            return Some(shown);
        }
        // `file -C` compiles a magic file and writes `.mgc` into the current folder.
        if prog == "file"
            && args
                .iter()
                .any(|a| a.starts_with("--c") || writer_short_flag(a, 'C'))
        {
            return Some(shown);
        }
        // A hard link from the drafts into the copy lets a write in the drafts change a file of the copy.
        if prog == "ln"
            || (matches!(prog, "cp" | "rsync")
                && args
                    .iter()
                    .any(|a| a.starts_with("--l") || (prog == "cp" && writer_short_flag(a, 'l'))))
        {
            return Some(shown);
        }
        // The writer only reads and needs no shell, interpreter or awk: a script it drafted, a file that
        // inline code loads and an awk pipe to a command all run code nobody reads. All are refused.
        // `rsync` (`-e`, `--rsh`, `--rsync-path` run a program, `--log-file` and `--write-batch` write
        // anywhere, `--remove-source-files` deletes) and `install` (`--strip-program` runs a program) are
        // refused outright, and so is `chmod`, which would make a drafted file a program.
        if code_prog
            || matches!(
                prog,
                "nawk"
                    | "busybox"
                    | "rsync"
                    | "install"
                    | "chmod"
                    | "chown"
                    | "chgrp"
                    | "cp"
                    | "mv"
            )
        {
            return Some(shown);
        }
        if COMPRESSORS.contains(&prog)
            || EDITORS.contains(&prog)
            || matches!(prog, "tar" | "unzip" | "patch" | "dd")
        {
            return Some(shown);
        }
    }
    None
}

/// `bf knowledge refresh` is the human's request, run by the conductor (D-24): a call whose payload names
/// an agent type is refused. A stated limit: the guard trusts the harness's agent type, as for
/// `bf unit unblock`.
fn knowledge_refresh_denial(cmd: &str) -> Option<Decision> {
    let refresh = crate::shellparse::engine_calls(cmd).iter().any(|c| {
        let plain = crate::cli::Args::parse(c.words.get(1..).unwrap_or(&[])).pos;
        plain.first().map(|x| x.as_str()) == Some("knowledge")
            && plain.get(1).map(|x| x.as_str()) == Some("refresh")
    });
    refresh.then(|| {
        let t = |k: &str| crate::strings::t(k, &[]);
        deny(
            &t("knowledge.guard.refresh.refused"),
            &t("knowledge.guard.refresh.because"),
            &[&t("knowledge.guard.refresh.do_this.1")],
            &t("knowledge.guard.refresh.worked_when"),
        )
    })
}

/// The writer of a note of code knowledge writes only its draft into its intent's drafts folder, never into
/// a code repository or its copy, and puts no record (R-24, C-14). A write by a shell command is judged
/// the same way: any redirect, writing program or git command that changes the repository outside the
/// drafts folder is refused.
fn knowledge_writer_denial(tool: &str, ti: &Value, cwd: &str, table: &Value) -> Option<Decision> {
    match tool {
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let raw = ti["file_path"]
                .as_str()
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            if raw.is_empty() {
                return None;
            }
            let abs = resolve(raw, cwd);
            if in_drafts_folder(&abs, table) {
                return None;
            }
            let t = |k: &str| crate::strings::t(k, &[("path", raw)]);
            Some(deny(
                &t("knowledge.guard.write.refused"),
                &t("knowledge.guard.write.because"),
                &[&t("knowledge.guard.write.do_this.1")],
                &t("knowledge.guard.write.worked_when"),
            ))
        }
        "Bash" => {
            let cmd = ti["command"].as_str().unwrap_or("");
            let put = crate::shellparse::engine_calls(cmd).iter().any(|c| {
                let plain = crate::cli::Args::parse(c.words.get(1..).unwrap_or(&[])).pos;
                plain.first().map(|x| x.as_str()) == Some("record")
                    && matches!(plain.get(1).map(|x| x.as_str()), Some("put" | "apply"))
            });
            if put {
                let t = |k: &str| crate::strings::t(k, &[]);
                return Some(deny(
                    &t("knowledge.guard.record.refused"),
                    &t("knowledge.guard.record.because"),
                    &[&t("knowledge.guard.record.do_this.1")],
                    &t("knowledge.guard.record.worked_when"),
                ));
            }
            writer_shell_write(cmd, cwd, table).map(|shown| {
                let t = |k: &str| crate::strings::t(k, &[("command", &shown)]);
                deny(
                    &t("knowledge.guard.shell.refused"),
                    &t("knowledge.guard.shell.because"),
                    &[&t("knowledge.guard.shell.do_this.1")],
                    &t("knowledge.guard.shell.worked_when"),
                )
            })
        }
        _ => None,
    }
}

/// `bf checkpoint finding --human` is the conductor's own step (R-81, D-170, TH-22): a call whose
/// payload names an agent type (every subagent, in a working copy or in the workspace) is refused,
/// also when its words before the subcommand cannot be read. A stated limit: the guard trusts the
/// harness's agent type as for `bf unit unblock`, so a second top-level session that the harness
/// does not mark as a subagent cannot be told from the conductor; the quote rule binds it.
///
/// A cargo alias call (an alias assignment, `export`, or `--config`) is refused for an agent when any
/// word after the program is read at run time: the alias name is then the first plain word, and the
/// words behind it may be `run -- checkpoint finding K-1 --human`. A `--config` that is not KEY=VALUE
/// names a TOML file the line cannot read, and is refused as opaque. A stated limit: an alias in a
/// `.cargo/config.toml` in the tree is beyond what a line can show, and is not covered.
fn human_finding_denial(agent: &str, cmd: &str) -> Option<Decision> {
    let t = |k: &str| crate::strings::t(k, &[("agent", agent)]);
    let calls = crate::shellparse::engine_calls(cmd);
    let human = |c: &crate::shellparse::Call| {
        c.words
            .iter()
            .any(|w| w == "--human" || w.starts_with("--human="))
    };
    let plain_of =
        |c: &crate::shellparse::Call| crate::cli::Args::parse(c.words.get(1..).unwrap_or(&[])).pos;
    if calls.iter().any(|c| {
        let plain = plain_of(c);
        plain.first().map(|x| x.as_str()) == Some("checkpoint")
            && plain.get(1).map(|x| x.as_str()) == Some("finding")
            && human(c)
    }) {
        return Some(deny(
            &t("human_finding.guard.refused"),
            &t("human_finding.guard.because"),
            &[&t("human_finding.guard.step")],
            &t("human_finding.guard.worked"),
        ));
    }
    let finding_call = |c: &crate::shellparse::Call| {
        let plain = plain_of(c);
        plain.first().map(|x| x.as_str()) == Some("checkpoint")
            && plain.get(1).map(|x| x.as_str()) == Some("finding")
    };
    if calls.iter().any(|c| {
        // A run-time word before the subcommand (also as a flag value the parser drops from the plain
        // words) may expand to `checkpoint finding --human`, so no literal `--human` is needed.
        run_time_before_subcommand(c.words.get(1..).unwrap_or(&[]))
            || (c.group && human(c))
            // A cargo alias call hides its words in the alias value: refuse it when the value holds
            // `--human` or `checkpoint finding`, or cannot be read (built at run time).
            || (c.cargo
                && c.group
                && (alias_value_hides_filing(cmd)
                    || c.words.iter().skip(1).any(|w| run_time_word(w))))
            // A word read at run time anywhere in a `checkpoint finding` call may be `--human`.
            || (finding_call(c) && c.words.iter().skip(1).any(|w| run_time_word(w)))
            // The subcommand itself read at run time (`bf $C finding K-1 $F`, `bf checkpoint $S K-1 $F`)
            // is enough by itself: one run-time word can expand to `finding --human`.
            || {
                let plain = plain_of(c);
                plain.first().is_some_and(|x| run_time_word(x))
                    || (plain.first().map(|x| x.as_str()) == Some("checkpoint")
                        && plain.get(1).is_some_and(|x| run_time_word(x)))
            }
    }) {
        return Some(deny(
            &t("human_finding.guard.opaque.refused"),
            &t("human_finding.guard.opaque.because"),
            &[&t("human_finding.guard.opaque.step")],
            &t("human_finding.guard.opaque.worked"),
        ));
    }
    None
}

/// Is a call one of `bf unit unblock`, or one that may be it because its words before the
/// subcommand cannot be read?
fn is_unblock_call(c: &crate::shellparse::Call) -> bool {
    // The plain words the command line parser keeps: flags may stand anywhere, before `unblock` too.
    let plain = crate::cli::Args::parse(c.words.get(1..).unwrap_or(&[])).pos;
    (plain.first().map(|x| x.as_str()) == Some("unit")
        && plain.get(1).map(|x| x.as_str()) == Some("unblock"))
        // `bf checkpoint sync <K> --unblock` is the conductor's own step too (U-103).
        || (plain.first().map(|x| x.as_str()) == Some("checkpoint")
            && plain.get(1).map(|x| x.as_str()) == Some("sync")
            && c.words.iter().any(|w| w == "--unblock" || w.starts_with("--unblock=")))
        || (plain.iter().any(|x| x == "unit")
            && (c.group || run_time_before_subcommand(c.words.get(1..).unwrap_or(&[]))))
}

/// How a subagent's command line reaches `bf unit unblock`: `Some(false)` when it is read as that
/// call, `Some(true)` when the line runs text the guard cannot read, `None` otherwise.
///
/// Read as the call: a plain call (also as `cargo run -- unit unblock`); a program built from a
/// variable the line assigns, read again with its value (`V='bf unit unblock U-1'; eval $V`,
/// `$=V`); and a program whose last part is built at run time given the words `unit` and then
/// `unblock` (`$B unit unblock U-1`). Text that cannot be read, closed by its shape and not by its
/// words: a program and arguments that are all built at run time from values the line does not give
/// (`eval "$(printf ..)"`, `$V`), and a shell, `source` or `.` that reads its script from a program
/// whose output the guard cannot see (`... | rev | sh`, `sh <(curl ..)`).
fn unblock_reading(cmd: &str) -> Option<bool> {
    if crate::shellparse::engine_calls(cmd)
        .iter()
        .any(is_unblock_call)
    {
        return Some(false);
    }
    let parsed = crate::shellparse::commands(cmd);
    // The values the line gives its variables.
    let mut vals: HashMap<String, Vec<String>> = HashMap::new();
    for p in &parsed {
        for w in &p.words {
            if let Some((k, v)) = w.split_once('=') {
                if crate::shellparse::program_index(std::slice::from_ref(w)).is_none()
                    && !k.is_empty()
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    vals.entry(k.to_string()).or_default().push(v.to_string());
                }
            }
        }
        // `for c in a b`: the loop variable takes each word.
        if p.words.first().is_some_and(|w| w == "for") && p.words.get(2).is_some_and(|w| w == "in")
        {
            if let Some(name) = p.words.get(1) {
                vals.entry(name.clone())
                    .or_default()
                    .extend(p.words[3..].iter().cloned());
            }
        }
    }
    // zsh runs `$READNULLCMD` or `$NULLCMD` for a command that is only a redirect: a line that
    // names either, in any way it may set it (an assignment, `export`, `typeset`, `read`,
    // `printf -v`, `${NULLCMD:=sh}`), may run its text wherever that redirect stands.
    let mut opaque = cmd.contains("NULLCMD") || vals.contains_key("NULLCMD");
    let defined = crate::shellparse::defined_functions(cmd);
    let positional = |w: &str| {
        let w = w.trim_start_matches('$');
        let w = w
            .strip_prefix('{')
            .and_then(|x| x.strip_suffix('}'))
            .unwrap_or(w);
        matches!(w, "@" | "*") || (!w.is_empty() && w.chars().all(|c| c.is_ascii_digit()))
    };
    // Every command, and the command of each `bf evidence run <check> -- <command>`.
    let mut lines: Vec<Vec<String>> = parsed.iter().map(|p| p.words.clone()).collect();
    for c in crate::shellparse::bf_calls(cmd) {
        if let Some(rest) = crate::shellparse::evidence_command(&c.words) {
            lines.push(rest);
        }
    }
    opaque |= parsed.iter().any(|p| p.script_unknown);
    for p in &parsed {
        let Some(i) = crate::shellparse::program_index(&p.words) else {
            continue;
        };
        let before = &p.words[..i];
        let prog = basename(&p.words[i]);
        // A positional parameter as the program (`run() { "$@"; }; run cargo test`, `sh -c '"$@"' _
        // cmd`): the words it stands for are those the function is called with on this line, or the
        // words after the `sh -c` string. Each is read as a command line.
        if positional(&p.words[i]) {
            let tail = p.words[i + 1..].join(" ");
            let mut lines_for: Vec<String> = Vec::new();
            for q in &parsed {
                if let Some(j) = crate::shellparse::program_index(&q.words) {
                    if defined.contains(&q.words[j]) && q.words.len() > j + 1 {
                        lines_for.push(q.words[j + 1..].join(" "));
                    }
                }
            }
            if let Some(b) = &p.bound {
                lines_for.push(b.iter().skip(1).cloned().collect::<Vec<_>>().join(" "));
            }
            if lines_for.iter().any(|l| {
                crate::shellparse::engine_calls(&format!("{l} {tail}"))
                    .iter()
                    .any(is_unblock_call)
            }) {
                return Some(false);
            }
            continue;
        }
        let reads_code =
            crate::shellparse::is_shell(prog) || matches!(prog, "eval" | "source" | ".");
        // `xargs sh -c`, `xargs eval`: the input becomes words of the code.
        if reads_code
            && before
                .iter()
                .any(|w| matches!(basename(w), "xargs" | "parallel"))
        {
            match &p.input {
                Some(text) => {
                    let line = format!("{} {}", p.words[i..].join(" "), text.replace('\n', " "));
                    if crate::shellparse::engine_calls(text)
                        .iter()
                        .chain(crate::shellparse::engine_calls(&line).iter())
                        .any(is_unblock_call)
                    {
                        return Some(false);
                    }
                }
                None => {
                    // Unknown input is refused only where it becomes code: no `-c` string at all,
                    // `eval` or `source`, or a string whose program is the replacement string or a
                    // word built at run time (`xargs -I{} sh -c '{}'`, `xargs sh -c '$0 "$@"'`).
                    let placeholder = before
                        .windows(2)
                        .find(|w| w[0] == "-I")
                        .map(|w| w[1].clone())
                        .or_else(|| {
                            before
                                .iter()
                                .find_map(|w| w.strip_prefix("-I").filter(|r| !r.is_empty()))
                                .map(|s| s.to_string())
                        })
                        .unwrap_or_else(|| "{}".to_string());
                    let code_from_input = match crate::shellparse::shell_string(&p.words, i) {
                        Some(j) if crate::shellparse::is_shell(prog) => {
                            crate::shellparse::commands(&p.words[j]).iter().any(|q| {
                                crate::shellparse::program_index(&q.words).is_some_and(|k| {
                                    q.words[k].contains(&placeholder)
                                        || run_time_program(&q.words[k])
                                })
                            })
                        }
                        _ => true,
                    };
                    if code_from_input {
                        opaque = true;
                    }
                }
            }
        }
        // A shell run as a coprocess reads what the line writes to it later.
        if crate::shellparse::is_shell(prog)
            && before.iter().any(|w| w == "coproc")
            && !p.words[i + 1..]
                .iter()
                .any(|a| a.starts_with('-') && a.contains('c'))
        {
            opaque = true;
        }
    }
    // Code kept in a variable as text runs when the line expands it as a pattern (zsh's `$~V`,
    // `glob_subst`) or evaluates it (arithmetic, `${(e)V}`, `${V@P}`): a pattern expansion of a
    // variable is refused, and an evaluation when a value the line gives holds code as text
    // (`V='a[$(cmd)]'`).
    let glob_subst = parsed.iter().any(|p| {
        p.words
            .iter()
            .any(|w| w.contains("$~") || w.contains("${~"))
    }) || cmd
        .to_ascii_lowercase()
        .replace('_', "")
        .contains("globsubst");
    let code_in_value = vals.values().flatten().any(|v| {
        let rest = v.replace("$(..)", "").replace("`..`", "");
        rest.contains("$(") || rest.contains('`') || rest.contains("${") || rest.contains("(e")
    });
    // The shell also expands a prompt as code: `PS4` under `set -x`, `PROMPT_COMMAND`, a prompt
    // with `prompt_subst`.
    let prompt = [
        "PS1",
        "PS2",
        "PS3",
        "PS4",
        "PROMPT",
        "RPROMPT",
        "xtrace",
        "set -x",
        "promptsubst",
    ]
    .iter()
    .any(|w| cmd.contains(w));
    if glob_subst || (code_in_value && (crate::shellparse::evaluates_text(cmd) || prompt)) {
        opaque = true;
    }
    for words in &lines {
        let Some(i) = crate::shellparse::program_index(words) else {
            continue;
        };
        let prog = &words[i];
        if !run_time_program(prog) || positional(prog) {
            continue;
        }
        let line = words[i..].join(" ");
        let mut known = false;
        for pick in [true, false] {
            let value = |n: &str| {
                vals.get(n)
                    .and_then(|v| if pick { v.last() } else { v.first() })
                    .cloned()
            };
            if let Some(s) = crate::shellparse::substitute(&line, &value) {
                // A value that is itself built at run time (`V="$(printf ..)"`) gives nothing known.
                known |= !s.contains(['$', '`']);
                if crate::shellparse::engine_calls(&s)
                    .iter()
                    .any(is_unblock_call)
                {
                    return Some(false);
                }
            }
        }
        let args = &words[i + 1..];
        // A program whose last part is built at run time may be the engine.
        let could_be_engine = run_time_word(basename(prog));
        let ordered = args
            .iter()
            .position(|w| w == "unit")
            .is_some_and(|u| args[u + 1..].iter().any(|w| w == "unblock"));
        if could_be_engine && ordered {
            return Some(false);
        }
        // A whole command built at run time from values the line does not give.
        let whole = (prog.starts_with('$') || prog.starts_with('`')) && !prog.contains('/');
        if !known && whole && args.iter().all(|a| run_time_word(a)) {
            opaque = true;
        }
    }
    opaque.then_some(true)
}

/// What the repair judge may not do (U-63, R-69): every write tool, and the commands that put records,
/// propose, narrow or approve an amendment, or issue a token. It cannot propose what it judges.
fn judge_role_denial(tool: &str, cmd: &str) -> Option<Decision> {
    let t = |k: &str, v: &[(&str, &str)]| crate::strings::t(k, v);
    if matches!(tool, "Write" | "Edit" | "MultiEdit" | "NotebookEdit") {
        return Some(deny(
            &t("judge_guard.write.refused", &[("tool", tool)]),
            &t("judge_guard.write.because", &[]),
            &[&t("judge_guard.write.step", &[])],
            &t("judge_guard.write.worked", &[]),
        ));
    }
    if tool != "Bash" {
        return None;
    }
    if let Some(what) = judge_code_at_run_time(cmd) {
        return Some(deny(
            &t("judge_guard.code.refused", &[("command", &what)]),
            &t("judge_guard.code.because", &[]),
            &[&t("judge_guard.code.step", &[])],
            &t("judge_guard.code.worked", &[]),
        ));
    }
    // `cargo run -- record put ...` runs the engine built from this project: its words count too.
    for c in crate::shellparse::engine_calls(cmd) {
        // The plain words the command line parser keeps: flags may stand anywhere, before the subcommand too.
        let plain_args = crate::cli::Args::parse(c.words.get(1..).unwrap_or(&[]));
        let plain = plain_args.pos.clone();
        let sub = plain.first().map(|x| x.as_str()).unwrap_or("");
        let second = plain.get(1).map(|x| x.as_str()).unwrap_or("");
        // A word the shell expands at run time (`$E`, `${E}check`) may vanish and leave the barred
        // subcommand: it cannot be read here, so it is refused where a bar stands. So is a call whose
        // words a pattern group cut (`x(N)`).
        let run_time = c.group || run_time_before_subcommand(c.words.get(1..).unwrap_or(&[]));
        let barred = match sub {
            _ if run_time => true,
            // A call reached through anything (`eval`, an alias, `hash`, a glob qualifier, `env -S`)
            // is not one of the judge's plain calls.
            _ if c.via.is_some() => true,
            "record" => matches!(second, "put" | "apply" | "remove"),
            "amend" => matches!(
                second,
                "open"
                    | "revise"
                    | "title"
                    | "narrow"
                    | "checkpoint"
                    | "approve"
                    | "withdraw"
                    | "seen"
            ),
            "roles" => true,
            // The human's forms of an accept are never the judge's: only its own `--judge` form runs.
            _ if human_findings_form(second, &plain, plain_args.has("judge")) => true,
            // The judge runs no check; a check's command would run with words the guard reads only
            // for calls of the engine.
            "evidence" => true,
            // The human's accept of a blocked check is their own act, never the judge's (D-110), and so is
            // the human's release, which the judge only takes through its own `--judge` form (R-75).
            "checkpoint" => {
                second == "check"
                    || (matches!(second, "review" | "fix") && plain_args.has("release"))
            }
            "unit" => second == "release" && !plain_args.has("judge"),
            _ => false,
        };
        if barred {
            let what = format!("{sub} {second}");
            return Some(deny(
                &t("judge_guard.command.refused", &[("command", what.trim())]),
                &t("judge_guard.command.because", &[]),
                &[&t("judge_guard.command.step", &[])],
                &t("judge_guard.command.worked", &[]),
            ));
        }
    }
    None
}

/// Is a program word built at run time (`$B`, `${B}`, a backtick, `$(..)`), or a pattern or brace
/// group the shell turns into another name (`b?`, `b[f]`, `{bf,}`, zsh's `=b*`)? `[` and `[[` are
/// the test commands.
fn run_time_program(w: &str) -> bool {
    !matches!(w, "[" | "[[") && run_time_word(w)
}

/// The programs the repair judge's shell may run besides the engine: they read and print text and
/// run nothing they are given (R-69: the judge reads the amendment, the plan and files, and reports).
pub const JUDGE_PROGRAMS: &[&str] = &[
    "cat", "head", "tail", "grep", "egrep", "fgrep", "rg", "ls", "wc", "sort", "uniq", "cut", "tr",
    "diff", "jq", "echo", "printf", "print", "test", "[", "[[", "cd", "pwd", "true", "false", ":",
    "for",
];

/// Folders a judge's program may be named from by its full path.
const JUDGE_PROGRAM_DIRS: &[&str] = &[
    "/bin/",
    "/usr/bin/",
    "/usr/local/bin/",
    "/opt/homebrew/bin/",
];

/// A command of the repair judge the guard cannot read, or that may run code it is handed: any
/// program besides the engine, a function the same line defines and the readers of `JUDGE_PROGRAMS`;
/// a program word built at run time; any expansion that is not plain (`$name`, `${name}`, `$( )`),
/// which covers arithmetic, subscripts, operators and zsh flags (`$((V))`, `$x[V]`, `${x:V}`,
/// `${(e)V}`, `$~V`); arithmetic commands (`(( ))`); a test with a number comparison, which bash's
/// `[[` evaluates; and the options of the readers that run a program (`printf -v`, a number format,
/// `rg --pre`, `sort --compress-program`). It closes by shape what a list of forms would leave open.
/// Its words, for the refusal.
fn judge_code_at_run_time(cmd: &str) -> Option<String> {
    let short = |s: String| -> String {
        let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > 60 {
            format!("{}...", one.chars().take(60).collect::<String>())
        } else {
            one
        }
    };
    if crate::shellparse::evaluates_text(cmd) {
        return Some(short(cmd.lines().next().unwrap_or("").to_string()));
    }
    // zsh runs `$READNULLCMD` or `$NULLCMD` for a command that is only a redirect.
    if crate::shellparse::null_command_with_redirect(cmd) {
        return Some(short(cmd.lines().next().unwrap_or("").to_string()));
    }
    let parsed = crate::shellparse::commands(cmd);
    // A variable the judge may set: a lower-case name that is none of zsh's special lower-case
    // parameters (an upper-case one may be a special the shell reads as arithmetic, `COLUMNS`, or
    // a setting a program reads, `RIPGREP_CONFIG_PATH`, `READNULLCMD`).
    let plain_name = |k: &str| {
        !k.is_empty()
            && k.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && !matches!(
                k,
                "path"
                    | "fpath"
                    | "cdpath"
                    | "manpath"
                    | "module_path"
                    | "mailpath"
                    | "psvar"
                    | "watch"
                    | "histchars"
                    | "prompt"
                    | "argv"
                    | "status"
                    | "pipestatus"
                    | "signals"
                    | "options"
                    | "parameters"
                    | "functions"
                    | "aliases"
                    | "commands"
            )
    };
    for p in &parsed {
        // Assignments: only to plain names, and never in front of a program.
        let i_opt = crate::shellparse::program_index(&p.words);
        for (k, w) in p.words.iter().enumerate() {
            if i_opt.is_some_and(|i| k >= i) {
                break;
            }
            if let Some((name, _)) = w.split_once('=') {
                let assignment =
                    crate::shellparse::program_index(std::slice::from_ref(w)).is_none();
                if assignment && (!plain_name(name.trim_end_matches('+')) || i_opt.is_some()) {
                    return Some(short(p.words.join(" ")));
                }
            }
        }
        // Output goes only to a descriptor or the null device: the judge writes nothing.
        if p.redirects
            .iter()
            .any(|t| !matches!(t.as_str(), "/dev/null" | "/dev/stdout" | "/dev/stderr"))
        {
            return Some(short(p.words.join(" ")));
        }
        let Some(i) = i_opt else {
            continue;
        };
        let prog = &p.words[i];
        let args = &p.words[i + 1..];
        let words = || short(p.words[i..].join(" "));
        if basename(prog) == "for" && !args.first().is_some_and(|v| plain_name(v)) {
            return Some(words());
        }
        // No wrapper stands before the program (`repeat V cmd` reads V as arithmetic, `env -S`
        // splits text): only assignments and keywords may.
        let first = p.words.iter().position(|w| {
            !(crate::shellparse::program_index(std::slice::from_ref(w)).is_none()
                && w.contains('='))
                && !matches!(
                    w.as_str(),
                    "{" | "}"
                        | "!"
                        | "if"
                        | "then"
                        | "else"
                        | "elif"
                        | "fi"
                        | "do"
                        | "done"
                        | "while"
                        | "until"
                        | "case"
                        | "esac"
                )
        });
        if first != Some(i) {
            return Some(short(p.words.join(" ")));
        }
        if crate::shellparse::is_engine(prog) && !run_time_program(prog) {
            continue;
        }
        // No exemption for a function the line defines: whether a definition is in effect where the
        // name is called (order, a subshell, a branch never taken) is not read here, so a name runs
        // only when it is the engine or a listed program.
        let base = basename(prog);
        let known = JUDGE_PROGRAMS.contains(&base)
            && !run_time_program(prog)
            && (!prog.contains('/') || JUDGE_PROGRAM_DIRS.iter().any(|d| prog.starts_with(d)));
        if !known {
            return Some(words());
        }
        // zsh reads the operand of a number comparison, of `-t` and of `-v` as arithmetic.
        let numeric_test = matches!(base, "[[" | "[" | "test")
            && args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" | "-t" | "-v"
                )
            });
        // zsh's `print` takes a few plain options; `-C`, `-c`, `-u`, `-P`, `-z`, `-s`, `-v` and the
        // rest read a number, a descriptor or a prompt, or write elsewhere.
        let print_option = base == "print"
            && args
                .iter()
                .take_while(|a| a.starts_with('-') && a.as_str() != "--")
                .any(|a| a != "-f" && !a[1..].chars().all(|c| "rnlNR".contains(c)));
        // `printf` and zsh's `print -f` read a number format as arithmetic (zsh: `printf %d V`), and
        // `-v` assigns through a name.
        let printer = matches!(base, "printf" | "print");
        let number_format = printer && {
            let fmt = if base == "printf" {
                args.iter().find(|a| !a.starts_with('-'))
            } else {
                args.windows(2).find(|w| w[0] == "-f").map(|w| &w[1])
            };
            fmt.is_some_and(|f| {
                let c: Vec<char> = f.chars().collect();
                // A width or precision taken from an argument (`%*s`) is a number too.
                f.contains('*')
                    || (0..c.len()).any(|k| {
                        c[k] == '%'
                            && (k == 0 || c[k - 1] != '%')
                            && c[k + 1..]
                                .iter()
                                .find(|x| x.is_ascii_alphabetic() || **x == '%')
                                .is_some_and(|x| !matches!(x, 's' | 'b' | 'q' | '%'))
                    })
            })
        };
        // Long options are matched by prefix, since GNU tools take an abbreviation
        // (`sort --compress-prog=sh`).
        let runs_program = (printer && args.iter().any(|a| a == "-v"))
            || number_format
            || print_option
            || (base == "rg" && args.iter().any(|a| a.starts_with("--pre")))
            || (base == "sort" && args.iter().any(|a| a.starts_with("--c")))
            // Writers by an option or an operand: `sort -o file` (and `--o..`, `-uo file`), and
            // `uniq in out`, which writes its second operand.
            || (base == "sort"
                && args.iter().any(|a| {
                    a.starts_with("--o")
                        || (a.starts_with('-') && !a.starts_with("--") && a.contains('o'))
                }))
            || (base == "uniq" && {
                // Operands, with the values of `-f`, `-s` and `-w` left out.
                let mut operands = 0;
                let mut k = 0;
                while k < args.len() {
                    let a = args[k].as_str();
                    if matches!(a, "-f" | "-s" | "-w") {
                        k += 2;
                        continue;
                    }
                    if !a.starts_with('-') || a == "-" {
                        operands += 1;
                    }
                    k += 1;
                }
                operands > 1
            });
        if numeric_test || runs_program {
            return Some(words());
        }
    }
    None
}

/// The amendment of the first call of `bf amend judge <A-n>` in a command, run directly.
fn judge_call_amend(cmd: &str) -> Option<String> {
    crate::shellparse::bf_calls(cmd).into_iter().find_map(|c| {
        if c.via.is_some() {
            return None;
        }
        let rest = bf_rest(&c.words);
        if rest.first().map(|x| x.as_str()) == Some("amend")
            && rest.get(1).map(|x| x.as_str()) == Some("judge")
        {
            rest.get(2).filter(|x| !x.starts_with('-')).cloned()
        } else {
            None
        }
    })
}

/// The verdict form of the judge's findings turn in a command, run directly: `bf checkpoint finding <K-n>
/// --judge --file ...` or `bf unit accept <U-n> --judge --file ...`. Gives the command's name and subject.
/// The list form has no `--file` and gives none (R-75).
fn judge_findings_call(cmd: &str) -> Option<(&'static str, String)> {
    crate::shellparse::bf_calls(cmd).into_iter().find_map(|c| {
        if c.via.is_some() {
            return None;
        }
        let args = crate::cli::Args::parse(bf_rest(&c.words));
        if !args.has("judge") || args.flag("file").is_none() || args.has("list") {
            return None;
        }
        let kind = match (
            args.pos.first().map(|x| x.as_str()),
            args.pos.get(1).map(|x| x.as_str()),
        ) {
            (Some("checkpoint"), Some("finding")) => crate::judge::findings::CMD_CHECKPOINT,
            (Some("unit"), Some("accept")) => crate::judge::findings::CMD_UNIT,
            (Some("checkpoint"), Some("release")) => crate::judge::release::CMD_CHECKPOINT,
            (Some("unit"), Some("release")) => crate::judge::release::CMD_UNIT,
            _ => return None,
        };
        args.pos.get(2).map(|x| (kind, x.clone()))
    })
}

/// Whether a call is a human form of `bf checkpoint finding` or `bf unit accept`, with no `--judge`.
fn human_findings_form(second: &str, plain: &[String], judge: bool) -> bool {
    !judge
        && ((plain.first().map(|x| x.as_str()) == Some("checkpoint") && second == "finding")
            || (plain.first().map(|x| x.as_str()) == Some("unit") && second == "accept"))
}

/// The folder the judge's pass is filed in: the state folder of the intent the call names with
/// `--intent`, else of the intent the session is tied to (`Layout::intent_state`): the flat first intent
/// keeps the state folder itself, every other intent has `intents/<space>/<intent>/` below it. Otherwise
/// it is the workspace's only intent, or the state folder, which the engine reads when its intent has
/// no pass of its own (a token names an intent the guard does not see).
fn judge_pass_dir(table: &Value, sd: &str, cmd: &str) -> PathBuf {
    let in_intent = |space: &str, intent: &str| {
        let flat = table["intents"]
            .as_array()
            .and_then(|a| {
                a.iter().find(|e| {
                    e["space"].as_str() == Some(space) && e["intent"].as_str() == Some(intent)
                })
            })
            .and_then(|e| e["flat"].as_bool())
            .unwrap_or(
                space == crate::store::layout::DEFAULT_SPACE
                    && intent == crate::store::layout::FIRST_INTENT,
            );
        if flat {
            PathBuf::from(sd)
        } else {
            Path::new(sd).join("intents").join(space).join(intent)
        }
    };
    // An intent the call names comes first, as the engine reads it.
    let named = crate::shellparse::bf_calls(cmd).into_iter().find_map(|c| {
        if c.via.is_some() {
            return None;
        }
        let args = crate::cli::Args::parse(bf_rest(&c.words));
        let intent = args.flag("intent")?.to_string();
        let space = args.flag("space").map(str::to_string).or_else(|| {
            let mut spaces = table["intents"].as_array()?.iter().filter_map(|e| {
                (e["intent"].as_str() == Some(intent.as_str()))
                    .then(|| e["space"].as_str().map(str::to_string))
                    .flatten()
            });
            match (spaces.next(), spaces.next()) {
                (Some(s), None) => Some(s),
                _ => None,
            }
        })?;
        Some((space, intent))
    });
    if let Some((space, intent)) = named {
        return in_intent(&space, &intent);
    }
    match session_tie(table) {
        Tie::Intent { space, intent, .. } => in_intent(&space, &intent),
        _ => match table["intents"].as_array().map(|a| a.as_slice()) {
            Some([only]) => in_intent(
                only["space"].as_str().unwrap_or(""),
                only["intent"].as_str().unwrap_or(""),
            ),
            _ => PathBuf::from(sd),
        },
    }
}

/// Write the signed one-use pass of the judge when an allowed call of `bf amend judge <A-n>` came from a
/// subagent of type `repair-judge`. Any other agent type, or none, writes no pass (TH-17).
fn write_judge_pass(input: &Value, table: &Value) {
    if kind::effective_type(input, table) != crate::judge::AGENT_TYPE
        || input["tool_name"].as_str() != Some("Bash")
    {
        return;
    }
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    let sd = state_dir(table);
    if sd.is_empty() {
        return;
    }
    let dir = judge_pass_dir(table, sd, cmd);
    if let Some((kind, subject)) = judge_findings_call(cmd) {
        let _ = crate::judge::findings::write_pass_in(
            Path::new(sd),
            &dir,
            input["session_id"].as_str().unwrap_or(""),
            input["agent_id"].as_str().unwrap_or(""),
            kind,
            &subject,
            cmd,
        );
        return;
    }
    let Some(amend) = judge_call_amend(cmd) else {
        return;
    };
    let _ = crate::judge::write_pass_in(
        Path::new(sd),
        &dir,
        input["session_id"].as_str().unwrap_or(""),
        input["agent_id"].as_str().unwrap_or(""),
        &amend,
        cmd,
    );
}

/// Words of a command with their quotes kept apart: split on spaces, quotes and shell punctuation.
fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || "\"'`()<>|&;=,{}[]".contains(c))
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// Is this an option that gives a program its code as text (`-c`, `-e`, `-m`)?
fn is_inline_flag(a: &str) -> bool {
    matches!(a, "-m" | "--eval" | "--command" | "--print")
        || (a.starts_with('-')
            && !a.starts_with("--")
            && (a.ends_with('c') || a.ends_with('e') || a.ends_with('E')))
}

/// The names of the session variables the guard watches: the table's, and the adapter's and the
/// engine's own, so a table of today's form names them too (C-6, D-51).
fn session_variable_names(table: &Value) -> Vec<String> {
    let mut names: Vec<String> = table["harness"]["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(|x| x.to_string()))
        .collect();
    names.push(crate::adapter::DATA.fallback_variable.to_string());
    names.push("BF_SESSION".to_string());
    names.retain(|n| !n.is_empty());
    names.sort();
    names.dedup();
    names
}

/// Does a command line assign (`V=x`, `V+=x`, `${V:=x}`), export, declare or unset (`unset V`,
/// `env -u V`) one of the session variables? A name counts only as a whole name.
fn assigns_session_variable(table: &Value, cmd: &str) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for name in session_variable_names(table) {
        let mut from = 0;
        while let Some(at) = cmd[from..].find(name.as_str()) {
            let start = from + at;
            let end = start + name.len();
            from = end;
            if !spend(1) {
                return true;
            }
            if cmd[..start].chars().next_back().is_some_and(is_name)
                || cmd[end..].chars().next().is_some_and(is_name)
            {
                continue;
            }
            let after = &cmd[end..];
            if after.starts_with('=') || after.starts_with("+=") || after.starts_with(":=") {
                return true;
            }
            // The words before it: skipping options, the first word that is not one names what is done.
            let before = &cmd[..start];
            let words: Vec<&str> = before
                .split(|c: char| c.is_whitespace() || ";&|()`{}\"'".contains(c))
                .filter(|x| !x.is_empty())
                .collect();
            for w in words.iter().rev().take(6) {
                if matches!(*w, "-u" | "--unset") {
                    return true;
                }
                if w.starts_with('-') {
                    continue;
                }
                if matches!(
                    *w,
                    "unset" | "export" | "declare" | "typeset" | "readonly" | "local"
                ) {
                    return true;
                }
                break;
            }
        }
    }
    false
}

fn session_variable_denial() -> Decision {
    use crate::strings::t;
    deny(
        &t("guard_harness.variable.refused", &[]),
        &t("guard_harness.variable.because", &[]),
        &[&t("guard_harness.variable.step", &[])],
        &t("guard_harness.variable.worked", &[]),
    )
}

fn session_move_denial(sub: &str) -> Decision {
    use crate::strings::t;
    deny(
        &t("guard_harness.move.refused", &[("sub", sub)]),
        &t("guard_harness.move.because", &[]),
        &[&t("guard_harness.move.step", &[])],
        &t("guard_harness.move.worked", &[]),
    )
}

/// Is the line a call of `bf space edit accept`? Only a call read plainly counts.
fn runs_space_edit_accept(cmd: &str) -> bool {
    crate::shellparse::bf_calls(cmd).iter().any(|c| {
        c.via.is_none() && !c.group && {
            let a = crate::cli::Args::parse(bf_rest(&c.words));
            a.pos.len() >= 3 && a.pos[0] == "space" && a.pos[1] == "edit" && a.pos[2] == "accept"
        }
    })
}

/// The folder of the one-use passes of an acceptance of a space's edit copy, in the state folder (D-53).
pub const SPACE_EDIT_PASS_DIR: &str = "space-edit-passes";
/// A pass older than this many seconds is removed when the next one is written.
const SPACE_EDIT_PASS_AGE: u64 = 60;

/// At an allowed call of `bf space edit accept`, file the sealed one-use pass under the payload's checked
/// session id, and remove the passes older than a minute (D-53, T-2). The one call that writes: any other
/// call writes no file. The state folder is the table's, which the engine wrote from the one resolver.
fn write_space_edit_pass(input: &Value, table: &Value) {
    if input["tool_name"].as_str() != Some("Bash") {
        return;
    }
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    let sid = input["session_id"].as_str().unwrap_or("");
    if !crate::session::id::valid_id(sid) || !runs_space_edit_accept(cmd) {
        return;
    }
    let sd = state_dir_at_call(table);
    if sd.is_empty() {
        return;
    }
    let Ok(key) = read_counted(&Path::new(&sd).join("key")) else {
        return;
    };
    let dir = Path::new(&sd).join(SPACE_EDIT_PASS_DIR);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() > SPACE_EDIT_PASS_AGE);
            if old {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let mut body = json!({"v": 1, "kind": "space-edit-accept", "session": sid,
        "at": util::now_secs(), "command_sha": util::sha256_hex(cmd.as_bytes())});
    let sig = util::hmac_sha256_hex(key.trim().as_bytes(), body.to_string().as_bytes());
    body["sig"] = Value::String(sig);
    let _ = util::atomic_write(
        &dir.join(format!("{sid}.json")),
        body.to_string().as_bytes(),
    );
}

fn check_bash(table: &Value, cwd: &str, cmd: &str) -> Decision {
    // A subagent's folder is always the workspace root, and a `cd` does not carry over between its
    // commands, so a worker agent that is given a copy starts each command with `cd <copy> && ...`. Such
    // a command is judged as run from that copy: the rest of the line, with the copy as its folder.
    if GETS_COPY.with(|g| g.get()) && !matches!(zone_of(table, cwd).kind, "unit" | "checkpoint") {
        if let Some((target, rest)) = cmd
            .trim_start()
            .strip_prefix("cd ")
            .and_then(|r| r.split_once("&&"))
        {
            let t = target.trim();
            let plain = !t.is_empty()
                && !t
                    .contains(|c: char| c.is_whitespace() || "\"'`$;|&<>()\\*?~{}[]!#".contains(c));
            if plain {
                let abs = resolve(t, cwd);
                let z = zone_of(table, &abs);
                if matches!(z.kind, "unit" | "checkpoint") {
                    if let Some(d) =
                        across_intents_denial(table, cwd, &zone_of(table, cwd), &z, &abs)
                    {
                        return d;
                    }
                    return check_bash(table, &abs, rest);
                }
            }
        }
    }
    // Where would a shell really run `bf`? Only a word in command position counts; the word `bf` as an
    // argument, in a pattern or in a heredoc for another program is data.
    let calls = crate::shellparse::bf_calls(cmd);
    if crate::shellparse::runtime_program_with_word(cmd, "human-turn")
        || crate::shellparse::interpreter_arg_with_phrase(cmd, "bf human-turn")
    {
        return human_turn_denial();
    }
    if let Some(d) = absent::shell_denial(cmd) {
        return d;
    }
    if budget_spent() {
        return budget_denial();
    }
    for c in &calls {
        if let Some(d) = judge_call(c) {
            return d;
        }
    }
    let parsed = crate::shellparse::commands(cmd);
    if !spend(cmd.len() / 16 + parsed.len()) {
        return budget_denial();
    }
    // The engine's name followed by `human-turn` in any argument position, behind any wrapper program the
    // parse does not know (`stdbuf -o0 bf human-turn`, `find . -exec bf human-turn ;`), is the same call.
    if parsed.iter().any(|p| names_human_turn_call(&p.words)) {
        return human_turn_denial();
    }
    // `cargo run -- human-turn` runs the engine's own binary with that subcommand.
    // Cargo's own options and a toolchain may come first (`cargo -q run`, `cargo +stable run`).
    if parsed.iter().any(|p| {
        crate::shellparse::program_index(&p.words).is_some_and(|i| {
            let w = &p.words[i..];
            basename(&w[0]) == "cargo"
                && w.get(1).is_some_and(|a| a == "run" || a == "r")
                // Cargo hands the words after the program's name to it, with or without `--`.
                && w.iter().skip(2).any(|a| a == "human-turn")
        }) || crate::shellparse::cargo_run_args(&p.words)
            .is_some_and(|args| args.iter().any(|a| a == "human-turn"))
    }) || crate::shellparse::engine_calls(cmd)
        .iter()
        // A cargo alias the line sets may be `run` (`CARGO_ALIAS_X='run --' cargo x human-turn`).
        .any(|c| c.cargo && c.words.iter().any(|w| w == "human-turn"))
    {
        return human_turn_denial();
    }
    // The state folder, however it is spelled: no command word or redirect target may name it. The body
    // of a heredoc is not a word.
    for p in &parsed {
        for w in p.words.iter().chain(p.redirects.iter()) {
            if !spend(w.len() / 16 + 1) {
                return budget_denial();
            }
            if names_state(table, w) {
                return state_denial();
            }
            if names_harness(table, cwd, w) && !harness_word_open(table, cwd, w) {
                return harness_denial();
            }
        }
    }
    let here = zone_of(table, cwd);
    let in_worker = here.kind == "unit";
    let in_cp = here.kind == "checkpoint";

    // A `bf` call whose line assigns, exports or unsets a session variable chooses the session by the
    // shell's word and not by the harness's file (TH-5, D-51).
    if !calls.is_empty() && assigns_session_variable(table, cmd) {
        return session_variable_denial();
    }

    // -- bf subcommands, for each real call
    for call in &calls {
        let w = &call.words;
        {
            let mut i = 1;
            let mut dash_c = false;
            while i < w.len() && w[i].starts_with('-') {
                if w[i] == "-C" {
                    dash_c = true;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let sub = w.get(i).map(|s| s.as_str()).unwrap_or("");
            // A session moves to an intent or a space on its human's words, from the main checkout, by the
            // session itself: not from a working copy, and not by any subagent (TH-5, D-51).
            if matches!(sub, "intent" | "space")
                && w.get(i + 1).map(|x| x.as_str()) == Some("use")
                && (in_worker || in_cp || ROLE.with(|r| r.get()) != 0)
            {
                return session_move_denial(sub);
            }
            if (in_worker || in_cp) && dash_c {
                return deny(
                    &strings::t("sweep_core.guard.check_bash.1", &[]),
                    &strings::t("sweep_core.guard.check_bash.2", &[]),
                    &[&strings::t("sweep_core.guard.check_bash.3", &[])],
                    &strings::t("sweep_core.guard.check_bash.4", &[]),
                );
            }
            if in_worker || in_cp {
                let list: &[(&str, &[&str])] = if in_worker { UNIT_BF } else { CP_BF };
                let second = w.get(i + 1).map(|x| x.as_str()).unwrap_or("");
                let ok = sub.is_empty()
                    || matches!(sub, "help" | "version")
                    // The resolver of an open sync reports from the checkpoint's working copy.
                    || (in_cp && sub == "report" && here.sync)
                    // A built-stage role (an auditor) reports on a checkpoint with its own token.
                    || (in_cp
                        && sub == "report"
                        && w.windows(2)
                            .any(|x| x[0] == "--role" && crate::roles::is_new_role(&x[1])))
                    // The report an audit directive names, for its role and check, with a token: the
                    // verifier audits an agent check with no role of its own (`ckaudit::role_of`).
                    || (in_cp && sub == "report" && audit_report(&here, &w[i..]))
                    || list.iter().any(|(c, subs)| *c == sub && (subs.is_empty() || subs.contains(&second)))
                    // Of `record put`, only a finding.
                    && !(sub == "record"
                        && second == "put"
                        && !PUT_KINDS.contains(&w.get(i + 2).map(|x| x.as_str()).unwrap_or("")));
                if !ok {
                    return deny(
                        &strings::t(
                            "sweep_core.guard.check_bash.5",
                            &[("sub", sub), ("second", second)],
                        )
                        .replace("  ", " "),
                        &(if in_worker {
                            strings::t("sweep_core.guard.check_bash.6", &[])
                        } else {
                            strings::t("sweep_core.guard.check_bash.7", &[])
                        }),
                        &[
                            &strings::t("sweep_core.guard.check_bash.8", &[]),
                            &strings::t("sweep_core.guard.check_bash.9", &[]),
                        ],
                        &strings::t("sweep_core.guard.check_bash.10", &[]),
                    );
                }
            }
        }
    }

    // -- every command: where it runs, what it would execute, where it would write or delete
    let root = table["root"].as_str().unwrap_or("");
    let mut all_vars = assigned_vars(&parsed);
    // A name set from `mktemp` (`T=$(mktemp -d)`) holds a temporary path, outside the project: a write
    // into it is an ordinary one. (The parse keeps no text of a substitution, so the line is read.)
    for name in mktemp_names(cmd) {
        if let Some(values) = all_vars.get_mut(&name) {
            for v in values
                .iter_mut()
                .filter(|v| v.contains("$(..)") || v.contains("`..`"))
            {
                *v = "/tmp/bf-mktemp".to_string();
            }
        }
    }
    let vars: HashMap<String, String> = all_vars
        .iter()
        .filter_map(|(k, v)| v.last().map(|x| (k.clone(), x.clone())))
        .collect();
    let readings = var_readings(&all_vars);
    let unread = unread_vars(&parsed, &all_vars);
    // `shopt -s dotglob`, `bash -O dotglob` and `GLOBIGNORE`, anywhere in the line (a quoted script too).
    let dot_globs = changes_dot_globs(&parsed, &all_vars);
    // A substitution (or a variable it filled) that a command not known to only read is handed.
    let subst_feeds_writer = (cmd.contains("$(") || cmd.contains('`'))
        && parsed.iter().any(|q| {
            crate::shellparse::program_index(&q.words).is_some_and(|k| {
                !outer_reads(basename(&q.words[k]))
                    && q.words[k..]
                        .iter()
                        .any(|w| w.contains('$') || w.contains('`'))
            })
        });
    if budget_spent() {
        return budget_denial();
    }
    let mut dirs: HashMap<usize, Option<String>> = HashMap::new();
    dirs.insert(0, Some(cwd.to_string()));
    // The last folder (`cd -`) and the folders `pushd` left (`popd`), as far as the line shows them.
    let mut prev_dir: Option<String> = None;
    let mut dir_stack: Vec<Option<String>> = Vec::new();
    // The shells whose code sets its own positional parameters with `set --`.
    let sets_positional: std::collections::HashSet<usize> = parsed
        .iter()
        .filter(|q| {
            crate::shellparse::program_index(&q.words).is_some_and(|i| {
                crate::shellparse::basename(&q.words[i]) == "set"
                    && q.words.get(i + 1).is_some_and(|a| a == "--")
            })
        })
        .map(|q| q.scope)
        .collect();
    for p in &parsed {
        if !spend(1 + p.words.len()) {
            return budget_denial();
        }
        let start: Option<String> = match dirs.get(&p.scope) {
            Some(d) => d.clone(),
            None => dirs
                .get(&p.parent)
                .cloned()
                .unwrap_or_else(|| Some(cwd.to_string())),
        };
        // A folder the guard cannot know (after `cd -`, `popd`, `cd $(...)`): the command is judged as if
        // it ran in the engine's folder, where a bare lock name and any write are refused.
        let unknown_dir = start.is_none();
        let start: Option<String> = if unknown_dir {
            Some(format!("{root}/.bf"))
        } else {
            start
        };
        let dir_str = start.clone().unwrap_or_else(|| cwd.to_string());
        // A long chain of `cd` makes a long folder, and each later command works on it.
        if !spend(dir_str.len() / 16) {
            return budget_denial();
        }
        let mut after = if unknown_dir { None } else { start.clone() };

        // The variables that point git at another folder, index or object store, set in any way:
        // `VAR=x git ...`, `env VAR=x git ...`, `export VAR=x`.
        if p.words.iter().any(|w| git_env_assignment(w)) {
            return deny(
                &crate::strings::t("guard_recommended.gitenv.refused", &[]),
                &crate::strings::t("guard_recommended.gitenv.because", &[]),
                &[&crate::strings::t("guard_recommended.gitenv.step", &[])],
                &crate::strings::t("guard_recommended.gitenv.worked", &[]),
            );
        }
        // A path in the state folder, whatever the program and however it is spelled.
        let message_at = commit_message_words(&p.words);
        for (wk, w) in p.words.iter().chain(p.redirects.iter()).enumerate() {
            if !spend(1 + w.len() / 16) {
                return budget_denial();
            }
            // The text of a commit message is text, whatever files it names.
            if message_at.contains(&wk) {
                continue;
            }
            // A line that turns on `dotglob` or sets `GLOBIGNORE` changes what every glob matches: no
            // glob word on it can be decided.
            if dot_globs && w.contains(['*', '?', '[']) {
                return undecided_denial();
            }
            if let Some(d) = word_path_denial(table, w, &dir_str) {
                return d;
            }
            // A variable the line set earlier: the word is judged under each value it may have, and a
            // variable nothing set (or a `~-`), followed by the path of a lock, is refused.
            if w.contains('$') || w.starts_with('~') {
                for r in &readings {
                    if !spend(1 + w.len() / 16) {
                        return budget_denial();
                    }
                    let f = subst_vars(w, r);
                    if f != *w {
                        if let Some(d) = word_path_denial(table, &f, &dir_str) {
                            return d;
                        }
                    }
                    if var_tail_names_lock(table, &f) {
                        return lock_denial();
                    }
                }
            }
        }

        let mut writes: Vec<(String, String, Reach)> = Vec::new();
        let mut mktemp_faults: Vec<Decision> = Vec::new();
        for t in &p.redirects {
            if t.starts_with("/dev/") {
                continue;
            }
            writes.push((
                t.clone(),
                strings::t("sweep_core.guard.check_bash.11", &[("t", &t.to_string())]),
                Reach::Write,
            ));
        }
        if let Some(i) = crate::shellparse::program_index(&p.words) {
            let prog = basename(&p.words[i]).to_string();
            let args = &p.words[i + 1..];
            if !crate::shellparse::is_engine(&p.words[i]) {
                // -- leaving the working copy, and the folder later commands run in
                if matches!(prog.as_str(), "cd" | "pushd" | "popd") {
                    let given = args
                        .iter()
                        .find(|a| !is_flag(a))
                        .map(|s| subst_vars(s, &vars));
                    let target_text = given.clone().unwrap_or_else(|| {
                        if prog == "cd" {
                            "~".to_string()
                        } else {
                            String::new()
                        }
                    });
                    let target = target_text.as_str();
                    // The folder the line is in before this command, when the guard knows it.
                    let here_now = if unknown_dir {
                        None
                    } else {
                        Some(dir_str.clone())
                    };
                    // `cd -` goes back to the last folder, `popd` to the one `pushd` left: the guard
                    // follows both along the line, and does not know a folder it was not told of.
                    let stack_move = prog == "popd"
                        || (prog == "cd" && target == "-")
                        || (prog == "pushd"
                            && (target.is_empty() || target.starts_with(['+', '-'])));
                    let moved: Option<String> = if !stack_move {
                        None
                    } else if prog == "popd" && target.is_empty() {
                        dir_stack.pop().flatten()
                    } else if prog == "cd" {
                        prev_dir.clone()
                    } else {
                        None
                    };
                    // Where the command goes, when that is known.
                    let abs_to: Option<String> = if stack_move {
                        moved.clone()
                    } else if target.contains(['$', '`'])
                        || target.starts_with("~-")
                        || target.starts_with("~+")
                    {
                        None
                    } else {
                        Some(resolve(target, &dir_str))
                    };
                    if let Some(abs) = &abs_to {
                        if (in_worker || in_cp) && under(abs, &here.base).is_none() {
                            return deny(
                                &crate::strings::t("guard_intents.cd_leave.refused", &[]),
                                &crate::strings::t("guard_intents.cd_leave.because", &[]),
                                &[&crate::strings::t(
                                    "guard_intents.cd_leave.step",
                                    &[("base", here.base.as_str())],
                                )],
                                &crate::strings::t("guard_intents.cd_leave.worked", &[]),
                            );
                        }
                        if !(in_worker || in_cp) && !GETS_COPY.with(|g| g.get()) {
                            // A session outside every working copy does not step into one: it would stand
                            // where a builder stands and be taken for it. A worker agent that is given a copy
                            // starts at the root and enters it as its first step, so it may. The guard
                            // cannot tell which copy the caller was given, so such a worker may enter any.
                            if matches!(zone_of(table, abs).kind, "unit" | "checkpoint") {
                                return deny(
                                    &crate::strings::t("guard_intents.cd_enter.refused", &[]),
                                    &crate::strings::t("guard_recommended.cd.because", &[]),
                                    &[&crate::strings::t("guard_recommended.cd.step", &[])],
                                    &crate::strings::t("guard_recommended.cd.worked", &[]),
                                );
                            }
                        }
                        if !(in_worker || in_cp) {
                            let z = zone_of(table, abs);
                            if matches!(z.kind, "unit" | "checkpoint") {
                                if let Some(d) = across_intents_denial(table, cwd, &here, &z, abs) {
                                    return d;
                                }
                            }
                        }
                    }
                    // A folder named by a glob or a brace group that could be the engine's own: the commands
                    // that follow would run there, and the guard cannot tell where that is.
                    if target.contains(['*', '?', '[', '{'])
                        && could_spell_engine_folder_as(target, true)
                    {
                        return lock_denial();
                    }
                    // `CDPATH` sends a relative `cd` to a folder of its own list.
                    let plain_path = target.starts_with(['/', '~'])
                        || target == "."
                        || target == ".."
                        || target.starts_with("./")
                        || target.starts_with("../");
                    if all_vars.contains_key("CDPATH") && !plain_path {
                        return undecided_denial();
                    }
                    // The folder the line is in after this command: followed when the guard knows it, and
                    // unknown (so judged as the engine's folder) when it does not (a variable, a
                    // substitution, a stack it was not told of).
                    after = if stack_move {
                        moved
                    } else if abs_to.is_none() {
                        None
                    } else {
                        target_abs(target, &start)
                    };
                    // What `cd -` and `popd` go back to.
                    match prog.as_str() {
                        "popd" => prev_dir = here_now,
                        "cd" if target == "-" => prev_dir = here_now,
                        "cd" => prev_dir = here_now,
                        _ => {
                            if !stack_move {
                                dir_stack.push(here_now.clone());
                            }
                            prev_dir = here_now;
                        }
                    }
                }

                // -- a program told to run in, or to look in, another folder (`env -C`, `make -C`,
                // `git -C`, `tar -C`, `npm --prefix`, `cargo --manifest-path`, ...) is judged for that
                // folder as a `cd` is, from inside a working copy and from outside one alike
                let mut folders = folder_operands(&prog, &p.words, i);
                // `export CARGO_TARGET_DIR=...` (or `declare -x`) on an earlier command of the line
                // is judged as the prefix and `env` forms are.
                if prog == "cargo" {
                    if let Some(vals) = all_vars.get("CARGO_TARGET_DIR") {
                        folders.extend(vals.iter().cloned());
                    }
                }
                for d in folders {
                    if !spend(1) {
                        return budget_denial();
                    }
                    let d = subst_vars(&d, &vars);
                    // A folder under the temporary folder is a temporary one.
                    if d.starts_with("$TMPDIR")
                        || d.starts_with("${TMPDIR}")
                        || d.starts_with("$TMP/")
                    {
                        continue;
                    }
                    if d.contains(['$', '`', '*', '?', '[', '{']) {
                        return undecided_denial();
                    }
                    let abs = resolve(&d, &dir_str);
                    if in_worker || in_cp {
                        // A folder wholly outside the project is for the rules of writes outside it.
                        if under(&abs, root).is_some() && under(&abs, &here.base).is_none() {
                            return deny(
                                &crate::strings::t("guard_intents.leave.refused", &[]),
                                &crate::strings::t("guard_intents.leave.because", &[]),
                                &[&crate::strings::t(
                                    "guard_intents.leave.step",
                                    &[("base", here.base.as_str())],
                                )],
                                &crate::strings::t("guard_intents.leave.worked", &[]),
                            );
                        }
                    } else {
                        let z = zone_of(table, &abs);
                        if matches!(z.kind, "unit" | "checkpoint") {
                            if let Some(den) = across_intents_denial(table, cwd, &here, &z, &abs) {
                                return den;
                            }
                        }
                        if in_state_or_base(table, &abs) {
                            return state_denial();
                        }
                        if in_engine_dir(table, &abs) {
                            return undecided_denial();
                        }
                    }
                }

                // -- git
                if prog == "git" {
                    let d = judge_git(table, &dir_str, &p.words[i..]);
                    if !d.allow {
                        return d;
                    }
                }

                // -- what it would execute
                let mut runs: Vec<(String, String)> = Vec::new();
                if p.words[i].contains('/') {
                    runs.push((
                        p.words[i].clone(),
                        strings::t(
                            "sweep_core.guard.check_bash.12",
                            &[("v1", &p.words[i].to_string())],
                        ),
                    ));
                }
                if matches!(prog.as_str(), "source" | ".") {
                    if let Some(a) = args.iter().find(|a| !is_flag(a)) {
                        runs.push((a.clone(), format!("`{prog} {a}`")));
                    }
                }
                let shell = SHELLS.contains(&prog.as_str());
                let interp = is_interpreter(&prog);
                if (shell || (interp && prog != "awk" && prog != "gawk" && prog != "mawk"))
                    && !args.iter().any(|a| is_inline_flag(a))
                {
                    if let Some(a) = args.iter().find(|a| !is_flag(a) && a.as_str() != "-") {
                        runs.push((
                            a.clone(),
                            strings::t(
                                "sweep_core.guard.check_bash.13",
                                &[("a", &a.to_string()), ("prog", &prog.to_string())],
                            ),
                        ));
                    }
                }
                for (t, part) in runs {
                    if let Some(d) = judge_text_path(table, &t, &start, &part, Reach::Run) {
                        return d;
                    }
                }

                // -- a makefile read from standard input: its recipe lines are shell commands that run
                if matches!(prog.as_str(), "make" | "gmake") {
                    let from_stdin = args.windows(2).any(|w| {
                        (w[0] == "-f" || w[0] == "--file" || w[0] == "--makefile")
                            && (w[1] == "/dev/stdin" || w[1] == "-")
                    }) || args.iter().any(|a| {
                        a == "-f/dev/stdin"
                            || a == "-f-"
                            || a == "--file=/dev/stdin"
                            || a == "--file=-"
                    });
                    if let (true, Some(text)) = (from_stdin, &p.input) {
                        let recipe: String = text
                            .lines()
                            .filter(|l| l.starts_with('\t'))
                            .map(|l| l.trim_start_matches(['\t', '@', '-', '+']))
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !recipe.trim().is_empty() {
                            let d = check_bash(table, &dir_str, &recipe);
                            if !d.allow {
                                return d;
                            }
                        }
                    }
                }

                // -- text fed to an interpreter: only paths in it count, never words
                if interp {
                    // Code on standard input and code after an inline flag are judged alike: a call of
                    // the command that records a human message is refused, the phrase alone is not.
                    let mut code = args.join("\n");
                    if let Some(h) = &p.input {
                        code.push('\n');
                        code.push_str(h);
                    }
                    if code_calls_human_turn(&code) {
                        return human_turn_denial();
                    }
                    if let Some(d) = absent::code_denial(&code) {
                        return d;
                    }
                    // A path the code opens for writing is a write like any other: the protected places
                    // and, in a unit's working copy, the unit's file scope judge it.
                    let made = made_literals(&code);
                    let mut written = written_literals(&code);
                    if matches!(prog.as_str(), "awk" | "gawk" | "mawk") {
                        written.extend(awk_written(&code));
                    }
                    // Code that deletes or changes a file by whatever it is handed (a file object, a
                    // variable, `f.name`) names its path outside the call: every path-like literal it
                    // holds is judged as a write, as an absolute one already is.
                    // `sys.path` is a list of folders to import from: `sys.path.remove('src')` is no delete.
                    // A delete that is given a string literal first names its path in the call.
                    let unnamed = mask_literal_deletes(&code.replace("sys.path", "sys_path"));
                    if writes_without_literal(&unnamed) && code_may_write(&code) {
                        for t in literals_for_unnamed_writes(&code, &start) {
                            if !written.contains(&t) {
                                written.push(t);
                            }
                        }
                    }
                    for t in written {
                        let reach = if made.contains(&t) {
                            Reach::Make
                        } else {
                            Reach::Write
                        };
                        writes.push((
                            t.clone(),
                            strings::t(
                                "sweep_core.guard.check_bash.14",
                                &[("prog", &prog.to_string()), ("t", &t.to_string())],
                            ),
                            reach,
                        ));
                    }
                    // A real path in the code is only a read where the code has nothing that writes: a
                    // record opened by its absolute path is judged as it is by a relative one. The state
                    // folder is closed to reads too.
                    let may_write = code_may_write(&code);
                    let reads = read_literals(&code);
                    for t in interpreter_paths(p, args) {
                        let part = strings::t(
                            "sweep_core.guard.check_bash.15",
                            &[("prog", &prog.to_string()), ("t", &t.to_string())],
                        );
                        if let Some(abs) = target_abs(&t, &start) {
                            if in_state_or_base(table, &abs) {
                                return state_denial();
                            }
                        }
                        // A path that every mention reads (opened for reading, or the source of a copy)
                        // is not a write; the paths the code writes are judged above.
                        let only_read = !writes_without_literal(&unnamed)
                            && reads
                                .get(&t)
                                .is_some_and(|n| *n >= code.matches(&t).count());
                        if may_write && !only_read {
                            if let Some(d) = judge_text_path(table, &t, &start, &part, Reach::Text)
                            {
                                return d;
                            }
                        }
                    }
                }

                // -- what it would write or delete
                let deleting = matches!(prog.as_str(), "rm" | "rmdir" | "unlink" | "shred")
                    || (prog == "find" && args.iter().any(|a| a == "-delete"));
                let mut writer_in: Vec<String> = args.to_vec();
                let via_xargs = p.words[..i].iter().any(|w| basename(w) == "xargs");
                if via_xargs {
                    // xargs adds its input to the writer's arguments (or puts it where the
                    // replacement string stands).
                    let mut repl: Option<String> = None;
                    for (k, w) in p.words[..i].iter().enumerate() {
                        if w == "-I" {
                            repl = p.words.get(k + 1).cloned();
                        } else if let Some(r) = w.strip_prefix("-I").filter(|r| !r.is_empty()) {
                            repl = Some(r.to_string());
                        } else if w == "-i" || w == "--replace" {
                            repl = Some("{}".to_string());
                        } else if let Some(r) = w
                            .strip_prefix("--replace=")
                            .or_else(|| w.strip_prefix("-i"))
                            .filter(|r| !r.is_empty())
                        {
                            repl = Some(r.to_string());
                        }
                    }
                    // `-a FILE` and `--arg-file=FILE` read the input from a file, not the pipe.
                    let arg_file = p.words[..i]
                        .iter()
                        .any(|w| w == "-a" || w == "--arg-file" || w.starts_with("--arg-file="));
                    let known_input = if arg_file { &None } else { &p.input };
                    match known_input {
                        Some(text) => {
                            let toks: Vec<String> = text
                                .replace("\\0", "\n")
                                .split_whitespace()
                                .map(|s| s.to_string())
                                .collect();
                            match repl {
                                Some(r) => {
                                    writer_in = Vec::new();
                                    for t in &toks {
                                        writer_in.extend(args.iter().map(|a| a.replace(&r, t)));
                                    }
                                }
                                None => writer_in.extend(toks),
                            }
                        }
                        None => {
                            // Does the unknown input become a write target? Without a replacement
                            // string xargs appends it to the arguments; with one it lands where the
                            // string stands.
                            const SENTINEL: &str = "\u{1}xargs-input";
                            let mut probe = args.to_vec();
                            probe.push(SENTINEL.to_string());
                            let becomes_target = match &repl {
                                Some(r) => writer_args(&prog, args, &start)
                                    .iter()
                                    .any(|t| t.contains(r.as_str())),
                                None => writer_args(&prog, &probe, &start)
                                    .iter()
                                    .any(|t| t == SENTINEL),
                            };
                            if becomes_target && !deletes_or_edits(&prog, args) {
                                return deny(
                                    &strings::t(
                                        "sweep_core.guard.check_bash.16",
                                        &[("prog", &prog.to_string())],
                                    ),
                                    &strings::t(
                                        "sweep_core.guard.check_bash.17",
                                        &[("prog", &prog.to_string())],
                                    ),
                                    &[
                                        &strings::t("sweep_core.guard.check_bash.18", &[]),
                                        &strings::t("sweep_core.guard.check_bash.19", &[]),
                                    ],
                                    &strings::t("sweep_core.guard.check_bash.20", &[]),
                                );
                            }
                            // Unknown names handed to a copy into a folder land in that folder as a
                            // wildcard: judged like `dir/*`.
                            if prog == "mv" || COPIERS.contains(&prog.as_str()) {
                                writer_in = probe.clone();
                            }
                            if deletes_or_edits(&prog, args) {
                                return deny(
                                    &strings::t(
                                        "sweep_core.guard.check_bash.16",
                                        &[("prog", &prog.to_string())],
                                    ),
                                    &strings::t(
                                        "sweep_core.guard.check_bash.21",
                                        &[("prog", &prog.to_string())],
                                    ),
                                    &[
                                        &strings::t("sweep_core.guard.check_bash.22", &[]),
                                        &strings::t("sweep_core.guard.check_bash.19", &[]),
                                    ],
                                    &strings::t("sweep_core.guard.check_bash.23", &[]),
                                );
                            }
                        }
                    }
                }
                // A variable set by `read` from input the guard cannot see stands for unknown paths.
                if !via_xargs && !unread.is_empty() {
                    let destructive = deletes_or_edits(&prog, args);
                    let hit = if destructive {
                        args.iter()
                            .filter(|a| !is_flag(a))
                            .find_map(|a| mentions_var(a, &unread))
                    } else {
                        writer_args(&prog, args, &start)
                            .iter()
                            .find_map(|a| mentions_var(a, &unread))
                    };
                    if let Some(n) = hit {
                        if destructive {
                            return deny(
                                &strings::t(
                                    "sweep_core.guard.check_bash.24",
                                    &[("prog", &prog.to_string()), ("n", &n.to_string())],
                                ),
                                &strings::t(
                                    "sweep_core.guard.check_bash.25",
                                    &[("prog", &prog.to_string()), ("n", &n.to_string())],
                                ),
                                &[
                                    &strings::t("sweep_core.guard.check_bash.22", &[]),
                                    &strings::t("sweep_core.guard.check_bash.26", &[]),
                                ],
                                &strings::t("sweep_core.guard.check_bash.23", &[]),
                            );
                        }
                        return deny(
                            &strings::t(
                                "sweep_core.guard.check_bash.24",
                                &[("prog", &prog.to_string()), ("n", &n.to_string())],
                            ),
                            &strings::t(
                                "sweep_core.guard.check_bash.27",
                                &[("prog", &prog.to_string()), ("n", &n.to_string())],
                            ),
                            &[
                                &strings::t("sweep_core.guard.check_bash.28", &[]),
                                &strings::t("sweep_core.guard.check_bash.29", &[]),
                            ],
                            &strings::t("sweep_core.guard.check_bash.20", &[]),
                        );
                    }
                }
                // Unpacking an archive into the working copy with no member named: the members that land
                // are the archive's own, so the unit's file scope cannot be applied to them.
                if (in_worker || in_cp) && unpacks_unnamed(&prog, &writer_in) {
                    if let Some(base) = writer_args(&prog, &writer_in, &start).last() {
                        if let Some(abs) = target_abs(base, &start) {
                            if under(&abs, &here.base).is_some() {
                                return deny(
                                    &strings::t(
                                        "sweep_core.guard.check_bash.30",
                                        &[("abs", &abs.to_string())],
                                    ),
                                    &strings::t(
                                        "sweep_core.guard.check_bash.31",
                                        &[("prog", &prog.to_string())],
                                    ),
                                    &[
                                        &strings::t("sweep_core.guard.check_bash.32", &[]),
                                        &strings::t("sweep_core.guard.check_bash.33", &[]),
                                    ],
                                    &strings::t("sweep_core.guard.check_bash.34", &[]),
                                );
                            }
                        }
                    }
                }
                // A target that is a folder holding a protected place (the project's root, `.claude`,
                // `.git`) is deleted, moved, re-permissioned, linked or checked out as a whole: refused
                // like a target inside the place.
                {
                    let all = writer_args(&prog, &writer_in, &start);
                    let tp = transfer_parts(&prog, &writer_in);
                    let covering: Vec<&String> = match prog.as_str() {
                        // Taking permissions away (`chmod -R go-w .`) gives no access to anything.
                        "chmod" if chmod_only_removes(&writer_in) => Vec::new(),
                        "rm" | "rmdir" | "unlink" | "shred" | "chmod" | "chown" | "git" => {
                            all.iter().collect()
                        }
                        // Only `-delete` removes what the starting point holds; `-exec` runs a
                        // command that is judged by itself.
                        "find" if args.iter().any(|a| a == "-delete") => all.iter().collect(),
                        // Every source of a move goes, with or without `-t`.
                        "mv" => tp
                            .sources
                            .iter()
                            .chain(tp.dest.iter().filter(|d| !goes_into_folder(&tp, d, &start)))
                            .collect(),
                        // A copy onto a name that is no folder yet makes that name: `cp -r evil .claude` makes the
                        // protected folder out of `evil`.
                        "cp" | "rsync" | "install" => tp
                            .dest
                            .iter()
                            .filter(|d| {
                                target_abs(d, &start).is_none_or(|a| !Path::new(&a).is_dir())
                            })
                            .collect(),
                        // A link that replaces a folder (`ln -sfn x .claude`) takes it with it; a link
                        // made inside a folder does not.
                        "ln" => tp
                            .dest
                            .iter()
                            .filter(|d| !goes_into_folder(&tp, d, &start))
                            .collect(),
                        _ => Vec::new(),
                    };
                    for t in covering {
                        if let Some(abs) = target_abs(t, &start) {
                            if let Some(hit) = covers_protected(table, &abs) {
                                return cover_denial(&abs, &hit, &prog, t);
                            }
                        }
                    }
                    // A folder copied or synchronised into a folder that holds a protected place, from a
                    // source that is, or holds, a protected folder's name or its whole contents. (Unpacking
                    // an archive there is not judged: see docs/engine.md.)
                    if matches!(prog.as_str(), "cp" | "rsync") {
                        let recursive = prog == "rsync"
                            || args.iter().any(|a| {
                                a == "--recursive"
                                    || a == "--archive"
                                    || (a.starts_with('-')
                                        && !a.starts_with("--")
                                        && a[1..].contains(['r', 'R', 'a']))
                            });
                        let dest = tp.dest.clone();
                        // `cp -rT a b` puts what `a` holds into `b`, whatever `a` is called.
                        if let (true, Some(dest)) = (recursive || tp.plain, dest) {
                            let lands = target_abs(&dest, &start)
                                .and_then(|abs| covers_protected(table, &abs).map(|h| (abs, h)));
                            if let Some((abs, hit)) = lands {
                                for s in &tp.sources {
                                    let trimmed = s.trim_end_matches('/');
                                    let last = trimmed.rsplit('/').next().unwrap_or("");
                                    let whole = tp.plain
                                        || s.ends_with('/')
                                        || s.as_str() == "."
                                        || s.as_str() == ".."
                                        || last == "."
                                        || last == ".."
                                        // A pattern in the last segment stands for the entries
                                        // of a folder, any of which may be a protected name.
                                        || last.contains(['*', '?', '[']);
                                    if whole
                                        || matches!(last, "factory" | ".bf" | ".claude" | ".git")
                                    {
                                        return cover_denial(&abs, &hit, &prog, s);
                                    }
                                }
                            }
                        }
                    }
                }
                // Unpacking, with no member named, into a folder that holds a protected place
                // (`tar xf a.tar -C .claude`): whatever the archive holds lands there.
                if matches!(prog.as_str(), "tar" | "bsdtar" | "gtar" | "unzip")
                    && unpacks_unnamed(&prog, &writer_in)
                {
                    if let Some(d) = unpack_dir(&prog, &writer_in) {
                        if let Some(abs) = target_abs(&d, &start) {
                            if abs.trim_end_matches('/') != root.trim_end_matches('/') {
                                if let Some(hit) = covers_protected(table, &abs) {
                                    return cover_denial(&abs, &hit, &prog, &d);
                                }
                            }
                        }
                    }
                }
                // A `find` with a name filter that deletes, or hands its matches to a program that
                // writes: what counts is whether a protected file can be one of the matches.
                if prog == "find" {
                    if let Some(d) = find_over_copies_denial(table, args, &start) {
                        return d;
                    }
                }
                // A file list made by a walk (`rm $(find .)`, `sed -i s/a/b/ $(grep -rl a .)`) and handed
                // to a command that is not known to only read: judged by where the walk starts.
                if subst_feeds_writer {
                    if let Some(s) = walk_starts(&prog, args) {
                        if let Some(d) = starts_over_copies_denial(table, &s, &start) {
                            return d;
                        }
                    }
                }
                if prog == "find" && !in_worker && !in_cp {
                    if let Some(d) = find_filter_denial(table, args, &start) {
                        return d;
                    }
                }
                let git_removes = prog == "git"
                    && git_sub(&p.words[i..]).is_some_and(|(k, s)| {
                        s == "rm" && !git_index_only("rm", &p.words[i + k + 1..])
                    });
                if prog == "mktemp" {
                    mktemp_faults.extend(mktemp_refusal(&writer_in));
                }
                for t in writer_args(&prog, &writer_in, &start) {
                    let part = if via_xargs {
                        strings::t(
                            "sweep_core.guard.check_bash.35",
                            &[("prog", &prog.to_string()), ("t", &t.to_string())],
                        )
                    } else {
                        strings::t(
                            "sweep_core.guard.check_bash.36",
                            &[("prog", &prog.to_string()), ("t", &t.to_string())],
                        )
                    };
                    writes.push((
                        t,
                        part,
                        if deleting
                            || git_removes
                            || (prog == "find"
                                && !args.iter().any(|a| a.starts_with("-fprint") || a == "-fls"))
                        {
                            Reach::Delete
                        } else if matches!(prog.as_str(), "chmod" | "chown" | "chgrp")
                            && !(prog == "chmod" && chmod_only_removes(&writer_in))
                            && writer_in.iter().any(|a| {
                                a == "--recursive"
                                    || (a.starts_with('-')
                                        && !a.starts_with("--")
                                        && a[1..].contains('R'))
                            })
                        {
                            Reach::Perm
                        } else if prog == "mkdir"
                            || (prog == "install"
                                && args.iter().any(|a| a == "-d" || a == "--directory"))
                        {
                            Reach::Make
                        } else {
                            Reach::Write
                        },
                    ));
                }
            }
        }

        let mut expanded: Vec<(String, String, Reach)> = Vec::new();
        for (t, part, reach) in writes {
            // In a `sh -c` string, `$0`, `$1` and `$@` are the words given after the string: they
            // are judged as the paths they stand for. A string that sets its own parameters with
            // `set --` keeps them as variables the line does not assign. In a script fed to a
            // shell the parameters are unknown and stand for a path the caller named.
            if p.scope != 0 && !sets_positional.contains(&p.scope) {
                match &p.bound {
                    Some(args) => {
                        for v in bind_positional(&t, args) {
                            expanded.push((v, part.clone(), reach));
                        }
                    }
                    None => expanded.push((neutral_positional(&t), part, reach)),
                }
            } else {
                expanded.push((t, part, reach));
            }
        }
        for (t, part, reach) in expanded {
            match judge_target(table, &t, &start, &part, reach, &readings) {
                Err(d) => return d,
                Ok(found) => {
                    for (abs, pattern) in found {
                        // Whatever the writer, a target that is a folder above a protected place (`.claude`,
                        // `.bf`, the root) is made, replaced or filled whole: refused like a write inside it.
                        // (Archives have their own rule, and taking permissions away gives no access.)
                        let own_rule = [
                            "`tar`", "`bsdtar`", "`gtar`", "`unzip`", "`chmod`", "`chown`",
                            "`chgrp`",
                        ]
                        .iter()
                        .any(|n| part.starts_with(n));
                        if pattern.is_none()
                            && !own_rule
                            && matches!(
                                reach,
                                Reach::Write | Reach::Make | Reach::Perm | Reach::Delete
                            )
                        {
                            if let Some(hit) = covers_protected(table, &abs) {
                                return cover_denial(&abs, &hit, &part, &t);
                            }
                        }
                        // -- writes from a working copy stay in it
                        let inside_root =
                            under(&abs, root).is_some() || repo_containing(table, &abs).is_some();
                        let own = under(&abs, &here.base).is_some();
                        if (in_cp || in_worker) && !inside_root && !own && !is_scratch(&abs) {
                            return deny(
                                &strings::t(
                                    "sweep_core.guard.check_bash.37",
                                    &[("abs", &abs.to_string())],
                                ),
                                &crate::strings::t(
                                    "guard_recommended.outside_project.because",
                                    &[("base", here.base.as_str())],
                                ),
                                &[&crate::strings::t(
                                    "guard_recommended.outside_project.step",
                                    &[],
                                )],
                                &crate::strings::t("guard_recommended.outside_project.worked", &[]),
                            );
                        }
                        if (in_cp || in_worker) && inside_root && !own {
                            return deny(
                                &strings::t("sweep_core.guard.check_bash.38", &[]),
                                &strings::t(
                                    "sweep_core.guard.check_bash.39",
                                    &[
                                        ("part", &part.to_string()),
                                        ("abs", &abs.to_string()),
                                        ("base", &here.base.to_string()),
                                    ],
                                ),
                                &[&crate::strings::t("guard_recommended.outside.step", &[])],
                                &strings::t("sweep_core.guard.check_bash.40", &[]),
                            );
                        }
                        // -- a call from the main checkout into a working copy of an intent the session is not
                        // tied to is judged as the write tool judges it (R-12)
                        if !(in_cp || in_worker) {
                            let z = zone_of(table, &abs);
                            if z.kind != "main" {
                                if let Some(d) = across_intents_denial(table, cwd, &here, &z, &abs)
                                {
                                    return d;
                                }
                            }
                        }
                        // -- inside the unit's own copy, the unit's file scope governs, as for any write tool
                        // (A folder given as a whole, and the folder before a wildcard, are judged for where
                        // they are, not for the scope of the files in them.)
                        // A pattern is held to the scope as written: it must match a scope entry itself.
                        // (Unpacking or downloading into the copy's root names no member, so it is a known
                        // gap of the scope rule; docs/engine.md says so.)
                        // In a checkpoint's copy the files of an open sync are the only ones to write.
                        if (in_worker || in_cp) && own {
                            // The root of the working copy is a folder like any other: deleting it
                            // deletes files outside the scope too.
                            if abs == here.base
                                && pattern.is_none()
                                && matches!(reach, Reach::Delete | Reach::Perm)
                            {
                                let verb = if matches!(reach, Reach::Perm) {
                                    strings::t("sweep_core.guard.check_bash.41", &[])
                                } else {
                                    strings::t("sweep_core.guard.check_bash.verb_delete", &[])
                                };
                                return deny(
                                    &strings::t(
                                        "sweep_core.guard.check_bash.42",
                                        &[("verb", &verb.to_string())],
                                    ),
                                    &crate::strings::t(
                                        "guard_recommended.whole.because",
                                        &[
                                            ("part", part.as_str()),
                                            ("verb", verb.as_str()),
                                            ("abs", abs.as_str()),
                                        ],
                                    ),
                                    &[
                                        &crate::strings::t("guard_recommended.whole.step1", &[]),
                                        &crate::strings::t("guard_recommended.whole.step2", &[]),
                                    ],
                                    &crate::strings::t("guard_recommended.whole.worked", &[]),
                                );
                            }
                            let checked = match &pattern {
                                None if abs != here.base => Some(abs.clone()),
                                Some(pat) => Some(pat.clone()),
                                None => None,
                            };
                            if let Some(c) = checked {
                                let d = check_write(table, cwd, &c);
                                // Position: removing (never creating) a backup copy of an allowed file,
                                // the leftover of an editor or of `sed -i.bak`, is housekeeping on a file
                                // the unit may touch. Only a delete of an exact `.bak`, `.orig` or `~`
                                // name beside an allowed file passes; any other delete stays in scope.
                                let backup_of_allowed = matches!(reach, Reach::Delete)
                                    && pattern.is_none()
                                    && ["~", ".bak", ".orig"].iter().any(|suf| {
                                        c.strip_suffix(suf)
                                            .filter(|stem| !stem.is_empty() && !stem.ends_with('/'))
                                            .is_some_and(|stem| check_write(table, cwd, stem).allow)
                                    });
                                // Making a folder that leads to a path the unit may write is allowed.
                                let leads = !d.allow
                                    && matches!(reach, Reach::Make)
                                    && pattern.is_none()
                                    && under(&c, &here.base).is_some_and(|rel| {
                                        let z = zone_of(table, &c);
                                        z.kind == "unit"
                                            && !is_protected_in_wc(table, rel)
                                            && rel.to_lowercase() != ".git"
                                            && !rel.to_lowercase().starts_with(".git/")
                                            && leads_to_scope(&z.files, rel)
                                    });
                                if !d.allow && !backup_of_allowed && !leads {
                                    return d;
                                }
                            }
                        }
                    }
                }
            }
        }
        // A `mktemp` line the two programs read differently is refused once every path it makes has
        // been judged, so a path in a protected place is named first.
        if let Some(d) = mktemp_faults.into_iter().next() {
            return d;
        }
        dirs.insert(p.scope, after);
    }
    allow()
}

/// Decide one tool call. Pure apart from resolving symlinks on disk and reading git's list of the
/// workspace's worktrees: input JSON and table JSON in, decision out.
pub fn decide(input: &Value, table: &Value) -> Decision {
    crate::loadstats::bump(crate::loadstats::Kind::GuardParses, 1);
    let tool = input["tool_name"].as_str().unwrap_or("");
    let ti = &input["tool_input"];
    let cwd_raw = input["cwd"].as_str().unwrap_or("");
    let cwd = if cwd_raw.is_empty() {
        table["root"].as_str().unwrap_or("/").to_string()
    } else {
        resolve(cwd_raw, "/")
    };
    SESSION.with(|s| *s.borrow_mut() = input["session_id"].as_str().unwrap_or("").to_string());
    HARNESS_NOW.with(|c| *c.borrow_mut() = None);
    // The kind of the call first (C-28): the explore hold, the human's correction form, and for the four
    // roles the binding. It gives the agent type every rule below keys on: the bound kind for a bound
    // agent, today's agent type for any other.
    let etype = match kind::resolve(input, table) {
        Ok(t) => t,
        Err(d) => return d,
    };
    let atype = etype.as_str();
    // A session the table names and ties to no intent runs nothing the guard is there to keep whole: it
    // is free, whatever the tool (D-53). A table with no sessions, and a payload with no session id, are
    // judged as before.
    if session_is_free(table) {
        return allow();
    }
    GETS_COPY.with(|g| g.set(COPY_ROLES.contains(&atype)));
    ROLE.with(|r| {
        r.set(match atype {
            "" => 0,
            "builder" => 1,
            _ => 2,
        })
    });
    if atype == crate::judge::AGENT_TYPE {
        if let Some(d) = judge_role_denial(tool, ti["command"].as_str().unwrap_or("")) {
            return d;
        }
    }
    if tool == "Bash" && !atype.is_empty() {
        if let Some(d) = unblock_denial(atype, ti["command"].as_str().unwrap_or("")) {
            return d;
        }
    }
    // The design refusal comes first, so a design type keeps the refusal it names for a call.
    if tool == "Bash" && design::binds(atype) {
        if let Some(d) = design::shell_denial(ti["command"].as_str().unwrap_or(""), &cwd, table) {
            return d;
        }
    }
    if tool == "Bash" && !atype.is_empty() {
        if let Some(d) = human_finding_denial(atype, ti["command"].as_str().unwrap_or("")) {
            return d;
        }
    }
    if tool == "Bash" && !atype.is_empty() {
        if let Some(d) = kind::human_rule_denial(atype, ti["command"].as_str().unwrap_or("")) {
            return d;
        }
    }
    if tool == "Bash" && !atype.is_empty() {
        if let Some(d) = knowledge_refresh_denial(ti["command"].as_str().unwrap_or("")) {
            return d;
        }
    }
    if atype == crate::knowledge::ROLE {
        if let Some(d) = knowledge_writer_denial(tool, ti, &cwd, table) {
            return d;
        }
    }
    if let Some(d) = absent::judge(input, table) {
        return d;
    }
    match tool {
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            if p.is_empty() {
                return allow();
            }
            check_write(table, &cwd, p)
        }
        "Read" | "Grep" | "Glob" | "NotebookRead" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["path"].as_str())
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            let pat = ti["pattern"].as_str().unwrap_or("");
            let sd = state_dir(table);
            let at_base = !p.is_empty() && state_base(table) == Some(resolve(p, &cwd).as_str());
            if at_base
                || (!p.is_empty() && in_state(table, &resolve(p, &cwd)))
                || (!sd.is_empty() && pat.contains(sd))
                || (tool == "Glob"
                    && !p.is_empty()
                    && under(&resolve(p, &cwd), table["root"].as_str().unwrap_or("")).is_none()
                    && pat.contains("blackfactory"))
            {
                return state_denial();
            }
            allow()
        }
        "Bash" => {
            let cmd = ti["command"].as_str().unwrap_or("");
            check_bash_budgeted(table, &cwd, cmd)
        }
        _ => allow(),
    }
}

// ---------------------------------------------------------------- finding the table

struct Loc {
    dir: PathBuf,
    table_text: Option<String>,
    has_factory: bool,
}

/// The project that owns `start`: the outermost folder above it that has a guard table or a `factory/`
/// folder. The outermost wins, so a table planted deeper (for example inside a working copy) is ignored.
fn find_exact(dir: &Path) -> Option<Loc> {
    let text = read_counted(&crate::store::layout::guard_file(dir)).ok();
    let has_factory = crate::store::layout::flat_log_file(dir).is_file();
    if text.is_some() || has_factory {
        Some(Loc {
            dir: dir.to_path_buf(),
            table_text: text,
            has_factory,
        })
    } else {
        None
    }
}

fn find_project(start: &Path) -> Option<Loc> {
    let mut found: Option<Loc> = None;
    let mut dir = Some(start);
    while let Some(d) = dir {
        let text = read_counted(&crate::store::layout::guard_file(d)).ok();
        let has_factory = crate::store::layout::flat_log_file(d).is_file();
        if text.is_some() || has_factory {
            found = Some(Loc {
                dir: d.to_path_buf(),
                table_text: text,
                has_factory,
            });
        }
        dir = d.parent();
    }
    found
}

/// The table, if it is whole and signed. A folder with a `factory/` must have one.
fn load_table(loc: &Loc) -> Result<Value, String> {
    let Some(text) = &loc.table_text else {
        return Err(if loc.has_factory {
            strings::t("sweep_core.guard.load_table.1", &[])
        } else {
            strings::t("sweep_core.guard.load_table.2", &[])
        });
    };
    let mut table: Value = serde_json::from_str(text)
        .map_err(|_| strings::t("sweep_core.guard.load_table.3", &[]).to_string())?;
    let canon = fs::canonicalize(&loc.dir).unwrap_or_else(|_| loc.dir.clone());
    if table["root"].as_str().map(Path::new) != Some(canon.as_path()) {
        return Err(strings::t("sweep_core.guard.load_table.4", &[]));
    }
    let sig = table.as_object_mut().and_then(|o| o.remove("sig"));
    match sig.as_ref().and_then(|s| s.as_str()) {
        Some(sig) => {
            let sd = state_dir_at_call(&table);
            let key_path = Path::new(if sd.is_empty() { "/nonexistent" } else { &sd }).join("key");
            let key = read_counted(&key_path)
                .map_err(|_| strings::t("sweep_core.guard.load_table.5", &[]).to_string())?;
            let want = util::hmac_sha256_hex(
                key.trim().as_bytes(),
                serde_json::to_string(&table).unwrap_or_default().as_bytes(),
            );
            if want != sig {
                return Err(strings::t("sweep_core.guard.load_table.6", &[]));
            }
        }
        None => {
            if loc.has_factory {
                return Err(strings::t("sweep_core.guard.load_table.7", &[]));
            }
        }
    }
    // A table older than the newest one the engine wrote is a copy put back.
    let sd = state_dir_at_call(&table);
    let counter = read_counted(
        &Path::new(if sd.is_empty() { "/nonexistent" } else { &sd }).join("guard.gen"),
    )
    .ok()
    .and_then(|t| t.trim().parse::<u64>().ok())
    .unwrap_or(0);
    if table["gen"].as_u64().unwrap_or(0) < counter {
        return Err(strings::t("sweep_core.guard.load_table.8", &[]));
    }
    if table["sections"].is_array() {
        flatten_sections(&mut table);
    } else if second_intent_has_copies(&table) {
        // A table in today's form is the first intent's section only while no second intent has working
        // copies (D-53, TH-7): after that it is a table that does not verify.
        return Err(crate::strings::t("guard_intents.old_table", &[]));
    }
    // While a checkpoint fix is open, the engine hands the guard the files that fix may change.
    crate::ckfix::overlay(&mut table);
    Ok(table)
}

/// Put the rows of every section into one list of working copies, each row with the folder of its
/// intent's state, so a path finds its row whichever intent it belongs to.
fn flatten_sections(table: &mut Value) {
    let mut rows: Vec<Value> = Vec::new();
    if let Some(sections) = table["sections"].as_array() {
        for s in sections {
            let state = s["state"].clone();
            for w in s["worktrees"].as_array().into_iter().flatten() {
                let mut w = w.clone();
                w["state"] = state.clone();
                rows.push(w);
            }
        }
    }
    table["worktrees"] = Value::Array(rows);
}

/// Does a folder of the work root hold the working copies of a second intent (`<space>/<intent>/<id>`)?
fn second_intent_has_copies(table: &Value) -> bool {
    let wp = table["work_prefix"].as_str().unwrap_or("");
    if wp.is_empty() {
        return false;
    }
    let named = |e: &fs::DirEntry| {
        e.path().is_dir() && crate::store::layout::name_rule_ok(&e.file_name().to_string_lossy())
    };
    let Ok(spaces) = fs::read_dir(wp) else {
        return false;
    };
    for sp in spaces.flatten().filter(named) {
        let Ok(intents) = fs::read_dir(sp.path()) else {
            continue;
        };
        for it in intents.flatten().filter(named) {
            if fs::read_dir(it.path())
                .map(|mut d| d.next().is_some())
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    false
}

pub fn render(d: &Decision, explicit_allow: bool) -> String {
    if !d.allow {
        return json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": d.reason,
        }})
        .to_string();
    }
    if !explicit_allow {
        // Say nothing: the harness's own permission prompts stay on.
        return "{}".into();
    }
    json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "allow",
        "permissionDecisionReason": d.reason,
    }})
    .to_string()
}

/// The absolute paths a command names as words, redirect targets or the paths in code given to an
/// interpreter: the places whose project may hold the table that judges the call.
fn absolute_words(cmd: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in crate::shellparse::commands(cmd) {
        for w in p.words.iter().chain(p.redirects.iter()) {
            out.extend(tokens(w));
        }
        if let Some(i) = crate::shellparse::program_index(&p.words) {
            if is_interpreter(basename(&p.words[i])) {
                out.extend(interpreter_paths(&p, &p.words[i + 1..]));
            }
        }
    }
    out.into_iter()
        .filter(|t| t.starts_with('/') || t.starts_with("~/"))
        .take(8)
        .collect()
}

/// The whole hook: stdin text in, stdout text out. A damaged or unsigned table in a project denies.
/// `root` (from `--root` or `$BF_ROOT`) names the project when the harness knows it.
pub fn run_hook(stdin: &str, process_cwd: &Path, root: Option<&str>) -> String {
    let input: Value = match serde_json::from_str(stdin) {
        Ok(v) => v,
        Err(_) => {
            return render(
                &deny(
                    &crate::strings::t("guard_intents.payload.refused", &[]),
                    &crate::strings::t("guard_intents.payload.because", &[]),
                    &[&crate::strings::t("guard_intents.payload.step", &[])],
                    &crate::strings::t("guard_intents.payload.worked", &[]),
                ),
                false,
            )
        }
    };
    // Everything after the payload is read, whatever the tool and the agent type, runs in one worker
    // under one deadline. Past it, on a panic, or when the worker cannot start, the call is refused: a
    // hook that answers late or not at all lets the call through.
    install_fault_hook();
    let limit = STEPS.with(|s| s.get().1);
    let (tx, rx) = std::sync::mpsc::channel();
    let (cwd0, root0) = (process_cwd.to_path_buf(), root.map(str::to_string));
    let spawned = std::thread::Builder::new()
        .name(GUARD_WORKER.into())
        .stack_size(256 << 20)
        .spawn(move || {
            STEPS.with(|s| s.set((0, limit)));
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                if input["tool_input"]["command"].as_str() == Some(TEST_PANIC) {
                    panic!("injected");
                }
                run_hook_body(input, &cwd0, root0.as_deref())
            }));
            let _ = tx.send(out.unwrap_or_else(|_| render(&fault_denial(), false)));
        });
    let Ok(_handle) = spawned else {
        return render(&fault_denial(), false);
    };
    match rx.recv_timeout(BASH_DEADLINE) {
        Ok(s) => s,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => render(&budget_denial(), false),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => render(&fault_denial(), false),
    }
}

const GUARD_WORKER: &str = "bf-guard-worker";

/// The command that makes the worker panic in the unit tests (the one place a panic can be injected).
#[cfg(test)]
const TEST_PANIC: &str = "__bf_test_injected_panic__";

fn fault_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.fault.refused", &[]),
        &crate::strings::t("guard_intents.fault.because", &[]),
        &[&crate::strings::t("guard_intents.fault.step", &[])],
        &crate::strings::t("guard_intents.fault.worked", &[]),
    )
}

/// The hidden argument that tells `bf guard` it is the judge, run by the hook's own process as a child.
/// It is an argument and not a variable, so a stray or leaked environment cannot make a hook run as the
/// judge, and the hook always answers through its own process.
pub const JUDGE_ARG: &str = "--bf-guard-judge";

/// How long the hook's process waits for its judge. The judge answers a call it cannot finish in
/// `BASH_DEADLINE` by itself; this is for a judge that does not answer at all. The hook's own limit is 5 s.
const JUDGE_WAIT: std::time::Duration = std::time::Duration::from_millis(4000);

fn judge_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.judge.refused", &[]),
        &crate::strings::t("guard_intents.judge.because", &[]),
        &[&crate::strings::t("guard_intents.judge.step", &[])],
        &crate::strings::t("guard_intents.judge.worked", &[]),
    )
}

/// Whether text is exactly the one answer a hook gives: `{}`, or a decision of the harness's form.
fn is_one_answer(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return false;
    };
    match v.as_object() {
        Some(o) if o.is_empty() => true,
        Some(o) => {
            o.len() == 1
                && matches!(
                    v["hookSpecificOutput"]["permissionDecision"].as_str(),
                    Some("allow") | Some("deny")
                )
        }
        None => false,
    }
}

/// The whole hook, judged by a child process of this program: the child ends in any way it can (an
/// abort, a stack overflow, an allocation that fails, a kill, no answer, more than one answer, a
/// wrong exit), and this process still prints exactly one answer, a refusal unless the child gave a
/// usable one and ended well.
pub fn run_hook_isolated(stdin: &str, root: Option<&str>) -> String {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let refuse = |d: Decision| render(&d, false);
    let Ok(exe) = std::env::current_exe() else {
        return refuse(judge_denial());
    };
    let mut c = Command::new(exe);
    c.arg("guard");
    if let Some(r) = root {
        c.arg("--root").arg(r);
    }
    c.arg(JUDGE_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = c.spawn() else {
        return refuse(judge_denial());
    };
    let pid = child.id();
    let (Some(mut to), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return refuse(judge_denial());
    };
    let payload = stdin.to_string();
    std::thread::spawn(move || {
        let _ = to.write_all(payload.as_bytes());
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        // An answer is a few kilobytes: a child that writes more is not answering.
        let _ = (&mut from).take(1 << 20).read_to_end(&mut out);
        let status = child.wait();
        let _ = tx.send((status.map(|s| s.success()).unwrap_or(false), out));
    });
    match rx.recv_timeout(JUDGE_WAIT) {
        Ok((true, out)) => {
            let text = String::from_utf8_lossy(&out).to_string();
            if is_one_answer(&text) {
                text.trim().to_string()
            } else {
                refuse(judge_denial())
            }
        }
        Ok((false, _)) => refuse(judge_denial()),
        Err(_) => {
            // SAFETY: `kill` on the id of the child just started; a wrong id cannot be reached since
            // the child has not been waited for.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
            refuse(budget_denial())
        }
    }
}

/// A build that aborts on a panic cannot catch it: its panic hook answers for the worker instead, with a
/// refusal, and ends the process.
fn install_fault_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if cfg!(panic = "abort") {
            let prior = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if std::thread::current().name() == Some(GUARD_WORKER) {
                    println!("{}", render(&fault_denial(), false));
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    std::process::exit(0);
                }
                prior(info);
            }));
        }
    });
}

fn run_hook_body(input: Value, process_cwd: &Path, root: Option<&str>) -> String {
    let cwd = input["cwd"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(|| process_cwd.to_path_buf());
    let cwd = fs::canonicalize(&cwd).unwrap_or(cwd);
    // Every place the call touches may belong to a project: the working directory, the file written,
    // and the absolute paths a shell command names.
    let mut starts: Vec<PathBuf> = Vec::new();
    // When the harness names the project, that folder is the project: a `factory/` folder further up
    // cannot take its place.
    if let Some(r) = root {
        starts.push(PathBuf::from(r));
    } else {
        starts.push(cwd.clone());
    }
    let ti = &input["tool_input"];
    if root.is_none() {
        for k in ["file_path", "notebook_path", "path"] {
            if let Some(p) = ti[k].as_str() {
                let abs = resolve(p, &cwd.to_string_lossy());
                starts.push(
                    Path::new(&abs)
                        .parent()
                        .map(|x| x.to_path_buf())
                        .unwrap_or_else(|| PathBuf::from("/")),
                );
            }
        }
        if let Some(c) = ti["command"].as_str() {
            for a in absolute_words(c) {
                let abs = resolve(&a, &cwd.to_string_lossy());
                starts.push(
                    Path::new(&abs)
                        .parent()
                        .map(|x| x.to_path_buf())
                        .unwrap_or_else(|| PathBuf::from("/")),
                );
            }
        }
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut explicit = false;
    let mut any = false;
    let mut tables: Vec<Value> = Vec::new();
    for s in starts {
        // A place in a worktree's copy of a workspace belongs to the workspace in the main checkout, whose
        // table judges the call; the copy holds no table of its own (C-1).
        let s = crate::store::layout::as_in_main(&fs::canonicalize(&s).unwrap_or(s));
        let found = if root.is_some() {
            find_exact(&s)
        } else {
            find_project(&s)
        };
        let Some(loc) = found else {
            continue;
        };
        if seen.contains(&loc.dir) {
            continue;
        }
        seen.push(loc.dir.clone());
        any = true;
        let table = match load_table(&loc) {
            Ok(t) => t,
            Err(why) => {
                return render(
                    &deny(
                        &crate::strings::t("guard_intents.table_fault.refused", &[]),
                        &why,
                        &[
                            &crate::strings::t("guard_intents.table_fault.step1", &[]),
                            &crate::strings::t("guard_intents.table_fault.step2", &[]),
                        ],
                        &crate::strings::t("guard_intents.table_fault.worked", &[]),
                    ),
                    false,
                )
            }
        };
        let d = decide(&input, &table);
        if !d.allow {
            return render(&d, false);
        }
        tables.push(table.clone());
        explicit |= table["allow"].as_str() == Some("allow");
    }
    if !any {
        // Not a factory project: nothing to guard.
        return "{}".into();
    }
    // The judge's pass is written only when every project table has allowed the call.
    for table in &tables {
        write_judge_pass(&input, table);
        kind::write_claim_pass(&input, table);
        write_space_edit_pass(&input, table);
    }
    render(&allow(), explicit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Value {
        json!({
            "v": 1, "root": "/p", "allow": "abstain",
            "protected": ["factory/", ".bf/", ".claude/settings.json"],
            "state_dir": "/state/abc123def4567890", "project_id": "abc123def4567890",
            "worker_bf_allow": ["report", "evidence", "status"],
            "checkpoint_bf_allow": ["evidence", "status"],
            "worktrees": [
                {"kind":"unit","id":"U-1","path":"/p/.bf/work/U-1","files":["src/a.rs","docs/"]},
                {"kind":"checkpoint","id":"K-1","path":"/p/.bf/work/K-1","files":[]}
            ],
            "main_branch": "main", "branch_prefix": "bf/"
        })
    }

    #[test]
    fn a_folder_that_leads_to_a_path_the_unit_may_write_may_be_made() {
        let files: Vec<String> = ["src/hello.txt", "docs/", "lib/deep/x.rs", "gen/**"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        for ok in ["src", "lib", "lib/deep", "gen", "gen/a/b", "docs"] {
            assert!(leads_to_scope(&files, ok), "{ok}");
        }
        for no in [
            "other",
            "src/hello.txt",
            "lib/deep/x.rs",
            "lib/other",
            "srcx",
            "",
        ] {
            assert!(!leads_to_scope(&files, no), "{no}");
        }
    }

    #[test]
    fn a_folder_above_a_protected_place_covers_it() {
        let t = table();
        for above in ["/p", "/", "/p/.claude", "/p/.claude/"] {
            assert!(covers_protected(&t, above).is_some(), "{above}");
        }
        for not in ["/p/src", "/p/.bf/work/U-1", "/q", "/p/factory"] {
            assert!(covers_protected(&t, not).is_none(), "{not}");
        }
    }

    fn call(tool: &str, input: Value, cwd: &str) -> Decision {
        decide(
            &json!({"tool_name": tool, "tool_input": input, "cwd": cwd}),
            &table(),
        )
    }

    fn bash(cmd: &str, cwd: &str) -> bool {
        call("Bash", json!({"command": cmd}), cwd).allow
    }

    #[test]
    fn mktemp_is_judged_by_the_new_file_not_by_the_folder_it_is_made_in() {
        // A project that lies in `/tmp`, as on the Linux runner: the folder `/tmp` holds its protected
        // places, and a file made in it does not.
        // (Where `/tmp` is a link, as on macOS, the project lies under what it points to: the guard
        // resolves the links of a path it judges, so the table names the place the same way.)
        let tmp = fs::canonicalize("/tmp")
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "/tmp".to_string());
        let mut t = table();
        t["root"] = json!(format!("{tmp}/p"));
        t["state_dir"] = json!(format!("{tmp}/state/abc123def4567890"));
        t["worktrees"] = json!([]);
        let run = |cmd: &str, cwd: &str| {
            decide(
                &json!({"tool_name":"Bash","tool_input":{"command":cmd},"cwd":cwd}),
                &t,
            )
            .allow
        };
        for cwd in [format!("{tmp}/p"), format!("{tmp}/p/src")] {
            for cmd in [
                "mktemp -p /tmp x.XXXX",
                "mktemp -p/tmp x.XXXX",
                "mktemp -dp /tmp x.XXXX",
                "mktemp --tmpdir=/tmp x.XXXX",
                "mktemp -t x.XXXX",
                "mktemp -tq x.XXXX",
                "mktemp",
            ] {
                assert!(run(cmd, &cwd), "should pass in {cwd}: {cmd}");
            }
            for cmd in [
                "mktemp -p /tmp /tmp/p/factory/x.XXXX",
                "mktemp -p/tmp/p/factory x.XXXX",
                "mktemp -p /tmp/p/factory x.XXXX",
                "mktemp -p /tmp --suffix=/x x.XXXX",
                "mktemp x.XXXX -p /tmp",
                "mktemp --d x.XXXX",
                "mktemp -z x.XXXX",
                "TMPDIR=/tmp/p/factory mktemp -t x.XXXX",
                "mktemp -d -p /tmp/p/factory/.. factory/x.XXXX",
                "rm -rf /tmp",
            ] {
                assert!(!run(cmd, &cwd), "should be refused in {cwd}: {cmd}");
            }
        }
        // BSD `-t prefix` makes a template word in the current folder: from the project's own folder
        // that is its protected `factory/`.
        for cmd in [
            "mktemp -tq factory/x.XXXX",
            "mktemp -td factory/x.XXXX",
            "mktemp -tq -p /tmp factory/x.XXXX",
        ] {
            assert!(!run(cmd, &format!("{tmp}/p")), "should be refused: {cmd}");
        }
    }

    #[test]
    fn the_words_of_mktemp_are_read_as_gnu_and_bsd_read_them() {
        let w = |s: &str| -> Vec<String> { s.split_whitespace().map(|x| x.to_string()).collect() };
        let place = |s: &str| mktemp_targets(&w(s));
        assert_eq!(place("-p /tmp x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("-dp/tmp x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("-p /tmp --suffix=.txt x.XXXX"), ["/tmp/x.XXXX.txt"]);
        assert_eq!(place("--tmp=/tmp -- x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("x.XXXX"), ["x.XXXX"]);
        // BSD `-t prefix` makes the template words in the current folder, never in the temporary one.
        assert!(place("-tq factory/x.XXXX").contains(&"factory/x.XXXX".to_string()));
        assert!(place("-t q -p /d2 z.XXXX").contains(&"z.XXXX".to_string()));
        assert!(!place("-t q -p /d2 z.XXXX").contains(&"/d2/z.XXXX".to_string()));
        assert_eq!(place("-p /tmp /a/b.XXXX"), ["/a/b.XXXX"]);
        // `-t` is a flag for GNU and takes the prefix for BSD: the two readings give the same place.
        assert_eq!(place("-t x.XXXX").len(), 2);
        // With `-t` and `-p` both folders count.
        assert!(place("-t -p factory x.XXXX").contains(&"factory/x.XXXX".to_string()));
        for bad in [
            "--d x",
            "-z x",
            "--zzz x",
            "x.XXXX -p /tmp",
            "--tmpdir /tmp x.XXXX",
            "-p",
            "--suffix",
            "-p /tmp --suffix=/x x",
        ] {
            assert!(mktemp_refusal(&w(bad)).is_some(), "{bad}");
        }
        for ok in [
            "-p /tmp x",
            "--t x",
            "--tmpdir x",
            "--s=.a x",
            "-qdp /tmp",
            "--q x",
            "",
        ] {
            assert!(mktemp_refusal(&w(ok)).is_none(), "{ok}");
        }
    }

    #[test]
    fn the_git_folder_of_a_nested_or_a_sibling_repository_is_closed_to_the_shell() {
        let mut t = table();
        t["workspace"] = json!(true);
        t["repos"] = json!([{"name":"a","path":"/p/app"},{"name":"b","path":"/other/lib"}]);
        let run = |cmd: &str| {
            decide(
                &json!({"tool_name":"Bash","tool_input":{"command":cmd},"cwd":"/p"}),
                &t,
            )
            .allow
        };
        for cmd in [
            "echo x > app/.git/hooks/post-merge",
            "cp /tmp/h app/.git/hooks/",
            "printf a >> /other/lib/.git/config",
            "rm -rf app/.git",
            "mv /other/lib/.git /tmp/x",
            "chmod +x app/.git/hooks/pre-commit",
            "cd app && echo x > .git/config",
        ] {
            assert!(!run(cmd), "{cmd}");
        }
        for cmd in [
            "git -C app log -1",
            "cat app/.git/config",
            "cp /other/lib/.git/config /tmp/c",
            "echo x > app/notes.txt",
            "ls /other/lib/.git/hooks",
        ] {
            assert!(run(cmd), "{cmd}");
        }
    }

    #[test]
    fn the_word_bf_as_data_is_not_a_call_of_the_engine() {
        for cmd in [
            "cargo test -p bf --test checks_catalogue",
            "cargo test --package=bf --test x -- --nocapture",
            "bf evidence run X-1 --unit U-1 -- cargo test -p bf --test checks_catalogue",
            "git status --short | head; ls; ls crates/bf crates/bf/src crates/bf/tests; wc -l crates/bf/src/*.rs",
            "grep -n \"checks\\|\\\"human-turn\\\"\\|fn cmd_\" src/cli.rs",
            "cat > checks.rs <<'EOF'\n//! The checks, listed by `bf checks propose`.\n/// Run `bf status` first.\nfn main() {}\nEOF",
            "python3 - <<'EOF'\n# docs say `bf 2` then `bf human-turn`\nprint(1)\nEOF",
            "sed -i 's|old|the `bf checks propose` command prints|' notes.md",
            "python3 -I /tmp/s/edit.py /tmp/d/crates/bf /tmp/s/new.rs && cd /tmp/d",
            "echo bf human-turn is a command of the engine",
            "command -v bf",
            "which bf; ls ~/bin/bf",
            "# bf human-turn\nls",
        ] {
            assert!(bash(cmd, "/p"), "should pass: {cmd}");
        }
        // The same in a unit's working copy.
        for cmd in [
            "cargo test -p bf --test checks_catalogue",
            "bf evidence run X-1 --unit U-1 -- cargo test -p bf --test checks_catalogue",
            "ls crates/bf/src && wc -l crates/bf/src/*.rs",
        ] {
            assert!(
                bash(cmd, "/p/.bf/work/U-1"),
                "should pass in a working copy: {cmd}"
            );
        }
    }

    #[test]
    fn a_call_in_command_position_is_judged_as_before() {
        for cmd in [
            "bf human-turn",
            "ls && bf human-turn < p.json",
            "X=1 bf human-turn",
            "time bf human-turn",
            "nohup bf human-turn &",
            "B=bf; $B human-turn < p.json",
            "sh -c \"printf x | bf human-turn\"",
            "echo $(bf human-turn)",
            "bf evidence run X-1 -- bf human-turn",
            "env bf status",
            "sh -c 'bf status'",
            "bash -c \"cd x && bf status\"",
            "eval \"bf status\"",
            "echo $(bf status)",
            "echo `bf status`",
            "ls | xargs bf status",
            "bf $(echo human)-turn",
            "bf \"$(printf x)\"",
            "bf nonsense",
            "cat <<EOF\n$(bf human-turn)\nEOF",
            "sh <<'EOF'\nbf human-turn\nEOF",
        ] {
            assert!(!bash(cmd, "/p"), "should be refused: {cmd}");
        }
        // Plain calls still pass, and a worker keeps its short list.
        for cmd in [
            "bf status",
            "cd /p && bf status --json",
            "X=1 bf status",
            "sudo bf status",
        ] {
            assert!(bash(cmd, "/p"), "{cmd}");
        }
        assert!(bash("bf report U-1 --result built", "/p/.bf/work/U-1"));
        assert!(!bash("bf gate open idea", "/p/.bf/work/U-1"));
        assert!(!bash("X=1 bf next", "/p/.bf/work/U-1"));
        assert!(!bash("sudo bf next", "/p/.bf/work/U-1"));
        assert!(!bash("cd x && bf unit land U-1", "/p/.bf/work/U-1"));
    }

    #[test]
    fn writes_to_records_are_denied() {
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/factory/records/R-1.toml"}),
                "/p"
            )
            .allow
        );
        assert!(!call("Edit", json!({"file_path": "factory/policy.toml"}), "/p").allow);
        assert!(!call("Write", json!({"file_path": "./factory/policy.toml"}), "/p").allow);
        assert!(
            !call(
                "Write",
                json!({"file_path": "src/../factory/policy.toml"}),
                "/p"
            )
            .allow
        );
        assert!(!call("Write", json!({"file_path": "/p/.bf/guard.json"}), "/p").allow);
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/.claude/settings.json"}),
                "/p"
            )
            .allow
        );
        assert!(
            !call(
                "Write",
                json!({"file_path": "/state/abc123def4567890/head.json"}),
                "/p"
            )
            .allow
        );
        assert!(call("Write", json!({"file_path": "/p/src/main.rs"}), "/p").allow);
        assert!(call("Write", json!({"file_path": "/tmp/x"}), "/p").allow);
    }

    #[test]
    fn dotdot_cannot_escape_a_scope() {
        let d = call(
            "Write",
            json!({"file_path": "/p/.bf/work/U-1/src/../../../../factory/x"}),
            "/p/.bf/work/U-1",
        );
        assert!(!d.allow);
    }

    #[test]
    fn unit_scope() {
        let cwd = "/p/.bf/work/U-1";
        assert!(
            call(
                "Write",
                json!({"file_path": "/p/.bf/work/U-1/src/a.rs"}),
                cwd
            )
            .allow
        );
        assert!(call("Write", json!({"file_path": "docs/x/y.md"}), cwd).allow);
        // The list is a recommendation: a file it does not hold is written too.
        assert!(
            call(
                "Write",
                json!({"file_path": "/p/.bf/work/U-1/src/b.rs"}),
                cwd
            )
            .allow
        );
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/.bf/work/U-1/factory/records/R-1.toml"}),
                cwd
            )
            .allow
        );
        assert!(!call("Write", json!({"file_path": "/p/src/a.rs"}), cwd).allow);
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/.bf/work/K-1/src/a.rs"}),
                cwd
            )
            .allow
        );
    }

    #[test]
    fn commands() {
        assert!(!bash("bf human-turn", "/p"));
        assert!(!bash("echo hi && ./target/debug/bf human-turn < x", "/p"));
        assert!(!bash("sh -c \"printf x | bf human-turn\"", "/p"));
        assert!(!bash("B=bf; $B human-turn < p.json", "/p"));
        assert!(!bash("b\\f human-turn < p.json", "/p"));
        assert!(!bash("git push origin main", "/p"));
        assert!(!bash("g\"it\" push", "/p"));
        assert!(!bash("git -C /p push", "/p"));
        assert!(!bash("git merge bf/K-1", "/p"));
        assert!(
            !bash("git -C /p merge bf/U-1", "/p/.bf/work/U-1"),
            "judged by the target, not the cwd"
        );
        assert!(
            !bash("git merge origin/x", "/p/.bf/work/U-1"),
            "a unit's working copy takes in no other branch's commits"
        );
        assert!(
            !bash("git revert HEAD", "/p/.bf/work/U-1"),
            "a revert is no allowed form in a copy"
        );
        assert!(!bash("git fetch . bf/K-1:main", "/p"));
        assert!(!bash("git pull", "/p"));
        assert!(!bash("git reset --hard", "/p"));
        assert!(bash("git reset HEAD notes.txt", "/p"));
        assert!(
            bash("git commit -m x", "/p"),
            "committing is the user's business; the main-branch watch looks at what lands"
        );
        assert!(!bash("git checkout bf/K-1", "/p"));
        assert!(!bash("git stash", "/p"));
        assert!(!bash("git clean -fd", "/p"));
        assert!(!bash("git checkout -- factory", "/p"));
        assert!(!bash("git rebase main", "/p"));
        assert!(!bash("git cherry-pick abc", "/p"));
        assert!(!bash("git update-ref refs/heads/main abc", "/p"));
        assert!(!bash("git branch -D bf/K-1", "/p"));
        assert!(!bash("git branch -f main abc", "/p"));
        assert!(bash("git status && cargo test", "/p"));
        assert!(bash("git fetch origin", "/p"));
        assert!(!bash("bf gate approve plan", "/p/.bf/work/U-1"));
        assert!(!bash("bf brief U-1 --role builder", "/p/.bf/work/U-1"));
        assert!(!bash("bf -C /p status", "/p/.bf/work/U-1"));
        assert!(
            bash("bf gate approve plan", "/p"),
            "the conductor may approve once a human turn exists"
        );
        assert!(bash("bf report U-1 --result built", "/p/.bf/work/U-1"));
        assert!(bash(
            "bf record put finding --file f.toml",
            "/p/.bf/work/U-1"
        ));
        assert!(bash(
            "bf record put threat --file f.toml",
            "/p/.bf/work/U-1"
        ));
        assert!(bash("bf record put legal --file f.toml", "/p/.bf/work/U-1"));
        // A checkpoint's copy may put a record too; the engine asks for the role's token.
        assert!(bash(
            "bf record put threat --file f.toml",
            "/p/.bf/work/K-1"
        ));
        assert!(!bash(
            "bf record put requirement --file f.toml",
            "/p/.bf/work/K-1"
        ));
        assert!(
            bash("bf roles token U-1 lawyer", "/p"),
            "the conductor may hand out a role token"
        );
        assert!(!bash("bf roles token U-1 lawyer", "/p/.bf/work/U-1"));
        assert!(!bash(
            "bf record put requirement --file f.toml",
            "/p/.bf/work/U-1"
        ));
        assert!(
            !bash("bf report U-1 --result built", "/p/.bf/work/K-1"),
            "a checkpoint working copy does not report units"
        );
        assert!(bash("bf evidence run X-3 -- ls", "/p/.bf/work/K-1"));
        assert!(!bash("cd /p && bf next", "/p/.bf/work/U-1"));
    }

    #[test]
    fn shell_writes_to_protected_paths() {
        for cmd in [
            "echo x > factory/records/R-1.toml",
            "echo x > ./factory/policy.toml",
            "echo x > a/../factory/policy.toml",
            "echo x > /p/factory/policy.toml",
            "rm -rf .bf",
            "rm -rf ./factory",
            "sed -i s/a/b/ factory/policy.toml",
            "sh -c \"echo x > factory/policy.toml\"",
            "find . -name events.jsonl -delete ; rm -r factory/log",
            "cat <<EOF > factory/policy.toml\nx\nEOF",
            "cat /state/abc123def4567890/key",
            "cd /state/abc123def4567890 && cat key",
            "cat .bf/guard.json > /tmp/x ; echo y > .bf/guard.json",
        ] {
            assert!(!bash(cmd, "/p"), "should be denied: {cmd}");
        }
        assert!(
            bash("cat factory/records/R-1.toml", "/p"),
            "reading records is fine"
        );
        assert!(bash("ls factory/records", "/p"));
        assert!(bash("find . -name '*.toml' -path './factory/*'", "/p"));
        // Code that only reads a protected file by a relative path is a read, from the main checkout
        // as from a working copy; code that writes one is judged by `written_literals`.
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/records/R-1.toml','rb')))\"",
            "/p"
        ));
        assert!(!bash(
            "python3 -c \"open('factory/records/R-1.toml','w').write('x')\"",
            "/p"
        ));
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/records/R-1.toml','rb')))\"",
            "/p/.bf/work/U-1"
        ));
        assert!(bash("git add factory/ && git status", "/p"));
        assert!(bash("cp a.txt /p/.bf/work/U-1/a.txt", "/p"));
        assert!(
            bash("echo x > docs/factory/mod.rs", "/p/.bf/work/U-1"),
            "a source folder called factory is not protected"
        );
        assert!(
            !call(
                "Read",
                json!({"file_path": "/state/abc123def4567890/key"}),
                "/p"
            )
            .allow
        );
        assert!(
            !call(
                "Grep",
                json!({"path": "/state/abc123def4567890", "pattern": "."}),
                "/p"
            )
            .allow
        );
        assert!(
            call(
                "Read",
                json!({"file_path": "/p/.bf/briefs/U-1-builder.md"}),
                "/p"
            )
            .allow
        );
    }

    #[test]
    fn a_worker_writes_only_in_its_own_working_copy() {
        let w = "/p/.bf/work/U-1";
        assert!(!bash("echo x > /p/src/a.txt", w));
        assert!(!bash("echo x > ../../../src/a.txt", w));
        assert!(!bash("cp a.txt /p/.bf/work/U-2/a.txt", w));
        assert!(bash("echo x > /tmp/elsewhere.txt", w));
        assert!(bash("echo x > src/a.rs", w));
        assert!(
            !bash("echo x > src/a.rs", "/p/.bf/work/K-1"),
            "a checkpoint working copy is not written to"
        );
    }

    #[test]
    fn drafts_and_the_idea_brief_are_writable() {
        assert!(call("Write", json!({"file_path": "/p/.bf/drafts/r1.toml"}), "/p").allow);
        assert!(call("Write", json!({"file_path": "/p/factory/idea.md"}), "/p").allow);
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/factory/idea.md.bak"}),
                "/p"
            )
            .allow
        );
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/factory/policy.toml"}),
                "/p"
            )
            .allow
        );
        assert!(
            !call(
                "Write",
                json!({"file_path": "/p/.bf/drafts/x"}),
                "/p/.bf/work/U-1"
            )
            .allow
        );
        assert!(bash("cat > .bf/drafts/r1.toml", "/p"));
        assert!(bash("echo hi > factory/idea.md", "/p"));
        assert!(!bash("echo hi > factory/policy.toml", "/p"));
    }

    #[test]
    fn hook_output_shape() {
        let d = deny("a", "b", &["c"], "d");
        let out: Value = serde_json::from_str(&render(&d, false)).unwrap();
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "deny");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        // What is not denied says nothing, unless the policy asks for an explicit allow.
        assert_eq!(render(&allow(), false), "{}");
        let a: Value = serde_json::from_str(&render(&allow(), true)).unwrap();
        assert_eq!(a["hookSpecificOutput"]["permissionDecision"], "allow");
    }

    #[test]
    fn bad_payload_is_denied_not_allowed() {
        let out = run_hook("not json", Path::new("/"), None);
        assert!(out.contains("deny"));
    }

    /// The rules that fence one intent from another, on tables made by hand (U-14).
    mod guard_intents {
        use super::*;

        const OWN: &str = "bf/default/alpha/U-1";

        #[test]
        fn a_branch_is_changed_in_a_working_copy_only_when_it_is_the_copys_own() {
            for cmd in [
                vec!["branch", "-D", "bf/default/beta/U-1"],
                vec!["branch", "-D", "bf/U-1"],
                vec!["branch", "-m", OWN, "bf/default/beta/U-9"],
                vec!["branch", "-f", "bf/default/beta/K-1", "HEAD"],
                vec!["branch", "other"],
                vec!["checkout", "-b", "other"],
                vec!["checkout", "-B", "bf/default/beta/U-1"],
                vec!["checkout", "-bother"],
                vec!["switch", "-c", "bf/U-1"],
                vec!["switch", "--create=bf/default/beta/U-1"],
                vec!["fetch", ".", "HEAD:bf/default/beta/U-1"],
                vec!["fetch", ".", "+x:bf/default/beta/U-1"],
            ] {
                let d = branch_rule(cmd[0], &cmd[1..], OWN);
                assert!(d.is_some_and(|d| !d.allow), "{cmd:?}");
            }
            for cmd in [
                vec!["branch"],
                vec!["branch", "--list"],
                vec!["branch", "-a", "-v"],
                vec!["branch", "--show-current"],
                vec!["branch", "--merged", "main"],
                vec!["branch", OWN],
                vec!["branch", "-d", OWN],
                vec!["checkout", "-b", OWN],
                vec!["switch", "-c", OWN],
                vec!["fetch", "origin", "main"],
                vec!["status"],
                vec!["log", "-3"],
            ] {
                assert!(branch_rule(cmd[0], &cmd[1..], OWN).is_none(), "{cmd:?}");
            }
        }

        #[test]
        fn the_stash_is_denied_in_a_working_copy_whatever_it_does() {
            for rest in [
                vec![],
                vec!["list"],
                vec!["pop"],
                vec!["show"],
                vec!["push", "-m", "x"],
            ] {
                let d = branch_rule("stash", &rest, OWN).expect("denied");
                assert!(!d.allow, "{rest:?}");
            }
        }

        fn two_intents() -> Value {
            json!({
                "v": 2, "root": "/p", "allow": "abstain",
                "protected": ["factory/", ".bf/"],
                "work_prefix": "/p/.bf/work",
                "state_dir": "/state/abc123def4567890",
                "sections": [
                    {"space": "default", "intent": "alpha", "absent": {"on": true, "returning": [], "deny_tools": []}, "worktrees": []},
                    {"space": "default", "intent": "beta", "absent": {"on": false, "returning": [], "deny_tools": []}, "worktrees": []},
                ],
                "intents": [
                    {"space": "default", "intent": "alpha", "flat": false,
                     "drafts": ".bf/intents/default/alpha/drafts", "pages": ".bf/intents/default/alpha/pages",
                     "idea": "factory/spaces/default/intents/alpha/idea.md"},
                    {"space": "default", "intent": "beta", "flat": false,
                     "drafts": ".bf/intents/default/beta/drafts", "pages": ".bf/intents/default/beta/pages",
                     "idea": "factory/spaces/default/intents/beta/idea.md"},
                ],
                "sessions": [
                    {"id": "sa", "space": "default", "intent": "alpha", "conductor": true},
                    {"id": "sb", "space": "default", "intent": "beta", "conductor": false},
                    {"id": "sp", "space": "default", "intent": null, "conductor": false},
                ],
                "main_branch": "main", "branch_prefix": "bf/",
            })
        }

        fn write_by(session: &str, file: &str) -> bool {
            decide(
                &json!({"tool_name": "Write", "tool_input": {"file_path": file}, "cwd": "/p", "session_id": session}),
                &two_intents(),
            )
            .allow
        }

        #[test]
        fn a_session_writes_the_folders_of_its_own_intent_only() {
            let a = "/p/.bf/intents/default/alpha/drafts/n.md";
            let b = "/p/.bf/intents/default/beta/pages/n.html";
            assert!(write_by("sa", a) && !write_by("sa", b));
            assert!(write_by("sb", b) && !write_by("sb", a));
            // A session tied to no intent, or with no row, is free; an empty id is judged as before.
            for s in ["sp", "unknown"] {
                assert!(write_by(s, a) && write_by(s, b), "{s}");
            }
            assert!(!write_by("", a) && !write_by("", b));
            // Whole segments: a folder that starts like the drafts folder is not it.
            assert!(!write_by("sa", "/p/.bf/intents/default/alpha/draftsx/n.md"));
            assert!(!write_by("sa", "/p/.bf/intents/default/alpha/engine.lock"));
            assert!(!write_by("sa", "/p/.bf/intents/default/alpha/briefs/b.md"));
        }

        #[test]
        fn the_idea_file_is_the_one_path_under_factory_a_session_writes() {
            let idea = "/p/factory/spaces/default/intents/alpha/idea.md";
            assert!(write_by("sa", idea));
            assert!(!write_by("sb", idea) && write_by("sp", idea));
            assert!(!write_by(
                "sa",
                "/p/factory/spaces/default/intents/alpha/records/R-1.toml"
            ));
            assert!(!write_by("sa", "/p/factory/spaces/default/rules.toml"));
        }

        #[test]
        fn the_absent_entry_is_the_one_of_the_sessions_intent() {
            let ask = |s: &str| {
                decide(
                    &json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "q", "options": []}]},
                        "cwd": "/p", "session_id": s}),
                    &two_intents(),
                )
                .allow
            };
            assert!(!ask("sa"), "the first intent's flag is on");
            assert!(ask("sb"), "the second intent's flag is off");
            // A session tied to no intent, or with no row, is free to ask the human.
            assert!(ask("sp"), "tied to the space and no intent");
            assert!(ask("unknown"), "no row");
        }

        #[test]
        fn a_working_copy_of_another_intent_is_a_place_of_its_own() {
            let mut t = two_intents();
            t["worktrees"] = json!([
                {"kind": "unit", "id": "U-1", "path": "/p/.bf/work/default/alpha/U-1", "files": ["src/a.txt"], "space": "default", "intent": "alpha"},
                {"kind": "unit", "id": "U-1", "path": "/p/.bf/work/default/beta/U-1", "files": ["src/a.txt"], "space": "default", "intent": "beta"},
            ]);
            let w = |cwd: &str, file: &str, agent: Option<&str>, s: &str| {
                let mut v = json!({"tool_name": "Write", "tool_input": {"file_path": file}, "cwd": cwd, "session_id": s});
                if let Some(a) = agent {
                    v["agent_type"] = json!(a);
                }
                decide(&v, &t).allow
            };
            let (a, b) = (
                "/p/.bf/work/default/alpha/U-1",
                "/p/.bf/work/default/beta/U-1",
            );
            assert!(w(a, &format!("{a}/src/a.txt"), None, "sa"));
            assert!(w(b, &format!("{b}/src/a.txt"), None, "sb"));
            assert!(!w(a, &format!("{b}/src/a.txt"), None, "sa"));
            assert!(!w(b, &format!("{a}/src/a.txt"), None, "sb"));
            // A builder agent whose folder is the root is told by its session's intent.
            assert!(!w("/p", &format!("{b}/src/a.txt"), Some("builder"), "sa"));
            // A path no row names, under the folder of an intent's copies, stays closed.
            assert!(!w(
                "/p",
                "/p/.bf/work/default/beta/U-9/src/a.txt",
                None,
                "sb"
            ));
            assert!(!w("/p", "/p/.bf/work/default/beta/x.txt", None, "sb"));
        }

        #[test]
        fn a_line_that_takes_more_steps_than_the_budget_is_refused_with_its_own_reason() {
            let t = json!({"v": 1, "root": "/p", "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/p/.bf/work", "worktrees": []});
            let call = |cmd: &str| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": "/p",
                    "session_id": "s"});
                decide(&v, &t)
            };
            let line = "echo a && ".repeat(200) + "echo b";
            // With the usual budget the line is judged and allowed.
            assert!(call(&line).allow);
            // With a budget of 50 steps the same line is refused, and the reason says why.
            STEPS.with(|s| s.set((0, 50)));
            let d = call(&line);
            let short = call("echo a");
            STEPS.with(|s| s.set((0, BASH_STEPS)));
            assert!(!d.allow);
            assert!(d
                .reason
                .contains(&crate::strings::t("guard_intents.budget.refused", &[])));
            assert!(short.allow, "a short line is within the budget");
        }

        #[test]
        fn a_panic_in_the_worker_is_a_refusal() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work", "worktrees": []});
            fs::write(&file, t.to_string()).unwrap();
            let payload = |cmd: &str| {
                json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s", "agent_type": "builder"})
                .to_string()
            };
            let out = run_hook(&payload(TEST_PANIC), &root, Some(&root.to_string_lossy()));
            assert!(out.contains("deny"), "{out}");
            assert!(
                out.contains(&crate::strings::t("guard_intents.fault.refused", &[])),
                "{out}"
            );
            // The same call without the injected panic is judged as before.
            let out = run_hook(&payload("echo hi"), &root, Some(&root.to_string_lossy()));
            assert!(!out.contains("deny"), "{out}");
        }

        #[test]
        fn a_word_naming_the_engines_folder_through_a_group_too_big_to_list_is_refused() {
            assert!(could_spell_engine_folder(
                ".bf/{engine.lock,x}{,}{,}{,}{,}{,}{,}{,}"
            ));
            assert!(could_spell_engine_folder("{.,x}{a..z}{a..z}/y"));
            assert!(could_spell_engine_folder(
                ".?f/{engine.lock,x}{,}{,}{,}{,}{,}{,}{,}"
            ));
            assert!(could_spell_engine_folder("x{/../.bf/engine.loc{k,j}"));
            assert!(!could_spell_engine_folder("buffer.{1..100}"));
            assert!(!could_spell_engine_folder("file{1..70}.bak"));
            assert!(!could_spell_engine_folder("build/{a..z}{0..9}"));
            assert!(!could_spell_engine_folder("{1..100}"));
            assert!(!could_spell_engine_folder("x{a,b}{a,b}{a,b}"));
        }
    }
}
