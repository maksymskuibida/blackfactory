//! The templates and documents of a space, as `bf space show` lists them (C-13, R-21, D-23).

use super::{accepted, accepted_text, Accepted};
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeMap;

/// The kinds of record a template may exist for, besides the idea file (D-23).
pub const TEMPLATE_KINDS: [&str; 13] = [
    "idea",
    "requirement",
    "journey",
    "screen",
    "component",
    "decision",
    "target",
    "threat",
    "unit",
    "handoff",
    "checkpoint",
    "check",
    "markets",
];

/// The kind of a template file, from its place `templates/<kind>.md`; `None` for any other place.
pub fn template_kind(rel: &str) -> Option<&str> {
    let name = rel.strip_prefix("templates/")?;
    if name.contains('/') {
        return None;
    }
    name.strip_suffix(".md")
}

/// One document of a space and whether it is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub path: String,
    pub size: u64,
    /// `None` when the file is read; else the key of the reason it is not.
    pub not_read: Option<&'static str>,
}

/// Whether a document is read: plain text and Markdown only (R-21). The one list every view uses.
pub(crate) fn is_text_name(rel: &str) -> bool {
    let low = rel.to_ascii_lowercase();
    [".md", ".markdown", ".txt"]
        .iter()
        .any(|e| low.ends_with(e))
}

/// The documents of a space: each file of the folder with its size, and whether it is read. A file of
/// another kind is never opened (R-21); a plain text or Markdown file is read from its accepted text.
pub fn documents(p: &Project, space: &str) -> Vec<Doc> {
    let acc: BTreeMap<String, Accepted> = accepted(p, space).unwrap_or_default();
    acc.iter()
        .filter(|(k, _)| k.starts_with("documents/"))
        .map(|(k, a)| {
            let not_read = if !is_text_name(k) {
                Some("spacefiles.documents.reason.kind")
            } else {
                match accepted_text(p, space, k) {
                    Some(b) if std::str::from_utf8(&b).is_ok() && !b.contains(&0) => None,
                    _ => Some("spacefiles.documents.reason.text"),
                }
            };
            Doc {
                path: k.clone(),
                size: a.size,
                not_read,
            }
        })
        .collect()
}

/// The line of a document, as the brief and `bf space show` print it.
pub fn doc_line(d: &Doc) -> String {
    let size = d.size.to_string();
    match d.not_read {
        None => t(
            "spacefiles.documents.read",
            &[("path", &d.path), ("size", &size)],
        ),
        Some(reason) => t(
            "spacefiles.documents.not_read",
            &[
                ("path", &d.path),
                ("size", &size),
                ("reason", &t(reason, &[])),
            ],
        ),
    }
}
