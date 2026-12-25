//! How a hook opens the project its payload names, and how a command is handed its context.

use crate::refusal::R;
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
        return match crate::session::of_root(&root) {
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

/// The project a message of the human is written to, and whether its session is on a run of the old flow.
/// The log is the log of the intent the session works on, when its file names one. A session tied to a
/// space and no intent, and one tied to nothing, have the workspace log, with no intent id; the hook ties
/// nothing and writes no mark (D-51). A message with no session id goes to the log of the workspace's
/// current intent when one is set, else to the workspace log. `or_else` finds the project where the folder
/// belongs to none.
///
/// In the one flow a word is never written to a run of the old flow: not to its log, not to its spool. The
/// words of a session on one are kept in the workspace log, so that the human can ask for the run to be
/// taken over and a new intent can be made on those words.
pub(crate) fn place_of_turn(
    dir: &std::path::Path,
    session: &str,
    file: Option<&crate::session::files::SessionFile>,
    or_else: impl FnOnce() -> R<Project>,
) -> R<(Project, bool)> {
    let tied = if session.is_empty() {
        // The workspace's current intent, which a flat first intent never is by itself (D-51).
        let root = crate::store::layout::project_root(dir).unwrap_or_else(|| dir.to_path_buf());
        crate::session::of_root(&root)
    } else {
        file.and_then(|f| f.space.clone().zip(f.intent.clone()))
    };
    let p = match tied {
        Some((space, intent)) => {
            Project::discover_in(dir, &space, &intent).or_else(|_| workspace_only(dir))
        }
        None => workspace_only(dir),
    }
    .or_else(|_| or_else())?;
    let on_old = p.layout.has_intent() && !crate::store::shape::writable(&p);
    Ok(if on_old {
        (workspace_only(dir)?, true)
    } else {
        (p, false)
    })
}

/// The project of the workspace with no intent in hand, even where the flat first intent of an old
/// project would be: a message of a session tied to no intent lies in the workspace log (D-52).
fn workspace_only(dir: &std::path::Path) -> R<Project> {
    let mut p = Project::discover_workspace(dir)?;
    p.layout.intent = None;
    Ok(p)
}
