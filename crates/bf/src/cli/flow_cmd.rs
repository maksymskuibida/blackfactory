//! The command lines of the one flow's promises and gates: `word`, `gate`, `verdict`, `change`, `decision`
//! and `judge`. Each reads its arguments, makes the context of the command and calls the function of
//! [`crate::flowcmd`] that does the work.

use super::{checked, no_such_word, out, read_stdin, Args};
use crate::around::checklist;
use crate::cli::context_of;
use crate::context::caller::asked::Called;
use crate::context::caller::Lack;
use crate::flow::decide::{decide, JudgeMode};
use crate::flowcmd::decision::{self, NewDecision};
use crate::flowcmd::events::{act_json, mode_name, mode_of};
use crate::flowcmd::gather::{gather_any, records_line, Want};
use crate::flowcmd::word::{self, WordIn};
use crate::flowcmd::{change, gate, listing, mode, openlist, said, verdict};
use crate::hook::MakeCx;
use crate::refusal::{from_key, R};
use crate::standing::own;
use crate::state::own_words;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn word_at(args: &Args, i: usize) -> &str {
    args.pos.get(i).map(|x| x.as_str()).unwrap_or("")
}

/// The words a command of the flow has no handler for.
fn unknown(args: &Args) -> crate::refusal::Fail {
    let words = [word_at(args, 0), word_at(args, 1)].join(" ");
    no_such_word(words.trim())
}

