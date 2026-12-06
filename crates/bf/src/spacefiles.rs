//! The space folders (component C-13, D-12, D-64, D-65): the folders of rules, templates, knowledge
//! documents and code knowledge of a space under `factory/spaces/<space>/`, the accepted hash and
//! size of each file in force, and the one function every write into those files goes through.
//! A missing folder or file reads as empty and the engine never makes one by itself (R-9, D-64).
//!
//! The edit copy and the look at the files belong to `edit`, the reading of layers into briefs to
//! `layers`; this file declares both so their units change no other file.

pub mod edit;
pub mod layers;
pub mod rules;

pub use edit::{look, look_quiet, look_state};
pub use layers::brief_sections;

use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most files the files in force of a space may hold (H-11).
pub const MAX_FILES: usize = 1000;
/// The most bytes the files in force of a space may hold: 32 MiB (H-11).
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// The folders of a space that hold files in force: rules, templates, knowledge documents and code
/// knowledge (D-12, D-64, D-66).
pub const FOLDERS: [&str; 4] = ["rules", "templates", "documents", "code"];

/// The layers of the rules, one file each, in the fixed order of a brief (D-64).
pub const LAYERS: [&str; 9] = [
    "organisation",
    "team",
    "project",
    "idea",
    "requirements",
    "ui",
    "architecture",
    "plan",
    "build",
];

/// The folder of a space's files in force.
pub fn space_dir(p: &Project, space: &str) -> PathBuf {
    let mut l = p.layout.clone();
    l.space = space.to_string();
    l.space_git()
}

/// The folder where the engine keeps the text it wrote, by hash.
pub fn seen_dir(p: &Project, space: &str) -> PathBuf {
    space_dir(p, space).join("seen")
}

/// The path of a layer's file, relative to the space's folder.
pub fn layer_path(layer: &str) -> Option<String> {
    LAYERS.contains(&layer).then(|| format!("rules/{layer}.md"))
}

/// Whether a path is one the engine may write: relative, inside one of the folders, no dot parts.
pub fn path_ok(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    parts.len() >= 2
        && FOLDERS.contains(&parts[0])
        && parts
            .iter()
            .all(|x| !x.is_empty() && *x != "." && *x != ".." && !x.contains('\\'))
}

/// The accepted hash and size of one file in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub hash: String,
    pub size: u64,
}

/// The accepted hash and size of each file in force of a space, as the engine last wrote it, from
/// the state of the workspace log and with no walk of the disk (H-11, D-49).
pub fn accepted(p: &Project, space: &str) -> R<BTreeMap<String, Accepted>> {
    let st = events::workspace::replay_workspace(p)?;
    Ok(accepted_in(&st, space))
}

