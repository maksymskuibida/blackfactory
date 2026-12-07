//! The page frame every page kind builds on: the base page data, a fact, a text block and the unit state map.

use crate::events::State;
use crate::evidence::Receipt;
use crate::plan::Plan;
use crate::run;
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;

mod catalogue;
mod revision;
mod rows;

pub use catalogue::*;
pub use rows::*;

pub(crate) fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn base(
    p: &Project,
    kind: &str,
    id: &str,
    crumbs: Vec<String>,
    status: (&str, &str),
    title: &str,
    lede: &str,
    facts: Vec<Value>,
) -> Value {
    json!({
        "contract": 1,
        "kind": kind,
        "id": id,
        "project": p.config.project,
        "built_at": util::now(),
        "page": {
            "crumbs": crumbs,
            "status": {"text": status.0, "tone": status.1},
            "title": title,
            "lede": lede,
            "facts": facts,
        },
        "sections": [],
    })
}

pub(crate) fn fact(label: &str, value: impl ToString, sub: &str) -> Value {
    json!({"label": label, "value": value.to_string(), "sub": sub})
}

pub(crate) fn state_map(
    p: &Project,
    pl: &Plan,
    st: &State,
    rc: &[Receipt],
) -> HashMap<String, String> {
    run::unit_states(p, pl, st, rc)
        .into_iter()
        .map(|(a, b, _)| (a, b))
        .collect()
}
