//! What each session read of a job. `bf job show` keeps the text it printed, one copy for each session in the project's
//! private folder, so that a later command can say that the text changed since. It refuses nothing, and a copy that is
//! gone only means that nothing is said.

use super::duties::naming;
use crate::around::hooktable::safe_name;
use crate::evidence::shell_quote;
use crate::jobs;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};

const FOLDER: &str = "jobs-read";
/// Before a job's name: the hash of the text that the session was told of. No job's name starts with a dot.
const TOLD: &str = ".told.";
/// Before a job's name: the text that the session read before the one it read last.
const BEFORE: &str = ".before.";

/// The copies of a session for the intent in hand of `p`.
fn folder(p: &Project, session: &str) -> PathBuf {
    let name = match safe_name(session) {
        Some(name) => name.to_string(),
        None => util::sha256_hex(session.as_bytes()),
    };
    p.layout.intent_bf().join(FOLDER).join(name)
}

fn beside(dir: &Path, mark: &str, job: &str) -> PathBuf {
    dir.join([mark, job].concat())
}

fn line(p: &Project, job: &str, old: &Path) -> String {
    let path = |file: &Path| shell_quote(&file.to_string_lossy());
    let new = p.layout.jobs_dir().join(job);
    t(
        "jobs.changed",
        &[
            ("name", job),
            ("at", &naming(p.space(), p.intent())),
            ("old", &path(old)),
            ("new", &path(&new)),
        ],
    )
}

/// Keep the text that `bf job show` prints as what this session read. The line when it read another one before.
pub fn note(p: &Project, session: &str, job: &str, text: &str) -> Option<String> {
    let dir = folder(p, session);
    let copy = dir.join(job);
    let old = fs::read_to_string(&copy).ok();
    let _ = fs::remove_file(beside(&dir, TOLD, job));
    if old.as_deref() == Some(text) {
        return None;
    }
    fs::create_dir_all(&dir).ok()?;
    let before = beside(&dir, BEFORE, job);
    let kept = old.and_then(|old| util::atomic_write(&before, old.as_bytes()).ok());
    let _ = util::atomic_write(&copy, text.as_bytes());
    kept.map(|_| line(p, job, &before))
}

/// When a session of this machine read the job last, in seconds.
pub(super) fn last_read(p: &Project, job: &str) -> Option<u64> {
    let all = fs::read_dir(p.layout.intent_bf().join(FOLDER));
    let all = all.into_iter().flatten().flatten();
    let times = all.filter_map(|e| fs::metadata(e.path().join(job)).ok()?.modified().ok());
    let last = times.max()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(last.as_secs())
}

/// One line for each job whose text is not what this session read, in every intent of the workspace. A text is told of
/// once, and again when the session hands that job back. A job that was handed back and closed is done with.
pub fn changed(p: &Project, session: &str, handed_back: Option<&str>) -> Vec<String> {
    let mut lines = Vec::new();
    for (space, intent) in layout::intents_of(&p.root) {
        let Ok(p) = p.clone().with_intent(&space, &intent) else {
            continue;
        };
        let dir = folder(&p, session);
        let mut names: Vec<String> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| jobs::is_name(name))
            .collect();
        names.sort();
        for job in names {
            let again = handed_back == Some(job.as_str());
            lines.extend(changed_one(&p, &dir, &job, again));
        }
    }
    lines
}

fn changed_one(p: &Project, dir: &Path, job: &str, again: bool) -> Option<String> {
    let copy = dir.join(job);
    let old = fs::read_to_string(&copy).ok()?;
    let now = fs::read_to_string(p.layout.jobs_dir().join(job)).ok()?;
    let told = beside(dir, TOLD, job);
    if now == old {
        let _ = fs::remove_file(told);
        return None;
    }
    let is_done = !jobs::is_open(&jobs::head(&now)) && p.layout.handbacks_dir().join(job).is_file();
    let hash = util::sha256_hex(now.as_bytes());
    let is_told = fs::read_to_string(&told).is_ok_and(|t| t == hash);
    if is_done || (is_told && !again) {
        return None;
    }
    let _ = util::atomic_write(&told, hash.as_bytes());
    Some(line(p, job, &copy))
}
