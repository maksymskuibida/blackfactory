//! The reading of a space's layers into briefs (unit U-41 fills it). Until then it adds nothing.

use crate::store::Project;

/// The sections a brief of the role carries from the space's files, as Markdown to put into the brief
/// (H-17). Called from `run/brief.rs` and `roles/design.rs`; empty until the layers are built.
pub fn brief_sections(_p: &Project, _role: &str) -> String {
    String::new()
}
