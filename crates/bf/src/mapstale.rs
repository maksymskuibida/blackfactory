//! `bf map stale`: whether the unit map is behind the log, answered in a few milliseconds.
//!
//! The answer needs four facts from the log: the position of the latest event that changes the map,
//! the position of the latest publish of the `map` page, whether a map page is recorded, and whether
//! the plan gate is open or approved. They are kept in a small file in the project's state folder,
//! beside the head. A call reads only the part of the log after the position the file covers, and
//! checks the result against the head (event count and last hash). A missing, unreadable or
//! mismatching file, a log that is shorter than the file says, and any gate event after it send the
//! call back to one full replay, which rewrites the file. The file holds no secret; it lives outside the project, as the head does.

use crate::events::{self, changes_map, Words};
use crate::refusal::R;
use crate::store::Project;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

/// What the cache file holds: the log up to `offset` bytes, `count` events, ending in `last_hash`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Cache {
    offset: u64,
    count: u64,
    last_hash: String,
    changed_seq: u64,
    published_seq: Option<u64>,
    has_map_page: bool,
    map_url: String,
    live_rev: u64,
    plan_gate_live: bool,
}

impl Cache {
    fn to_json(&self) -> Value {
        json!({
            "offset": self.offset, "count": self.count, "last_hash": self.last_hash,
            "changed_seq": self.changed_seq, "published_seq": self.published_seq,
            "has_map_page": self.has_map_page, "map_url": self.map_url, "live_rev": self.live_rev, "plan_gate_live": self.plan_gate_live,
        })
    }
    fn from_json(v: &Value) -> Option<Cache> {
        Some(Cache {
            offset: v["offset"].as_u64()?,
            count: v["count"].as_u64()?,
            last_hash: v["last_hash"].as_str()?.to_string(),
            changed_seq: v["changed_seq"].as_u64()?,
            published_seq: v["published_seq"].as_u64(),
            has_map_page: v["has_map_page"].as_bool()?,
            map_url: v["map_url"].as_str()?.to_string(),
            live_rev: v["live_rev"].as_u64()?,
            plan_gate_live: v["plan_gate_live"].as_bool()?,
        })
    }
}

fn cache_path(p: &Project) -> std::path::PathBuf {
    p.head_path().with_file_name("map-state.json")
}

fn read_cache(p: &Project) -> Option<Cache> {
    let t = std::fs::read_to_string(cache_path(p)).ok()?;
    Cache::from_json(&serde_json::from_str(&t).ok()?)
}

/// One full replay of the log, read under the log's shared lock.
fn rebuild(p: &Project) -> R<Cache> {
    let log = events::load_log(p)?;
    let st = events::replay_log_with(
        &log,
        &Words {
            approve: p.policy.human.approval_words.clone(),
            refuse: p.policy.human.refusal_words.clone(),
        },
    );
    Ok(Cache {
        offset: log.valid_len as u64,
        count: log.events.len() as u64,
        last_hash: log.last_hash.clone(),
        changed_seq: st.map_changed_seq,
        published_seq: st.map_published_seq,
        has_map_page: st.pages.contains_key("map"),
        map_url: st
            .pages
            .get("map")
            .map(|(u, _)| u.clone())
            .unwrap_or_default(),
        live_rev: st.map_live_rev,
        plan_gate_live: st
            .latest_gate("plan", None)
            .is_some_and(|g| g.status == "open" || g.status == "approved"),
    })
}

