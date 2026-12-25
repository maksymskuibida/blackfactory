//! A running session hears once that the rules changed. A hook compares two small numbers: how often an accepted text
//! changed on this machine, and where that number stood when the session last heard. It reads no log.

use super::quick;
use crate::around::hooktable::safe_name;
use crate::hook::MakeCx;
use crate::remote::own::space_of_rules;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};

fn mark(dir: &Path, session: &str) -> Option<PathBuf> {
    Some(dir.join("rules-told").join(safe_name(session)?))
}

/// The start of a session: it reads the rules as they are. One that goes on with an earlier conversation read
/// them before, and hears at its next step.
/// `source` is the harness's word for what started it. A compaction comes in the middle of a turn, which goes on.
pub fn session_starts(p: &Project, session: &str, source: &str) {
    let _ = quick::fresh(p);
    // Whatever turn this session had before is over.
    if source != "compact" {
        super::turn::over(p, session);
    }
    let dir = quick::dir(p);
    let (Some(now), Some(file)) = (quick::version_in(&dir), mark(&dir, session)) else {
        return;
    };
    if !(source == "resume" && file.exists()) {
        let _ = util::atomic_write(&file, now.to_string().as_bytes());
    }
}

/// The line for this session, once for each change. `root` is the project's folder.
pub fn notice(root: &Path, session: &str, make_cx: &MakeCx) -> Option<String> {
    notice_in(&quick::dir_of_root(root)?, session, || {
        crate::cli::hook::open_project(root, session).map(|p| make_cx(&p))
    })
}

/// The same with the folder of the quick copy. `open` gives the context of the session's intent. It is asked only
/// when the rules of a space changed, because those are for the sessions that work in that space.
pub fn notice_in(dir: &Path, session: &str, open: impl FnOnce() -> Option<Cx>) -> Option<String> {
    let now = quick::version_in(dir)?;
    let file = mark(dir, session)?;
    let last: Option<u64> = fs::read_to_string(&file)
        .ok()
        .and_then(|s| s.trim().parse().ok());
    if last == Some(now) {
        return None;
    }
    let written = util::atomic_write(&file, now.to_string().as_bytes()).is_ok();
    // A session that has no mark, or one from before the copy was lost, starts to count here. One that cannot be
    // marked would hear at every step.
    let last = last.filter(|l| *l < now && written)?;
    let q = quick::read(dir)?;
    let mut files: Vec<&str> = q
        .files
        .iter()
        // A first sight changes no text.
        .filter(|(_, h)| h.version > last && !h.sight && h.by != session)
        .map(|(path, _)| path.as_str())
        .collect();
    let factory = format!("{}factory", q.prefix);
    if files.iter().any(|f| space_of_rules(&factory, f).is_some()) {
        let mine = open().and_then(|mut cx| space_of(&mut cx));
        let mine = mine.as_deref();
        files.retain(|f| space_of_rules(&factory, f).is_none_or(|space| Some(space) == mine));
    }
    (!files.is_empty()).then(|| t("rulefiles.changed", &[("files", &files.join(", "))]))
}

/// The space whose rules hold for the intent in hand. A log that cannot be read says of no space that it is archived.
pub fn space_of(cx: &mut Cx) -> Option<String> {
    let p = cx.project();
    let space = p.layout.has_intent().then(|| p.space().to_string())?;
    let is_archived = cx
        .registry()
        .is_ok_and(|r| r.spaces.get(&space).is_some_and(|s| s.archived));
    (!is_archived).then_some(space)
}
