//! The code knowledge (component: the code knowledge). The places where it plugs in are made by
//! unit U-27 and each does nothing until unit U-29 fills it (H-26).

use crate::store::Project;
use serde_json::Value;

/// The section of a design role's brief that names the code knowledge of the space.
pub fn brief_section(_p: &Project, _role: &str) -> String {
    String::new()
}

/// The part of a brief that tells the agent writing code knowledge what to write.
pub fn writer_brief(_p: &Project, _role: &str) -> String {
    String::new()
}

/// The directives `bf next` adds for code knowledge that is missing or stale.
pub fn next_directive(_p: &Project) -> Vec<Value> {
    Vec::new()
}

/// The lines `bf doctor` adds for code knowledge, as a name and a note.
pub fn doctor_lines(_p: &Project) -> Vec<(String, String)> {
    Vec::new()
}

/// The notes of code knowledge that `bf space show` lists, each as a line.
pub fn space_show_notes(_p: &Project, _space: &str) -> Vec<String> {
    Vec::new()
}
