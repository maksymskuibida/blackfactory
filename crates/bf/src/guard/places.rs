//! What is closed: the engine's files, the state folder, the harness's folders and transcripts, and their copies in linked checkouts.

use super::refusals::No;
use crate::base::paths::{normalize, resolve};
use crate::context::caller::table::{entry_of_path, state_dir};
use serde_json::Value;
use std::path::Path;

/// What follows `base` in `path`, when `path` is `base` or lies below it. Names are compared without
/// regard to ASCII case, as on a volume that folds case; a name part that only looks like an ASCII one
/// (a long s, the Kelvin sign) is refused by `has_lookalike` where a path is judged.
pub(super) fn under<'a>(path: &'a str, base: &str) -> Option<&'a str> {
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

thread_local! {
    /// The linked checkouts of the workspace, with the root of the table they were read for: git's list of
    /// worktrees is read once for a root.
    static COPIES: std::cell::RefCell<Option<(String, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The copies of the table's workspace that linked git worktrees hold (the layout reads git's list of
/// worktrees). The engine never reads a copy, but its log is merged into the one the engine reads, so the
/// same places are closed there.
pub(super) fn worktree_copies(table: &Value) -> Vec<String> {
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
    (closed_rel(rel) || lookalike_of_closed(rel)).then(|| (copy, rel.to_string()))
}

/// The refusal of a write into a closed place of a linked checkout: it names the main checkout's file.
pub(super) fn copy_denial(table: &Value, abs: &str, raw: &str) -> Option<No> {
    let (copy, rel) = closed_in_copy(table, abs)?;
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    Some(No::WorktreeCopy {
        raw: raw.to_string(),
        copy,
        root: root.to_string(),
        rel,
    })
}

/// Is a path inside the drafts or the pages of some intent, whichever session asks? For a walk that
/// leaves those folders out, and not for a decision about a write.
pub(super) fn is_intent_folder_rel(table: &Value, rel: &str) -> bool {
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
/// transcript the harness names, never from another file there.
pub(super) fn in_transcripts(table: &Value, abs: &str) -> bool {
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
pub(super) fn transcript_write_ok(table: &Value, abs: &str) -> bool {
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
    // What opens is compared by its letters: where a disk folds case the path has the folder's own name by now.
    if rel[1] == "memory" {
        return true;
    }
    rel.len() > 2
        && Path::new(&format!("{project}/{}", rel[1])).is_dir()
        && !Path::new(abs).is_dir()
}

thread_local! {
    /// The real paths of the table's harness folders, read anew at the first need of a call.
    pub(super) static HARNESS_NOW: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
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
pub(super) fn harness_text(raw: &str) -> bool {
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

pub(super) fn state_base(table: &Value) -> Option<&str> {
    let sd = state_dir(table);
    sd.rsplit_once('/').map(|(b, _)| b)
}

pub(super) fn in_state(table: &Value, abs: &str) -> bool {
    let sd = state_dir(table);
    !sd.is_empty() && under(abs, sd).is_some()
}

/// A name part that is not ASCII but folds to an ASCII letter (`ſ`, the Kelvin sign, `ß`, a ligature)
/// names the same file as its ASCII look-alike on a volume that folds case: it is never written.
fn has_lookalike(rel: &str) -> bool {
    rel.chars().any(|c| {
        !c.is_ascii()
            && (c.to_lowercase().any(|x| x.is_ascii()) || c.to_uppercase().any(|x| x.is_ascii()))
    })
}

/// A name that is a closed place of the engine once its look-alike letters are read as the ASCII ones a
/// volume that folds case takes them for.
pub(super) fn lookalike_of_closed(rel: &str) -> bool {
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
        closed_rel(&plain)
    }
}

/// Does a path that is protected (in the project root or in any working copy) get named?
pub(super) fn is_protected_abs(table: &Value, abs: &str) -> bool {
    let root = table["root"].as_str().unwrap_or("");
    if let Some(rel) = under(abs, root) {
        if closed_rel(rel) {
            return true;
        }
    }
    closed_in_copy(table, abs).is_some()
}

/// The state folder or the folder above it.
pub(super) fn in_state_or_base(table: &Value, abs: &str) -> bool {
    in_state(table, abs)
        || state_base(table)
            .map(|b| under(abs, b).is_some())
            .unwrap_or(false)
}

/// Every place the guard protects, as absolute paths: the protected paths of the project and of each
/// working copy, the state folder and its parent, and the transcript root.
pub(super) fn protected_roots(table: &Value) -> Vec<String> {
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

pub(super) fn forbidden_abs(table: &Value, abs: &str) -> bool {
    in_state_or_base(table, abs) || in_transcripts(table, abs) || is_protected_abs(table, abs)
}

/// The folders of a run that only the engine writes.
pub(super) const ENGINE_FOLDERS: [&str; 3] = ["log", "receipts", "evidence"];

/// Does a path below the project root lie in a place only the engine writes and trusts? Its private folder
/// is closed but for the working copies an old run left and the folders of drafts and pages. Under
/// `factory/` the three folders of the flat run, the workspace's log, and the three folders of each run are
/// closed, and nothing else that happens to bear such a name.
pub(super) fn closed_rel(rel: &str) -> bool {
    let low = rel.to_lowercase();
    let parts: Vec<&str> = low.split('/').filter(|p| !p.is_empty()).collect();
    let written: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    // The open folders are compared by their letters, and the closed ones without regard to case.
    match written.as_slice() {
        [".bf", "work" | "drafts" | "pages" | "briefs", ..]
        | [".bf", "intents", _, _, "drafts" | "pages" | "briefs", ..] => return false,
        _ => {}
    }
    match parts.as_slice() {
        [".bf", ..] => true,
        ["factory", f, ..] if ENGINE_FOLDERS.contains(f) => true,
        ["factory", "spaces", "log", ..] => true,
        ["factory", "spaces", _, "intents", _, f, ..] => ENGINE_FOLDERS.contains(f),
        _ => false,
    }
}

/// The closed places that lie outside the project: a folder above one of them is taken with it.
pub(super) fn outside_places(table: &Value) -> Vec<String> {
    let mut out: Vec<String> = state_base(table)
        .filter(|b| !b.is_empty())
        .map(|b| vec![b.to_string()])
        .unwrap_or_default();
    for f in table["harness"]["folders"].as_array().into_iter().flatten() {
        for k in ["abs", "real"] {
            if let Some(a) = f[k].as_str().filter(|a| a.starts_with('/')) {
                out.push(a.trim_end_matches('/').to_string());
            }
        }
    }
    out
}
