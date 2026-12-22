//! The rescan of the code knowledge note (component C-33, requirement R-100): the old note, the new note and
//! what the put read, judged entry by entry, matched by part and name.
//!
//! A put says what it read: the files of a focused rescan (`--read`), or a full scan (`--full`). Against
//! the files of a focused rescan each entry of the old note is one of three kinds, judged by its list of
//! files in the old note:
//!
//! - on no rescan file: it stays byte for byte;
//! - on rescan files alone: it may be kept, changed or dropped;
//! - on a rescan file and other files: it may be reworded, keeps the other files and cannot be dropped.
//!
//! An added entry names a rescan file, and a gone file on the list is kept in no entry. A full scan may drop
//! an entry only when its coverage lists account for every file of it still in the repository, and a focused
//! rescan over a note with no entries is refused.

use super::note::{Entry, Note, COVERAGE};
use crate::gitx;
use crate::refusal::{from_key, R};
use std::collections::BTreeSet;
use std::path::Path;

/// What a put says it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scan {
    /// A full scan: its coverage lists show what it read and what it left out.
    Full,
    /// A focused rescan of these paths, a path of a file gone from the main branch included.
    Focused(Vec<String>),
}

impl Scan {
    /// The scan a put's flags state: the refusal when it states neither or both, or a path that does not lie
    /// inside the repository.
    pub fn from_flags(repo: &str, read: &[String], full: bool) -> R<Scan> {
        if full && !read.is_empty() {
            return Err(from_key("knowledge.read.both", &[("repo", repo)]));
        }
        if full {
            return Ok(Scan::Full);
        }
        if read.is_empty() {
            return Err(from_key("knowledge.read.none", &[("repo", repo)]));
        }
        let mut paths: Vec<String> = Vec::new();
        for r in read {
            let p = norm(r);
            let bad = p.is_empty()
                || r.starts_with('/')
                || p.split('/').any(|x| x == ".." || x.is_empty())
                || p.contains('\0');
            if bad {
                return Err(from_key(
                    "knowledge.read.path",
                    &[("repo", repo), ("path", r)],
                ));
            }
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
        Ok(Scan::Focused(paths))
    }

    /// The word the put's answer gives for the kind of scan.
    pub fn word(&self) -> &'static str {
        match self {
            Scan::Full => "full",
            Scan::Focused(_) => "focused",
        }
    }
}

/// A path as the note and the flags write it, without a leading `./` or a trailing slash.
pub fn norm(p: &str) -> String {
    let p = p.trim();
    let p = p.strip_prefix("./").unwrap_or(p);
    p.trim_end_matches('/').to_string()
}

fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether a path is the read path or lies under it, when it is a folder.
fn is_read(path: &str, read: &str) -> bool {
    path == read || under(path, read)
}

/// Whether an entry's path is on a read path: the same, inside it, or the folder that holds it.
fn covers(path: &str, read: &str) -> bool {
    is_read(path, read) || under(read, path)
}

/// The files of the copy the writer read, as paths of its commit. A folder holds the paths under it.
#[derive(Clone, Debug, Default)]
pub struct Files(BTreeSet<String>);

impl Files {
    /// The files of the commit the copy stands at; none for a folder that is no git copy.
    pub fn of_copy(dir: &Path) -> Files {
        if !dir.join(".git").exists() {
            return Files::default();
        }
        let out =
            gitx::must(dir, &["ls-tree", "-r", "-z", "--name-only", "HEAD"]).unwrap_or_default();
        Files(
            out.split('\0')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect(),
        )
    }

    pub fn from_paths<I: IntoIterator<Item = S>, S: Into<String>>(paths: I) -> Files {
        Files(paths.into_iter().map(Into::into).collect())
    }

    /// Whether the copy holds the path, as a file or as a folder with a file under it.
    pub fn holds(&self, path: &str) -> bool {
        self.0.contains(path) || self.blobs_under(path).next().is_some()
    }

    /// The files at the path: the file itself, or the files under the folder.
    fn blobs_under<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a String> + 'a {
        self.0.iter().filter(move |f| is_read(f, path))
    }
}

