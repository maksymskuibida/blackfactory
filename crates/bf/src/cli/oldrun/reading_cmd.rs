//! `bf oldrun ask`, `bf oldrun read` and `bf oldrun clear`: the reading of a migration by somebody who did not write it. The main session
//! asks and gets a token, and each reader records its verdicts with it. A "fail" stays until the text
//! changes or the main session clears it, which the human sees on their list. All three write to the log of the new
//! intent.
//!
//! The engine knows who asked and who reads from the guard ([`crate::guard::caller`]). It takes no verdict from whoever
//! asked, nor from an agent of the migrator's type. An agent of another type that wrote the files cannot be told from
//! any other, so that one is a rule for the agents alone.

use super::super::{out, Args};
use super::files::{new_files, texts_of};
use super::{check_cmd, facts_of, run_of};
use crate::events::{self, Place, TOKEN_HASH};
use crate::flow::decide::{Act, Ev};
use crate::flow::page;
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::events::{decode_with, FAILS};
use crate::flowcmd::gather;
use crate::flowcmd::token;
use crate::guard::caller::{self, Caller};
use crate::oldrun::reading::{self, Readings, Said};
use crate::oldrun::{facts, readback, state};
use crate::refusal::{from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The agent that writes a migration.
const MIGRATOR: &str = "migrator";

/// The intent that the run moves to, as the last start of the move says, also once the move is done.
fn target(cx: &Cx, run: &str) -> R<Option<Project>> {
    let log = cx.workspace_log()?;
    let mut lines = log.events.iter().rev();
    let started = lines.find(|l| l["kind"] == "oldrun.started" && l["run"] == run);
    let to = started.and_then(|l| state::split_run(l["to"].as_str()?));
    let p = cx.project();
    Ok(to.and_then(|(space, intent)| Project::discover_in(&p.root, space, intent).ok()))
}

/// The same for a command that rests on the readings. A damaged log is named as that, and not as a move that nobody
/// started or a token that nobody gave out.
fn target_or_no(cx: &Cx, run: &str) -> R<Project> {
    events::require_writable(cx.project(), Place::Workspace)?;
    let to = target(cx, run)?;
    let to = to.ok_or_else(|| from_key("oldrun.not_started", &[("run", run)]))?;
    events::require_writable(&to, Place::Intent)?;
    Ok(to)
}

/// The entries of the list that a word of the human asked to redo.
fn redo_asked(
    lines: &[Value],
    human_words: &BTreeSet<u64>,
    absent_moves: &BTreeMap<u64, bool>,
) -> BTreeSet<String> {
    let said = decode_with(lines, human_words, absent_moves).events;
    let acts = said.into_iter().filter_map(|e| match e {
        Ev::Word {
            human: true, acts, ..
        } => Some(acts),
        _ => None,
    });
    let redo = acts.flatten().filter_map(|a| match a {
        Act::Redo { entries } => Some(entries),
        _ => None,
    });
    redo.flatten().collect()
}

/// How the readings of these items stand. Each item is marked with its own. A damaged log of the new intent is said as
/// that: a verdict in it counts for nothing, and nobody can tell what it held.
pub(super) fn stand(cx: &Cx, run: &str, items: &mut [readback::Read]) -> R<Readings> {
    let verdicts = match target(cx, run)? {
        Some(q) => {
            events::require_writable(&q, Place::Intent)?;
            let mut there = cx.at(&q);
            let lines = there.log()?.events;
            let st = there.state()?;
            let said = redo_asked(&lines, &st.human_words, &st.absent_moves);
            reading::verdicts(&lines, run, &said)
        }
        None => Vec::new(),
    };
    Ok(reading::stand(items, &verdicts))
}

/// Refuse to call the move done while the check of the new intent's files finds a gap, or an item is unread or failed.
pub(super) fn all_read(args: &Args, cx: &Cx) -> R<()> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let q = target_or_no(cx, &run)?;
    let dir = q.records_dir();
    let texts = texts_of(&dir, &run)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let (report, readings) = check_cmd::look(cx, &f, &dir.to_string_lossy(), &texts)?;
    if !report.ok() {
        let gaps = report.gaps.len().to_string();
        let dir = crate::remote::shown_dir(&dir);
        let of = [("run", run.as_str()), ("gaps", &gaps), ("dir", &dir)];
        return Err(from_key("oldrun.done.gaps", &of));
    }
    if !readings.complete() {
        return Err(open("oldrun.done", &run, &readings));
    }
    Ok(())
}

