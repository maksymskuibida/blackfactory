//! What the human approved in old runs and a clean-up can lose, for `bf oldrun outside` and the cleanup list.

use super::super::{cleanup_cmd, out, Args};
use super::reading_cmd::{redo_asked, target_or_no};
use super::{facts_of, run_of};
use crate::context::caller;
use crate::flow::decide::{decide, Open};
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::events::{DECISION_ADDED, OUTSIDE_GIT};
use crate::flowcmd::gather;
use crate::oldrun::facts::Facts;
use crate::oldrun::outside_git::{
    folders_of, folds, gone_units, look, Folder, Matter, OutsideGit, Sought,
};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// Print the approved files that no main branch holds: of one run, or of every old run.
pub(super) fn cmd_outside(args: &Args, cx: &mut Cx) -> R<()> {
    let run = args.pos.get(2).map(String::as_str);
    let mut found = match run {
        Some(_) => {
            let (run, space, intent, log) = run_of(args, cx.project())?;
            let f = facts_of(cx, &run, &space, &intent, &log)?;
            outside_git_of(cx, &f, &log)
        }
        None => {
            let folders = cleanup_cmd::listed_folders(cx);
            outside_git(cx, &folders)
        }
    };
    let all = args.has("all");
    if !all {
        found.first_few();
    }
    out(args, &json!({"outside_git": found}), || {
        let lines = found.lines(all, &all_of(run));
        match lines.is_empty() {
            true => t("oldrun.outside.none", &[]),
            false => lines.join("\n"),
        }
    });
    Ok(())
}

/// The command that names every file, of one run or of all.
pub(crate) fn all_of(run: Option<&str>) -> String {
    match run {
        Some(run) => t("oldrun.outside.command.all", &[("run", run)]),
        None => t("oldrun.outside.command.all_runs", &[]),
    }
}

/// What a command says that does not look: the look walks every working copy whole, and the facts and the check of a
/// run are asked for many times.
pub(super) fn not_looked(run: &str) -> (Value, String) {
    let command = t("oldrun.outside.command", &[("run", run)]);
    let data = json!({"looked": false, "command": command});
    (data, t("oldrun.outside.where", &[("run", run)]))
}

/// Of every old run of the project. `folders` are those on the cleanup list.
pub(crate) fn outside_git(cx: &Cx, folders: &[Folder]) -> OutsideGit {
    let p = cx.project();
    let mut sought = Sought::default();
    let mut unread = Vec::new();
    let mut folders = folders.to_vec();
    for (run, log) in crate::oldrun::old_runs(&p.root) {
        let parts = run.split_once('/');
        let facts = parts.and_then(|(space, intent)| facts_of(cx, &run, space, intent, &log).ok());
        let Some(f) = facts else {
            unread.push(run);
            continue;
        };
        sought.add(&f, &log, &p.root);
        folders.extend(folders_of(&f));
    }
    let mut found = look(p, &sought, &folders);
    found.runs_not_read = unread;
    found
}

/// Of one run, in its own folders and in those on the cleanup lists.
fn outside_git_of(cx: &mut Cx, f: &Facts, log: &Path) -> OutsideGit {
    let p = &cx.project().clone();
    let mut sought = Sought::default();
    sought.add(f, log, &p.root);
    let mut folders = folders_of(f);
    folders.extend(cleanup_cmd::listed_folders(cx));
    look(p, &sought, &folders)
}

/// How many matters a refusal names. An entry on the human's list names all: their answer counts for each.
const MATTERS_IN_A_NO: usize = 10;

/// An entry on the human's list about files of this run.
struct Filed {
    id: String,
    hashes: BTreeSet<String>,
    /// The human kept it, or said that the list was seen.
    answered: bool,
}

/// The entries on the list of the new intent `q`. One that the human asked to redo counts for nothing any more: the
/// files are brought to a main branch then, or put before the human again.
fn filed(cx: &Cx, q: &Project, run: &str) -> R<Vec<Filed>> {
    let mut there = cx.at(q);
    let lines = there.log()?.events;
    let st = there.state()?;
    let redo = redo_asked(&lines, &st.human_words, &st.absent_moves);
    let open = decide(&gather::gather_log(&mut there)?.input()).open_list;
    let is_open = |id: &str| {
        open.iter()
            .any(|x| matches!(x, Open::Entry(e) | Open::Redo(e) if e == id))
    };
    let mine = lines
        .iter()
        .filter(|l| l["kind"] == DECISION_ADDED && l[OUTSIDE_GIT]["run"] == run);
    let entry = |l: &Value| {
        let id = l["id"].as_str()?.to_string();
        let hashes = l[OUTSIDE_GIT]["files"].as_array()?.iter();
        Some(Filed {
            hashes: hashes
                .filter_map(|x| Some(x.as_str()?.to_string()))
                .collect(),
            answered: !is_open(&id),
            id,
        })
    };
    let all = mine.filter_map(entry);
    Ok(all.filter(|x| !redo.contains(&x.id)).collect())
}

