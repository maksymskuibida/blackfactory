//! `bf oldrun start|done|aside`: what the engine keeps about an old run, in the state folder and the workspace log,
//! and the entry of a run set aside on the human's list.

use super::super::{out, Args};
use super::{facts_of, outside, reading_cmd, run_of};
use crate::events::kinds::NUMBERS_START;
use crate::events::{self, Event, Scope};
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::gather::append;
use crate::flowcmd::numbered::Numbers;
use crate::hook::shape;
use crate::oldrun::facts::Facts;
use crate::oldrun::state;
use crate::refusal::{from_key, Fail, R};
use crate::session::files;
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings;
use serde_json::{json, Value};

/// The lock over the old-run state.
const STATE_LOCK: &str = "old-runs.lock";

fn set_aside(run: &str, why: &str) -> NewDecision {
    let words = |key: &str| strings::t(key, &[("run", run)]);
    NewDecision {
        important: true,
        what: words("oldrun.aside.entry.what"),
        why: why.to_string(),
        undo: words("oldrun.aside.entry.undo"),
        redo_cost: words("oldrun.aside.entry.cost"),
        who: words("oldrun.aside.entry.who"),
    }
}

/// Set what a command said about a run, under the state lock, and record it in the workspace log. When the log
/// takes no line, the state goes back to what it was.
/// Returns whether an entry for the human's list was filed, which only `aside` asks for.
fn record(cx: &mut Cx, run: &str, entry: state::Entry, kind: &str, data: Value) -> R<bool> {
    let what = strings::t("oldrun.lock.what", &[]);
    let p = &cx.project().clone();
    events::require_writable(p, events::Place::Workspace)?;
    let lock = crate::lock::guards::state_leaf(cx, STATE_LOCK, &what)?;
    let was = state::entry(&p.state_dir(), run);
    let is_aside = matches!(entry, state::Entry::Aside { .. });
    state::set(&p.state_dir(), run, entry).map_err(|e| {
        Fail::Error(strings::t(
            "oldrun.state.unwritten",
            &[("why", &e.to_string())],
        ))
    })?;
    drop(lock);
    if let Err(e) = crate::context::record::append_to(p, &Scope::Workspace, Event::new(kind, data))
    {
        let _lock = crate::lock::guards::state_leaf(cx, STATE_LOCK, &what)?;
        let _ = state::put_back(&p.state_dir(), run, was);
        return Err(e);
    }
    // A run set aside goes on the list for the human, as an entry of the intent in hand. In the old run's own
    // session that intent takes none: the one the run was started to does, and with none the next command
    // that has one in hand.
    if !is_aside {
        return Ok(false);
    }
    if takes_entries(cx) {
        file_aside(cx, run)?;
        return Ok(true);
    }
    let to = match &was {
        Some(state::Entry::Started { to, .. }) => state::split_run(to),
        _ => None,
    };
    let to = to.and_then(|(space, intent)| Project::discover_in(&p.root, space, intent).ok());
    let to = to.map(|q| cx.at(&q));
    match to.and_then(|mut cx| takes_entries(&mut cx).then_some(cx)) {
        Some(mut cx) => {
            file_aside(&mut cx, run)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Whether an entry for the human's list can go into the intent `p` is open on. The list of an archived one is
/// shown to nobody.
pub(crate) fn takes_entries(cx: &mut Cx) -> bool {
    let p = cx.project().clone();
    let can = p.layout.has_intent() && shape::writable(&p) && !crate::reader::is_reader(&p);
    can && cx.registry().is_ok_and(|reg| {
        let shut = reg.spaces.get(p.space()).is_some_and(|s| s.archived);
        !shut
            && !reg
                .intent(p.space(), p.intent())
                .is_some_and(|i| i.archived)
    })
}

/// Put a run that was set aside on the human's list, as an entry of the intent `cx` is open on, unless an intent
/// took it already. It is marked as filed first, so two commands never file it twice, and the mark goes away
/// again when the entry cannot be written.
fn file_aside(cx: &mut Cx, run: &str) -> R<()> {
    let state_dir = cx.project().state_dir();
    let what = strings::t("oldrun.lock.what", &[]);
    let lock = crate::lock::guards::state_leaf(cx, STATE_LOCK, &what)?;
    let was = state::entry(&state_dir, run);
    let Some(state::Entry::Aside {
        why,
        at,
        unfiled: true,
    }) = was.clone()
    else {
        return Ok(());
    };
    let filed = state::Entry::Aside {
        why: why.clone(),
        at,
        unfiled: false,
    };
    state::set(&state_dir, run, filed.clone())?;
    drop(lock);
    // Another machine may have filed it, and its lines came here since.
    if events::takein::is_filed_in(cx.project(), run, at) {
        return Ok(());
    }
    if let Err(e) = decision::add_of_run(cx, set_aside(run, &why), run) {
        let _lock = crate::lock::guards::state_leaf(cx, STATE_LOCK, &what)?;
        // Another command may have dealt with the run since.
        if state::entry(&state_dir, run) == Some(filed) {
            state::put_back(&state_dir, run, was)?;
        }
        return Err(e);
    }
    Ok(())
}

/// A run that was set aside while no intent could take its entry goes on the human's list with the first command
/// that has an intent in hand.
pub(crate) fn file_waiting_asides(cx: &mut Cx) {
    if !takes_entries(cx) {
        return;
    }
    for run in state::unfiled(&cx.project().state_dir()) {
        // One that cannot be filed now stays noted for the next command.
        let _ = file_aside(cx, &run);
    }
}

/// The new intent counts its own decisions, policy edits and cleanup entries from above the highest old id of the same
/// letter, so that no old id is also a new one.
fn start_numbers(cx: &mut Cx, run: &str, facts: &Facts) -> R<()> {
    let ids = facts.approved.iter().map(|a| a.id.as_str());
    let ids = ids.chain(facts.dropped.iter().map(|d| d.id.as_str()));
    let ids = ids.chain(facts.changed_by_judge.iter().map(|c| c.id.as_str()));
    let ids = ids.chain(facts.rules.iter().map(|r| r.id.as_str()));
    let highest = Numbers::of(ids);
    if cx.state()?.flow_numbers.covers(&highest) {
        return Ok(());
    }
    let line = json!({"run": run, "above": highest});
    append(cx, vec![(NUMBERS_START.to_string(), line)])?;
    Ok(())
}

pub(super) fn cmd_start(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let Some(to) = args.flag("to") else {
        return Err(from_key("oldrun.no_to", &[("run", &run)]));
    };
    let (to_space, to_intent) = match to.split_once('/') {
        Some((s, i)) => (s.to_string(), i.to_string()),
        None => (space.clone(), to.to_string()),
    };
    let target = format!("{to_space}/{to_intent}");
    if !layout::intents_of(&p.root).contains(&(to_space.clone(), to_intent.clone()))
        || target == run
    {
        return Err(from_key("oldrun.no_target", &[("to", &target)]));
    }
    if crate::oldrun::is_old(&p.root, &to_space, &to_intent) {
        return Err(from_key("oldrun.old_target", &[("to", &target)]));
    }
    let facts = facts_of(cx, &run, &space, &intent, &log)?;
    let q = Project::discover_in(&p.root, &to_space, &to_intent)?;
    start_numbers(&mut cx.at(&q), &run, &facts)?;
    let session = args.ctx.as_ref().and_then(|c| c.session_id.clone());
    record(
        cx,
        &run,
        state::Entry::Started {
            to: target.clone(),
            at: crate::util::now_secs(),
        },
        "oldrun.started",
        json!({"run": run, "to": target, "session": session}),
    )?;
    // The session that starts the migration works on the new intent from here, with no word needed: the
    // run it leaves is history.
    if let Some(id) = &session {
        files::update(p, id, |f| {
            f.space = Some(to_space.clone());
            f.intent = Some(to_intent.clone());
            Ok(())
        })?;
    }
    let tied = session.is_some();
    let key = if tied {
        "oldrun.started.tied"
    } else {
        "oldrun.started.untied"
    };
    out(
        args,
        &json!({"run": run, "to": target, "tied": tied}),
        || strings::t(key, &[("run", &run), ("to", &target)]),
    );
    Ok(())
}

pub(super) fn cmd_done(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, ..) = run_of(args, p)?;
    let readings = reading_cmd::finished(args, cx)?;
    let beside = outside::settled(args, cx)?;
    record(
        cx,
        &run,
        state::Entry::Done {
            at: crate::util::now_secs(),
        },
        "oldrun.done",
        json!({"run": run}),
    )?;
    let v = json!({"run": run, "state": "done", "readings": readings.json()});
    out(args, &v, || {
        let mut said = vec![strings::t("oldrun.done.said", &[("run", &run)])];
        said.extend(readings.left_lines());
        said.extend(beside);
        said.join("\n")
    });
    Ok(())
}

pub(super) fn cmd_aside(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, ..) = run_of(args, p)?;
    let Some(why) = args.flag("why").filter(|w| !w.trim().is_empty()) else {
        return Err(from_key("oldrun.no_why", &[("run", &run)]));
    };
    let filed = record(
        cx,
        &run,
        state::Entry::Aside {
            why: why.to_string(),
            at: crate::util::now_secs(),
            unfiled: true,
        },
        "oldrun.aside",
        json!({"run": run, "why": why}),
    )?;
    out(
        args,
        &json!({"run": run, "state": "aside", "filed": filed}),
        || {
            let mut said = strings::t("oldrun.aside.said", &[("run", &run), ("why", why)]);
            if !filed {
                said.push('\n');
                said.push_str(&strings::t("oldrun.aside.not_filed", &[("run", &run)]));
            }
            said
        },
    );
    Ok(())
}
