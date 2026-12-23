//! The memo of the look at a space's files (C-67): for each file found equal to its accepted text, the
//! stamp it had when it was read, kept in `look.stamps` in the space's folder of the state folder under
//! an HMAC tag made with the project key. A later look made with no lock takes a file whose stamp and
//! accepted hash equal the memo's as unchanged with no read. A write the engine did not make changes the
//! status change time of its file, so it is found as it is with no memo (T-15, H-11).

use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The form number of the memo; a memo of another form is not used.
const FORM: u64 = 1;
/// A stamp is kept only when both times are at least this far behind the start of the look (D-228).
const SETTLED_NS: i64 = 2_000_000_000;

/// What the look sees of a file before it reads its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub size: u64,
    pub mtime: i64,
    pub ctime: i64,
    pub ino: u64,
    pub dev: u64,
}

impl Stamp {
    pub(super) fn of(m: &std::fs::Metadata) -> Stamp {
        Stamp {
            size: m.len(),
            mtime: m.mtime() * 1_000_000_000 + m.mtime_nsec(),
            ctime: m.ctime() * 1_000_000_000 + m.ctime_nsec(),
            ino: m.ino(),
            dev: m.dev(),
        }
    }
}

/// A stamp and the accepted hash the file was found equal to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub stamp: Stamp,
    pub hash: String,
}

/// One look's use of a space's memo.
pub(super) struct Look {
    old: BTreeMap<String, Entry>,
    start: i64,
    key: String,
    file: PathBuf,
    /// The entries of this look, for the files found equal and settled.
    fresh: Mutex<BTreeMap<String, Entry>>,
}

fn now_ns() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

fn body_of(entries: &BTreeMap<String, Entry>) -> String {
    let rows: Vec<Value> = entries
        .iter()
        .map(|(path, e)| {
            json!([
                path,
                e.stamp.size,
                e.stamp.mtime,
                e.stamp.ctime,
                e.stamp.ino,
                e.stamp.dev,
                e.hash
            ])
        })
        .collect();
    json!({"form": FORM, "entries": rows}).to_string()
}

fn read_memo(file: &Path, key: &str) -> BTreeMap<String, Entry> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return BTreeMap::new();
    };
    let Some((tag, body)) = text.split_once('\n') else {
        return BTreeMap::new();
    };
    if util::hmac_sha256_hex(key.as_bytes(), body.as_bytes()) != tag {
        return BTreeMap::new();
    }
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return BTreeMap::new();
    };
    if v["form"].as_u64() != Some(FORM) {
        return BTreeMap::new();
    }
    let mut out = BTreeMap::new();
    for row in v["entries"].as_array().into_iter().flatten() {
        let Some(r) = row.as_array() else { continue };
        let (Some(path), Some(size), Some(mtime), Some(ctime), Some(ino), Some(dev), Some(hash)) = (
            r.first().and_then(Value::as_str),
            r.get(1).and_then(Value::as_u64),
            r.get(2).and_then(Value::as_i64),
            r.get(3).and_then(Value::as_i64),
            r.get(4).and_then(Value::as_u64),
            r.get(5).and_then(Value::as_u64),
            r.get(6).and_then(Value::as_str),
        ) else {
            continue;
        };
        out.insert(
            path.to_string(),
            Entry {
                stamp: Stamp {
                    size,
                    mtime,
                    ctime,
                    ino,
                    dev,
                },
                hash: hash.to_string(),
            },
        );
    }
    out
}

impl Look {
    /// The memo of a space, for a look made with no lock. Without the project key there is none.
    pub(super) fn open(p: &Project, space_state: &Path) -> Option<Look> {
        let key = p.read_key()?;
        let file = space_state.join("look.stamps");
        Some(Look {
            old: read_memo(&file, &key),
            start: now_ns(),
            key,
            file,
            fresh: Mutex::new(BTreeMap::new()),
        })
    }

    /// Whether the file's stamp and accepted hash both equal the memo's.
    pub(super) fn unchanged(&self, rel: &str, stamp: &Stamp, accepted: &str) -> bool {
        self.old
            .get(rel)
            .is_some_and(|e| e.stamp == *stamp && e.hash == accepted)
    }

    /// The entry for a file found equal to `accepted`, when its stamp is settled (both times at least
    /// 2 seconds before the start of the look).
    pub(super) fn entry(&self, stamp: Stamp, accepted: &str) -> Option<Entry> {
        (stamp.mtime <= self.start - SETTLED_NS && stamp.ctime <= self.start - SETTLED_NS).then(
            || Entry {
                stamp,
                hash: accepted.to_string(),
            },
        )
    }

    pub(super) fn keep(&self, rel: &str, e: Entry) {
        if let Ok(mut f) = self.fresh.lock() {
            f.insert(rel.to_string(), e);
        }
    }

    /// Writes the memo, atomically, when an entry was added, changed or dropped.
    pub(super) fn finish(&self) {
        hold_for_a_test();
        let Ok(fresh) = self.fresh.lock() else { return };
        if *fresh == self.old {
            return;
        }
        let body = body_of(&fresh);
        let tag = util::hmac_sha256_hex(self.key.as_bytes(), body.as_bytes());
        let _ = util::atomic_write(&self.file, format!("{tag}\n{body}").as_bytes());
    }
}

/// The one point where a test holds a look: between the read of the files and the write of the memo. A test
/// build that finds `BF_HOLD_AT=look.stamps` names the point on standard error and waits until its input ends.
/// Any other build has nothing here.
fn hold_for_a_test() {
    #[cfg(feature = "test_seam")]
    {
        const POINT: &str = "look.stamps";
        if std::env::var("BF_HOLD_AT").is_ok_and(|v| v == POINT) {
            eprintln!("{POINT}");
            let mut rest = Vec::new();
            let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut rest);
        }
    }
}
