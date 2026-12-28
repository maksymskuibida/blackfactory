//! Whether the guard runs in a session. The harness runs it before every tool call, unless the session was started in a
//! folder that does not hold the settings with the hooks. Nothing else tells the two apart, so the guard leaves a mark for
//! the session at each call, and a command that finds a finished tool call with no mark after it says so.
//!
//! The marks lie in `.bf/` of the project that the call is made in and of the one the hook names, with and without the
//! project's key. The state folder is no place for them: the harness's sandbox hides it from the commands, and the guard
//! answers by whether it is there. A session may ask about another project than its own, so the marks are looked for where
//! the transcript says that its calls were made, and a call outside every project says nothing.

use super::caller::origin::spoken;
use crate::base::names::safe_name;
use crate::store::{layout, Project};
use crate::strings::t;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

fn folder(root: &Path) -> PathBuf {
    layout::workspace_bf(root).join("guard-calls")
}

/// Write the empty file, again when it is there, which renews its time.
fn write(root: &Path, name: &str) -> bool {
    let folder = folder(root);
    let file = folder.join(name);
    if std::fs::write(&file, "").is_ok() {
        return true;
    }
    // A clone may not ignore `.bf/`, so the folder keeps itself out of git.
    std::fs::create_dir_all(&folder).is_ok()
        && std::fs::write(folder.join(".gitignore"), "*\n").is_ok()
        && std::fs::write(&file, "").is_ok()
}

/// The guard was called in this session, for the project that `dir` lies in. Best effort: a mark that cannot be written
/// changes no answer of the guard.
pub(crate) fn mark(dir: &Path, session: &str) {
    if let (Some(root), Some(name)) = (layout::project_root(dir), safe_name(session)) {
        write(&root, name);
    }
}

/// When the guard was called last in the session for this project, in seconds.
fn last_call(root: &Path, name: &str) -> Option<u64> {
    let meta = std::fs::metadata(folder(root).join(name)).ok()?;
    let at = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(at.as_secs())
}

/// The line for a session in which a tool call went through with no guard. `None` also when nothing shows it: at the start
/// of a session, with no session id, with no transcript and where no mark could be written.
pub(crate) fn line(p: &Project, session: Option<&str>) -> Option<String> {
    let session = session?;
    let name = safe_name(session)?;
    let here = last_call(&p.root, name);
    // The guard runs right before the command that asks here, so nearly every session is done with this one look.
    if here.is_some_and(|at| at + JUST_NOW >= crate::util::now_secs()) {
        return None;
    }
    let calls: Vec<(PathBuf, u64)> = spoken::finished_calls(p, session)
        .into_iter()
        .filter_map(|(dir, at)| Some((layout::project_root(Path::new(&dir))?, at)))
        .collect();
    let marks = calls.iter().filter_map(|(root, _)| last_call(root, name));
    let last = marks.chain(here).max();
    let (root, _) = calls
        .iter()
        .find(|(_, at)| last.is_none_or(|last| *at > last))?;
    // Where nothing can be written the guard leaves no mark either, and a missing one says nothing.
    write(root, "probe").then(|| t("unguarded.line", &[("dir", &root.to_string_lossy())]))
}

/// A mark of this age in seconds needs no look into the transcript.
const JUST_NOW: u64 = 10;
