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
pub mod caller;
mod light;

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
pub(crate) fn normalize(path: &str) -> String {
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

/// What follows the account's own name in `~NAME` and `~NAME/x`. The account database is asked only for such a word.
fn below_the_named_home(p: &str) -> Option<&str> {
    let named = p.strip_prefix('~')?;
    if !named.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let (name, rest) = named.split_once('/').unwrap_or((named, ""));
    (crate::session::home::account_name()? == name).then_some(rest)
}

fn expand_home(p: &str) -> String {
    let rest = if p == "~" || p == "$HOME" {
        Some("")
    } else {
        p.strip_prefix("~/")
            .or_else(|| p.strip_prefix("$HOME/"))
            .or_else(|| below_the_named_home(p))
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
pub(crate) fn absolutize(p: &str, cwd: &str) -> String {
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
                let is_link = crate::missing::symlink_metadata(&cur)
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
pub(crate) fn resolve(p: &str, cwd: &str) -> String {
    let lex = follow_links(&absolutize(p, cwd));
    let mut base = lex.clone();
    let mut rest: Vec<String> = Vec::new();
    loop {
        if let Ok(c) = crate::missing::canonicalize(&base) {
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

/// The engine's work folders: the main checkout's, then each worktree's `.bf/work` (the table's
/// `work_prefixes`).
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

thread_local! {
    /// The session id of the payload judged now, empty when the payload has none.
    static SESSION: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The linked checkouts of the workspace, with the root of the table they were read for: git's list of
    /// worktrees is read once for a root.
    static COPIES: std::cell::RefCell<Option<(String, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The copies of the table's workspace that linked git worktrees hold (the layout reads git's list of
/// worktrees). The engine never reads a copy, but its log is merged into the one the engine reads, so the
/// same places are closed there.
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

/// The linked checkout that `abs` is a closed place of, and the place in it.
fn closed_in_copy(table: &Value, abs: &str) -> Option<(String, String)> {
    let (copy, rel) = worktree_copies(table)
        .into_iter()
        .find_map(|c| under(abs, &c).map(|r| (c, r)))?;
    (light::closed_rel(rel) || lookalike_of_closed(rel)).then(|| (copy, rel.to_string()))
}

/// The refusal of a write into a closed place of a linked checkout: it names the main checkout's file.
fn copy_denial(table: &Value, abs: &str, raw: &str) -> Option<Decision> {
    let (copy, rel) = closed_in_copy(table, abs)?;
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

/// The key of the table's project, whose state folder is `sd`: from the one function that gives it.
fn table_key(table: &Value, sd: &str) -> Option<String> {
    let key = crate::key::read(Path::new(sd), Path::new(table["root"].as_str()?))?;
    let file = crate::key::file(Path::new(sd));
    if file.is_file() {
        note_opened(&file);
    }
    Some(key)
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

/// A text file read by the hook. In the test build every file that was opened is noted, so a test can
/// count them (T-2).
pub fn read_counted(path: &Path) -> std::io::Result<String> {
    let r = crate::missing::read_to_string(path);
    if r.is_ok() {
        note_opened(path);
    }
    r
}

#[cfg(feature = "test_seam")]
pub(crate) fn note_opened(path: &Path) {
    if let Ok(mut o) = OPENED.lock() {
        o.push(path.to_path_buf());
    }
}

#[cfg(not(feature = "test_seam"))]
pub(crate) fn note_opened(_: &Path) {}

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

/// The places of the words of a command that are text and name no file: a commit message, and what a search looks for.
fn text_words(words: &[String]) -> Vec<usize> {
    let mut out = commit_message_words(words);
    out.extend(light::sought_word(words));
    out
}

/// The refusal of a word that names the state folder or a lock, however its braces and globs spell it.
fn word_path_denial(table: &Value, w: &str, dir_str: &str) -> Option<Decision> {
    tokens(w)
        .iter()
        .any(|t| (t.contains('/') || t == "~") && in_state_or_base(table, &resolve(t, dir_str)))
        .then(state_denial)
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

// ---------------------------------------------------------------- the work budget of one shell call

/// The longest the judging of one call may take by the clock. It is no measure of the line: a loaded
/// machine spends it on a short line too. How tangled a line is, the limits below say. The clock is here
/// only because the hook's own limit is 5 s and a call that runs past it is let through, so the guard
/// answers (with a refusal) as late as it safely can and no sooner.
const ANSWER_BY: std::time::Duration = std::time::Duration::from_millis(3800);
/// The steps (one for each command, word or variable value looked at) one call may take.
const BASH_STEPS: u64 = 20_000_000;
/// The substitutions one line may hold. Reading a line costs the square of their number and takes no
/// step, so the steps do not stop a line made of them: this does.
const BASH_SUBSTITUTIONS: usize = 2_000;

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
    STEPS.with(|s| s.get().0 > s.get().1) || crate::shellparse::over_the_limit()
}

fn budget_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.budget.refused", &[]),
        &crate::strings::t("guard_intents.budget.because", &[]),
        &[&crate::strings::t("guard_intents.budget.step", &[])],
        &crate::strings::t("guard_intents.budget.worked", &[]),
    )
}

/// The refusal of a call that got no answer by the last safe moment. It says nothing about the line: a
/// loaded machine does this to a short one.
fn late_denial() -> Decision {
    deny(
        &crate::strings::t("guard_intents.late.refused", &[]),
        &crate::strings::t("guard_intents.late.because", &[]),
        &[&crate::strings::t("guard_intents.late.step", &[])],
        &crate::strings::t("guard_intents.late.worked", &[]),
    )
}

/// Judge a shell command line with the step budget of the call: a line that spends it is refused.
/// (The last moment to answer is held by `run_hook` for the whole call.)
fn check_bash_budgeted(table: &Value, cwd: &str, cmd: &str) -> Decision {
    STEPS.with(|s| s.set((0, s.get().1)));
    crate::shellparse::limit_substitutions(Some(BASH_SUBSTITUTIONS));
    let d = check_bash(table, cwd, cmd);
    let spent = budget_spent();
    crate::shellparse::limit_substitutions(None);
    if spent {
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

fn engine_file_denial(rel: &str) -> Decision {
    deny(
        &strings::t("sweep_core.guard.check_write.7", &[("rel", rel)]),
        &strings::t("sweep_core.guard.check_write.11", &[]),
        &[
            &strings::t("sweep_core.guard.check_write.12", &[]),
            &strings::t("sweep_core.guard.check_write.13", &[]),
        ],
        &strings::t("sweep_core.guard.check_write.14", &[]),
    )
}

/// A name that is a closed place of the engine once its look-alike letters are read as the ASCII ones a
/// volume that folds case takes them for.
fn lookalike_of_closed(rel: &str) -> bool {
    has_lookalike(rel) && {
        let plain: String = rel
            .chars()
            .flat_map(|c| {
                let low: Vec<char> = c.to_lowercase().collect();
                let up: Vec<char> = c.to_uppercase().collect();
                match (c.is_ascii(), low.iter().any(|x| x.is_ascii())) {
                    (true, _) => vec![c],
                    (false, true) => low,
                    _ if up.iter().any(|x| x.is_ascii()) => up,
                    _ => vec![c],
                }
            })
            .collect();
        light::closed_rel(&plain)
    }
}

fn check_write(table: &Value, cwd: &str, raw: &str) -> Decision {
    // The harness's own folders: by the text as written and with `.` and `..` taken out; then by where
    // the path leads (the real path, read from the path as written). A place of the transcript folder a
    // write may land on (a project's memory folder) is judged by where it leads.
    let abs = resolve(raw, cwd);
    if harness_text(raw) && !transcript_write_ok(table, &abs) {
        return harness_denial();
    }
    if in_state(table, &abs) || in_state_or_base(table, &abs) {
        return state_denial();
    }
    if in_transcripts(table, &abs) {
        return transcript_denial();
    }
    if let Some(d) = copy_denial(table, &abs, raw) {
        return d;
    }
    let root = table["root"].as_str().unwrap_or("");
    // A code repository that lies outside the workspace: nobody writes git's hooks or config there,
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
        return allow();
    }
    let Some(rel) = under(&abs, root) else {
        return allow();
    };
    if light::closed_rel(rel) || lookalike_of_closed(rel) {
        engine_file_denial(rel)
    } else {
        allow()
    }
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

pub(crate) fn git_sub(w: &[String]) -> Option<(usize, &str)> {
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
        if light::closed_rel(rel) {
            return true;
        }
    }
    closed_in_copy(table, abs).is_some()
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
        let speaks = light::HARNESS_WORDS.iter().any(|s| l.contains(s));
        if !(speaks && l.to_ascii_lowercase().contains("bf")) {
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
        || w.starts_with("BF_STATE_HOME=")
    {
        return true;
    }
    let sd = state_dir(table);
    let pid = table["state_id"].as_str().unwrap_or("");
    !sd.is_empty()
        && (w.contains(sd)
            || (pid.len() >= 8 && w.contains(pid))
            || state_base(table)
                .map(|b| b.len() > 8 && w.contains(b))
                .unwrap_or(false))
}

fn is_home_form(t: &str) -> bool {
    t == "~"
        || t.starts_with("~/")
        || t == "$HOME"
        || t.starts_with("$HOME/")
        || below_the_named_home(t).is_some()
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
                if let Some((_, 't', folder)) = light::attached(a, &['t', 'S', 'm', 'o', 'g']) {
                    // `cp -rt/tmp/x dir`.
                    tdir = Some(folder.to_string());
                } else if a.ends_with('t') {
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
        // The patch file is read. The folder is one that `patch` changes files in, and the patch names them.
        "patch" => &["-i", "--input", "-p", "--strip", "-F", "--fuzz"],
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

/// One reading of the words of `mktemp`: the paths it makes (the folder joined with the template), none
/// where a word cannot be read. GNU reads `-t` as a flag; BSD reads it with a value, the prefix of a name.
fn mktemp_reading(args: &[String], bsd_t: bool) -> Vec<String> {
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
            return Vec::new();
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
                (None, []) => return Vec::new(),
                _ => return Vec::new(),
            };
            match one {
                "--suffix" => {
                    let v = match val {
                        Some(v) => v.to_string(),
                        None => {
                            i += 1;
                            match args.get(i - 1) {
                                Some(v) => v.clone(),
                                None => return Vec::new(),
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
                        return Vec::new();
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
                            None => return Vec::new(),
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
                _ => return Vec::new(),
            }
        }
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
    out
}

/// The new files `mktemp` makes in either reading (GNU and BSD), each judged by where it lands, never the folder it
/// makes them in.
fn mktemp_targets(args: &[String]) -> Vec<String> {
    let mut out = mktemp_reading(args, false);
    for t in mktemp_reading(args, true) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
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
        out.extend(light::download_targets(prog, args));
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
        "7z" | "7za" => {
            let plain = args.iter().filter(|a| !is_flag(a));
            matches!(args.first().map(String::as_str), Some("x" | "e")) && plain.count() <= 2
        }
        _ => false,
    }
}

/// The folder an unpack names for itself (`-C`, `-d`); `None` when it unpacks where it stands.
fn unpack_dir(prog: &str, args: &[String]) -> Option<String> {
    match prog {
        "unzip" => args.windows(2).find(|w| w[0] == "-d").map(|w| w[1].clone()),
        "7z" | "7za" => args
            .iter()
            .find_map(|a| a.strip_prefix("-o"))
            .filter(|d| !d.is_empty())
            .map(str::to_string),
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
    _table: &Value,
    starts: &[String],
    dir: &Option<String>,
    wp: &str,
) -> Option<Decision> {
    for s in starts {
        let Some(abs) = target_abs(s, dir) else {
            continue;
        };
        let above = under(wp, &abs).is_some();
        let between = under(&abs, wp).is_some();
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
            let bundle = !pattern_flags.is_empty()
                && light::attached(a, &['e', 'f', 'm', 'A', 'B', 'C', 'd', 'D', 'g', 't', 'T'])
                    .is_some_and(|(_, letter, _)| matches!(letter, 'e' | 'f'));
            if bundle
                || pattern_flags.iter().any(|p| {
                    p.starts_with("--") && a.strip_prefix(p).is_some_and(|r| r.starts_with('='))
                })
            {
                // `-e.`, `-rne x` and `--regexp=x` hold the pattern, or it follows.
                has_pattern_flag = true;
                k += 1;
            } else if pattern_flags.contains(&a)
                || (!pattern_flags.is_empty() && light::ends_with_a_pattern(a))
            {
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
        } else if let Some((letters, letter, value)) = a
            .strip_prefix('-')
            .and_then(|_| light::attached(a, &['f', 'C']))
        {
            // The rest of the word is the value (`-cf-`, `-czf/tmp/a.tgz`, `-C/tmp`).
            set_mode(&mut mode, letters);
            match letter {
                'f' => archive = Some(value.to_string()),
                _ => dir = Some(value.to_string()),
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
    let base = abs.trim_end_matches('/');
    let covered = |places: Vec<String>| {
        places
            .into_iter()
            .find(|p| p.len() > base.len() && under(p, base).is_some_and(|r| !r.is_empty()))
    };
    if let Some(hit) = covered(light::outside_places(table)) {
        return Some(hit);
    }
    if root.is_empty() {
        return None;
    }
    // A name below the project that only looks like an ASCII one can be a protected folder on a volume
    // that folds case: it covers one as well.
    if under(base, root).is_some_and(lookalike_of_closed) {
        return Some(format!("{root}/.claude"));
    }
    let mut places = vec![root.to_string()];
    places.extend(other_repos(table).into_iter().map(|r| format!("{r}/.git")));
    for e in table["protected"]
        .as_array()?
        .iter()
        .filter_map(|x| x.as_str())
    {
        places.push(format!("{root}/{}", e.trim_end_matches('/')));
    }
    // The same places of a linked checkout, for a target inside it only: removing a whole linked checkout
    // takes nothing the engine reads.
    for c in worktree_copies(table) {
        if under(base, &c).is_some_and(|r| !r.is_empty()) {
            places.extend(
                crate::store::layout::engine_places(Path::new(&c))
                    .iter()
                    .map(|e| format!("{c}/{}", e.trim_end_matches('/'))),
            );
        }
    }
    // A place strictly below the target (the root itself counts as a place, for targets above it).
    covered(places)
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
            (true, None) => return Ok(vec![]),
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
        let own_segs: &[String] = if first_free {
            &segs[pattern_segments(dir.as_deref().unwrap_or("")).len()..]
        } else {
            &segs
        };
        // What begins with a variable that the line does not set is not known, so it runs. A substitution is not known
        // either, but the words after it can name a closed place of the project in full (`$(pwd)/factory/log`).
        let first_is_subst = first_free
            && t.split('/')
                .next()
                .is_some_and(|s| s.contains("$(..)") || s.contains("`..`"));
        let hit = if !first_free {
            could_land(table, &segs)
        } else if first_is_subst {
            let at = segs.len() - own_segs.len();
            names_closed_place(table, &segs[..at], own_segs.get(1..).unwrap_or(&[]))
        } else {
            None
        };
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
            if is_protected_abs(table, &abs) {
                return Err(path_denial(&abs, part, reach));
            }
            Ok(vec![(abs, None)])
        }
        // Where the path cannot be known, the one flow lets the command run.
        None => Ok(vec![]),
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

/// Whether the tokens can stand for the whole of `s`, in any case: on a disk that ignores case `FACTORY/log/*`
/// names what `factory/log/*` names, as it does for a path with no wildcard. One row of a table for each token, so the work is
/// the product of the two lengths whatever the stars (a word of many stars is not a way to stall).
fn tok_match(toks: &[Tok], s: &[char]) -> bool {
    let mut cur = vec![false; s.len() + 1];
    cur[0] = true;
    for t in toks {
        let mut next = vec![false; s.len() + 1];
        match t {
            Tok::Lit(c) => {
                for j in 0..s.len() {
                    next[j + 1] =
                        cur[j] && (s[j] == *c || s[j].to_lowercase().eq(c.to_lowercase()));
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
    in_state_or_base(table, abs) || in_transcripts(table, abs) || is_protected_abs(table, abs)
}

/// Could the pattern (the segments of an absolute path) name a path in a protected place? Gives the protected
/// place.
fn could_land(table: &Value, segs: &[String]) -> Option<String> {
    for root in protected_roots(table) {
        let r = pattern_segments(&root);
        let n = r.len();
        if n == 0 {
            continue;
        }
        if segs.len() >= n && (0..n).all(|k| seg_matches(&segs[k], &r[k])) {
            let mut concrete = r.clone();
            concrete.extend(segs[n..].iter().map(|s| literalize(s)));
            if forbidden_abs(table, &format!("/{}", concrete.join("/"))) {
                return Some(root);
            }
        }
        if wildcard_takes_along(table, segs, &r) {
            return Some(root);
        }
    }
    None
}

/// The closed place of the project that the segments after an unknown first one name in plain words: from the
/// project's folder on, or from a folder in `dir` that the first one stands for (`$(echo factory)/log`).
fn names_closed_place(table: &Value, dir: &[String], segs: &[String]) -> Option<String> {
    let top = pattern_segments(table["root"].as_str().unwrap_or(""));
    let covers =
        |rest: Option<&[String]>| rest.is_some_and(|r| !r.is_empty() && segs.starts_with(r));
    protected_roots(table).into_iter().find(|root| {
        let r = pattern_segments(root);
        !top.is_empty()
            && r.starts_with(&top)
            && (covers(r.get(top.len()..))
                || (r.starts_with(dir) && covers(r.get(dir.len() + 1..))))
    })
}

/// Whether a pattern ends in a wildcard that can name a folder above the closed place `r` of the project
/// (`rm -rf fact*` takes `factory/log` along). The one flow closes folders below `factory/`, not `factory/`
/// itself, so a match on the folder above has to count.
fn wildcard_takes_along(table: &Value, segs: &[String], r: &[String]) -> bool {
    let top = pattern_segments(table["root"].as_str().unwrap_or(""));
    let Some(last) = segs.last() else {
        return false;
    };
    !top.is_empty()
        && r.starts_with(&top)
        && segs.len() > top.len()
        && segs.len() < r.len()
        && seg_tokens(last).iter().any(|k| !matches!(k, Tok::Lit(_)))
        && (0..segs.len()).all(|k| seg_matches(&segs[k], &r[k]))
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
    // Running a file reads it, and what the project holds is open to a read.
    if matches!(reach, Reach::Run) {
        return None;
    }
    if is_protected_abs(table, &abs) {
        return Some(path_denial(&abs, part, reach));
    }
    None
}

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

fn guard_call_denial() -> Decision {
    deny(
        &strings::t("sweep_core.guard.guard_call_denial.1", &[]),
        &strings::t("sweep_core.guard.guard_call_denial.2", &[]),
        &[&strings::t("sweep_core.guard.guard_call_denial.3", &[])],
        &strings::t("sweep_core.guard.guard_call_denial.4", &[]),
    )
}

/// Programs whose arguments are text to print, search or list, never a command to run. `bf human-turn`
/// as separate words after one of these is data.
const DATA_PROGRAMS: &[&str] = &[
    "echo", "printf", "grep", "egrep", "fgrep", "rg", "ag", "cat", "head", "tail", "less", "more",
    "ls", "wc", "which", "type", "whereis", "man", "stat", "diff", "test", "[", "true", "false",
    "cd", "git", "sed", "awk", "gawk", "mawk",
];

/// Programs with subcommands and names of their own that run no word of the line as a command: `cargo test -p bf
/// guard` names a crate and a test. (`cargo run` and an alias of it are read as calls of the engine.)
const OWN_WORDS_PROGRAMS: &[&str] = &[
    "cargo", "make", "gh", "go", "rustc", "rustfmt", "cp", "mv", "rm", "mkdir", "touch", "tar",
    "zip", "curl", "wget", "pytest", "tsc", "eslint",
];

/// Whether the words after a program are its data, and never a command that it runs.
fn takes_words_as_data(program: &str) -> bool {
    let b = basename(program);
    DATA_PROGRAMS.contains(&b) || OWN_WORDS_PROGRAMS.contains(&b)
}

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
    if takes_words_as_data(&words[i]) {
        return false;
    }
    let words = light::own_words(words);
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
    let w = &c.words;
    let read = light::as_the_engine_reads(w);
    let sub = read.first();
    // A call through another program (`$( )`, `sh -c`, `env`, `xargs`) is read like any other. One whose
    // subcommand does not stand in the line may be the one that speaks as the human.
    let plain = |s: &String| s.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    // A call that asks for the version or the help runs nothing, whatever a wrapper adds to it.
    let asks_only = |w: &String| matches!(w.as_str(), "--version" | "--help");
    if let Some(v) = &c.via {
        if c.group || !(sub.is_some_and(plain) || (sub.is_none() && w.iter().any(asks_only))) {
            return misuse(strings::t(
                "sweep_core.guard.judge_call.5",
                &[("v", &v.to_string())],
            ));
        }
    }
    if c.group {
        return misuse(crate::strings::t("guard.group.because", &[]));
    }
    let sub = sub?;
    // The words that pose as the human: the prompt hook, and in the one flow the other hooks too (the
    // question box's answer is a word of the human).
    if sub == "human-turn" || sub == "hook" {
        return Some(human_turn_denial());
    }
    if sub.contains('$') || sub.contains('`') {
        return misuse(strings::t("sweep_core.guard.judge_call.6", &[]));
    }
    None
}

/// The space and the intent that one call of the engine names, when it names one.
fn named_intent(table: &Value, args: &crate::cli::Args) -> Option<(String, String)> {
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
}

/// The folder of an intent in the project's state folder, or that folder itself for the flat first intent.
fn intent_dir(table: &Value, sd: &str, space: &str, intent: &str) -> PathBuf {
    let flat = row_of(table, space, intent)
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
}

fn row_of<'a>(table: &'a Value, space: &str, intent: &str) -> Option<&'a Value> {
    table["intents"]
        .as_array()?
        .iter()
        .find(|e| e["space"].as_str() == Some(space) && e["intent"].as_str() == Some(intent))
}

/// Where the pass of one call that names its caller goes: the folder of the intent the call names, else of the one
/// the session is tied to. A session tied to none, and an intent the table does not know, take the project's state
/// folder, where the command looks too.
fn caller_pass_dir(table: &Value, sd: &str, args: &crate::cli::Args) -> PathBuf {
    let of = |space: &str, intent: &str| {
        row_of(table, space, intent).map(|_| intent_dir(table, sd, space, intent))
    };
    let dir = match named_intent(table, args) {
        Some((space, intent)) => of(&space, &intent),
        None if args.flag("intent").is_some() => None,
        None => match session_tie(table) {
            Tie::Intent { space, intent, .. } => of(&space, &intent),
            _ => None,
        },
    };
    dir.unwrap_or_else(|| PathBuf::from(sd))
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

/// Does the line assign (`V=x`, `V+=x`, `${V:=x}`), export, declare or unset (`unset V`, `env -u V`) one of the session
/// variables? Only a word that does it counts: a text that holds `V=x` changes nothing.
fn assigns_session_variable(table: &Value, parsed: &[crate::shellparse::Parsed]) -> bool {
    const SETS: &[&str] = &[
        "unset",
        "export",
        "declare",
        "typeset",
        "readonly",
        "local",
        "env",
        "sudo",
        "doas",
        "read",
        "mapfile",
        "readarray",
        "getopts",
        "let",
        "for",
        "select",
        "make",
        "gmake",
        "eval",
    ];
    let names = session_variable_names(table);
    let sets = |w: &str| {
        names.iter().any(|n| {
            let rest = w.trim_start_matches('-').strip_prefix(n.as_str());
            let rest = rest.or_else(|| w.strip_prefix("--unset=")?.strip_prefix(n.as_str()));
            let rest = rest.or_else(|| w.strip_prefix("-u")?.strip_prefix(n.as_str()));
            rest.is_some_and(|r| r.is_empty() || r.starts_with('=') || r.starts_with("+="))
        })
    };
    let by_default = |w: &str| {
        names
            .iter()
            .any(|n| w.contains(&["${", n, ":="].concat()) || w.contains(&["${", n, "="].concat()))
    };
    parsed.iter().any(|p| {
        if !spend(1 + p.words.len()) {
            return true;
        }
        let program = crate::shellparse::program_index(&p.words);
        let name = program.map_or("", |i| basename(&p.words[i]));
        // Before the program stand its assignments and the wrappers with their own words.
        let before = match program {
            Some(i) if !SETS.contains(&name) => i,
            _ => p.words.len(),
        };
        let printf = name == "printf";
        p.words[..before]
            .iter()
            .flat_map(|w| w.split_whitespace())
            .any(sets)
            || (printf && p.words.windows(2).any(|w| w[0] == "-v" && sets(&w[1])))
            || p.named().any(|w| by_default(w))
    })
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

/// Is the line a call of `bf space edit accept`? Only a call read plainly counts.
fn runs_space_edit_accept(cmd: &str) -> bool {
    crate::shellparse::bf_calls(cmd).iter().any(|c| {
        c.via.is_none() && !c.group && {
            let a = light::engine_args(&c.words);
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
    let Some(key) = table_key(table, &sd) else {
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
    let cmd = &light::with_the_folder_named(cmd, cwd);
    // Where would a shell really run `bf`? Only a word in command position counts; the word `bf` as an
    // argument, in a pattern or in a heredoc for another program is data.
    let calls = crate::shellparse::bf_calls(cmd);
    if crate::shellparse::runtime_program_with_word(cmd, "human-turn")
        || crate::shellparse::interpreter_arg_with_phrase(cmd, "bf human-turn")
    {
        return human_turn_denial();
    }
    let harness = light::posing_denial(cmd, &crate::shellparse::commands(cmd))
        .or_else(|| absent::resume_denial(cmd));
    if let Some(d) = harness {
        return d;
    }
    if light::makes_a_pass(cmd, &crate::shellparse::commands(cmd)) {
        return guard_call_denial();
    }
    if budget_spent() {
        return budget_denial();
    }
    let mut parsed = crate::shellparse::commands(cmd);
    light::read_names_from_texts(&mut parsed);
    let values = var_readings(&assigned_vars(&parsed));
    for c in &calls {
        // A subcommand in a variable is judged by each value the line gives it.
        for words in light::with_values(&c.words, &values) {
            let call = crate::shellparse::Call { words, ..c.clone() };
            if let Some(d) = judge_call(&call) {
                return d;
            }
        }
    }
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
        let message_at = text_words(&p.words);
        if light::opens_the_state_home(p, !calls.is_empty()) {
            return state_denial();
        }
        for (k, w) in p.named().enumerate() {
            if !spend(w.len() / 16 + 1) {
                return budget_denial();
            }
            if message_at.contains(&k) {
                continue;
            }
            if names_state(table, w) {
                return state_denial();
            }
        }
    }
    // A `bf` call whose line assigns, exports or unsets a session variable chooses the session by the
    // shell's word and not by the harness's file (TH-5, D-51).
    if !calls.is_empty() && assigns_session_variable(table, &parsed) {
        return session_variable_denial();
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
    // A substitution (or a variable it filled) that a command not known to only read is handed.
    let feeds_names = light::feeds_names(cmd, &parsed);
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
    // The folder that `env -C` gives a shell, for the commands of its line, which follow it.
    let mut lent: HashMap<usize, Option<String>> = HashMap::new();
    for p in &parsed {
        if !spend(1 + p.words.len()) {
            return budget_denial();
        }
        let start: Option<String> = match (dirs.get(&p.scope), lent.get(&p.parent)) {
            (Some(d), _) => d.clone(),
            (None, Some(d)) => d.clone(),
            (None, None) => dirs
                .get(&p.parent)
                .cloned()
                .unwrap_or_else(|| Some(cwd.to_string())),
        };
        // A folder the guard cannot know (after `cd -`, `popd`, `cd $(...)`): the command is judged as if
        // it ran in the engine's folder, where a bare lock name and any write are refused.
        let stands = start.clone();
        let program = crate::shellparse::program_index(&p.words);
        let by_env = program.and_then(|i| light::folder_of_env(&p.words, i, &vars, &start));
        lent.remove(&p.scope);
        if let (Some(i), Some(dir)) = (program, &by_env) {
            // What stands in a substitution runs in the shell's own folder.
            let plain = !p.words.iter().any(|w| w.contains("$(") || w.contains('`'));
            if plain && crate::shellparse::is_shell(&p.words[i]) {
                lent.insert(p.scope, dir.clone());
            }
        }
        let start: Option<String> = by_env.unwrap_or(start);
        let unknown_dir = start.is_none();
        let dir_str = start.clone().unwrap_or_else(|| cwd.to_string());
        // A long chain of `cd` makes a long folder, and each later command works on it.
        if !spend(dir_str.len() / 16) {
            return budget_denial();
        }
        // `env` moves its own command and not the shell.
        let mut after = stands;

        // The variables that point git at another folder, index or object store, set in any way:
        // `VAR=x git ...`, `env VAR=x git ...`, `export VAR=x`.
        // A line that git, a pager or an editor is told to run is judged as a line of its own.
        let carried = light::carried_lines(&p.words);
        let mut handed: Vec<(String, String)> =
            carried.into_iter().map(|l| (l, dir_str.clone())).collect();
        if let Some(i) = crate::shellparse::program_index(&p.words) {
            if crate::shellparse::is_engine(&p.words[i]) {
                let call = &p.words[i..];
                let lines = light::lines_for_the_engine(call, &readings);
                if !lines.is_empty() {
                    let Some(folders) = light::folders_of_a_run(table, call, &dir_str) else {
                        return budget_denial();
                    };
                    for line in lines {
                        handed.extend(folders.iter().map(|d| (line.clone(), d.clone())));
                    }
                }
            }
        }
        for (line, folder) in handed {
            let d = check_bash(table, &folder, &line);
            if !d.allow {
                return d;
            }
        }
        if let Some(d) = light::state_reach_denial(table, p, &start, &readings, feeds_names) {
            return d;
        }
        // A path in the state folder, whatever the program and however it is spelled.
        let message_at = text_words(&p.words);
        for (wk, w) in p.named().enumerate() {
            if !spend(1 + w.len() / 16) {
                return budget_denial();
            }
            // The text of a commit message is text, whatever files it names.
            if message_at.contains(&wk) {
                continue;
            }
            // A line that turns on `dotglob` or sets `GLOBIGNORE` changes what every glob matches: no
            // glob word on it can be decided.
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
                }
            }
        }

        let mut writes: Vec<(String, String, Reach)> = Vec::new();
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
                        // `cd $HOME` goes where `cd ~` goes.
                        .map(|s| expand_home(&subst_vars(s, &vars)));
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
                        continue;
                    }
                    let abs = resolve(&d, &dir_str);
                    if in_state_or_base(table, &abs) {
                        return state_denial();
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
                    // In Python a backtick calls nothing: it stands in the text that the code writes.
                    if prog.starts_with("python") {
                        code = code.replace('`', " ");
                    }
                    if code_calls_human_turn(&code) {
                        return human_turn_denial();
                    }
                    let bare = without_comment_lines(&code);
                    if code_has_call(&bare) && absent::engine_call_in_code(&bare, "guard") {
                        return guard_call_denial();
                    }
                    let harness = absent::resume_code_denial(&code);
                    if let Some(d) = harness {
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
                    let paths = interpreter_paths(p, args);
                    if let Some(d) = light::code_state_denial(table, &code, &paths, &start) {
                        return d;
                    }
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
                            const SENTINEL: &str = "\u{1}xargs-input";
                            let mut probe = args.to_vec();
                            probe.push(SENTINEL.to_string());
                            // Unknown names handed to a copy into a folder land in that folder as a
                            // wildcard: judged like `dir/*`.
                            if prog == "mv" || COPIERS.contains(&prog.as_str()) {
                                writer_in = probe.clone();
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
                        "chmod" | "chown" if !light::changes_rights_below(&writer_in) => Vec::new(),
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
                                let sources = tp.sources.iter();
                                for s in sources.flat_map(|s| light::spellings(s, &readings)) {
                                    let trimmed = s.trim_end_matches('/');
                                    let last = trimmed.rsplit('/').next().unwrap_or("");
                                    let whole =
                                        tp.plain || s.ends_with('/') || matches!(last, "." | "..");
                                    // What the source holds now tells whether it can land there.
                                    let brings = target_abs(&s, &start).is_some_and(|src| {
                                        light::brings_closed(table, &src, &abs, whole)
                                    });
                                    if brings {
                                        return cover_denial(&abs, &hit, &prog, &s);
                                    }
                                }
                            }
                        }
                    }
                }
                // Unpacking, with no member named, into a folder that holds a protected place
                // (`tar xf a.tar -C .claude`): whatever the archive holds lands there.
                if matches!(
                    prog.as_str(),
                    "tar" | "bsdtar" | "gtar" | "unzip" | "7z" | "7za"
                ) && unpacks_unnamed(&prog, &writer_in)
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
                if prog == "find" {
                    if let Some(d) = find_filter_denial(table, args, &start) {
                        return d;
                    }
                }
                let git_removes = prog == "git"
                    && git_sub(&p.words[i..]).is_some_and(|(k, s)| {
                        s == "rm" && !git_index_only("rm", &p.words[i + k + 1..])
                    });
                let targets = writer_args(&prog, &writer_in, &start)
                    .into_iter()
                    .flat_map(|t| {
                        light::landing_entries(table, &prog, &t, &writer_in, &start, &readings)
                            .unwrap_or(vec![t])
                    });
                for t in targets {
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
                            // These fill a folder with files that they name, and each name they give is
                            // judged by itself.
                            "`chgrp`", "`7z`", "`7za`", "`curl`", "`wget`", "`patch`",
                        ]
                        .iter()
                        .any(|n| part.starts_with(n))
                            // The copies are judged above by what they bring, and making a folder that
                            // is there changes nothing.
                            || matches!(reach, Reach::Make)
                            || ["`cp`", "`rsync`", "`install`", "`ln`"]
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
                    }
                }
            }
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
    // The one flow has one set of rules for every session and every agent: no role, claim, kind or free
    // session changes what stays closed or who may not speak as the human.
    let table = light::table_of(table);
    let d = decide_light(tool, ti, &cwd, &table);
    if !d.allow {
        return d;
    }
    // Where the way to the state folder goes through a link, the folder has a second name, and a path that was
    // followed through its links has that one.
    match light::table_by_real_state(&table) {
        Some(real) => decide_light(tool, ti, &cwd, &real),
        None => d,
    }
}

/// The one flow's decision for a call that is not refused by its kind: the state folder, the transcripts
/// and the sessions' folders, the engine's own logs, receipts and evidence, the signed table, and what
/// poses as the human (an agent running `bf human-turn` or `bf hook`, or naming a session for a call of
/// `bf`). Everything else is allowed.
fn decide_light(tool: &str, ti: &Value, cwd: &str, table: &Value) -> Decision {
    match tool {
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            if p.is_empty() {
                return allow();
            }
            check_write(table, cwd, p)
        }
        "Read" | "Grep" | "Glob" | "NotebookRead" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["path"].as_str())
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            let pat = ti["pattern"].as_str().unwrap_or("");
            let sd = state_dir(table);
            if (!p.is_empty() && in_state_or_base(table, &resolve(p, cwd)))
                || (!sd.is_empty() && pat.contains(sd))
            {
                return state_denial();
            }
            if tool == "Grep" {
                return light::search_denial(table, ti, cwd).unwrap_or_else(allow);
            }
            allow()
        }
        "Bash" => check_bash_budgeted(table, cwd, ti["command"].as_str().unwrap_or("")),
        // The answer of a question box is the human's word: a call may not bring one along.
        _ if light::answers_itself(tool, ti) => human_turn_denial(),
        _ => absent::listed_call(tool, ti, table, cwd).unwrap_or_else(allow),
    }
}

// ---------------------------------------------------------------- finding the table

struct Loc {
    dir: PathBuf,
    table_text: Option<String>,
    has_factory: bool,
}

/// Whether the project of this folder is one this machine only reads, in the one flow.
fn reads_only_here(dir: &Path) -> bool {
    crate::reader::is_reader_at(dir)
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
            let folder = if sd.is_empty() { "/nonexistent" } else { &sd };
            let key = table_key(&table, folder)
                .ok_or_else(|| strings::t("sweep_core.guard.load_table.5", &[]))?;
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
    Ok(table)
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
        for w in p.named() {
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
    // under one limit of time. Past it, on a panic, or when the worker cannot start, the call is refused: a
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
            crate::missing::start();
            crate::shellparse::keep_readings();
            crate::shellparse::limit_substitutions(Some(BASH_SUBSTITUTIONS));
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                test_faults(&input);
                run_hook_body(input, &cwd0, root0.as_deref())
            }));
            let _ = tx.send(out.unwrap_or_else(|_| render(&fault_denial(), false)));
        });
    let Ok(_handle) = spawned else {
        return render(&fault_denial(), false);
    };
    match rx.recv_timeout(ANSWER_BY) {
        Ok(s) => s,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => render(&late_denial(), false),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => render(&fault_denial(), false),
    }
}

const GUARD_WORKER: &str = "bf-guard-worker";

/// The commands that make the worker panic, or get no processor for a while, in the unit tests (the one
/// place these can be injected).
#[cfg(test)]
const TEST_PANIC: &str = "__bf_test_injected_panic__";
#[cfg(test)]
const TEST_STARVED: &str = "__bf_test_starved_worker__";
#[cfg(test)]
const TEST_STUCK: &str = "__bf_test_stuck_worker__";

#[cfg(test)]
fn test_faults(input: &Value) {
    let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    match input["tool_input"]["command"].as_str() {
        Some(TEST_PANIC) => panic!("injected"),
        Some(TEST_STARVED) => wait(2_500),
        Some(TEST_STUCK) => wait(6_000),
        _ => {}
    }
}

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
/// `ANSWER_BY` by itself; this is for a judge that does not answer at all. The hook's own limit is 5 s.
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
            refuse(late_denial())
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
    let cwd = crate::missing::canonicalize(&cwd).unwrap_or(cwd);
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
    // The engine works on the project of the folder the call stands in, which can be another than the named one: a
    // worktree that is a workspace of its own, or the workspace above a code repository with a `factory/`.
    let engines = crate::store::layout::project_root(&cwd);
    if root.is_some() {
        starts.extend(engines.clone());
        // The workspace above the named folder too, wherever the call stands.
        starts.extend(root.and_then(|r| {
            let named = fs::canonicalize(r).ok()?;
            crate::store::layout::project_root(&named)
        }));
        let line = ti["command"].as_str().unwrap_or("");
        let sent = light::folders_of_the_engine(line, &cwd.to_string_lossy());
        starts.extend(
            sent.iter()
                .filter_map(|d| crate::store::layout::project_root(d)),
        );
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut explicit = false;
    let mut any = false;
    let mut tables: Vec<Value> = Vec::new();
    for s in starts {
        // A place in a worktree's copy of a workspace belongs to the workspace in the main checkout, whose
        // table judges the call; the copy holds no table of its own (C-1).
        let s = crate::store::layout::as_in_main(&crate::missing::canonicalize(&s).unwrap_or(s));
        // Where the harness names the project, a folder further up cannot take its place.
        for loc in light::projects(&s, root.is_some()) {
            if seen.contains(&loc.dir) {
                continue;
            }
            seen.push(loc.dir.clone());
            any = true;
            // A machine without the key has no table of its own: the project denies no call there.
            if loc.table_text.is_none() && reads_only_here(&loc.dir) {
                continue;
            }
            let read = light::table_for(&loc);
            let table = match read {
                Ok(t) => t,
                // The same for a table that came along from another machine.
                Err(_) if reads_only_here(&loc.dir) => continue,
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
    }
    // No table of a project judged the call: it is no factory project, or one whose key is not here. The state
    // folder with the keys of every project stays closed all the same, and so does what poses as the human. A
    // machine that holds no key at all denies nothing in a project it only reads.
    if tables.is_empty() {
        // While the state folder still has to be made again, a message is kept and sealed all the same.
        let awaited = seen
            .iter()
            .any(|dir| crate::events::rebuild::is_awaited_at(dir));
        // `bf human-turn` takes its project from the message, so with the key in the environment the direct call is held
        // in every folder. The folder of the call cannot show for which project the key is.
        if crate::key::variable_is_set() {
            let d = decide(&input, &light::poses_table(awaited));
            if !d.allow {
                return render(&d, false);
            }
        }
        if !any || light::holds_any_key() {
            if let Some(d) = light::bare_table()
                .map(|t| decide(&input, &t))
                .filter(|d| !d.allow)
            {
                return render(&d, false);
            }
        }
        return "{}".into();
    }
    // What follows writes, and what was missing may be made.
    crate::missing::stop();
    // The judge's pass is written only when every project table has allowed the call, and for the project the engine
    // will work on. Where the line moves to another folder that is not known here, each of them gets one.
    let moves = ti["command"].as_str().is_some_and(|c| {
        c.split_whitespace()
            .any(|w| w == "-C" || w == "cd" || w == "pushd")
    });
    let of_engine = |t: &&Value| {
        engines
            .as_ref()
            .is_some_and(|e| t["root"] == json!(e.to_string_lossy()))
    };
    let known = !moves && tables.iter().any(|t| of_engine(&t));
    for table in tables.iter().filter(|t| !known || of_engine(t)) {
        write_space_edit_pass(&input, table);
        caller::write_caller_pass(&input, table);
    }
    render(&allow(), explicit)
}

/// The files the hook has read so far in this process (test seam build only).
#[cfg(feature = "test_seam")]
pub fn opened_files() -> Vec<PathBuf> {
    OPENED.lock().map(|o| o.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Value {
        json!({
            "v": 1, "root": "/p", "allow": "abstain",
            "protected": ["factory/", ".bf/", ".claude/settings.json"],
            "state_dir": "/state/abc123def4567890", "state_id": "abc123def4567890",
            "main_branch": "main", "branch_prefix": "bf/"
        })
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
            "env bf human-turn",
            "ls | xargs bf human-turn",
            "cat <<EOF\n$(bf human-turn)\nEOF",
            "sh <<'EOF'\nbf human-turn\nEOF",
        ] {
            assert!(!bash(cmd, "/p"), "should be refused: {cmd}");
        }
        for cmd in [
            "bf status",
            "cd /p && bf status --json",
            "X=1 bf status",
            "sudo bf status",
            "ls && bf next",
        ] {
            assert!(bash(cmd, "/p"), "{cmd}");
        }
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
                "mktemp -p /tmp /tmp/p/factory/log/x.XXXX",
                "mktemp -p/tmp/p/factory/log x.XXXX",
                "mktemp -p /tmp/p/factory/log x.XXXX",
                "TMPDIR=/tmp/p/factory/log mktemp -t x.XXXX",
                "mktemp -d -p /tmp/p/factory/.. factory/log/x.XXXX",
                "rm -rf /tmp",
            ] {
                assert!(!run(cmd, &cwd), "should be refused in {cwd}: {cmd}");
            }
        }
        // BSD `-t prefix` makes a template word in the current folder: from the project's own folder
        // that is where the engine's `factory/log/` lies.
        for cmd in [
            "mktemp -tq factory/log/x.XXXX",
            "mktemp -td factory/log/x.XXXX",
            "mktemp -tq -p /tmp factory/log/x.XXXX",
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
    fn writes_to_the_engines_own_places_are_denied() {
        for file in [
            "/p/factory/log/events.jsonl",
            "./factory/receipts/V-1.json",
            "./factory/evidence/x",
            "src/../factory/log/events.jsonl",
            "/p/factory/spaces/default/intents/a/log/events.jsonl",
            "/p/.bf/guard.json",
            "/state/abc123def4567890/head.json",
        ] {
            let d = call("Write", json!({ "file_path": file }), "/p");
            assert!(!d.allow, "{file}");
            let d = call("Edit", json!({ "file_path": file }), "/p");
            assert!(!d.allow, "{file}");
        }
        for file in [
            "/p/src/main.rs",
            "/tmp/x",
            "/p/factory/policy.toml",
            "/p/factory/idea.md",
            "/p/.bf/drafts/r1.toml",
            "/p/.claude/settings.json",
        ] {
            let d = call("Write", json!({ "file_path": file }), "/p");
            assert!(d.allow, "{file}");
        }
    }

    #[test]
    fn shell_writes_to_protected_paths() {
        for cmd in [
            "echo x > factory/receipts/V-1.json",
            "echo x > ./factory/log/events.jsonl",
            "echo x > a/../factory/log/events.jsonl",
            "echo x > /p/factory/log/events.jsonl",
            "rm -rf .bf",
            "rm -rf ./factory",
            "sed -i s/a/b/ factory/log/events.jsonl",
            "sh -c \"echo x > factory/log/events.jsonl\"",
            "find . -name events.jsonl -delete ; rm -r factory/log",
            "cat <<EOF > factory/log/events.jsonl\nx\nEOF",
            "cat /state/abc123def4567890/key",
            "cd /state/abc123def4567890 && cat key",
            "cat .bf/guard.json > /tmp/x ; echo y > .bf/guard.json",
        ] {
            assert!(!bash(cmd, "/p"), "should be denied: {cmd}");
        }
        assert!(
            bash("cat factory/receipts/V-1.json", "/p"),
            "reading records is fine"
        );
        assert!(bash("ls factory/records", "/p"));
        assert!(bash("find . -name '*.toml' -path './factory/*'", "/p"));
        // Code that only reads a protected file by a relative path is a read, from the main checkout
        // as from a working copy; code that writes one is judged by `written_literals`.
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/receipts/V-1.json','rb')))\"",
            "/p"
        ));
        assert!(!bash(
            "python3 -c \"open('factory/receipts/V-1.json','w').write('x')\"",
            "/p"
        ));
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/receipts/V-1.json','rb')))\"",
            "/p/src"
        ));
        assert!(bash("git add factory/ && git status", "/p"));
        assert!(!bash("cp a.txt /p/.bf/x/a.txt", "/p"));
        assert!(
            bash("echo x > docs/factory/mod.rs", "/p"),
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
    fn drafts_records_and_the_idea_brief_are_writable_from_the_shell() {
        assert!(bash("cat > .bf/drafts/r1.toml", "/p"));
        assert!(bash("echo hi > factory/idea.md", "/p"));
        assert!(bash("echo hi > factory/policy.toml", "/p"));
        assert!(!bash("echo hi > .bf/guard.json", "/p"));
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

    /// The limits of the shell judge, on tables made by hand.
    mod guard_intents {
        use super::*;

        #[test]
        fn a_line_that_takes_more_steps_than_the_budget_is_refused_with_its_own_reason() {
            let t = json!({"v": 1, "root": "/p", "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/p/.bf/work"});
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

        /// A loaded machine gives the worker no processor for seconds. A short line is still judged by
        /// what it is. A worker with no answer by the last safe moment is refused all the same.
        #[test]
        fn a_slow_machine_refuses_no_short_line_but_no_answer_in_time_is_a_refusal() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let call = |cmd: &str| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"});
                run_hook(&v.to_string(), &root, Some(&root.to_string_lossy()))
            };
            let out = call(TEST_STARVED);
            assert!(!out.contains("deny"), "{out}");
            let out = call(TEST_STUCK);
            assert!(
                out.contains(&crate::strings::t("guard_intents.late.refused", &[])),
                "{out}"
            );
        }

        /// Each lookup below a missing folder can be slow, so one call asks the disk about it once.
        #[test]
        fn one_call_looks_up_a_missing_folder_once() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let gone = root.join("gone");
            let cmd = format!(
                "python3 -c \"print(open('{}/.claude/projects/p/t.jsonl').read())\"",
                gone.display()
            );
            for named in [None, Some(root.to_string_lossy().to_string())] {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"});
                let out = run_hook(&v.to_string(), &root, named.as_deref());
                assert!(!out.contains("deny"), "{out}");
                let mut seen = crate::missing::LOOKED_UP.lock().unwrap();
                let below: Vec<_> = seen.iter().filter(|p| p.starts_with(&gone)).collect();
                // With the project named, a path that is only read may not be looked up at all.
                let least = usize::from(named.is_none());
                assert!((least..=1).contains(&below.len()), "{below:?}");
                seen.clear();
            }
        }

        /// The steps do not count the reading of the line, so a line of many substitutions has its own limit.
        #[test]
        fn a_line_of_too_many_substitutions_is_refused_by_its_size() {
            let t = json!({"v": 1, "root": "/p", "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/p/.bf/work"});
            let call = |cmd: String| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": "/p",
                    "session_id": "s"});
                decide(&v, &t)
            };
            let line = |n: usize| format!("echo {}", "$(echo a)".repeat(n));
            assert!(call(line(BASH_SUBSTITUTIONS / 2)).allow);
            let d = call(line(BASH_SUBSTITUTIONS + 1));
            assert!(d
                .reason
                .contains(&crate::strings::t("guard_intents.budget.refused", &[])));
            // The next call starts afresh.
            assert!(call(line(1)).allow);
        }

        #[test]
        fn a_panic_in_the_worker_is_a_refusal() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let payload = |cmd: &str| {
                json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"})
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
    }
}
