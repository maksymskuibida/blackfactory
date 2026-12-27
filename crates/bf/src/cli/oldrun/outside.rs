//! What the human approved in old runs and a clean-up can lose, for `bf oldrun outside` and the cleanup list.

use super::super::{cleanup_cmd, out, Args};
use super::reading_cmd::{redo_asked, target_or_no};
use super::whose;
use super::{facts_of, run_of};
use crate::context::caller;
use crate::flow::decide::{decide, Open};
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::events::{DECISION_ADDED, OUTSIDE_GIT, SETTLES};
use crate::flowcmd::gather;
use crate::oldrun::facts::Facts;
use crate::oldrun::outside_git::{
    folders_of, folds, gone_units, look, names_place, Folder, Matter, OutsideGit, Sought,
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
            outside_git_of(cx, &run, &f, &log)?.0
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

/// Of one run, in its own folders and in those on the cleanup lists. Second is what lies only in places of another
/// intent or run.
fn outside_git_of(cx: &mut Cx, run: &str, f: &Facts, log: &Path) -> R<(OutsideGit, OutsideGit)> {
    let p = &cx.project().clone();
    let mut sought = Sought::default();
    sought.add(f, log, &p.root);
    let mut folders = folders_of(f);
    folders.extend(cleanup_cmd::listed_folders(cx));
    let mut found = look(p, &sought, &folders);
    let owners = whose::owners(cx, run, log, f, &found)?;
    let apart = found.set_apart(&owners);
    Ok((found, apart))
}

/// How many matters a refusal names. An entry on the human's list names all: their answer counts for each.
const MATTERS_IN_A_NO: usize = 10;

/// An entry on the human's list about files of this run.
struct Filed {
    id: String,
    hashes: BTreeSet<String>,
    /// The folds that the human was shown.
    listed: Vec<String>,
    /// The places that the entry is about as a whole. None for an entry of an older engine.
    places: Option<Vec<String>>,
    /// The human kept it, or said that the list was seen.
    answered: bool,
    /// The human asked to redo it, so it answers for nothing: its files are brought to a main branch, or put before them
    /// again.
    redo: bool,
}

impl Filed {
    /// Whether it is about this whole place.
    fn holds(&self, place: &String) -> bool {
        match &self.places {
            Some(places) => places.contains(place),
            None => names_place(&self.listed, place),
        }
    }

    /// Whether it is about some of this.
    fn touches(&self, m: &Matter) -> bool {
        m.hashes.iter().any(|x| self.hashes.contains(x)) || covers(&[self], m)
    }
}

/// The texts in a list of a line.
fn texts(v: &Value) -> Option<Vec<String>> {
    let all = v.as_array()?.iter();
    Some(all.filter_map(|x| Some(x.as_str()?.into())).collect())
}

/// The entries on the list of the new intent `q`, in their order. One that settled itself is left out, because the human
/// did not answer it, unless they asked to redo it.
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
    let settled = mine.clone().filter_map(|l| texts(&l[OUTSIDE_GIT][SETTLES]));
    let settled: BTreeSet<String> = settled.flatten().collect();
    let entry = |l: &Value| {
        let id = l["id"].as_str()?.to_string();
        let about = &l[OUTSIDE_GIT];
        Some(Filed {
            hashes: texts(&about["files"])?.into_iter().collect(),
            listed: texts(&about["listed"]).unwrap_or_default(),
            places: texts(&about["places"]),
            redo: redo.contains(&id),
            answered: !is_open(&id) && !redo.contains(&id),
            id,
        })
    };
    let all = mine.filter_map(entry);
    Ok(all.filter(|x| x.redo || !settled.contains(&x.id)).collect())
}

/// Whether these entries are about all of it: about each of its files, or about every place it lies in.
fn covers(entries: &[&Filed], m: &Matter) -> bool {
    let there = |hash: &String| entries.iter().any(|x| x.hashes.contains(hash));
    let placed = |place: &String| entries.iter().any(|x| x.holds(place));
    m.hashes.iter().all(there)
        || (m.by_place && !m.places.is_empty() && m.places.iter().all(placed))
}

