//! The seal of one line of a log.

use crate::util;
use serde_json::{Map, Value};

/// The keyed hash of one event: HMAC-SHA256 with the project's key over the previous hash and the
/// event's own fields. Without the key (it lives outside the project) no line can be made to verify.
pub fn event_hash(key: &str, prev: &str, ev: &Map<String, Value>) -> String {
    let mut m = ev.clone();
    event_hash_of(&util::HmacKey::new(key.as_bytes()), prev, &mut m)
}

/// The same for an event the caller owns: its `h` is taken out for the hash and put back, so the event
/// is not copied.
pub(crate) fn event_hash_of(key: &util::HmacKey, prev: &str, m: &mut Map<String, Value>) -> String {
    let h = m.remove("h");
    let body = serde_json::to_string(&*m).unwrap_or_default();
    if let Some(h) = h {
        m.insert("h".into(), h);
    }
    let mut msg = String::with_capacity(prev.len() + 1 + body.len());
    msg.push_str(prev);
    msg.push('\n');
    msg.push_str(&body);
    key.hex(msg.as_bytes())
}