/// Bring a cache up to the end of the log by reading only the new lines. `None` when the cache cannot
/// be trusted: the log is shorter, the byte before the offset is not a line end, a gate event came in,
/// a line does not parse, or the head disagrees with the result.
fn advance(p: &Project, mut c: Cache) -> Option<Cache> {
    let mut f = std::fs::File::open(p.log_path()).ok()?;
    let len = f.metadata().ok()?.len();
    if len < c.offset {
        return None;
    }
    let mut tail = Vec::new();
    if c.offset > 0 {
        f.seek(SeekFrom::Start(c.offset - 1)).ok()?;
        f.read_to_end(&mut tail).ok()?;
        if tail.first() != Some(&b'\n') {
            return None;
        }
        tail.remove(0);
    } else {
        f.read_to_end(&mut tail).ok()?;
    }
    let end = tail
        .iter()
        .rposition(|b| *b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    for line in tail[..end].split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let ev: Value = serde_json::from_slice(line).ok()?;
        let kind = ev["kind"].as_str()?;
        let seq = ev["seq"].as_u64()?;
        c.count += 1;
        if seq != c.count {
            return None;
        }
        c.last_hash = ev["h"].as_str()?.to_string();
        if kind.starts_with("gate.") {
            return None;
        }
        if changes_map(kind) {
            c.changed_seq = seq;
        }
        if let Some(upto) = events::map_updated_at(&ev, seq) {
            c.published_seq = Some(c.published_seq.unwrap_or(0).max(upto));
        }
        if kind == "page.published" && ev["name"].as_str() == Some("map") {
            let url = ev["url"].as_str().unwrap_or("");
            if !url.is_empty() {
                c.has_map_page = true;
                c.map_url = url.to_string();
                c.live_rev = ev["live_rev"].as_u64().unwrap_or(0);
            }
        }
    }
    c.offset += end as u64;
    let head = events::read_head(p)?;
    (head.count == c.count && head.last_hash == c.last_hash).then_some(c)
}

fn current(p: &Project) -> R<Cache> {
    let old = read_cache(p);
    if let Some(c) = old.clone().and_then(|c| advance(p, c)) {
        if Some(&c) != old.as_ref() {
            let _ = crate::util::atomic_write(&cache_path(p), c.to_json().to_string().as_bytes());
        }
        return Ok(c);
    }
    let c = rebuild(p)?;
    let _ = crate::util::atomic_write(&cache_path(p), c.to_json().to_string().as_bytes());
    Ok(c)
}

/// The answer: `stale` is true when the map is behind the log, or when the plan holds units, its gate
/// is open or approved and no map is published yet (`first`, `since` 0).
pub fn answer(p: &Project) -> R<Value> {
    let c = current(p)?;
    let behind = c
        .published_seq
        .filter(|published| c.changed_seq > *published);
    let first = behind.is_none()
        && !c.has_map_page
        && c.plan_gate_live
        && crate::plan::load(p)
            .map(|pl| !pl.units.is_empty())
            .unwrap_or(false);
    let t = crate::strings::t;
    let mut v = json!({ "stale": behind.is_some() || first });
    if behind.is_some() || first {
        let url = if first {
            String::new()
        } else {
            c.map_url.clone()
        };
        // A data push is enough when the recorded page is the live map page this engine draws.
        let push = !first && c.live_rev == events::MAP_LIVE_REV;
        v["push"] = json!(push);
        v["since"] = json!(behind.unwrap_or(0));
        v["first"] = json!(first);
        v["render_command"] = json!(t("pages.publish_map.render", &[]));
        v["page_url"] = json!(url);
        v["record_command"] = json!(t(
            "pages.publish_map.record",
            &[("url", if first { "<url>" } else { url.as_str() })]
        ));
        v["note"] = json!(t(
            if first {
                "pages.publish_map.first_note"
            } else {
                "pages.publish_map.note"
            },
            &[]
        ));
    }
    Ok(v)
}

/// The answer of the unit map's stop hook (`bf hook stop-map`): the block for the conductor session of
/// an intent whose map is behind the log, and `None` for everyone else. The session comes from the
/// payload and its tie from its own file, the same one the guard table is built from; the intent in
/// hand of the workspace is never asked. A payload with no session, a session with no file, one tied to
/// no intent, one without the conductor mark, an agent, and a stop already blocked once get nothing.
pub fn stop_answer(workspace: &Project, payload: &Value) -> Option<Value> {
    if payload["stop_hook_active"].as_bool() == Some(true) || crate::absent::is_subagent(payload) {
        return None;
    }
    let id = payload["session_id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let f = crate::session::files::read_in(&workspace.state_dir(), id)
        .ok()
        .flatten()?;
    if !f.conductor {
        return None;
    }
    let (space, intent) = (f.space?, f.intent?);
    let p = workspace.clone().with_intent(&space, &intent).ok()?;
    let stale = answer(&p).ok()?["stale"].as_bool() == Some(true);
    stale.then(
        || json!({"decision": "block", "reason": crate::strings::t("hooks.stop_map.reason", &[])}),
    )
}
