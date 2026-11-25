//! The amendment page. Empty until a later unit builds it; the dispatch already calls it.

use crate::events::State;
use crate::refusal::{self, R};
use crate::store::Project;
use serde_json::Value;

pub(crate) fn build(_p: &Project, _st: &State, _arg: Option<&str>) -> R<Value> {
    Err(refusal::from_key("view.amendment.not_built", &[]))
}

/// The rows this page kind adds to the index's state section. None until the page is built.
pub(crate) fn index_rows(_p: &Project, _st: &State) -> R<Vec<Value>> {
    Ok(Vec::new())
}
