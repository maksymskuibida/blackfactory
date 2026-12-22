//! The origin of an intent and the key of a file (C-49, D-228).
//!
//! The origin names where the intent's items lie: `flat` (the old layout), `moving` (the move of C-55 has
//! begun and has not finished), `moved` (finished) or `folder` (an intent that was never flat). A part
//! names the origin it was written under and is thrown away under any other, and no part is read or
//! written while the origin is `moving`.
//!
//! The key of a file is its size, change time with nanoseconds and inode. A file whose change time is not
//! at least two seconds older than the time of the walk that saw it may be rewritten at the same size in
//! the same tick of the file system clock, so the walk keeps a hash of its content, reads it in full on
//! the next walk and compares.

use crate::store::layout;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The name of the marker C-55 writes in the first intent's folder while the move runs and leaves
/// after it.
pub const MOVE_MARKER: &str = "moved-from-flat";

/// A file whose change time is not at least this much older than the walk is read in full.
pub const RACY_MARGIN_SECS: u64 = 2;

const RACY_MARGIN_NS: u64 = RACY_MARGIN_SECS * 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Flat,
    Moving,
    Moved,
    Folder,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Flat => "flat",
            Origin::Moving => "moving",
            Origin::Moved => "moved",
            Origin::Folder => "folder",
        }
    }
}

/// The path of the marker of the move: in the folder of the first intent after the move.
pub fn marker_path(p: &Project) -> PathBuf {
    layout::workspace_git(&p.root)
        .join("spaces")
        .join(layout::DEFAULT_SPACE)
        .join("intents")
        .join(layout::FIRST_INTENT)
        .join(MOVE_MARKER)
}

/// The origin of the intent in hand, from the marker, the sequence of the first `intent.moved` of the
/// workspace state (`moved_first`) and the layout.
pub fn origin_with(p: &Project, moved_first: Option<u64>) -> Origin {
    if marker_path(p).exists() {
        if moved_first.is_none() {
            Origin::Moving
        } else {
            Origin::Moved
        }
    } else if p.layout.is_flat() {
        Origin::Flat
    } else {
        Origin::Folder
    }
}

/// The origin, read from the workspace state the command's context holds.
pub fn origin(cx: &mut super::Cx) -> Origin {
    cx.origin()
}

/// The key of a file: its size, change time in nanoseconds and inode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileKey {
    pub size: u64,
    pub ctime: i64,
    pub ino: u64,
}

/// The key of the file at `path`, none when it is not a file.
pub fn file_key(path: &Path) -> Option<FileKey> {
    let m = fs::metadata(path).ok()?;
    m.is_file().then(|| key_of(&m))
}

#[cfg(unix)]
fn key_of(m: &fs::Metadata) -> FileKey {
    use std::os::unix::fs::MetadataExt;
    FileKey {
        size: m.size(),
        ctime: m
            .ctime()
            .saturating_mul(1_000_000_000)
            .saturating_add(m.ctime_nsec()),
        ino: m.ino(),
    }
}

#[cfg(not(unix))]
fn key_of(m: &fs::Metadata) -> FileKey {
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    FileKey {
        size: m.len(),
        ctime: t,
        ino: 0,
    }
}

/// The key of a file from metadata already read (a symbolic link's own, when it was read so).
pub fn file_key_of(m: &fs::Metadata) -> FileKey {
    key_of(m)
}

/// Now, in nanoseconds since the epoch.
pub fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Whether a change time is not at least the margin older than `at`: the same-tick rule.
pub fn racy(ctime: i64, at: u64) -> bool {
    let at = at as i128;
    at - (ctime as i128) < RACY_MARGIN_NS as i128
}

/// What a walk keeps of one file: its key, and a hash of its content when it was racy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub key: FileKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// The facts of the files of one folder: where each lay at the time of a walk, by path relative to the
/// folder, and that time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub at: u64,
    pub files: BTreeMap<String, Entry>,
}

/// What one stat walk found against the cached facts.
#[derive(Clone, Debug, Default)]
pub struct Walk {
    /// The facts now, to be kept in the next part.
    pub facts: Facts,
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// There was no cached facts to compare with.
    pub cold: bool,
}

