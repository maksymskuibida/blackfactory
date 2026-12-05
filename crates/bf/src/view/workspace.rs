//! The workspace, space and rules page kinds (component: view workspace). The place is made by unit U-1;
//! `cli/view.rs` routes the three kinds here (U-33) and unit U-32 fills the data in. Until then this
//! module refuses, in words from the unit's strings file, and builds nothing.

use crate::refusal::{refuse_owned, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;

/// The page kinds this module builds.
pub const KINDS: &[&str] = &["workspace", "space", "rules"];

/// Whether `kind` is one of the page kinds of this module.
pub fn handles(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The data of a workspace, space or rules page. Not built yet: the refusal says so.
pub fn build(_p: &Project, kind: &str, _arg: Option<&str>) -> R<Value> {
    Err(refuse_owned(
        t("page.workspace.pending.what", &[("kind", kind)]),
        t("page.workspace.pending.why", &[]),
        vec![t("page.workspace.pending.step", &[])],
        t("page.workspace.pending.check", &[]),
    ))
}