/// The matters that the entries `answers` leave open. What the human asked to redo is one also in a place of another, and
/// no answer for the whole place that is older than that entry holds for it.
fn left<'a>(
    all: &'a [Matter],
    entries: &[Filed],
    answers: impl Fn(&Filed) -> bool,
) -> Vec<&'a Matter> {
    let is_left = |m: &&Matter| {
        let redo = entries.iter().rposition(|x| x.redo && x.touches(m));
        let good = entries
            .iter()
            .enumerate()
            .filter(|(_, x)| !x.redo && answers(x));
        let (later, older): (Vec<_>, Vec<_>) =
            good.partition(|(at, _)| redo.is_none_or(|r| *at > r));
        let later: Vec<&Filed> = later.into_iter().map(|(_, x)| x).collect();
        let has = |hash: &String| older.iter().any(|(_, x)| x.hashes.contains(hash));
        !covers(&later, m) && !m.hashes.iter().all(has)
    };
    all.iter().filter(is_left).collect()
}

/// What the move has to ask about: what lies in its own places, and what the human asked to redo, wherever it lies. The
/// second is the rest of what lies in the places of others.
fn asked_about(look: &Look, entries: &[Filed]) -> (Vec<Matter>, Vec<Matter>) {
    let mut all = look.found.matters();
    if entries.iter().all(|x| x.answered) {
        return (all, Vec::new());
    }
    let is_redo = |m: &Matter| entries.iter().any(|x| x.redo && x.touches(m));
    let (redo, theirs): (Vec<_>, Vec<_>) = look.apart.matters().into_iter().partition(is_redo);
    all.extend(redo);
    (all, theirs)
}

/// Close each open entry that asks nothing any more: what it is about lies in a place of another intent or run, or has
/// an answer of the human in another entry. A note on the list of the new intent says why, and the answer here names the entry too.
/// `theirs` is what lies only in the places of others. `may` says whether the caller may close these entries.
fn settle(
    cx: &Cx,
    q: &Project,
    look: &Look,
    (matters, theirs): (&[Matter], &[Matter]),
    entries: &mut Vec<Filed>,
    may: impl FnOnce(&str) -> R<()>,
) -> R<Vec<String>> {
    let answered: Vec<&Filed> = entries.iter().filter(|x| x.answered).collect();
    let left = left(matters, entries, |x| x.answered);
    let mut notes = Vec::new();
    for x in entries.iter().filter(|x| !x.answered && !x.redo) {
        let of_others = theirs.iter().filter(|m| x.touches(m));
        let places: BTreeSet<&String> = of_others.flat_map(|m| &m.places).collect();
        let mut done = matters.iter().filter(|m| x.touches(m));
        let is_answered = done.any(|m| answered.iter().any(|a| a.touches(m)));
        if left.iter().any(|m| x.touches(m)) || (places.is_empty() && !is_answered) {
            continue;
        }
        let of = look.found.of_others.iter();
        let mut why: Vec<String> = of
            .filter(|o| places.contains(&o.path))
            .map(|o| {
                let of = [("path", o.path.as_str()), ("of", &o.of.join(", "))];
                t("oldrun.outside.settled.of_other", &of)
            })
            .collect();
        // A note names no entry: a sync can give an entry another number, and moves none inside a sentence.
        if is_answered {
            why.push(t("oldrun.outside.settled.answered", &[]));
        }
        let of = [("run", look.run.as_str())];
        let note = NewDecision {
            what: t("oldrun.outside.settled.what", &of),
            why: why.join(" "),
            who: t("oldrun.outside.settled.who", &of),
            ..NewDecision::default()
        };
        notes.push((x.id.clone(), note));
    }
    if notes.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = notes.iter().map(|(id, _)| id.as_str()).collect();
    may(&ids.join(", "))?;
    entries.retain(|x| !ids.contains(&x.id.as_str()));
    let mut said = Vec::new();
    for (id, note) in notes {
        let of = [("entry", id.as_str()), ("why", &note.why)];
        said.push(t("oldrun.outside.settled.said", &of));
        let settles = json!({"run": look.run, SETTLES: [id]});
        decision::add_outside(&mut cx.at(q), note, settles)?;
    }
    Ok(said)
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

/// What a look at one run found.
struct Look {
    run: String,
    facts: Facts,
    found: OutsideGit,
    /// What lies only in places of another intent or run. The move does not wait for it.
    apart: OutsideGit,
}

fn look_at_run(args: &Args, cx: &mut Cx) -> R<Look> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let facts = facts_of(cx, &run, &space, &intent, &log)?;
    let (found, apart) = outside_git_of(cx, &run, &facts, &log)?;
    Ok(Look {
        run,
        facts,
        found,
        apart,
    })
}

