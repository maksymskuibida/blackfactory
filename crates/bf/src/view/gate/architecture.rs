//! The extra sections of the architecture gate page. Empty until a later unit fills it.

use crate::events::Gate;
use crate::refusal::R;
use crate::store::Project;
use serde_json::Value;

/// The sections this stage adds to its gate page, or none. The gate module calls it for this stage only.
pub fn sections(_p: &Project, _gate: Option<&Gate>) -> R<Vec<Value>> {
    Ok(Vec::new())
}
