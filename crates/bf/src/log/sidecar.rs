//! The snapshot files beside a log (C-48, TH-29): a snapshot sits in a file named by its SHA-256 alone.
//! The path comes from the hash and nothing else, the file is opened without following a link, and
//! only a file whose bytes hash to its name is accepted. The whole check and the writers of snapshot
//! files share these three rules.

use crate::store::head::Place;
use crate::store::Project;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

/// The event fields that name a snapshot file, one for each kind that carries a snapshot (C-56): the
/// field holds the SHA-256 and the length of the snapshot's bytes.
pub(crate) const FILE_FIELDS: [&str; 3] = ["snapshot_file", "changes_file", "content_file"];

/// Whether an event names a snapshot file.
pub(crate) fn names_a_file(ev: &Value) -> bool {
    FILE_FIELDS.iter().any(|f| ev.get(f).is_some())
}

/// The folder of the snapshot files of a place's log.
pub(crate) fn dir(p: &Project, place: Place) -> PathBuf {
    place
        .log_path(p)
        .parent()
        .map(|d| d.join("snapshots"))
        .unwrap_or_else(|| PathBuf::from("snapshots"))
}

/// A hash is 64 lower-case hex digits, nothing else (no separator, no dot, no link name).
pub(crate) fn is_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The path of the snapshot file of a hash, `snapshots/<first two hex>/<sha256>.json`, none for a text
/// that is not a hash.
pub(crate) fn path_of(p: &Project, place: Place, hash: &str) -> Option<PathBuf> {
    is_hash(hash).then(|| dir(p, place).join(&hash[..2]).join(format!("{hash}.json")))
}

/// Open a file for reading without following a link at its last step.
pub(crate) fn open_plain(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        if std::fs::symlink_metadata(path)?.file_type().is_symlink() {
            return Err(std::io::Error::other("link"));
        }
        std::fs::File::open(path)
    }
}

/// The bytes of a snapshot file, only when it is a plain file (and its two-hex folder no link) whose
/// hash is `hash` and whose length is `length`. The error is the message of what is wrong.
pub(crate) fn read_checked(
    p: &Project,
    place: Place,
    hash: &str,
    length: u64,
) -> Result<Vec<u8>, String> {
    let missing = || crate::strings::t("events.whole.snapshot_missing", &[("hash", hash)]);
    let path = path_of(p, place, hash).ok_or_else(missing)?;
    let sub = path.parent().ok_or_else(missing)?;
    if !std::fs::symlink_metadata(sub)
        .map(|m| m.is_dir())
        .unwrap_or(false)
    {
        return Err(missing());
    }
    let mut f = open_plain(&path).map_err(|_| missing())?;
    if !f.metadata().map(|m| m.is_file()).unwrap_or(false) {
        return Err(missing());
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|_| missing())?;
    if bytes.len() as u64 != length || crate::util::sha256_hex(&bytes) != hash {
        return Err(crate::strings::t(
            "events.whole.snapshot_changed",
            &[("hash", hash)],
        ));
    }
    Ok(bytes)
}

/// The first snapshot file an event of the list names that is missing or changed, as a message.
pub(crate) fn check_events(p: &Project, place: Place, events: &[Value]) -> Option<String> {
    for ev in events {
        for field in FILE_FIELDS {
            let Some(v) = ev.get(field) else { continue };
            let hash = v.get("sha256").and_then(|h| h.as_str());
            let length = v.get("length").and_then(|l| l.as_u64());
            let (Some(hash), Some(length)) = (hash, length) else {
                return Some(crate::strings::t(
                    "events.whole.snapshot_missing",
                    &[("hash", field)],
                ));
            };
            if let Err(e) = read_checked(p, place, hash, length) {
                return Some(e);
            }
        }
    }
    None
}
