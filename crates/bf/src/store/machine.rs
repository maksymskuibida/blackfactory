//! A machine without the project's key is a reader: it reads everything, writes only a file of its own with
//! lines that carry no seal, and answers every sealed act with one "no".
//!
//! Whether this machine holds the key is asked through [`holds_key`] and nowhere else, so that another source of
//! the key has one place to come in.

use super::{layout, shape, Project};
use crate::base::commands::{is_sealed, Holds, ROWS};
use crate::key::Found;
use crate::refusal::{from_key, Fail};
use crate::strings::t;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Whether this machine holds the project's key and a state folder that says what the log says. One whose state
/// folder could not be made again from the log yet is a reader too.
pub fn holds_key(p: &Project) -> bool {
    p.read_key().is_some() && !is_due(p)
}

/// Whether this machine is a reader of the project.
pub fn is_reader(p: &Project) -> bool {
    !holds_key(p)
}

/// Whether the project at `root` is one this machine only reads, from its id and the key alone. No other
/// file of the project has to parse, so a broken policy or workspace file leaves the answer as it is. Where the
/// config names no id, the guard's table answers: only a machine that held the key has written one.
pub fn is_reader_at(root: &Path) -> bool {
    // A folder with no config is no project that a machine could read.
    let Ok(text) = std::fs::read_to_string(layout::config_file(root)) else {
        return false;
    };
    let Some(id) = project_id(&text) else {
        return !layout::guard_file(root).exists();
    };
    let Some((base, _)) = layout::state_base() else {
        return true;
    };
    let state = base.join(id);
    crate::key::read(&state, root).is_none() || is_due_at(&state, root)
}

/// The project's id in the text of its config, found by its line, so a fault elsewhere in the file hides
/// nothing.
pub(crate) fn project_id(config: &str) -> Option<String> {
    config.lines().find_map(|l| {
        let value = l
            .trim()
            .strip_prefix("project_id")?
            .trim_start()
            .strip_prefix('=')?;
        let id = value.trim().trim_start_matches('"').split('"').next()?;
        (!id.is_empty()).then(|| id.to_string())
    })
}

/// What the last rebuild of this process said "no" to, for the answers that come after it.
static WHY_NOT: Mutex<Option<WhyNot>> = Mutex::new(None);

/// Notes for the project that something was told. What it is, the rebuild knows, which gives this along.
pub(crate) type Told = Arc<dyn Fn(&Project) + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct WhyNot {
    pub why: String,
    /// Notes that what `why` prints was told, when the human may take the logs.
    pub told: Option<Told>,
    /// Whether a sync is the way out.
    pub apart: bool,
    /// Whether the human may take the logs as they stand.
    pub takeable: bool,
}

/// Keep what a rebuild said, or that it said nothing.
pub(crate) fn keep(no: Option<WhyNot>) {
    *WHY_NOT.lock().unwrap_or_else(|e| e.into_inner()) = no;
}

/// Why the state folder of this machine is not there yet, when that is what makes it a reader. Whoever asks prints it, so
/// the faults in it count as told.
pub fn why_not(p: &Project) -> Option<String> {
    if p.read_key().is_none() || !is_due(p) {
        return None;
    }
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(no) = kept else {
        return Some(t("rebuild.not_tried", &[]));
    };
    if let Some(told) = no.told.filter(|_| no.takeable) {
        told(p);
    }
    Some(no.why)
}

/// Whether this machine has the key and its state folder still has to be made again. What the human says until then
/// waits in the spool.
pub fn is_awaited(p: &Project) -> bool {
    p.read_key().is_some() && is_due(p)
}

/// The same with no project opened, for the guard.
pub fn is_awaited_at(root: &Path) -> bool {
    let state = Project::state_dir_of_root(root);
    state.is_some_and(|state| is_due_at(&state, root) && crate::key::read(&state, root).is_some())
}

/// Whether the rebuild of this process said that this clone and the remote both have lines of their own. Then the sync
/// joins them with the key alone, and the rebuild comes after it.
pub fn waits_for_a_sync() -> bool {
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner());
    kept.as_ref().is_some_and(|no| no.apart)
}

/// Whether the rebuild of this process said "no" to a log that the human may take as it stands.
pub fn may_be_taken() -> bool {
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner());
    kept.as_ref().is_some_and(|no| no.takeable)
}

pub(crate) fn holds_a_line(log: &Path) -> bool {
    fs::metadata(log).is_ok_and(|m| m.len() > 0)
}