/// The "no" of a command that asks for a full reading, with the counts and whose step is next.
pub(super) fn open(key: &str, run: &str, readings: &Readings) -> Fail {
    let ids: Vec<&str> = readings.failed.iter().map(|(id, _)| id.as_str()).collect();
    let named = if ids.is_empty() {
        String::new()
    } else {
        t("oldrun.reading.failed_ids", &[("ids", &ids.join(", "))])
    };
    // Whose step comes first depends on whether a reader failed something.
    let key = match readings.failed.is_empty() {
        true => [key, "unread"].join("."),
        false => [key, "failed"].join("."),
    };
    from_key(
        &key,
        &[
            ("run", run),
            ("needed", &readings.needed.to_string()),
            ("failed", &readings.failed.len().to_string()),
            ("unread", &readings.unread.len().to_string()),
            ("ids", &named),
        ],
    )
}

fn no_migrator(who: &Caller) -> R<()> {
    match who.agent_type == MIGRATOR {
        true => Err(from_key("oldrun.reading.migrator", &[])),
        false => Ok(()),
    }
}

/// What a reader has to read, from the files that `--records` names.
fn to_read(args: &Args, cx: &Cx) -> R<(String, String, facts::Facts, Vec<readback::Read>)> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let (dir, texts) = new_files(args, &run)?;
    let (pages, _) = gather::parse_records(&texts)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let items = readback::items(&f, &pages, &[]);
    Ok((run, dir, f, items))
}

pub(super) fn cmd_ask(args: &Args, cx: &mut Cx) -> R<()> {
    // Whoever asks may not read. An agent that asked would leave its session free to pass its own work.
    let caller = caller::take(cx.project(), args)?;
    if !caller.agent.is_empty() {
        return Err(from_key("oldrun.reading.ask_agent", &[]));
    }
    let (run, dir, f, items) = to_read(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let token = token::fresh()?;
    let line = json!({"run": run, "asker": caller.who(), "items": items.len(), TOKEN_HASH: token::hash(&token)});
    gather::append(&mut cx.at(&q), vec![(reading::ASKED.to_string(), line)])?;
    let n = items.len();
    let parts = readback::split(items).len();
    let damaged = readback::damaged(&f);
    let v = json!({"run": run, "token": token, "items": n, "parts": parts, "damaged": damaged});
    out(args, &v, || {
        let mut said = damaged.clone();
        said.push(t(
            "oldrun.reading.asked",
            &[
                ("run", &run),
                ("dir", &crate::remote::shown_dir(dir.as_ref())),
                ("token", &token),
                ("items", &n.to_string()),
                ("parts", &parts.to_string()),
            ],
        ));
        said.join("\n\n")
    });
    Ok(())
}

/// The verdicts of a reader's file.
fn verdicts_in(file: &str) -> R<Vec<Said>> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        let words = [("file", file), ("why", &*e.to_string())];
        from_key("oldrun.reading.no_file", &words)
    })?;
    let parsed = page::parse(file, &text).map_err(|e| gather::parse_refusal(&e))?;
    let mut said = Vec::new();
    for item in parsed.items {
        let pass = match item.kind.to_ascii_lowercase().as_str() {
            "pass" => true,
            "fail" => false,
            _ => {
                let of = [("id", item.id.as_str()), ("kind", item.kind.as_str())];
                return Err(from_key("oldrun.reading.no_verdict", &of));
            }
        };
        let mark = item
            .parts
            .iter()
            .find(|(name, _)| name == reading::MARK_PART);
        said.push(Said {
            pass,
            mark: mark.map_or(String::new(), |(_, text)| text.trim().to_string()),
            id: item.id,
            sentence: item.sentence,
        });
    }
    if said.is_empty() {
        return Err(from_key("oldrun.reading.empty", &[("file", file)]));
    }
    Ok(said)
}