/// Refuse to call the move done while the look finds a file that nobody committed and that the human has not answered
/// for. The look is taken here, so no mark of an earlier one can be out of date. The answer is what is said beside the
/// success: the approved files that are only on a branch, the places of others, the files no record names, and what was
/// not looked at.
pub(super) fn settled(args: &Args, cx: &mut Cx) -> R<Vec<String>> {
    let look = look_at_run(args, cx)?;
    let (run, found) = (look.run.clone(), &look.found);
    let mut said = found.lines_of_committed(false, &all_of(Some(&run)));
    said.extend(found.lines_of_others_places());
    said.extend(found.lines_of_unnamed(false));
    let gone = gone_units(&look.facts).to_string();
    said.push(t("oldrun.done.not_looked", &[("n", &gone)]));
    if found.of_others.is_empty() && found.matters().is_empty() {
        return Ok(said);
    }
    let q = target_or_no(cx, &run)?;
    let mut entries = filed(cx, &q, &run)?;
    let (matters, theirs) = asked_about(&look, &entries);
    let may = |ids: &str| {
        if caller::take(cx.project(), args)?.agent.is_empty() {
            return Ok(());
        }
        let of = [("run", run.as_str()), ("ids", ids)];
        Err(from_key("oldrun.done.agent", &of))
    };
    said.extend(settle(
        cx,
        &q,
        &look,
        (&matters, &theirs),
        &mut entries,
        may,
    )?);
    let missing = left(&matters, &entries, |_| true);
    if !missing.is_empty() {
        let of = [
            ("run", run.as_str()),
            ("n", &missing.len().to_string()),
            ("some", &first_named(&missing)),
        ];
        return Err(from_key("oldrun.done.outside", &of));
    }
    if !left(&matters, &entries, |x| x.answered).is_empty() {
        let open = entries.iter().filter(|x| !x.answered && !x.redo);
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
    let look = look_at_run(args, cx)?;
    let (run, found) = (look.run.clone(), &look.found);
    let q = target_or_no(cx, &run)?;
    let mut entries = filed(cx, &q, &run)?;
    let (matters, theirs) = asked_about(&look, &entries);
    let mut told = found.lines_of_others_places();
    // An agent was refused above.
    told.extend(settle(
        cx,
        &q,
        &look,
        (&matters, &theirs),
        &mut entries,
        |_| Ok(()),
    )?);
    let missing = left(&matters, &entries, |_| true);
    if missing.is_empty() {
        let there = entries.iter().filter(|x| !x.redo);
        let ids: Vec<&str> = there.map(|x| x.id.as_str()).collect();
        let v = json!({"run": run, "entry": null, "entries": ids});
        out(args, &v, || {
            told.push(match matters.is_empty() {
                true => t("oldrun.outside_ask.none", &[]),
                false => t("oldrun.outside_ask.there", &[("ids", &ids.join(", "))]),
            });
            told.join("\n")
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
    // Only the places that a fold names: the human answers for no other.
    let whole: BTreeSet<&String> = missing.iter().flat_map(|m| &m.places).collect();
    let whole: Vec<&String> = whole
        .into_iter()
        .filter(|x| names_place(&listed, x))
        .collect();
    let files = json!({"run": run, "files": hashes, "listed": listed, "places": whole});
    let entry = decision::add_outside(&mut cx.at(&q), entry, files)?;
    let v = json!({"run": run, "entry": entry, "matters": missing.len()});
    out(args, &v, || {
        told.push(t(
            "oldrun.outside_ask.said",
            &[("entry", &entry), ("run", &run)],
        ));
        told.join("\n")
    });
    Ok(())
}
