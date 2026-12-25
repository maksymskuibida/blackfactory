//! The numbers of what the engine files in the log: decisions `D-n`, edits of the policy `P-n` and cleanup entries
//! `C-n`. A number is taken and its line written under one hold of the log's lock, so two commands at the same
//! moment never get the same one.

use crate::events::Item;
use crate::lock::guards;
use crate::refusal::R;
use crate::state::numbers::letter_of;
pub use crate::state::numbers::Numbers;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;

/// Append a line of `kind` with the next free id in its field, and return that id.
pub fn append(cx: &mut Cx, kind: &str, mut payload: Value) -> R<String> {
    let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
    let mut id = String::new();
    if let Some((letter, field)) = letter_of(kind) {
        id = log.state()?.flow_numbers.next(letter);
        payload[field] = Value::String(id.clone());
    }
    log.append(vec![Item::new(kind, payload)])?;
    Ok(id)
}
