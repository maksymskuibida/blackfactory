//! `bf oldrun ask`, `bf oldrun read` and `bf oldrun clear`: the reading of a migration by somebody who did not write it. The main session
//! asks and gets a token, and each reader records its verdicts with it. A "fail" stays until the text
//! changes or the main session clears it, which the human sees on their list. All three write to the log of the new
//! intent.
//!
//! The engine knows who asked and who reads from the guard ([`crate::context::caller`]). It takes no verdict from whoever
//! asked, nor from an agent of the migrator's type. An agent of another type that wrote the files cannot be told from
//! any other, so that one is a rule for the agents alone.

use super::super::{out, Args};
use super::files::{from_here, new_files, texts_of};
use super::{check_cmd, facts_of, gate_page, readback_cmd, run_of, waits};
use crate::context::caller::{self, Caller};
use crate::events::{self, Place, TOKEN_HASH};
use crate::flow::decide::{Act, Ev};
use crate::flow::page;
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::events::{decode_with, FAILS};
use crate::flowcmd::gather;
use crate::flowcmd::token;
use crate::oldrun::pairs::{approved_texts, is_contradiction};
use crate::oldrun::reading::{self, Left, Readings, Said, Verdict};
use crate::oldrun::{blind, facts, readback, state};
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
pub(super) fn target(cx: &Cx, run: &str) -> R<Option<Project>> {
    let log = cx.workspace_log()?;
    let mut lines = log.events.iter().rev();
    let started = lines.find(|l| l["kind"] == "oldrun.started" && l["run"] == run);
    let to = started.and_then(|l| state::split_run(l["to"].as_str()?));
    let p = cx.project();
    Ok(to.and_then(|(space, intent)| Project::discover_in(&p.root, space, intent).ok()))
}

/// What the human said, which lies in the log of the intent that the run moves to.
pub(super) fn theirs(cx: &Cx, run: &str) -> R<Option<gate_page::Said>> {
    let to = target(cx, run)?;
    let to = to.map(|q| gate_page::Said::of(&mut cx.at(&q)));
    to.transpose()
}

/// The same for a command that rests on the readings. A damaged log is named as that, and not as a move that nobody
/// started or a token that nobody gave out.
pub(super) fn target_or_no(cx: &Cx, run: &str) -> R<Project> {
    events::require_writable(cx.project(), Place::Workspace)?;
    let to = target(cx, run)?;
    let to = to.ok_or_else(|| from_key("oldrun.not_started", &[("run", run)]))?;
    events::require_writable(&to, Place::Intent)?;
    Ok(to)
}