/// The matters that none of these entries covers whole.
fn not_in<'a>(matters: &'a [Matter], entries: &[&Filed]) -> Vec<&'a Matter> {
    let there = |hash: &String| entries.iter().any(|x| x.hashes.contains(hash));
    let open = matters.iter().filter(|m| !m.hashes.iter().all(there));
    open.collect()
}

fn first_named(matters: &[&Matter]) -> String {
    let lines = matters.iter().map(|m| m.line.as_str());
    let lines: Vec<&str> = lines.take(MATTERS_IN_A_NO).collect();
    let some = lines.join("; ");
    match matters.len().saturating_sub(MATTERS_IN_A_NO) {
        0 => some,
        more => t(
            "oldrun.outside.and_more",
            &[("some", &some), ("n", &more.to_string())],
        ),
    }
}

fn look_at_run(args: &Args, cx: &mut Cx) -> R<(String, Facts, OutsideGit)> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let found = outside_git_of(cx, &f, &log);
    Ok((run, f, found))
}

/// Refuse to call the move done while the look finds a file that nobody committed and that the human has not answered
/// for. The look is taken here, so no mark of an earlier one can be out of date. The answer is what is said beside the
/// success: the approved files that are only on a branch, the files no record names, and what was not looked at.
pub(super) fn settled(args: &Args, cx: &mut Cx) -> R<Vec<String>> {
    let (run, f, found) = look_at_run(args, cx)?;
    let mut said = found.lines_of_committed(false, &all_of(Some(&run)));
    said.extend(found.lines_of_unnamed(false));
    let gone = gone_units(&f).to_string();
    said.push(t("oldrun.done.not_looked", &[("n", &gone)]));
    let matters = found.matters();
    if matters.is_empty() {
        return Ok(said);
    }
    let q = target_or_no(cx, &run)?;
    let entries = filed(cx, &q, &run)?;
    let missing = not_in(&matters, &entries.iter().collect::<Vec<_>>());
    if !missing.is_empty() {
        let of = [
            ("run", run.as_str()),
            ("n", &missing.len().to_string()),
            ("some", &first_named(&missing)),
        ];
        return Err(from_key("oldrun.done.outside", &of));
    }
    let answered: Vec<&Filed> = entries.iter().filter(|x| x.answered).collect();
    if !not_in(&matters, &answered).is_empty() {
        let open = entries.iter().filter(|x| !x.answered);
        let ids: Vec<&str> = open.map(|x| x.id.as_str()).collect();
        let of = [("run", run.as_str()), ("ids", &ids.join(", "))];
        return Err(from_key("oldrun.done.outside_open", &of));
    }
    Ok(said)
}

/// Put what the look finds before the human, as one entry on their list. The main session runs it.
pub(super) fn cmd_outside_ask(args: &Args, cx: &mut Cx) -> R<()> {
    let caller = caller::take(cx.project(), args)?;
    if !caller.agent.is_empty() {
        return Err(from_key("oldrun.outside_ask.agent", &[]));
    }
    let (run, _, found) = look_at_run(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let matters = found.matters();
    let entries = filed(cx, &q, &run)?;
    let missing = not_in(&matters, &entries.iter().collect::<Vec<_>>());
    if missing.is_empty() {
        let ids: Vec<&str> = entries.iter().map(|x| x.id.as_str()).collect();
        let v = json!({"run": run, "entry": null, "entries": ids});
        out(args, &v, || match matters.is_empty() {
            true => t("oldrun.outside_ask.none", &[]),
            false => t("oldrun.outside_ask.there", &[("ids", &ids.join(", "))]),
        });
        return Ok(());
    }
    let mut listed = folds(&missing);
    let places = listed.len();
    listed.extend(found.counted());
    let of = [
        ("run", run.as_str()),
        (
            "n",
            &missing.iter().map(|m| m.count).sum::<usize>().to_string(),
        ),
        ("folds", &places.to_string()),
        ("command", &all_of(Some(&run))),
    ];
    let entry = NewDecision {
        important: true,
        what: t("oldrun.outside_ask.entry.what", &of),
        why: t("oldrun.outside_ask.entry.why", &of),
        undo: t("oldrun.outside_ask.entry.undo", &of),
        redo_cost: t("oldrun.outside_ask.entry.cost", &of),
        who: t("oldrun.outside_ask.entry.who", &of),
    };
    let hashes: BTreeSet<&String> = missing.iter().flat_map(|m| &m.hashes).collect();
    let files = json!({"run": run, "files": hashes, "listed": listed});
    let entry = decision::add_outside(&mut cx.at(&q), entry, files)?;
    let v = json!({"run": run, "entry": entry, "matters": missing.len()});
    out(args, &v, || {
        t(
            "oldrun.outside_ask.said",
            &[("entry", &entry), ("run", &run)],
        )
    });
    Ok(())
}
