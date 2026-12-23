//! The state folder of a command (component: session state, C-3, D-48): the two refusals for a state
//! folder that cannot serve the command, a key that is missing for a project whose log or head
//! exists, and no state folder at all. The engine never makes a key here and writes nothing.

use crate::refusal::{from_key, Fail};
use crate::store::{layout, Project};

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
        // In the one flow a machine without the key is a reader, which the doctor says in its own line.
        Some(_) | None => folder_none(),
    };
    match f {
        Some(Fail::Refused(r)) => Some(crate::strings::t(
            "cli.doctor.state_refused",
            &[("because", &r.because)],
        )),
        _ => None,
    }
}