/// The entries of the list that a word of the human asked to redo.
pub(super) fn redo_asked(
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

/// The lines of the new intent's log, and the verdicts on the run in them. A damaged log is said as that: a verdict in it
/// counts for nothing, and nobody can tell what it held.
fn recorded(cx: &Cx, run: &str) -> R<(Vec<Value>, Vec<Verdict>)> {
    let Some(q) = target(cx, run)? else {
        return Ok(Default::default());
    };
    events::require_writable(&q, Place::Intent)?;
    let mut there = cx.at(&q);
    let lines = there.log()?.events;
    let st = there.state()?;
    let said = redo_asked(&lines, &st.human_words, &st.absent_moves);
    let verdicts = reading::verdicts(&lines, run, &said);
    Ok((lines, verdicts))
}

/// How the readings of these items stand. Each item is marked with its own.
pub(super) fn stand(cx: &Cx, run: &str, items: &mut [readback::Read]) -> R<Readings> {
    let (_, verdicts) = recorded(cx, run)?;
    Ok(reading::stand(items, &verdicts))
}

/// The same with the items that left the reading. `pages` are the files, or nothing when they
/// do not parse: then nobody can say what left.
pub(super) fn stand_and_left(
    cx: &Cx,
    run: &str,
    items: &mut [readback::Read],
    pages: Option<&[page::Page]>,
) -> R<Readings> {
    let (lines, verdicts) = recorded(cx, run)?;
    let mut readings = reading::stand(items, &verdicts);
    if let Some(pages) = pages {
        let (there, pairs) = (reading::places(pages), reading::pairs_in(pages));
        readings.left = reading::left(&lines, run, &verdicts, items, &there, &pairs);
    }
    Ok(readings)
}

/// Refuse to call the move done while the check of the new intent's files finds a gap, an item is unread or failed, or
/// something of the move waits for the human. Gives how the readings stand.
pub(super) fn finished(args: &Args, cx: &Cx) -> R<Readings> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let q = target_or_no(cx, &run)?;
    let dir = q.records_dir();
    let texts = texts_of(&dir, &run)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let looked = check_cmd::look(cx, &f, &dir.to_string_lossy(), &texts)?;
    if !looked.ok() {
        let gaps = looked.gaps().to_string();
        let dir = crate::remote::shown_dir(&dir);
        let of = [("run", run.as_str()), ("gaps", &gaps), ("dir", &dir)];
        return Err(from_key("oldrun.done.gaps", &of));
    }
    let (report, readings) = (looked.report, looked.readings);
    none_left("oldrun.done", &run, &readings)?;
    if !readings.complete() {
        return Err(open("oldrun.done", &run, &readings));
    }
    waits::nothing_waits(cx, &q, &run, &report.rules, &texts)?;
    Ok(readings)
}

/// Refuse while an item that had to be read is in the reading no more, and nobody let it go. One that a reader failed must not
/// drop out by losing its old ids or its place. The check and the end of the move ask the same, so that nothing comes up only
/// after the human approved.
pub(super) fn none_left(key: &str, run: &str, readings: &Readings) -> R<()> {
    if readings.left.is_empty() {
        return Ok(());
    }
    let what = readings.left_lines().join(" ");
    let key = [key, "left"].join(".");
    Err(from_key(&key, &[("run", run), ("what", &what)]))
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
            (
                "unread",
                &(readings.unread.len() + readings.half_read()).to_string(),
            ),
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
struct ToRead {
    run: String,
    dir: String,
    facts: facts::Facts,
    items: Vec<readback::Read>,
    /// The files that hold the entry of a contradiction.
    pairs: Vec<String>,
}

fn to_read(args: &Args, cx: &Cx) -> R<ToRead> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let (dir, texts) = new_files(args, &run)?;
    let (pages, _) = gather::parse_records(&texts)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let theirs = theirs(cx, &run)?;
    let said = |words: &str, ids: &[&str]| theirs.as_ref()?.answers(words, ids);
    let items = readback::items_told(&f, &pages, &[], &said);
    let holds = |p: &&page::Page| p.items.iter().any(is_contradiction);
    let pairs = pages.iter().filter(holds).map(|p| p.file.clone()).collect();
    Ok(ToRead {
        run,
        dir,
        facts: f,
        items,
        pairs,
    })
}