/// Every id of every use of the flag, split at commas.
fn ids(args: &Args, flag: &str) -> Vec<String> {
    args.multi
        .get(flag)
        .into_iter()
        .flatten()
        .flat_map(|v| v.split(','))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

/// The flags of `bf word` that take ids.
const OF_IDS: [&str; 5] = ["change", "keep", "decline", "redo", "except"];

/// The ids behind the one flag that takes some, with those that follow it after a space: "--decline RP-1 RP-2" names both. With two
/// such flags nobody can tell whose they are.
fn with_spaced_ids(args: &Args) -> R<Args> {
    let mut args = args.clone();
    let spaced: Vec<String> = args.pos.drain(1..).collect();
    let used: Vec<&str> = OF_IDS
        .into_iter()
        .filter(|f| args.multi.contains_key(*f))
        .collect();
    match (spaced.is_empty(), &used[..]) {
        (true, _) => {}
        (false, [flag]) => args
            .multi
            .entry(flag.to_string())
            .or_default()
            .extend(spaced),
        (false, _) => {
            let of = [("words", spaced.join(" "))];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            return Err(from_key("flowcmd.word.loose", &of));
        }
    }
    Ok(args)
}

fn quote_of(args: &Args) -> R<String> {
    Ok(args.need("quote", "word")?.to_string())
}

fn absent_of(args: &Args) -> Option<bool> {
    if args.has("absent") {
        Some(true)
    } else if args.has("back") {
        Some(false)
    } else {
        None
    }
}

fn folder(p: &crate::store::Project) -> String {
    p.records_dir().display().to_string()
}

/// What a command says, then the folder of the records it read.
fn with_folder(p: &crate::store::Project, text: String) -> String {
    [text, records_line(&p.records_dir())].join("\n")
}

/// Record the word and print what it recorded.
fn record_word(args: &Args, cx: &mut Cx, w: &WordIn) -> R<()> {
    let done = word::record(cx, w)?;
    let acts: Vec<Value> = done.acts.iter().map(act_json).collect();
    let mut value = json!({"turn": done.turn, "acts": acts, "reminder": done.reminder, "records": folder(cx.project())});
    said::put(&mut value, &done.said);
    if !done.gone.is_empty() {
        let row = |(id, was): &(String, String)| json!({"id": id, "was": was});
        value["gone"] = done.gone.iter().map(row).collect();
    }
    if !done.closed.is_empty() {
        let row = |(id, line): &(String, String)| json!({"id": id, "what": line});
        value["closed"] = done.closed.iter().map(row).collect();
    }
    if !done.left.is_empty() {
        let row = |(id, word): &(String, String)| json!({"id": id, "word": word});
        value["left"] = done.left.iter().map(row).collect();
    }
    if !done.uncounted.is_empty() {
        value["uncounted"] = json!(done.uncounted);
    }
    if !done.handed.is_empty() {
        value["handed"] = json!(done.handed);
    }
    if !done.without_text.is_empty() {
        value["without_text"] = json!(done.without_text);
    }
    if let Some(d) = &done.outdated {
        value["outdated"] = json!(said::outdated_words(d));
    }
    let gate = w.gate.as_ref().filter(|_| done.outdated.is_none());
    let moved = match gate {
        Some((gate, _)) => {
            let log = cx.log_lines()?;
            crate::flowcmd::on_commit::moved_since(cx.project(), &log, gate)
        }
        None => Vec::new(),
    };
    if !moved.is_empty() {
        value["trunk_moved"] = json!(moved);
    }
    out(args, &value, || {
        let text = [vec![word::done_text(&done)], moved].concat();
        with_folder(cx.project(), text.join("\n"))
    });
    Ok(())
}

pub(crate) fn cmd_word(args: &Args, make_cx: &MakeCx) -> R<()> {
    let args = &with_spaced_ids(args)?;
    let mut cx = checked(args, make_cx)?;
    record_word(args, &mut cx, &word_in(args)?)
}

/// The human's word as the flags of a command say it. Each command that takes one reads them all, because the message
/// is used up and the human would have to type again.
fn word_in(args: &Args) -> R<WordIn> {
    let gate = args
        .flag("gate")
        .map(|g| (g.to_string(), ids(args, "except")));
    Ok(WordIn {
        turn_down: None,
        quote: quote_of(args)?,
        gate,
        changes: ids(args, "change"),
        keep: ids(args, "keep"),
        decline: ids(args, "decline"),
        redo: ids(args, "redo"),
        seen: args.has("seen"),
        loosen_mode: args.has("loosen-judge"),
        absent: absent_of(args),
        build_later: args.has("build-later"),
        build: args.flag("build").map(String::from),
        hold: None,
    })
}

pub(crate) fn cmd_gate(args: &Args, make_cx: &MakeCx) -> R<()> {
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    let name = word_at(args, 2);
    match word_at(args, 1) {
        "open" => {
            if args.flag("records").is_some() {
                return Err(from_key("flowcmd.gate.records_flag", &[]));
            }
            let files: Vec<PathBuf> = ids(args, "file").into_iter().map(PathBuf::from).collect();
            let files = (!files.is_empty()).then_some(files.as_slice());
            let kind = args.flag("kind").unwrap_or("");
            // An edit of the policy is noted first, so that the gate's page lists it.
            crate::around::view::note_policy_edit(&mut cx)?;
            crate::around::wake::list_what_is_left(&mut cx);
            let dirs = super::verify::dirs(args);
            let jobs = |on: &[&_]| crate::around::job_work::for_a_gate(&p, on);
            let o = gate::open_with(&mut cx, name, kind, files, &dirs, Some(&jobs))?;
            out(
                args,
                &json!({
                    "gate": o.name,
                    "round": o.round,
                    "promises": o.promises,
                    "page": o.page,
                    "data_md": o.data_md.display().to_string(),
                    "data_json": o.data_json.display().to_string(),
                    "records": o.records.display().to_string(),
                    "about": o.about,
                }),
                || {
                    let mut text = gate::opened_text(&o);
                    if o.kind == crate::flow::decide::GateKind::Final {
                        let n = crate::around::intent_rules::proposed_or_set(&mut cx);
                        let line = checklist::Line::RulesWorthKeeping(n);
                        text = [text, checklist::sentence(&line)].join("\n");
                    }
                    text
                },
            );
        }
        "approve" => {
            if let Some(other) = args.flag("gate").filter(|g| *g != name) {
                let names = [("name", name), ("other", other)];
                return Err(from_key("flowcmd.gate.approve_two", &names));
            }
            let w = WordIn {
                gate: Some((name.to_string(), ids(args, "except"))),
                ..word_in(args)?
            };
            return record_word(args, &mut cx, &w);
        }
        "list" => {
            let rows = gate::list(&mut cx)?;
            let checked = crate::reader::holds_key(&p);
            let data: Vec<Value> = rows
                .iter()
                .map(|r| {
                    let mut row = gate::row_json(r);
                    row["checked"] = json!(checked);
                    row
                })
                .collect();
            out(args, &Value::Array(data), || {
                rows.iter()
                    .map(|r| crate::reader::mark(&p, &gate::row_text(r)))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        "show" => {
            let (row, snapshot) = gate::show(&mut cx, name)?;
            let mut data = gate::row_json(&row);
            data["checked"] = json!(crate::reader::holds_key(&p));
            data["snapshot"] = crate::flowcmd::snapshot::to_json(&snapshot);
            let page = gate::data_path(&p, &row.name);
            out(args, &data, || {
                crate::reader::mark_all(&p, &gate::show_text(&row, &page))
            });
        }
        _ => return Err(unknown(args)),
    }
    Ok(())
}

/// `bf verdict ask --rule` and the judge's answer to it. The rule files belong to the project, so a session that works on
/// no intent can ask too. This is the context such a call works in, and `None` when the call is about promises.
fn rule_project(args: &Args, make_cx: &MakeCx) -> R<Option<Cx>> {
    let asks = args.flag("rule").or(args.flag("proposal")).is_some();
    let sub = word_at(args, 1);
    if !(sub == "ask" && asks || sub == "give") {
        return Ok(None);
    }
    let cx = match args.ctx.as_ref().is_some_and(|c| c.intent.is_none()) {
        true => make_cx(&crate::store::Project::discover_workspace(
            &super::start_dir(args),
        )?),
        false => checked(args, make_cx)?,
    };
    let token = args.flag("token").unwrap_or("");
    Ok((asks || crate::rulefiles::ask::is_mine(cx.project(), token)).then_some(cx))
}

fn rule_verdict(args: &Args, caller: &Called, cx: &mut Cx) -> R<()> {
    use crate::rulefiles::ask;
    let each = |flag: &str| args.multi.get(flag).cloned().unwrap_or_default();
    if word_at(args, 1) == "ask" {
        let (files, proposals) = (each("rule"), each("proposal"));
        let a = ask::ask(
            cx,
            caller,
            &files,
            &proposals,
            args.flag("quote").unwrap_or(""),
        )?;
        let items: Vec<Value> = a
            .items
            .iter()
            .map(|i| json!({"path": i.path, "proposal": i.proposal, "was": i.was, "now": i.now}))
            .collect();
        let v = json!({"token": a.token, "items": items, "message": a.message, "ended": a.ended});
        out(args, &v, || ask::ask_text(&a));
        return Ok(());
    }
    let text = answers(args, cx.project())?;
    let g = ask::give(cx, caller, args.need("token", "token")?, &text)?;
    let v = json!({"asked": g.asked, "not_asked": g.not_asked, "not_put_in": g.not_put_in});
    out(args, &v, || ask::given_text(&g));
    Ok(())
}

/// The judge's answers, from the file the call names or from standard input.
fn answers(args: &Args, p: &crate::store::Project) -> R<String> {
    let file = args.need("file", "file")?;
    Ok(match file {
        "-" => read_stdin(),
        _ => std::fs::read_to_string(p.safe_input(Path::new(file))?)?,
    })
}

pub(crate) fn cmd_verdict(args: &Args, make_cx: &MakeCx) -> R<()> {
    // The pass is taken before every other check: a call that stops leaves none for somebody else.
    let here = super::project_unchecked(args)
        .or_else(|_| crate::store::Project::discover_workspace(&super::start_dir(args)));
    let caller = here
        .map_err(|_| Lack::None)
        .and_then(|p| crate::context::caller::taken(&p, args));
    if let Some(mut cx) = rule_project(args, make_cx)? {
        return rule_verdict(args, &caller, &mut cx);
    }
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    match word_at(args, 1) {
        "ask" => {
            let a = verdict::ask(&mut cx, &caller)?;
            let items: Vec<Value> = a
                .items
                .iter()
                .map(
                    |i| json!({"id": i.id, "from": i.from, "to": i.to, "was": i.was, "now": i.now}),
                )
                .collect();
            let dir = p.records_dir();
            let v = json!({"token": a.token, "items": items, "records": dir.display().to_string()});
            out(args, &v, || {
                [verdict::ask_text(&a), records_line(&dir)].join("\n")
            });
        }
        "give" => {
            let token = args.need("token", "token")?;
            let text = answers(args, &p)?;
            let g = verdict::give(&mut cx, &caller, token, &text)?;
            out(
                args,
                &json!({"fixes": g.fixes, "changes": g.changes, "records": folder(&p)}),
                || with_folder(&p, verdict::given_text(&g)),
            );
        }
        _ => return Err(unknown(args)),
    }
    Ok(())
}

pub(crate) fn cmd_change(args: &Args, make_cx: &MakeCx) -> R<()> {
    if word_at(args, 1) != "file" {
        return Err(unknown(args));
    }
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    let filed = change::file(
        &mut cx,
        word_at(args, 2),
        args.flag("undo").unwrap_or(""),
        args.flag("redo-cost").unwrap_or(""),
    )?;
    let dir = p.records_dir();
    let v = json!({"id": filed.id, "records": dir.display().to_string()});
    out(args, &v, || {
        [change::filed_text(&filed), records_line(&dir)].join("\n")
    });
    Ok(())
}

/// A reader's decision: a line without a seal in this session's own file.
fn own_decision(args: &Args, p: &crate::store::Project, d: &NewDecision) -> R<String> {
    decision::complete(d)?;
    let session = context_of(args).ok().and_then(|c| c.session_id);
    let data = json!({
        "important": d.important,
        "what": d.what.trim(),
        "why": d.why.trim(),
        "undo": d.undo.trim(),
        "redo_cost": d.redo_cost.trim(),
        "who": d.who.trim(),
    });
    own::write(p, &own::identity(session.as_deref()), own::DECISION, data)
}

/// `bf decision list`: what is open for the human now, and the notes, lines without a seal included.
fn list_decisions(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // An edit of the policy's text is an entry of this list. A list that cannot note it is still printed.
    let _ = crate::around::view::note_policy_change(cx);
    let mut g = gather_any(cx, Want::default())?;
    let mut st = decide(&g.input());
    own::join(cx, &mut g, &mut st)?;
    let lists = openlist::lists(&g, &st);
    let not_counted = match args.has("json") {
        true => None,
        false => listing::note(args, cx, &st, listing::Prints::Words).line,
    };
    let part = |e: &crate::flowcmd::pagedata::Entry, name: &str| {
        let found = e.parts.iter().find(|(n, _)| n == name);
        found.map(|(_, text)| text.clone())
    };
    // A decision stands with its reason.
    let why = |e: &crate::flowcmd::pagedata::Entry| {
        let why = part(e, "why").filter(|w| e.kind == "decision" && !w.trim().is_empty());
        why.map(|w| t("reader.decision.why", &[("why", &w)]))
    };
    let row = |key: &str, e: &crate::flowcmd::pagedata::Entry| {
        let id = match key {
            "reader.decision.item" => own_words::at_start(&e.id),
            _ => e.id.clone(),
        };
        let line = t(key, &[("id", &id), ("what", &e.sentence)]);
        let line = match e.id.starts_with(own::PREFIX) {
            true => line,
            false => crate::reader::mark(&p, &line),
        };
        [Some(line), why(e)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    };
    let json_row = |e: &crate::flowcmd::pagedata::Entry| json!({"id": e.id, "what": e.sentence, "sealed": !e.id.starts_with(own::PREFIX), "was": part(e, "was"), "now": part(e, "now"), "why": part(e, "why"), "who": part(e, "who")});
    let read = own::read(&p);
    let value = json!({
        "checked": crate::reader::holds_key(&p),
        "skipped": read.skipped,
        "damaged": read.damaged,
        "records": folder(&p),
        "open": lists.open.iter().map(json_row).collect::<Vec<_>>(),
        "notes": lists.notes.iter().map(json_row).collect::<Vec<_>>(),
    });
    out(args, &value, || {
        let mut lines: Vec<String> = lists
            .open
            .iter()
            .flat_map(|e| {
                let texts = openlist::both_texts(e);
                let texts = texts.into_iter().map(|l| crate::reader::mark(&p, &l));
                std::iter::once(row("reader.decision.item", e)).chain(texts)
            })
            .chain(lists.notes.iter().map(|e| row("reader.decision.note", e)))
            .collect();
        if lines.is_empty() {
            lines.push(t("reader.decision.empty", &[]));
        }
        lines.extend(read.left_out());
        lines.extend(not_counted.clone());
        lines.push(records_line(&p.records_dir()));
        lines.join("\n")
    });
    Ok(())
}

pub(crate) fn cmd_decision(args: &Args, make_cx: &MakeCx) -> R<()> {
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    let text = |k: &str| args.flag(k).unwrap_or("").to_string();
    match word_at(args, 1) {
        "add" => {
            let important = args.has("important");
            let note = args.has("note") || args.flag("note").is_some();
            if important == note {
                return Err(from_key("flowcmd.decision.weight", &[]));
            }
            let who = args
                .flag("who")
                .map(str::to_string)
                .or_else(|| context_of(args).ok().and_then(|c| c.session_id))
                .unwrap_or_default();
            let new = NewDecision {
                important,
                what: text("what"),
                why: text("why"),
                undo: text("undo"),
                redo_cost: text("redo-cost"),
                who,
            };
            let id = if crate::reader::is_reader(&p) {
                own_decision(args, &p, &new)?
            } else {
                decision::add(&mut cx, new)?
            };
            out(args, &json!({"id": id}), || {
                decision::added_text(&id, important)
            });
        }
        "list" => list_decisions(args, &mut cx)?,
        "redone" => {
            let id = word_at(args, 2);
            decision::redone(&mut cx, id)?;
            out(args, &json!({"id": id, "records": folder(&p)}), || {
                with_folder(&p, decision::redone_text(id))
            });
        }
        _ => return Err(unknown(args)),
    }
    Ok(())
}

pub(crate) fn cmd_judge(args: &Args, make_cx: &MakeCx) -> R<()> {
    if word_at(args, 1) != "mode" {
        return Err(unknown(args));
    }
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    let given = word_at(args, 2);
    if given.is_empty() {
        let now = mode::current(&mut cx)?;
        let checked = crate::reader::holds_key(&p);
        out(
            args,
            &json!({"mode": mode_name(now), "checked": checked}),
            || crate::reader::mark(&p, &mode::current_text(now)),
        );
        return Ok(());
    }
    let Some(to) = mode_of(given) else {
        return Err(from_key("flowcmd.mode.unknown", &[("given", given)]));
    };
    // Loosening takes the human's word, which `--quote` carries: it is recorded first.
    let mut value = json!({"mode": mode_name(to)});
    let mut lines = Vec::new();
    if to == JudgeMode::Normal && args.flag("quote").is_some() {
        // With nothing to loosen the message stays free, unless the command carries another act.
        let already = mode::current(&mut cx)? == JudgeMode::Normal;
        let w = WordIn {
            loosen_mode: !already,
            ..word_in(args)?
        };
        if already && w.settles_nothing() {
            out(args, &value, || mode::current_text(to));
            return Ok(());
        }
        let done = word::record(&mut cx, &w)?;
        said::put(&mut value, &done.said);
        lines = word::done_text(&done).lines().map(str::to_string).collect();
    }
    mode::set(&mut cx, to)?;
    lines.push(mode::set_text(to));
    out(args, &value, || lines.join("\n"));
    Ok(())
}
