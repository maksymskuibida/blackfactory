//! The tie for reading: which intent and which job a session works for when it is tied to none, as a conductor or a
//! worker that names its intent with `--intent`. Only the reads of the panel (`--panel --json`) and the reminder of the
//! state file use it. It grants nothing: it lies in a file of its own that no other command looks at, so a gate, a
//! word and a promise answer as if it were not there. The session's own tie always wins.

use crate::base::args::Args;
use crate::base::context::{Ctx, Named};
use crate::base::names::safe_name;
use crate::context::caller::{self, Told};
use crate::jobs;
use crate::store::{layout, Project};
use crate::util;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The flag of the panel's reads.
pub const FLAG: &str = "panel";
const FOLDER: &str = "reading";

/// The commands that the panel reads with, by their words.
const READS: [&[&str]; 5] = [
    &["status"],
    &["progress"],
    &["waiting"],
    &["ledger"],
    &["cleanup", "list"],
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tie {
    pub space: String,
    pub intent: String,
    /// The jobs whose state file the session wrote with a file tool. To look at a job says nothing. It works on the one
    /// of them that is still open, and when there are several nobody can tell which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<Work>,
}

/// A job with its intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub space: String,
    pub intent: String,
    pub job: String,
}

fn file(root: &Path, session: &str) -> Option<PathBuf> {
    let name = [safe_name(session)?, "json"].join(".");
    Some(layout::workspace_bf(root).join(FOLDER).join(name))
}

fn read(root: &Path, session: &str) -> Option<Tie> {
    serde_json::from_str(&fs::read_to_string(file(root, session)?).ok()?).ok()
}

/// What the session works for by this tie, in the workspace at `root` and nowhere else.
pub fn of(root: &Path, session: &str) -> Option<Tie> {
    let tie = read(root, session)?;
    let at = (tie.space.clone(), tie.intent.clone());
    layout::intents_of(root).contains(&at).then_some(tie)
}

/// Whether the session has a tie of its own, which the human's words made.
pub fn has_its_own(p: &Project, session: &str) -> bool {
    let file = crate::session::files::read(p, session).ok().flatten();
    file.is_some_and(|f| f.intent.is_some())
}

/// Note the intent of `p`. A call of a helper agent ties nobody, where the guard named it.
pub fn note(args: &Args, p: &Project) {
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    let Some(session) = session else { return };
    let by_agent = match caller::peek(p, args) {
        Told::By(c) => !c.agent.is_empty(),
        Told::Contested { agent } => agent,
        Told::Untold => false,
    };
    if !by_agent {
        write(p, session, None);
    }
}

/// Note that the session works on a job of the intent of `p`, because it wrote the state of the job.
pub(super) fn works_on(p: &Project, session: &str, job: &str) {
    let work = Work {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
        job: job.to_string(),
    };
    write(p, session, Some(work));
}

fn write(p: &Project, session: &str, works: Option<Work>) {
    if !p.layout.has_intent() || has_its_own(p, session) {
        return;
    }
    let had = read(&p.root, session);
    // A command that names an intent says nothing of a job.
    let mut all = had.as_ref().map(|t| t.works.clone()).unwrap_or_default();
    all.extend(works.filter(|w| !all.contains(w)));
    let tie = Tie {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
        works: all,
    };
    if had.as_ref() == Some(&tie) {
        return;
    }
    let path = file(&p.root, session);
    if let (Some(path), Ok(text)) = (path, serde_json::to_string(&tie)) {
        let _ = path.parent().map(fs::create_dir_all);
        let _ = util::atomic_write(&path, text.as_bytes());
    }
}

/// Note what a command that went through named with `--intent`.
pub(crate) fn after(args: &Args, open: impl FnOnce() -> Option<Project>) {
    if args.flag("intent").is_none() {
        return;
    }
    if let Some(p) = open() {
        note(args, &p);
    }
}

/// Whether the call is a read of the panel.
pub fn is_panels(args: &Args) -> bool {
    let words: Vec<&str> = args.pos.iter().map(String::as_str).collect();
    args.has(FLAG) && args.has("json") && READS.contains(&words.as_slice())
}

/// The context of a command. For a read of the panel in a session that works on no intent it is that of the tie, as if
/// the call had named the intent. For every other command it is what it was.
pub(crate) fn context(args: &Args, root: Option<&Path>, c: Ctx) -> Ctx {
    if !is_panels(args) || c.intent.is_some() || c.from_flags() {
        return c;
    }
    let tie = root
        .zip(c.session_id.as_deref())
        .and_then(|(root, session)| of(root, session));
    match tie {
        Some(tie) => Ctx {
            space: tie.space,
            intent: Some(tie.intent),
            named: Named::Flags,
            no_space: false,
            ..c
        },
        None => c,
    }
}

/// The one open job that the session works on, with its intent in hand. None for a session with a tie of its own, and where
/// nobody can tell which job it is.
pub fn work_of(p: &Project, session: &str) -> Option<(Project, String)> {
    let works = read(&p.root, session)
        .filter(|_| !has_its_own(p, session))?
        .works;
    let intents = layout::intents_of(&p.root);
    let mut open = works.into_iter().filter_map(|w| {
        let at = (w.space.clone(), w.intent.clone());
        let p = intents
            .contains(&at)
            .then(|| p.clone().with_intent(&w.space, &w.intent).ok())??;
        let head = jobs::head(&jobs::read(&p, &w.job).ok()?);
        let is_done = !jobs::is_open(&head) || p.layout.handbacks_dir().join(&w.job).is_file();
        (!is_done).then_some((p, w.job))
    });
    let one = open.next()?;
    open.next().is_none().then_some(one)
}

/// The same in the intent of `p` alone, for the panel.
pub fn job_of(p: &Project, session: &str) -> Option<String> {
    let (of, job) = work_of(p, session)?;
    ((of.space(), of.intent()) == (p.space(), p.intent())).then_some(job)
}
