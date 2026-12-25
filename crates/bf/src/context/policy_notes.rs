//! What the policy files of the spaces say that is not taken as written.

use crate::policy::space::file_of;
use crate::statecache::Cx;
use crate::store::layout::DEFAULT_SPACE;
use crate::store::Project;
use std::fs;

/// What the policy files of the workspace say that is not taken as written, by space. Spaces with nothing to
/// say are left out.
pub fn notes(p: &Project) -> Vec<(String, crate::policy::check::Findings)> {
    notes_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn notes_cx(cx: &mut Cx) -> Vec<(String, crate::policy::check::Findings)> {
    let p = &cx.project().clone();
    let mut spaces = vec![DEFAULT_SPACE.to_string()];
    if let Ok(reg) = cx.registry_now() {
        spaces.extend(reg.spaces.keys().filter(|s| *s != DEFAULT_SPACE).cloned());
    }
    spaces
        .into_iter()
        .filter_map(|s| {
            let f = crate::policy::check::examine_bytes(&fs::read(file_of(p, &s)).ok()?);
            (!f.is_empty()).then_some((s, f))
        })
        .collect()
}
