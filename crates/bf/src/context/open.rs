//! How a hook opens the project its payload names, and how a command is handed its context.

use crate::statecache::Cx;
use crate::store::Project;

/// Makes the command's context once the hook has found the project its payload names. The dispatch
/// hands it in.
pub(crate) type MakeCx<'a> = dyn Fn(&crate::store::Project) -> Cx + 'a;

/// The project a hook event works on, opened as `bf human-turn` opens it: the intent the payload's
/// session is tied to, with no session id the workspace's current intent. A tied intent that cannot be
/// opened gives a project with no intent, never the flat `first` (F-812); a session tied to no intent
/// falls back to the workspace alone, which holds the flat first intent of an old project (R-9).
/// `None` when no project is found from `dir`.
pub(crate) fn open_project(dir: &std::path::Path, session: &str) -> Option<Project> {
    let root = crate::store::layout::project_root(dir).unwrap_or_else(|| dir.to_path_buf());
    let none = |p: Project| {
        let mut p = p;
        p.layout.intent = None;
        p
    };
    let workspace = || Project::discover_workspace(dir).ok();
    if session.is_empty() {
        return match crate::session::current::of_root(&root) {
            Some((space, intent)) => Project::discover_in(dir, &space, &intent)
                .ok()
                .or_else(|| workspace().map(none)),
            None => workspace(),
        };
    }
    let file = Project::state_dir_of_root(&root)
        .and_then(|d| crate::session::files::read_in(&d, session).ok().flatten());
    match file
        .as_ref()
        .and_then(|f| f.space.as_deref().zip(f.intent.as_deref()))
    {
        Some((space, intent)) => Project::discover_in(dir, space, intent)
            .ok()
            .or_else(|| workspace().map(none)),
        None => workspace(),
    }
}