/// The same, from a state already replayed.
pub fn accepted_in(
    st: &events::workspace::WorkspaceState,
    space: &str,
) -> BTreeMap<String, Accepted> {
    let sizes = st.accepted_sizes.get(space);
    st.accepted
        .get(space)
        .map(|m| {
            m.iter()
                .map(|(path, hash)| {
                    let size = sizes.and_then(|s| s.get(path)).copied().unwrap_or(0);
                    (
                        path.clone(),
                        Accepted {
                            hash: hash.clone(),
                            size,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The accepted text of a file in force, kept by its hash, never read from the place it lies in.
pub fn accepted_text(p: &Project, space: &str, rel: &str) -> Option<Vec<u8>> {
    let a = accepted(p, space).ok()?;
    accepted_text_of(p, space, rel, &a)
}

/// The same, with the accepted files of the space already in hand.
pub fn accepted_text_of(
    p: &Project,
    space: &str,
    rel: &str,
    a: &BTreeMap<String, Accepted>,
) -> Option<Vec<u8>> {
    let want = a.get(rel)?;
    let bytes = std::fs::read(seen_dir(p, space).join(&want.hash)).ok()?;
    (util::sha256_hex(&bytes) == want.hash).then_some(bytes)
}

/// The accepted text of a layer, empty when the layer has none (a missing file is an empty layer).
pub fn layer_text(p: &Project, space: &str, layer: &str) -> String {
    layer_path(layer)
        .and_then(|rel| accepted_text(p, space, &rel))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// The regular files that lie in the folders of a space, with their sizes, walked without following
/// a link. A missing folder is empty. Links and files that are not regular are left out here.
pub fn files_on_disk(p: &Project, space: &str) -> Vec<(String, u64)> {
    let root = space_dir(p, space);
    let mut out = Vec::new();
    for f in FOLDERS {
        walk(&root, &root.join(f), &mut out);
    }
    out.sort();
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        let Ok(m) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if m.is_dir() {
            walk(root, &path, out);
        } else if m.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push((rel.to_string_lossy().replace('\\', "/"), m.len()));
            }
        }
    }
}

/// One change to a file in force: new bytes, or `None` to remove the file.
#[derive(Clone, Debug)]
pub struct Change {
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

impl Change {
    pub fn put(path: &str, bytes: Vec<u8>) -> Change {
        Change {
            path: path.to_string(),
            bytes: Some(bytes),
        }
    }
    pub fn remove(path: &str) -> Change {
        Change {
            path: path.to_string(),
            bytes: None,
        }
    }
}

/// The count and the bytes the files in force of a space would hold after the changes, from the
/// accepted sizes (T-15).
pub fn totals_after(accepted: &BTreeMap<String, Accepted>, changes: &[Change]) -> (usize, u64) {
    let mut sizes: BTreeMap<&str, u64> =
        accepted.iter().map(|(k, v)| (k.as_str(), v.size)).collect();
    for c in changes {
        match &c.bytes {
            Some(b) => {
                sizes.insert(&c.path, b.len() as u64);
            }
            None => {
                sizes.remove(c.path.as_str());
            }
        }
    }
    (sizes.len(), sizes.values().sum())
}

/// Refuse a change after which the files in force of the space would pass the limit (H-11).
pub fn check_limit(p: &Project, space: &str, changes: &[Change]) -> R<()> {
    check_limit_in(&accepted(p, space)?, changes)
}

/// The same, against accepted files already read.
pub fn check_limit_in(accepted: &BTreeMap<String, Accepted>, changes: &[Change]) -> R<()> {
    let (files, bytes) = totals_after(accepted, changes);
    if files > MAX_FILES || bytes > MAX_BYTES {
        return Err(from_key(
            "spacefiles.limit",
            &[
                ("files", &files.to_string()),
                ("bytes", &bytes.to_string()),
                ("max_files", &MAX_FILES.to_string()),
                ("max_bytes", &MAX_BYTES.to_string()),
            ],
        ));
    }
    Ok(())
}

/// What a write put in force, as the hashes and sizes the event carries.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub hashes: BTreeMap<String, String>,
    pub sizes: BTreeMap<String, u64>,
    pub removed: Vec<String>,
}

/// A folder of the way to a file that is a link or not a folder is refused; a missing one is made.
fn real_folders(root: &Path, rel: &str) -> R<()> {
    let mut cur = root.to_path_buf();
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    for part in parts {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(from_key("spacefiles.not_a_folder", &[("path", rel)])),
            Err(_) => std::fs::create_dir_all(&cur)?,
        }
    }
    Ok(())
}

/// The same check with nothing made: each folder on the way that exists must be a real folder. A
/// missing one passes, since a write makes it and a removal finds nothing there.
fn check_folders(root: &Path, rel: &str) -> R<()> {
    let mut cur = root.to_path_buf();
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    for part in parts {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(from_key("spacefiles.not_a_folder", &[("path", rel)])),
            Err(_) => return Ok(()),
        }
    }
    Ok(())
}

fn c_writes(changes: &[Change]) -> bool {
    changes.iter().any(|c| c.bytes.is_some())
}

/// The one function every write into the files in force goes through: a listing's acceptance, a rule's
/// block and the creation of a space. It checks the limit against the accepted sizes, writes each file
/// as a new file renamed over the old one in folders that are no links, keeps the text of each by its
/// hash, and appends the event the caller names with the hashes, sizes and removed paths added. The
/// caller holds the workspace lock, which the argument shows (H-11, T-15).
pub fn write(
    p: &Project,
    _lock: &crate::lock::EngineLock,
    space: &str,
    changes: &[Change],
    event_kind: &str,
    fields: Value,
) -> R<Written> {
    for c in changes {
        if !path_ok(&c.path) {
            return Err(from_key("spacefiles.bad_path", &[("path", &c.path)]));
        }
    }
    check_limit(p, space, changes)?;
    let root = space_dir(p, space);
    let seen = seen_dir(p, space);
    // Every refusal runs before the first byte is written: the folders of each change, a removal's
    // included, and the folder of the kept texts (D-65).
    for c in changes {
        check_folders(&root, &c.path)?;
    }
    if c_writes(changes) {
        check_folders(&root, "seen/x")?;
    }
    let mut w = Written::default();
    for c in changes {
        let target = root.join(&c.path);
        match &c.bytes {
            Some(bytes) => {
                real_folders(&root, &c.path)?;
                let hash = util::sha256_hex(bytes);
                let kept = seen.join(&hash);
                if !kept.is_file() {
                    util::atomic_write(&kept, bytes)?;
                }
                util::atomic_write(&target, bytes)?;
                w.hashes.insert(c.path.clone(), hash);
                w.sizes.insert(c.path.clone(), bytes.len() as u64);
            }
            None => {
                if std::fs::symlink_metadata(&target).is_ok() {
                    std::fs::remove_file(&target)?;
                }
                w.removed.push(c.path.clone());
            }
        }
    }
    let mut data: Map<String, Value> = match fields {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    data.insert("space".into(), json!(space));
    data.insert("hashes".into(), json!(w.hashes));
    data.insert("sizes".into(), json!(w.sizes));
    data.insert("removed".into(), json!(w.removed));
    events::append_to(
        p,
        &Scope::Workspace,
        Event::new(event_kind, Value::Object(data)),
    )?;
    Ok(w)
}

/// The copy a new space gets of the default space's organisation and stage layers, as changes taken
/// from the accepted text, so the copy passes the limit as any write does (R-20, D-65).
pub fn new_space_copy(p: &Project) -> Vec<Change> {
    let from = crate::store::layout::DEFAULT_SPACE;
    LAYERS
        .iter()
        .filter(|l| !matches!(**l, "team" | "project"))
        .filter_map(|l| {
            let rel = layer_path(l)?;
            accepted_text(p, from, &rel).map(|b| Change::put(&rel, b))
        })
        .collect()
}

/// What a space holds, for `bf space show`: each layer with whether it is empty.
pub fn layer_rows(p: &Project, space: &str) -> Vec<(String, bool)> {
    let acc = accepted(p, space).unwrap_or_default();
    LAYERS
        .iter()
        .map(|l| {
            let rel = layer_path(l).unwrap_or_default();
            (l.to_string(), acc.get(&rel).is_none_or(|a| a.size == 0))
        })
        .collect()
}
