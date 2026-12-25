//! Which intent is the workspace's current one: what the file of `current` says, checked against the registry.

use super::current::read_in;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use std::path::Path;

/// The workspace's current intent: what the file names, when that intent exists and is not archived.
/// None on every project that holds no record, an old one included (D-51).
pub fn workspace_current(p: &Project) -> R<Option<(String, String)>> {
    workspace_current_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn workspace_current_cx(cx: &mut Cx) -> R<Option<(String, String)>> {
    let Some((space, intent)) = read_in(&cx.project().state_dir()) else {
        return Ok(None);
    };
    let reg = cx.registry_now()?;
    Ok(reg
        .intent(&space, &intent)
        .is_some_and(|i| !i.archived)
        .then_some((space, intent)))
}

/// The same for a command that has only the workspace's root so far. A log that cannot be replayed
/// leaves the file's word as it is: the command that reads the log says why it is broken.
pub fn of_root(root: &Path) -> Option<(String, String)> {
    let dir = Project::state_dir_of_root(root)?;
    let named = read_in(&dir)?;
    match Project::discover_workspace(root) {
        Ok(mut p) => {
            p.state_base = dir.parent().map(Path::to_path_buf);
            match workspace_current(&p) {
                Ok(c) => c,
                Err(_) => Some(named),
            }
        }
        Err(_) => Some(named),
    }
}
