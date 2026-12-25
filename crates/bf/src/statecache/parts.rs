//! The part file of the state cache (C-49, D-228): `state.json` in `<intent state folder>/cache/`.
//!
//! A part is one line with the HMAC of the workspace key over the rest of the file, then the rest: a
//! JSON object that names the form, the engine version, the part, the space, the intent, the intent's
//! origin, the first event hash of the open log, the cached head and the time of the write, and holds the
//! body. The tag is checked before any parse. A part that is over the limit, that fails the tag, that
//! does not parse, or whose any identity field is not what the reader expects is thrown away (deleted),
//! so the next command rebuilds it from the files (TH-23). While the origin is `moving` no part is read,
//! written or deleted. A part is written to a new file and renamed into place under the intent log's
//! lock.

use super::key::{now_ns, Origin};
use crate::events::CachedHead;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// The form of a part; a part of another form is thrown away. The engine version of the envelope is the
/// crate's version, the same for every build, so this number is what keeps a part of an older build
/// out: every change of the shape of a part's body, or of what a part's body means, must bump it by hand.
pub const FORM: u32 = 12;

/// The largest part that is read or written.
pub const LIMIT: u64 = 64 * 1024 * 1024;

/// The name of the one part: the folded state of the intent's log.
const PART: &str = "state";

/// The folder of the intent's cache parts, in the intent's state folder, never under `factory/`.
pub fn cache_dir(p: &Project) -> PathBuf {
    p.intent_state_file("cache")
}

fn path_of(p: &Project) -> PathBuf {
    cache_dir(p).join(format!("{PART}.json"))
}

/// What a reader expects of a part: the identity of the intent it asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub space: String,
    pub intent: String,
    pub origin: Origin,
    /// The hash of the first event of the open log ("" when it has none).
    pub first_hash: String,
}

impl Identity {
    /// The identity of the intent in hand under an origin, with the first event hash of its open log
    /// read from the log's first line.
    pub fn of(p: &Project, origin: Origin) -> Identity {
        Identity {
            space: p.space().to_string(),
            intent: p.intent().to_string(),
            origin,
            first_hash: first_hash(p),
        }
    }
}

/// The hash of the first event of the open log of the intent in hand, "" when there is none.
pub fn first_hash(p: &Project) -> String {
    use std::io::{BufRead, BufReader};
    let Ok(f) = fs::File::open(p.log_path()) else {
        return String::new();
    };
    let mut line = String::new();
    let _ = BufReader::new(f).read_line(&mut line);
    serde_json::from_str::<Value>(&line)
        .ok()
        .and_then(|v| v["h"].as_str().map(str::to_string))
        .unwrap_or_default()
}

#[derive(Serialize, Deserialize)]
struct Head {
    count: u64,
    len: u64,
    last_hash: String,
    first_seq: u64,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    form: u32,
    version: String,
    part: String,
    space: String,
    intent: String,
    origin: Origin,
    first_hash: String,
    head: Head,
    written: u64,
    body: Value,
}

/// A part that held: the head it was written at, when it was written and its body.
#[derive(Clone, Debug)]
pub struct Cached {
    pub head: CachedHead,
    pub body: Value,
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Read a part. None when it is missing, when the origin is `moving` (the folder is left as found), or
/// when it fails any check, in which case the file is thrown away. Whether the log extends the head it
/// names is the caller's check (`events::load_tail`).
pub fn read(p: &Project, want: &Identity) -> Option<Cached> {
    if want.origin == Origin::Moving {
        return None;
    }
    let path = path_of(p);
    let meta = fs::metadata(&path).ok()?;
    let got = check(p, want, &path, meta.len());
    if got.is_none() {
        let _ = fs::remove_file(&path);
    }
    got
}

fn check(p: &Project, want: &Identity, path: &std::path::Path, len: u64) -> Option<Cached> {
    if len > LIMIT {
        return None;
    }
    let key = p.read_key()?;
    let mac = util::HmacKey::new(key.as_bytes());
    // Bounded: a file replaced since the metadata was read is not read whole whatever its size.
    use std::io::Read;
    let mut raw = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() as u64 > LIMIT {
        return None;
    }
    let cut = raw.iter().position(|b| *b == b'\n')?;
    let (given, body) = (&raw[..cut], &raw[cut + 1..]);
    // The tag first, before any parse.
    if mac.hex(body).as_bytes() != given {
        return None;
    }
    let e: Envelope = serde_json::from_slice(body).ok()?;
    let ok = e.form == FORM
        && e.version == version()
        && e.part == PART
        && e.space == want.space
        && e.intent == want.intent
        && e.origin == want.origin
        && e.first_hash == want.first_hash;
    ok.then_some(Cached {
        head: CachedHead {
            count: e.head.count,
            len: e.head.len,
            last_hash: e.head.last_hash,
            first_seq: e.head.first_seq,
        },
        body: e.body,
    })
}

/// Write a part for the head it was folded to, after the state it carries was applied. The write goes to
/// a new file renamed into place, under the intent log's lock. Nothing is written while the origin is
/// `moving`, with no key, with no state folder, or when the part would pass the limit (a stale part of
/// that name is then taken away). Returns whether a part was written; a part that cannot be written is no
/// failure: the next command rebuilds it.
pub fn write(p: &Project, id: &Identity, head: &CachedHead, body: Value) -> bool {
    write_part(p, id, head, body).is_some()
}

fn write_part(p: &Project, id: &Identity, head: &CachedHead, body: Value) -> Option<()> {
    if id.origin == Origin::Moving || !p.state_dir().is_dir() {
        return None;
    }
    let key = p.read_key()?;
    let env = Envelope {
        form: FORM,
        version: version().to_string(),
        part: PART.to_string(),
        space: id.space.clone(),
        intent: id.intent.clone(),
        origin: id.origin,
        first_hash: id.first_hash.clone(),
        head: Head {
            count: head.count,
            len: head.len,
            last_hash: head.last_hash.clone(),
            first_seq: head.first_seq,
        },
        written: now_ns(),
        body,
    };
    let bytes = serde_json::to_vec(&env).ok()?;
    let mac = util::HmacKey::new(key.as_bytes());
    let tag = mac.hex(&bytes);
    let mut out = tag.into_bytes();
    out.push(b'\n');
    out.extend_from_slice(&bytes);
    let path = path_of(p);
    let _lock =
        crate::lock::raw::intent_log(p, &crate::strings::t("lock.step.write_cache_part", &[]))
            .ok()?;
    if out.len() as u64 > LIMIT {
        let _ = fs::remove_file(&path);
        return None;
    }
    util::atomic_write(&path, &out).is_ok().then_some(())
}