fn paths_of(e: &Entry) -> Vec<String> {
    e.files.iter().map(|f| norm(f)).collect()
}

/// Judge the new note against the old one and what the put read: the first fault is refused with the
/// four-part refusal naming the part and the entry.
pub fn judge(repo: &str, old: &Note, new: &Note, scan: &Scan, files: &Files) -> R<()> {
    match scan {
        Scan::Full => full(repo, old, new, files),
        Scan::Focused(read) => focused(repo, old, new, read, files),
    }
}

fn find<'a>(part: &'a [Entry], name: &str) -> Option<&'a Entry> {
    part.iter().find(|e| e.name == name)
}

fn focused(repo: &str, old: &Note, new: &Note, read: &[String], files: &Files) -> R<()> {
    if old.parts.iter().all(|p| p.entries.is_empty()) {
        return Err(from_key("knowledge.rescan.empty", &[("repo", repo)]));
    }
    let list = read.join(", ");
    let gone: Vec<&String> = read.iter().filter(|r| !files.holds(r)).collect();
    for (i, part) in old.parts.iter().enumerate() {
        for e in &part.entries {
            let paths = paths_of(e);
            let at = |key: &str, file: &str| {
                from_key(
                    key,
                    &[
                        ("repo", repo),
                        ("part", part.name),
                        ("entry", &e.name),
                        ("file", file),
                        ("read", &list),
                    ],
                )
            };
            let now = find(&new.parts[i].entries, &e.name);
            let touched = paths.iter().any(|p| read.iter().any(|r| covers(p, r)));
            if !touched {
                match now {
                    None => return Err(at("knowledge.rescan.dropped_other", "")),
                    Some(n) if n.text != e.text => {
                        return Err(at("knowledge.rescan.changed_other", ""))
                    }
                    Some(_) => {}
                }
                continue;
            }
            // The files of the entry that the rescan did not read: a folder that it read a file of is one.
            let outside = paths
                .iter()
                .filter(|p| !read.iter().any(|r| is_read(p, r)))
                .collect::<Vec<_>>();
            match now {
                None => {
                    if let Some(f) = outside.first() {
                        return Err(at("knowledge.rescan.dropped_mixed", f));
                    }
                }
                Some(n) => {
                    let kept = paths_of(n);
                    if let Some(f) = outside.iter().find(|f| !kept.contains(f)) {
                        return Err(at("knowledge.rescan.lost_file", f));
                    }
                }
            }
        }
    }
    for (i, part) in new.parts.iter().enumerate() {
        for n in &part.entries {
            let paths = paths_of(n);
            let at = |key: &str, file: &str| {
                from_key(
                    key,
                    &[
                        ("repo", repo),
                        ("part", part.name),
                        ("entry", &n.name),
                        ("file", file),
                        ("read", &list),
                    ],
                )
            };
            if let Some(f) = paths.iter().find(|p| gone.iter().any(|g| is_read(p, g))) {
                return Err(at("knowledge.rescan.gone_kept", f));
            }
            let added = find(&old.parts[i].entries, &n.name).is_none();
            if added && !paths.iter().any(|p| read.iter().any(|r| covers(p, r))) {
                return Err(at("knowledge.rescan.added", ""));
            }
        }
    }
    Ok(())
}

fn full(repo: &str, old: &Note, new: &Note, files: &Files) -> R<()> {
    let listed: Vec<String> = new.parts[COVERAGE]
        .entries
        .iter()
        .flat_map(paths_of)
        .collect();
    for (i, part) in old.parts.iter().enumerate() {
        for e in &part.entries {
            if find(&new.parts[i].entries, &e.name).is_some() {
                continue;
            }
            for p in paths_of(e) {
                if let Some(f) = files
                    .blobs_under(&p)
                    .find(|f| !listed.iter().any(|c| is_read(f, c)))
                {
                    return Err(from_key(
                        "knowledge.rescan.full_dropped",
                        &[
                            ("repo", repo),
                            ("part", part.name),
                            ("entry", &e.name),
                            ("file", f),
                        ],
                    ));
                }
            }
        }
    }
    Ok(())
}
