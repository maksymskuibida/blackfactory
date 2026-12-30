//! What the rule files hold against what is accepted of them, and the lines of a first sight.

use super::accepted_line;
use super::copy;
use super::watch::{self, prefix_of, Watch};
use crate::log::kinds::lead::RULEFILE_ACCEPTED;
use crate::project::own_files::{inside, is_rule, spelled, INSTALL_LIST};
use crate::store::accepted::{advice_path, stands_for_other, Quick};
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;

/// The watch with the roots of the accepted policy, or of the file before the first sight.
pub fn watch_of(p: &Project, q: &Quick) -> Option<Watch> {
    let policy = match q.begun() {
        true => q.policy(),
        false => watch::advice_now(p),
    };
    Watch::open(p, policy.as_deref())
}

/// What the file at `path` holds, against what is accepted there.
pub fn state(w: &Watch, q: &Quick, path: &str) -> Option<String> {
    let held = q.files.get(path);
    w.seen(path, held.and_then(|h| h.link.as_deref()))
}

/// The same for every rule file on the disk and every one that has a line.
pub fn states(w: &Watch, q: &Quick) -> BTreeMap<String, Option<String>> {
    w.all(q.files.keys())
        .into_keys()
        .map(|path| {
            let now = state(w, q, &path);
            (path, now)
        })
        .collect()
}

/// The lines of a first sight for the roots that have none yet, the whole project included: each file as it
/// stands, and a line without a text for a folder and for what is not there. `policy` is the accepted text of
/// the advisor's file that names the roots, or the file as it is before the first sight. A file that was a rule file
/// before a new root named it has no first sight.
pub fn first_items(w: &Watch, q: &Quick) -> Vec<(String, Value)> {
    let whole = !q.begun();
    let factory = format!("{}factory", w.prefix);
    let new_roots: Vec<&String> = w
        .roots
        .iter()
        .filter(|r| !q.files.contains_key(*r))
        .collect();
    // Every root that was ever named has a line, also one that the policy names no more. What was a rule file under one
    // of them has no second first sight: a text there that nobody accepted stays one.
    // An older engine took a path as the policy wrote it.
    let old_roots: Vec<String> = match new_roots.is_empty() {
        true => Vec::new(),
        false => {
            let named = q.files.keys().filter_map(|path| inside(path));
            named.map(|path| spelled(&w.top, &path)).collect()
        }
    };
    let was_rule = |path: &str| !whole && is_rule(&factory, &old_roots, path);
    let mut paths: BTreeMap<String, Option<String>> = BTreeMap::new();
    if whole {
        for name in ["policy.md", "policy.toml"] {
            paths.insert(format!("{factory}/{name}"), None);
        }
    }
    for r in new_roots.iter().filter(|r| !was_rule(r)) {
        paths.insert((*r).clone(), None);
    }
    for path in w.on_disk() {
        let below = new_roots.iter().any(|r| {
            path == **r
                || path
                    .strip_prefix(r.as_str())
                    .is_some_and(|x| x.starts_with('/'))
        });
        if (whole || below) && !q.files.contains_key(&path) && !was_rule(&path) {
            // A link is accepted as one when it leads to a file. A link to a link is only what it is.
            let text = w.seen(&path, w.link(&path).as_deref());
            paths.insert(path, text);
        }
    }
    if paths.is_empty() {
        return Vec::new();
    }
    let sight = util::random_hex(4).unwrap_or_default();
    paths
        .into_iter()
        .map(|(path, text)| {
            let from = match installed(w, &path) {
                true => "engine",
                false => "first",
            };
            let mut line = accepted_line(&path, text.as_deref(), from);
            line["sight"] = json!(sight);
            if let Some(to) = w.link(&path).filter(|_| !stands_for_other(text.as_deref())) {
                line["link"] = json!(to);
            }
            // A file that is no text is accepted by its hash. Its bytes are kept here, in case it has to go back.
            let _ = w.keep_bytes(&path, text.as_deref());
            (RULEFILE_ACCEPTED.to_string(), line)
        })
        .collect()
}

/// The accepted line for the file at `path` as it stands on the disk, one without a text when it is not there.
pub(super) fn as_it_stands(w: &Watch, path: &str) -> Value {
    let link = w.link(path);
    let text = w.seen(path, link.as_deref());
    let mut line = accepted_line(path, text.as_deref(), "first");
    if let Some(to) = link.filter(|_| !stands_for_other(text.as_deref())) {
        line["link"] = json!(to);
    }
    // As in a first sight, the bytes of a file that is no text are kept here.
    let _ = w.keep_bytes(path, text.as_deref());
    line
}

/// The first sight for the lines of a log that the caller holds, for the append that carries an old state folder over.
pub fn first_texts(p: &Project, events: &[Value]) -> Vec<(String, Value)> {
    let q = copy::fold(events, &prefix_of(p));
    match watch_of(p, &q) {
        Some(w) => first_items(&w, &q),
        None => Vec::new(),
    }
}

/// The path of a file below the folder of the installed harness.
pub(crate) fn in_harness<'a>(w: &Watch, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(w.prefix.as_str())?
        .strip_prefix(".claude/")
}

/// Whether a text at `path` is the product's own, word for word: the file of this engine or of an earlier release, or the
/// title alone that `bf init` writes into the advisor's text. `prefix` is the factory's folder below the top. Nobody has to
/// accept such a text.
pub(crate) fn is_the_products(prefix: &str, path: &str, text: &str) -> bool {
    if path == advice_path(prefix) {
        let written = crate::strings::t("cli.init.advice_file", &[]);
        return watch::canon(prefix, path, Some(written)).as_deref() == Some(text);
    }
    let name = path
        .strip_prefix(prefix)
        .and_then(|p| p.strip_prefix(".claude/"));
    let hash = || util::sha256_hex(text.as_bytes());
    name.is_some_and(|name| crate::base::shipped::is_the_products(name, &hash()))
}

/// Whether the file at `path` is as the installer wrote it, by the installer's own list.
pub(crate) fn installed(w: &Watch, path: &str) -> bool {
    let Some(name) = in_harness(w, path) else {
        return false;
    };
    let harness = w.top.join(format!("{}.claude", w.prefix));
    let list = fs::read(harness.join(INSTALL_LIST)).unwrap_or_default();
    let list: Value = serde_json::from_slice(&list).unwrap_or_default();
    let Ok(now) = util::sha256_file(&w.top.join(path)) else {
        return false;
    };
    let mut files = list["files"].as_array().into_iter().flatten();
    // What the human kept in place of the shipped file is theirs, although the list names it.
    files.any(|f| f["path"] == name && f["sha256"] == now.as_str() && f["kept"].is_null())
}
