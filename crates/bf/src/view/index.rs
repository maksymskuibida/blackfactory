//! The index page: the list of pages.

use super::shared::*;
use crate::events::State;
use crate::refusal::R;
use crate::store::Project;
use serde_json::{json, Value};

pub(crate) fn when(at: &str) -> String {
    at.get(..16).unwrap_or(at).replace('T', " ")
}

pub(crate) fn page_row(id: &str, title: &str, href: &str, meta: &str, note: &str) -> Value {
    json!({"id": id, "title": title, "href": href, "meta": meta, "body": [text(note)]})
}

/// A catalogue page name and the function that gives the rows it adds to the index.
pub(crate) type Source = (&'static str, fn(&Project, &State) -> R<Vec<Value>>);
