//! The state folder of a command (component: session state, C-3, D-48): the two refusals for a state
//! folder that cannot serve the command, a key that is missing for a project whose log or head
//! exists, and no state folder at all. The engine never makes a key here and writes nothing.

use crate::refusal::{from_key, Fail};
use crate::store::{layout, Project};

/// The refusal for a project whose key the state folder does not hold, when its log or head exists.
pub fn key_missing(p: &Project) -> Option<Fail> {
    if p.read_key().is_some() {
        return None;
    }
    // With no intent in hand there is no intent log or head to look for.
    let known = (p.layout.has_intent() && (p.log_path().exists() || p.head_path().exists()))
        || p.workspace_head_path().exists();
    if !known {
        return None;
    }
    let (base, source) = layout::state_base()?;
    let folder = base.display().to_string();
    let (stem, second) = match source {
        "BF_STATE_HOME" => ("cli.refusal.state_key_missing.bf_state_home", None),
        "XDG_STATE_HOME" => ("cli.refusal.state_key_missing.xdg_state_home", None),
        _ => match super::home::env_home_state_text() {
            Some(s) => ("cli.refusal.state_key_missing.home_differs", Some(s)),
            None => ("cli.refusal.state_key_not_on_machine", None),
        },
    };
    Some(from_key(
        stem,
        &[
            ("folder", &folder),
            ("second", second.as_deref().unwrap_or("")),
        ],
    ))
}

/// The refusal for no state folder at all: the account database gives no home and neither state
/// variable is set.
pub fn folder_none() -> Option<Fail> {
    if layout::state_base().is_some() {
        return None;
    }
    Some(from_key("cli.refusal.state_folder_none", &[]))
}

/// The line `bf doctor` gives for a state folder that cannot serve (the reason the other commands
/// are refused), or none.
pub fn doctor_line(p: Option<&Project>) -> Option<String> {
    let f = match p {
        Some(p) => key_missing(p).or_else(folder_none),
        None => folder_none(),
    };
    match f {
        Some(Fail::Refused(r)) => Some(crate::strings::t(
            "cli.doctor.state_refused",
            &[("because", &r.because)],
        )),
        _ => None,
    }
}
