//! Which lines of a log this machine's key sealed, and sealing a whole log again.

use super::kinds::lead::FIRST_SEAL;
use super::load::Log;
use crate::project::seal::event_hash;
use crate::refusal::R;
use crate::store::head::{self, Place};
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Which of these lines count. Each has a good seal for this log, stands there for the first time, and behind no line that
/// was written after it. A line that an engine of before wrote behind a damaged log can have a smaller number than the one
/// before, and then its time says so. A copy, or a line put elsewhere, is none.
pub(crate) fn lines_that_hold(p: &Project, place: Place, key: &str, events: &[Value]) -> Vec<bool> {
    let mut seals = Seals::new(key);
    let name = place.seal_name(p);
    let (mut seen, mut last, mut newest) = (BTreeSet::new(), 0, String::new());
    let each = events.iter().map(|e| {
        let named = e[head::PLACE_KEY].as_str() == name.as_deref();
        let first = e[FIRST_SEAL].as_str().or(e["h"].as_str()).unwrap_or("");
        let (seq, at) = (
            e["seq"].as_u64().unwrap_or(0),
            e["at"].as_str().unwrap_or(""),
        );
        let holds = named && seals.hold(e) && (seq > last || at >= newest.as_str());
        if !holds || !seen.insert(first.to_string()) {
            return false;
        }
        last = last.max(seq);
        if at > newest.as_str() {
            newest = at.to_string();
        }
        true
    });
    each.collect()
}

/// Tells the lines that a key sealed itself, each against the `prev` that it names. A line that stands there twice
/// counts once.
pub(crate) struct Seals<'a> {
    key: &'a str,
    seen: BTreeSet<String>,
}

impl<'a> Seals<'a> {
    pub(crate) fn new(key: &'a str) -> Seals<'a> {
        Seals {
            key,
            seen: BTreeSet::new(),
        }
    }

    pub(crate) fn hold(&mut self, e: &Value) -> bool {
        let seal = e["h"].as_str().unwrap_or("");
        let prev = e["prev"].as_str().unwrap_or("");
        let line = e.as_object().cloned().unwrap_or_default();
        event_hash(self.key, prev, &line) == seal && self.seen.insert(seal.to_string())
    }
}

/// How many lines from the start of a log are good: each sealed by this machine's key on the one before.
pub(crate) fn good_lines(p: &Project, events: &[Value]) -> usize {
    let Some(key) = p.read_key() else {
        return 0;
    };
    let (mut seals, mut prev) = (Seals::new(&key), "");
    let good = events.iter().take_while(|e| {
        let follows = e["prev"].as_str() == Some(prev) && seals.hold(e);
        prev = e["h"].as_str().unwrap_or("");
        follows
    });
    good.count()
}

/// Whether this machine's key sealed any of these lines.
pub(crate) fn any_line_holds(p: &Project, events: &[Value]) -> bool {
    p.read_key().is_some_and(|key| {
        let mut seals = Seals::new(&key);
        events.iter().any(|e| seals.hold(e))
    })
}

/// Write the log of a place again with every line sealed under `key`, and give the last hash.
pub(crate) fn chain_again(p: &Project, place: Place, log: &Log, key: &str) -> R<String> {
    let mut prev = String::new();
    let mut out = String::new();
    for (i, e) in log.events.iter().enumerate() {
        let mut m = e.as_object().cloned().unwrap_or_default();
        m.insert("seq".into(), json!(i as u64 + 1));
        m.insert("prev".into(), json!(prev));
        let h = event_hash(key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        out.push_str(&serde_json::to_string(&Value::Object(m))?);
        out.push('\n');
    }
    util::atomic_write(&place.log_path(p), out.as_bytes())?;
    Ok(prev)
}
