//! The per-file ids of the code knowledge note (component C-33, requirements R-100 and R-101, decision
//! D-203): the git object id of each file an entry was read from, kept beside the note in
//! `code/<repo>.files.toml`, keyed by part, entry name and path. An entry is stale when a file of it has
//! no id for it, is gone from the main branch or has another id there. A put sets an entry's id for a path
//! only when it read that path, so a focused rescan never vouches for a file it did not read.

use super::note::{Note, COVERAGE};
use super::rescan::{norm, Scan};
use super::Stale;
use crate::gitx;
use crate::strings::t;
use std::collections::BTreeMap;
use std::path::Path;

/// The word of a coverage entry that has no id and is never stale: the file was left out.
const LEFT_OUT: &str = "left out";

/// How many times the ids of a tree were read from git. A test counts them (T-19).
#[cfg(feature = "test_seam")]
pub static LS_TREE_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The object ids of every file and folder of one commit, by path: one `git ls-tree -r -t`.
#[derive(Clone, Debug, Default)]
pub struct Tree(BTreeMap<String, String>);

impl Tree {
    /// The ids of the commit `rev` in the repository at `dir`. A folder that is no repository, a commit that
    /// does not exist and an empty repository give an empty tree.
    pub fn of(dir: &Path, rev: &str) -> Tree {
        if rev.is_empty() {
            return Tree::default();
        }
        #[cfg(feature = "test_seam")]
        LS_TREE_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let out = match gitx::run(dir, &["ls-tree", "-r", "-t", "-z", rev], &[]) {
            Ok(o) if o.ok => o.stdout,
            _ => return Tree::default(),
        };
        Tree::parse(&out)
    }

    /// The tree an answer of `git ls-tree -z` gives: `<mode> <type> <id>` a tab and the path, each entry
    /// ended by a NUL.
    pub fn parse(out: &str) -> Tree {
        let mut m = BTreeMap::new();
        for rec in out.split('\0').filter(|r| !r.is_empty()) {
            let Some((head, path)) = rec.split_once('\t') else {
                continue;
            };
            let id = head.split(' ').nth(2).unwrap_or("");
            if !id.is_empty() {
                m.insert(path.to_string(), id.to_string());
            }
        }
        Tree(m)
    }

    pub fn from_pairs<I: IntoIterator<Item = (S, S)>, S: Into<String>>(pairs: I) -> Tree {
        Tree(
            pairs
                .into_iter()
                .map(|(p, i)| (p.into(), i.into()))
                .collect(),
        )
    }

    pub fn get(&self, path: &str) -> Option<&String> {
        self.0.get(path)
    }
}

/// The ids kept for a note: part, entry name, path, id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ids(BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>);

impl Ids {
    /// The ids a file of ids holds. A file that does not parse holds none, so every entry is stale.
    pub fn parse(text: &str) -> Ids {
        Ids(toml::from_str(text).unwrap_or_default())
    }

    /// The text of the file of ids.
    pub fn render(&self) -> String {
        let body = toml::to_string(&self.0).unwrap_or_default();
        format!("{}\n{body}", t("knowledge.ids.header", &[]))
    }

    pub fn get(&self, part: &str, entry: &str, path: &str) -> Option<&String> {
        self.0.get(part)?.get(entry)?.get(path)
    }

    /// Give an entry's path an id.
    pub fn set(&mut self, part: &str, entry: &str, path: &str, id: &str) {
        self.0
            .entry(part.to_string())
            .or_default()
            .entry(entry.to_string())
            .or_default()
            .insert(path.to_string(), id.to_string());
    }