pub(super) fn cmd_ask(args: &Args, cx: &mut Cx) -> R<()> {
    // Whoever asks may not read. An agent that asked would leave its session free to pass its own work.
    let caller = caller::take(cx.project(), args)?;
    if !caller.agent.is_empty() {
        return Err(from_key("oldrun.reading.ask_agent", &[]));
    }
    let ToRead {
        run,
        dir,
        facts: f,
        mut items,
        pairs,
    } = to_read(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let token = token::fresh()?;
    // The parts are cut from what the read-back prints now. What a blind reader of this round places elsewhere comes on top. They
    // hold only what is still to be read, and are written down, so that a number means the same items until the next ask.
    stand(cx, &run, &mut items)?;
    let of = |parts: &[Vec<readback::Read>]| -> Vec<Vec<String>> {
        let ids = |part: &Vec<readback::Read>| part.iter().map(|i| i.id.clone()).collect();
        parts.iter().map(ids).collect()
    };
    let blind = readback_cmd::blind_parts(&items, &approved_texts(&f));
    let parts = readback_cmd::word_parts(&items);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let line = json!({"run": run, "asker": caller.who(), "items": items.len(), "ids": ids,
        reading::parts_field(false): of(&parts), reading::parts_field(true): of(&blind),
        TOKEN_HASH: token::hash(&token)});
    gather::append(&mut cx.at(&q), vec![(reading::ASKED.to_string(), line)])?;
    let n = items
        .iter()
        .filter(|i| i.waits.words || i.waits.blind)
        .count();
    let (blind, parts) = (blind.len(), parts.len());
    let damaged = readback::damaged(&f);
    let v = json!({"run": run, "token": token, "items": n, "all": items.len(), "parts": parts, "blind_parts": blind, "damaged": damaged});
    out(args, &v, || {
        let mut said = damaged.clone();
        let pairs = match pairs.is_empty() {
            true => t("oldrun.reading.asked.no_pairs", &[]),
            false => t(
                "oldrun.reading.asked.pairs",
                &[("files", &pairs.join(", "))],
            ),
        };
        let of = [
            ("pairs", pairs.as_str()),
            ("run", run.as_str()),
            ("dir", &crate::remote::shown_dir(dir.as_ref())),
            ("token", &token),
            ("items", &n.to_string()),
            ("all", &items.len().to_string()),
            ("parts", &parts.to_string()),
            ("blind", &blind.to_string()),
        ];
        let keys: &[&str] = match (n, blind) {
            (0, _) => &["oldrun.reading.asked.none"],
            (_, 0) => &["oldrun.reading.asked", "oldrun.reading.asked.no_blind"],
            _ => &["oldrun.reading.asked", "oldrun.reading.asked.blind"],
        };
        said.extend(keys.iter().map(|key| t(key, &of)));
        said.join("\n\n")
    });
    Ok(())
}

/// The units that a reader gave to the lines of a promise.
fn units_given(item: &page::Item) -> R<Vec<blind::Given>> {
    let lines = item.parts.iter().filter(|(name, _)| name == blind::LINE);
    let given = |line: &str| {
        let of = [("id", item.id.as_str()), ("line", line)];
        blind::given(line).ok_or_else(|| from_key("oldrun.blind.no_given", &of))
    };
    lines
        .flat_map(|(_, text)| text.lines())
        .map(given)
        .collect()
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
        let mut blind = None;
        let pass = match item.kind.to_ascii_lowercase().as_str() {
            "pass" => true,
            // The engine says whether it passes, once it compared the units.
            blind::KIND => {
                blind = Some(units_given(&item)?);
                false
            }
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
        let mut keeps = Vec::new();
        let lines = item.parts.iter().filter(|(name, _)| name == "keeps");
        for line in lines.flat_map(|(_, text)| text.lines()) {
            let Some(of) = reading::keeps(line) else {
                let of = [("id", item.id.as_str()), ("line", line)];
                return Err(from_key("oldrun.reading.no_keeps", &of));
            };
            keeps.push(of);
        }
        said.push(Said {
            pass,
            keeps,
            blind,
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
    let file = &from_here(args, args.flag("file").unwrap_or(""));
    if Path::new(file).exists() {
        p.safe_input(Path::new(file))?;
    }
    let caller = caller::take(&p, args)?;
    no_migrator(&caller)?;
    let ToRead {
        run,
        facts: f,
        mut items,
        ..
    } = to_read(args, cx)?;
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
    let (_, before) = recorded(cx, &run)?;
    // The marks are those of the read-back, which shows what the first reader gave elsewhere.
    reading::stand(&mut items, &before);
    let who = caller.who();
    let verdicts =
        reading::recorded(&items, &said, &approved_texts(&f), &who, &before).map_err(|unfit| {
            let first = [
                ("oldrun.reading.unknown", unfit.unknown.join(", ")),
                ("oldrun.reading.other_text", unfit.other_text.join(", ")),
                ("oldrun.reading.other_way", unfit.other_way.join(", ")),
                ("oldrun.reading.read_before", unfit.read_before.join(", ")),
                ("oldrun.reading.too_early", unfit.too_early.join(", ")),
                ("oldrun.reading.words", unfit.words.join(" ")),
            ];
            let first = first.into_iter().find(|(_, ids)| !ids.is_empty());
            let (key, ids) = first.unwrap_or_default();
            from_key(key, &[("ids", &ids)])
        })?;
    let line = json!({"run": run, "reading": crate::util::random_hex(6)?, "by": caller.who(), "agent_type": caller.agent_type, "items": verdicts});
    let recorded_now = verdicts.clone();
    gather::append(&mut there, vec![(reading::RECORDED.to_string(), line)])?;
    // Their own verdicts and nothing of the others: what those failed would tell a reader what the brackets name, and a total of all
    // readers moves for reasons that this one does not see. `bf oldrun check` has the totals.
    let own = recorded_now
        .iter()
        .map(|x| json!({"id": x["id"], "pass": x["pass"], "said": x["said"]}));
    let own: Vec<Value> = own.collect();
    let passed = own.iter().filter(|x| x["pass"] == true).count();
    let v = json!({"run": run, "recorded": said.len(), "own": own, "passed": passed, "failed": own.len() - passed});
    out(args, &v, || {
        let of = [
            ("n", &*said.len().to_string()),
            ("passed", &*passed.to_string()),
            ("failed", &*(own.len() - passed).to_string()),
        ];
        let mut lines = vec![t("oldrun.reading.recorded", &of)];
        for x in own.iter().filter(|x| x["pass"] != true) {
            let text = |k: &str| x[k].as_str().unwrap_or("");
            let of = [("id", text("id")), ("said", text("said"))];
            lines.push(t("oldrun.reading.own_fail", &of));
        }
        lines.join("\n")
    });
    Ok(())
}

/// Let an item go that had to be read once and is in the reading no more. The human sees that on their list, and when they
/// ask to redo the entry, the item counts as missing again.
fn let_go(args: &Args, cx: &mut Cx, run: &str, left: &Left, why: &str) -> R<()> {
    let said = match left.said.is_empty() {
        true => String::new(),
        false => t("oldrun.clear.gone.reader", &[("said", &left.said)]),
    };
    let id = left.id.as_str();
    let what = match left.pair {
        true => "oldrun.clear.gone.pair",
        false => "oldrun.clear.gone.what",
    };
    let of = [("run", run), ("id", id), ("said", said.as_str())];
    let entry = NewDecision {
        important: true,
        what: t(what, &of).trim().to_string(),
        why: why.to_string(),
        undo: t("oldrun.clear.entry.undo", &of),
        redo_cost: t("oldrun.clear.entry.cost", &of),
        who: t("oldrun.clear.entry.who", &of),
    };
    let cleared = json!({"run": run, "id": id, reading::GONE: true});
    let entry = decision::add_clearing(cx, entry, cleared)?;
    let v = json!({"run": run, "id": id, "entry": entry});
    out(args, &v, || {
        t("oldrun.clear.gone.said", &[("id", id), ("entry", &entry)])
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
    let ToRead {
        run,
        dir,
        mut items,
        ..
    } = to_read(args, cx)?;
    let q = target_or_no(cx, &run)?;
    let (pages, _) = gather::parse_records(&texts_of(Path::new(&dir), &run)?)?;
    let readings = stand_and_left(cx, &run, &mut items, Some(&pages))?;
    if let Some(left) = readings.left.iter().find(|x| x.id == *id) {
        return let_go(args, &mut cx.at(&q), &run, left, why);
    }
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