pub(super) fn cmd_read(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // A file that is a link into the state folder is not read for the caller.
    let file = args.flag("file").unwrap_or("");
    if Path::new(file).exists() {
        p.safe_input(Path::new(file))?;
    }
    let caller = caller::take(&p, args)?;
    no_migrator(&caller)?;
    let (run, _, _, mut items) = to_read(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let mut there = cx.at(&q);
    let lines = there.log()?.events;
    let ended = token::ended_by_archive(&q, &lines);
    let given = args.flag("token").unwrap_or("");
    let asked = |l: &&Value| {
        l["kind"] == reading::ASKED && l["run"] == run.as_str() && token::is_of(l, given)
    };
    if !lines.iter().filter(asked).any(|l| !ended.is_over(l)) {
        return Err(from_key("oldrun.reading.bad_token", &[("run", &run)]));
    }
    if reading::askers(&lines, &run).contains(caller.who().as_str()) {
        return Err(from_key("oldrun.reading.asker", &[]));
    }
    let said = verdicts_in(file)?;
    let verdicts = reading::recorded(&items, &said).map_err(|unfit| {
        let (unknown, other) = (unfit.unknown.join(", "), unfit.other_text.join(", "));
        match unknown.is_empty() {
            true => from_key("oldrun.reading.other_text", &[("ids", &other)]),
            false => from_key("oldrun.reading.unknown", &[("ids", &unknown)]),
        }
    })?;
    let line = json!({"run": run, "reading": crate::util::random_hex(6)?, "by": caller.who(), "agent_type": caller.agent_type, "items": verdicts});
    gather::append(&mut there, vec![(reading::RECORDED.to_string(), line)])?;
    let readings = stand(cx, &run, &mut items)?;
    let v = json!({"run": run, "recorded": said.len(), "readings": readings.json()});
    out(args, &v, || {
        let n = said.len().to_string();
        let mut lines = vec![t("oldrun.reading.recorded", &[("n", &n)])];
        lines.extend(readings.lines());
        lines.join("\n")
    });
    Ok(())
}

/// Let an item stand that a reader failed. The entry on the human's list says what the reader said and why the main
/// session does not follow it, and it is the line that clears the "fail".
pub(super) fn cmd_clear(args: &Args, cx: &mut Cx) -> R<()> {
    let caller = caller::take(cx.project(), args)?;
    if !caller.agent.is_empty() {
        return Err(from_key("oldrun.clear.agent", &[]));
    }
    let why = args.flag("why").unwrap_or("").trim();
    let Some(id) = args.pos.get(3).filter(|_| !why.is_empty()) else {
        return Err(from_key("oldrun.clear.unsaid", &[]));
    };
    let (run, _, _, mut items) = to_read(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let readings = stand(cx, &run, &mut items)?;
    let failed = readings.failed.iter().find(|(of, _)| of == id);
    let item = items.iter().find(|i| i.id == *id);
    let (Some((_, said)), Some(item)) = (failed, item) else {
        return Err(from_key("oldrun.clear.not_failed", &[("id", id)]));
    };
    let of = [("run", run.as_str()), ("id", id), ("said", said)];
    let entry = NewDecision {
        important: true,
        what: t("oldrun.clear.entry.what", &of),
        why: why.to_string(),
        undo: t("oldrun.clear.entry.undo", &of),
        redo_cost: t("oldrun.clear.entry.cost", &of),
        who: t("oldrun.clear.entry.who", &of),
    };
    let cleared = json!({"run": run, "id": id, "fp": reading::fingerprint(item),
        FAILS: readings.fails.get(id.as_str())});
    let entry = decision::add_clearing(&mut cx.at(&q), entry, cleared)?;
    let now = stand(cx, &run, &mut items)?;
    let v = json!({"run": run, "id": id, "entry": entry, "readings": now.json()});
    out(args, &v, || {
        let mut lines = vec![t("oldrun.clear.said", &[("id", id), ("entry", &entry)])];
        lines.extend(now.lines());
        lines.join("\n")
    });
    Ok(())
}
