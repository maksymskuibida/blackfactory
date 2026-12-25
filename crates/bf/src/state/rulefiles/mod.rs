//! What the lines of the workspace log say of the rule files: which text of each file is in force, which changes wait, and
//! which files are watched. The acts on them stand in `rulefiles`.

pub mod copy;
pub mod first;
pub mod in_force;
pub mod layer;
pub mod settings;
pub mod stands;
pub mod step;
pub mod watch;

use crate::util;
use serde_json::{json, Value};

/// The hash of a text of a rule file, and nothing for no file.
pub fn sha_of(text: Option<&str>) -> String {
    text.map(|t| util::sha256_hex(t.as_bytes()))
        .unwrap_or_default()
}

/// The payload of a line `rulefile.accepted`.
pub(crate) fn accepted_line(path: &str, text: Option<&str>, from: &str) -> Value {
    let mut v = json!({"path": path, "from": from});
    if let Some(t) = text {
        v["text"] = json!(t);
        v["sha256"] = json!(sha_of(text));
    }
    v
}

/// The start of the id of a proposal.
pub(crate) const PROPOSAL: &str = "RP-";

/// Whether an entry of this id is a proposal of a rule or of a change of a rule file.
pub fn is_proposal(id: &str) -> bool {
    id.starts_with(PROPOSAL)
}