/// Whether an intent of the folder has a log with something in it, and whether the workspace has one.
pub(crate) fn logs_that_hold_lines(root: &Path) -> (bool, bool) {
    let of_intents = layout::intents_of(root).into_iter().any(|(space, intent)| {
        let l = layout::Layout::new(root.to_path_buf()).with_intent(&space, &intent);
        l.is_ok_and(|l| holds_a_line(&l.log_file()))
    });
    (of_intents, holds_a_line(&layout::workspace_log(root)))
}

/// Whether the state folder says nothing of a project that has a log. The caller knows that this machine has the
/// key. While the head of the workspace log is there, this is one look at the folder.
pub fn is_due_at(state: &Path, root: &Path) -> bool {
    if layout::workspace_head(state).exists() {
        return false;
    }
    if holds_a_line(&layout::workspace_log(root)) {
        return true;
    }
    // An older project may have no workspace log yet. Its intents tell.
    let mut any = false;
    for (space, intent) in layout::intents_of(root) {
        let Ok(l) = layout::Layout::new(root.to_path_buf()).with_intent(&space, &intent) else {
            continue;
        };
        if l.head_file(state).exists() {
            return false;
        }
        any |= shape::of_log(&l.log_file()) == shape::Shape::Light;
    }
    any
}

pub fn is_due(p: &Project) -> bool {
    is_due_at(&p.state_dir(), &p.root)
}

/// One command line for each act that needs a seal, with each act of the human's word apart. An act on a cleanup
/// entry is not here: whether it needs a seal depends on the entry.
pub fn sealed_examples() -> Vec<Vec<&'static str>> {
    let mut all: Vec<Vec<&'static str>> = Vec::new();
    // The acts of the human's word are told apart by their flags, and those on an intent and a space are any but a few.
    let named_below = ["word", "intent", "space"];
    let sealed = ROWS.iter().filter(|r| r.seal == Holds::Yes);
    for row in sealed.filter(|r| !named_below.contains(&r.word)) {
        match row.subs {
            [] => all.push(vec![row.word]),
            subs => all.extend(subs.iter().map(|s| vec![row.word, *s])),
        }
    }
    all.push(vec!["judge", "mode", "strict"]);
    for act in ["new", "use", "archive", "unarchive"] {
        all.push(vec!["intent", act]);
        all.push(vec!["space", act]);
    }
    for act in [
        "--gate",
        "--seen",
        "--keep",
        "--redo",
        "--change",
        "--absent",
        "--back",
        "--loosen-judge",
    ] {
        all.push(vec!["word", act]);
    }
    all
}

/// The words a command line names that a reader cannot run, or `None` when the command reads, or writes only
/// the reader's own file. A command that slips through here and writes the log is still refused by the log,
/// which needs the key.
pub fn sealed_act(words: &[&str]) -> Option<String> {
    is_sealed(words).then(|| words.iter().take(2).copied().collect::<Vec<_>>().join(" "))
}

/// The words for this reader, by why it has no key: none, a wrong one, one that no line here confirms, a key file
/// that cannot be read.
fn worded<'a>(p: &Project, [missing, wrong, unconfirmed, unreadable]: [&'a str; 4]) -> &'a str {
    match crate::key::find(&p.state_dir(), &p.root) {
        Found::Wrong => wrong,
        Found::Unconfirmed => unconfirmed,
        Found::Unreadable(_) => unreadable,
        Found::Missing | Found::File(_) | Found::Environment(_) => missing,
    }
}

/// The one "no" for an act that needs a seal.
pub fn sealed_no(p: &Project, act: &str) -> Fail {
    if let Some(why) = why_not(p) {
        let key = match may_be_taken() {
            true => "rebuild.sealed_take",
            false => "rebuild.sealed",
        };
        return from_key(key, &[("act", act), ("why", &why)]);
    }
    let keys = [
        "reader.sealed",
        "key.wrong.sealed",
        "key.unconfirmed.sealed",
        "key.unreadable.sealed",
    ];
    from_key(worded(p, keys), &[("act", act)])
}

/// The "no" for a write to the log that no command line named before.
pub fn no_write(p: &Project) -> Fail {
    if let Some(why) = why_not(p) {
        let key = match may_be_taken() {
            true => "rebuild.no_write_take",
            false => "rebuild.no_write",
        };
        return from_key(key, &[("why", &why)]);
    }
    let keys = [
        "reader.no_write",
        "key.wrong.no_write",
        "key.unconfirmed.no_write",
        "key.unreadable.no_write",
    ];
    from_key(worded(p, keys), &[])
}

