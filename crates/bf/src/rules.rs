//! The learning loop (component: the learning loop). The places where it plugs in are made by
//! unit U-27 and each does nothing until unit U-30 fills it (H-12).

use crate::store::Project;
use serde_json::Value;

/// The part of a brief that tells the agent proposing rules what to propose.
pub fn proposer_brief(_p: &Project, _role: &str) -> String {
    String::new()
}

/// The directives `bf next` adds for rule proposals that wait.
pub fn next_directive(_p: &Project) -> Vec<Value> {
    Vec::new()
}