impl Walk {
    /// Whether any file was changed, added or removed, or there was nothing to compare with.
    pub fn moved(&self) -> bool {
        self.cold || !(self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty())
    }

    /// The files a command reads: the changed and the added.
    pub fn to_read(&self) -> impl Iterator<Item = &String> {
        self.changed.iter().chain(self.added.iter())
    }
}

fn files_under(dir: &Path, rel: &str, skip: &[&str], out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // A file being written is no input; it is renamed into its name when whole.
        if name.contains(".tmp") || (rel.is_empty() && skip.contains(&name.as_str())) {
            continue;
        }
        let path = e.path();
        let rel = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        match e.file_type() {
            Ok(t) if t.is_dir() => files_under(&path, &rel, skip, out),
            Ok(t) if t.is_file() => out.push((rel, path)),
            _ => {}
        }
    }
}

fn hash_of(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|b| util::sha256_hex(&b))
}

/// One stat walk of a folder against the cached facts (none: there is no part to compare with, and every
/// file is added). A file whose key equals its cached key is unchanged, except one that was racy at the
/// cached walk: it is read in full and its content compared. A file whose change time is not two seconds
/// older than this walk keeps a hash of its content in the new facts.
pub fn walk(dir: &Path, cached: Option<&Facts>) -> Walk {
    walk_at(dir, cached, now_ns())
}

/// `walk` with the time of the walk given.
pub fn walk_at(dir: &Path, cached: Option<&Facts>, at: u64) -> Walk {
    crate::loadstats::bump(crate::loadstats::Kind::StatWalks, 1);
    stat_dir(dir, cached, at, &[])
}

/// The walk of a folder that counts nothing: the context counts the walk of both folders as one (R-111
/// counts a walk as one listing of the record and receipt folders), and a read of every file as a scan.
/// `skip` names top-level entries of the folder that are left out.
pub fn stat_dir(dir: &Path, cached: Option<&Facts>, at: u64, skip: &[&str]) -> Walk {
    let mut found = Vec::new();
    files_under(dir, "", skip, &mut found);
    found.sort();
    let mut out = Walk {
        facts: Facts {
            at,
            files: BTreeMap::new(),
        },
        cold: cached.is_none(),
        ..Walk::default()
    };
    for (rel, path) in found {
        let Some(key) = file_key(&path) else {
            continue;
        };
        let now_racy = racy(key.ctime, at);
        let mut hash = if now_racy { hash_of(&path) } else { None };
        match cached.and_then(|c| c.files.get(&rel)) {
            None => out.added.push(rel.clone()),
            Some(old) if old.key != key => out.changed.push(rel.clone()),
            Some(old) => {
                if let Some(was) = &old.hash {
                    // Racy when last seen: only its content says whether it changed.
                    let now = hash.clone().or_else(|| hash_of(&path));
                    if now.as_ref() != Some(was) {
                        out.changed.push(rel.clone());
                    }
                    if now_racy {
                        hash = now;
                    }
                }
            }
        }
        out.facts.files.insert(rel, Entry { key, hash });
    }
    if let Some(c) = cached {
        for gone in c.files.keys() {
            if !out.facts.files.contains_key(gone) {
                out.removed.push(gone.clone());
            }
        }
    }
    out
}

/// The walk of the intent's record folder. A record found changed, added or removed, or a walk with no
/// cached facts, moves the intent's guard input counter `inputs.gen` (D-232).
pub fn walk_records(p: &Project, cached: Option<&Facts>) -> io::Result<Walk> {
    let w = walk(&p.records_dir(), cached);
    if w.moved() {
        crate::inputsgen::move_inputs(p)?;
    }
    Ok(w)
}

/// The walk of the intent's receipt folder. It moves no counter: `receipts.gen` is moved by the receipt's
/// own writer.
pub fn walk_receipts(p: &Project, cached: Option<&Facts>) -> Walk {
    walk(&p.receipts_dir(), cached)
}