/// The line a reader's output opens with.
pub fn banner(p: &Project) -> String {
    if let Some(why) = why_not(p) {
        return t("rebuild.banner", &[("why", &why)]);
    }
    let keys = [
        "reader.banner",
        "key.wrong.banner",
        "key.unconfirmed.banner",
        "key.unreadable.banner",
    ];
    t(worded(p, keys), &[])
}

/// The doctor's line: which kind of machine this is, and where its key comes from.
pub fn doctor_line(p: &Project) -> String {
    if let Some(why) = why_not(p) {
        return t("rebuild.banner", &[("why", &why)]);
    }
    match crate::key::find(&p.state_dir(), &p.root) {
        Found::File(_) => t("key.doctor.file", &[]),
        Found::Environment(_) => t("key.doctor.environment", &[]),
        Found::Missing => t("reader.doctor.reader", &[]),
        Found::Wrong => t("key.doctor.wrong", &[]),
        Found::Unconfirmed => t("key.doctor.unconfirmed", &[]),
        Found::Unreadable(why) => t("key.doctor.unreadable", &[("why", &why)]),
    }
}

/// The doctor's line for a project that a `bf init` of an earlier version left when it was stopped on this machine. What
/// tells it is the empty folder of the spaces, which that command made first: git brings no empty folder, so a clone of a
/// whole project, which may know nothing of the log, has none. A log in a commit that is known here speaks against it.
pub fn half_made_line(p: &Project) -> Option<String> {
    let may_be = matches!(
        crate::key::find(&p.state_dir(), &p.root),
        Found::Missing | Found::Unconfirmed
    );
    // A project whose branch for the records is named was whole once.
    if !may_be || !p.config.state_branch.is_empty() || holds_a_line(&layout::flat_log_file(&p.root))
    {
        return None;
    }
    let log = layout::workspace_log(&p.root);
    let spaces = log.ancestors().nth(2)?;
    if fs::read_dir(spaces).ok()?.next().is_some() {
        return None;
    }
    let [spaces, flat] =
        [spaces, &layout::flat_log_file(&p.root)].map(|at| p.layout.root_relative(at));
    let args = ["rev-list", "--all", "-n1", "--", &spaces, &flat];
    let known = crate::gitx::must(&p.root, &args).ok()?;
    known
        .trim()
        .is_empty()
        .then(|| t("reader.doctor.half_made", &[]))
}

/// What `bf init` says on a reader.
pub fn init_text(p: &Project) -> String {
    if let Some(why) = why_not(p) {
        return t("rebuild.banner", &[("why", &why)]);
    }
    let keys = [
        "reader.init",
        "key.wrong.init",
        "key.unconfirmed.init",
        "key.unreadable.init",
    ];
    t(worded(p, keys), &[])
}

/// The line as it is, or with the words that say its fact was not checked here.
pub fn mark(p: &Project, line: &str) -> String {
    if holds_key(p) {
        line.to_string()
    } else {
        t("reader.marked", &[("line", line)])
    }
}

/// Every line of a text of facts with those words, on a reader.
pub fn mark_all(p: &Project, text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim().is_empty() {
                l.to_string()
            } else {
                mark(p, l)
            }
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_projects_id_is_found_in_a_config_that_does_not_parse() {
        assert_eq!(
            project_id("project = \nproject_id = \"ab12\"\n[broken").as_deref(),
            Some("ab12")
        );
        assert_eq!(project_id("project = \"x\"\n"), None);
        assert_eq!(project_id("project_id = \"\"\n"), None);
    }

    #[test]
    fn what_needs_a_seal_is_named_and_what_reads_is_not() {
        for sealed in sealed_examples() {
            assert!(sealed_act(&sealed).is_some(), "{sealed:?}");
        }
        for open in [
            &["status"][..],
            &["gate", "list"],
            &["gate", "show", "plan"],
            &["verify", "run"],
            &["decision", "add"],
            &["decision", "list"],
            &["cleanup", "add"],
            &["hooks", "list"],
            &["judge", "mode"],
            &["doctor"],
            &["job", "show"],
            &["job", "handback"],
            &["duty", "list"],
            &["duty", "run"],
            &["duty", "prove"],
            &["page", "list"],
            &["sync"],
            &["pulse"],
        ] {
            assert!(sealed_act(open).is_none(), "{open:?}");
        }
        assert_eq!(sealed_act(&["gate", "open", "x"]).unwrap(), "gate open");
    }
}