    /// How many ids the file holds.
    pub fn len(&self) -> usize {
        self.0
            .values()
            .flat_map(|p| p.values())
            .map(|e| e.len())
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Whether the put read the path: it is a path the put read or lies under a folder it read. A folder it read
/// only a file of was not read as a whole. `read` is what `next_ids` works out once: a focused rescan's own
/// list, or for a full scan the files of the coverage entries read deeply or skimmed. No arm gives yes for
/// every path.
fn read_by(read: &[String], path: &str) -> bool {
    read.iter().any(|r| {
        path == r
            || path
                .strip_prefix(r.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// The paths the put read. A focused rescan read the paths it names. A full scan read the files of every
/// coverage entry of the new note whose read word is `deeply` or `skimmed`; a file it lists as left out, or
/// does not list, it did not read (R-100, acceptance 11).
fn read_paths(scan: &Scan, new: &Note) -> Vec<String> {
    match scan {
        Scan::Focused(read) => read.clone(),
        Scan::Full => new.parts[COVERAGE]
            .entries
            .iter()
            .filter(|e| matches!(e.read.as_deref(), Some("deeply") | Some("skimmed")))
            .flat_map(|e| e.files.iter().map(|f| norm(f)))
            .collect(),
    }
}

/// The ids after a put: for each entry of the new note and each of its paths, the id of the commit the put
/// read when the put read that path, else the entry's own old id of it, else none. A full scan reads only
/// the paths its coverage lists as read deeply or skimmed, so every other path keeps its old id or gets
/// none. An entry never takes the id another entry holds for a path, and a coverage entry left out has none.
pub fn next_ids(old: &Ids, new: &Note, scan: &Scan, tree: &Tree) -> Ids {
    let read = read_paths(scan, new);
    let mut out = Ids::default();
    for (i, part) in new.parts.iter().enumerate() {
        for e in &part.entries {
            if i == COVERAGE && e.read.as_deref() == Some(LEFT_OUT) {
                continue;
            }
            for f in &e.files {
                let path = norm(f);
                let id = if read_by(&read, &path) {
                    tree.get(&path)
                } else {
                    old.get(part.name, &e.name, &path)
                };
                if let Some(id) = id {
                    out.set(part.name, &e.name, &path, id);
                }
            }
        }
    }
    out
}

/// Why a file makes an entry stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    /// The file is gone from the main branch, so it can only be named in a rescan's list, not read.
    Gone,
    /// The entry has no id for the file.
    NoId,
    /// The file has another id on the main branch than the entry's.
    Changed,
}

impl Cause {
    fn word(self) -> String {
        t(
            match self {
                Cause::Gone => "knowledge.cause.gone",
                Cause::NoId => "knowledge.cause.no_id",
                Cause::Changed => "knowledge.cause.changed",
            },
            &[],
        )
    }
}

/// The stale entries of a note against the main branch's tree, in the order of the note.
pub fn stale(repo: &str, note: &Note, ids: &Ids, tree: &Tree) -> Vec<Stale> {
    let mut out = Vec::new();
    for (i, part) in note.parts.iter().enumerate() {
        for e in &part.entries {
            if i == COVERAGE && e.read.as_deref() == Some(LEFT_OUT) {
                continue;
            }
            let mut files: Vec<(String, Cause)> = Vec::new();
            for f in &e.files {
                let path = norm(f);
                let cause = match (tree.get(&path), ids.get(part.name, &e.name, &path)) {
                    (None, _) => Cause::Gone,
                    (Some(_), None) => Cause::NoId,
                    (Some(now), Some(then)) if now != then => Cause::Changed,
                    _ => continue,
                };
                if !files.iter().any(|(p, _)| *p == path) {
                    files.push((path, cause));
                }
            }
            if files.is_empty() {
                continue;
            }
            let same = files.iter().all(|(_, c)| *c == files[0].1);
            let cause = if same {
                files[0].1.word()
            } else {
                files
                    .iter()
                    .map(|(p, c)| t("knowledge.cause.file", &[("file", p), ("cause", &c.word())]))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            out.push(Stale {
                repo: repo.to_string(),
                part: part.name.to_string(),
                entry: e.name.clone(),
                files: files.into_iter().map(|(p, _)| p).collect(),
                cause,
            });
        }
    }
    out
}
