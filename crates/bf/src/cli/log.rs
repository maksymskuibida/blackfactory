//! `bf log`.

use super::{out, project_unchecked, Args};
use crate::events;
use crate::hook::{shape, MakeCx};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::verify::kept;
use serde_json::{json, Value};

pub(crate) fn cmd_log(args: &Args, make_cx: &MakeCx) -> R<()> {
    if args.has("bring-back") {
        return bring_back(args);
    }
    super::refuse_no_intent(args, make_cx)?;
    let p = project_unchecked(args)?;
    let mut cx = make_cx(&p);
    if p.layout.has_intent() && crate::reader::is_reader(&p) {
        super::refuse_unknown(&mut cx, "log")?;
    }
    // Checking a log takes the key. A reader never calls a log broken for the lack of it.
    if args.has("verify") && crate::reader::is_reader(&p) {
        return Err(from_key("reader.verify", &[]));
    }
    if args.has("verify") && args.has("all") {
        return verify_all(args, &mut cx);
    }
    // A session tied to a space and to no intent reads the workspace log.
    let outside = args
        .ctx
        .as_ref()
        .is_some_and(|c| c.intent.is_none() && !c.from_flags());
    if outside && !args.has("verify") && !args.has("whole") {
        return workspace_view(args, &cx);
    }
    if args.has("verify") {
        return verify_here(args, &p, !super::names_an_intent(args));
    }
    let log = cx.log()?;
    // One event whole, with every field, over several lines.
    if args.has("whole") {
        let want = args
            .flag("whole")
            .map(|x| x.to_string())
            .or_else(|| args.pos.get(1).cloned())
            .unwrap_or_default();
        let found = want
            .parse::<u64>()
            .ok()
            .and_then(|n| log.events.iter().find(|e| e["seq"] == n));
        return match found {
            Some(e) => {
                println!("{}", super::data_pretty(args, &unchecked(&p, e)));
                Ok(())
            }
            None => Err(from_key("cli.log.whole_none", &[("number", &want)])),
        };
    }
    let n = args
        .flag("tail")
        .and_then(|x| x.parse::<usize>().ok())
        .unwrap_or(log.events.len());
    let skip = log.events.len().saturating_sub(n);
    let evs: Vec<&Value> = log.events.iter().skip(skip).collect();
    if args.has("json") {
        let evs: Vec<Value> = evs.into_iter().map(|e| unchecked(&p, e)).collect();
        println!("{}", super::data_pretty(args, &json!(evs)));
    } else {
        super::print_context_line(args);
        for e in evs {
            let mut m = e.clone();
            if let Some(o) = m.as_object_mut() {
                for k in ["prev", "h"] {
                    o.remove(k);
                }
            }
            let line = serde_json::to_string(&m)?;
            println!("{}", crate::reader::mark(&p, &line));
        }
    }
    Ok(())
}

/// `bf log --bring-back`: the lines and the receipts that no commit held and that something took away come back from their
/// copies, in every log of the project.
fn bring_back(args: &Args) -> R<()> {
    let p = Project::discover_workspace(&super::start_dir(args))?;
    if crate::reader::is_reader(&p) {
        return Err(crate::reader::no_write(&p));
    }
    let done = crate::evidence::bring_back::run(&p)?;
    let logs = done.logs.iter();
    let logs: Vec<Value> = logs
        .map(|l| json!({"log": l.log, "lines": l.lines}))
        .collect();
    out(
        args,
        &json!({"logs": logs, "receipts": done.receipts}),
        || done.lines().join("\n"),
    );
    Ok(())
}

/// `bf log --verify`: the whole check, with the closed parts, the snapshot files and every link, for the intent's log and
/// for the workspace log. A call that works on no intent has the workspace log alone, and the answer names it. The project
/// cannot say which one it is: where the first intent lies flat, it is open in every call.
fn verify_here(args: &Args, p: &crate::store::Project, outside: bool) -> R<()> {
    let whole = |place| events::load_whole(p, place);
    let log = match outside {
        true => None,
        false => Some(whole(events::Place::Intent)?),
    };
    let ws = match crate::upkeep::take::workspace_is_known(p) {
        true => Some(whole(events::Place::Workspace)?),
        false => None,
    };
    let bad = |l: &&events::Log| !l.chain_ok || l.head_error.is_some();
    let error = |l: &events::Log| l.chain_error.clone().or(l.head_error.clone());
    let first_bad = log.iter().chain(&ws).find(bad);
    let count = |l: &Option<events::Log>| l.as_ref().map(|l| l.events.len());
    let v = json!({"chain_ok": first_bad.is_none(), "events": count(&log), "workspace_events": count(&ws),
        "error": first_bad.and_then(error)});
    out(args, &v, || {
        if log.is_none() && ws.is_none() {
            return strings::t("cli.log.verify.no_workspace", &[]);
        }
        let events = count(&log).or(count(&ws)).unwrap_or(0).to_string();
        let said = match first_bad {
            None => strings::t("cli.log.verify.ok", &[("events", &events)]),
            Some(l) => {
                let error = error(l).unwrap_or_default();
                strings::t("cli.log.verify.broken", &[("error", &error)])
            }
        };
        match outside {
            false => said,
            true => {
                let place = events::head::WORKSPACE_WORD;
                strings::t(
                    "cli.log.verify.place",
                    &[("place", place), ("result", &said)],
                )
            }
        }
    });
    if first_bad.is_some() {
        crate::upkeep::told::after_a_command(p, true);
        std::process::exit(2);
    }
    Ok(())
}

/// An event as the data form prints it: as it is, or with `checked: false` where its seal cannot be checked.
fn unchecked(p: &crate::store::Project, e: &Value) -> Value {
    let mut e = e.clone();
    if !crate::reader::holds_key(p) {
        e["checked"] = json!(false);
    }
    e
}

/// `bf log --verify --all`: every intent's log and the workspace log, each against its own head, and the receipts and the
/// evidence of each intent.
fn verify_all(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let mut rows: Vec<(String, events::Log)> = Vec::new();
    let mut kept: Vec<(String, kept::Kept)> = Vec::new();
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        let q = p.clone().with_intent(&space, &intent)?;
        let name = format!("{space}/{intent}");
        let log = events::load_whole(&q, events::Place::Intent)?;
        // The files of a run of the earlier flow have rules of their own.
        if !shape::of_log(&q.log_path()).is_closed() {
            let receipts = cx.of_intent(&space, &intent)?.receipts()?;
            kept.push((name.clone(), kept::look(&q, &log.events, &receipts)));
        }
        rows.push((name, log));
    }
    if crate::upkeep::take::workspace_is_known(p) {
        rows.push((
            events::head::WORKSPACE_WORD.to_string(),
            events::load_whole(p, events::Place::Workspace)?,
        ));
    }
    let bad = |l: &events::Log| !l.chain_ok || l.head_error.is_some();
    let of = |name: &String| kept.iter().find(|(n, _)| n == name).map(|(_, k)| k);
    let said_of = |name: &String| of(name).map(|k| k.sentences()).unwrap_or_default();
    let v = json!(rows
        .iter()
        .map(
            |(n, l)| json!({"place": n, "chain_ok": !bad(l), "events": l.events.len(),
            "error": l.chain_error.clone().or(l.head_error.clone()), "kept": said_of(n)})
        )
        .collect::<Vec<_>>());
    let any_bad = rows.iter().any(|(_, l)| bad(l));
    out(args, &v, || {
        rows.iter()
            .map(|(n, l)| {
                let r = if bad(l) {
                    strings::t(
                        "cli.log.verify.broken",
                        &[(
                            "error",
                            &l.chain_error
                                .clone()
                                .or(l.head_error.clone())
                                .unwrap_or_default(),
                        )],
                    )
                } else {
                    strings::t(
                        "cli.log.verify.ok",
                        &[("events", &l.events.len().to_string())],
                    )
                };
                let mut said = said_of(n);
                said.insert(0, r);
                strings::t(
                    "cli.log.verify.place",
                    &[("place", n), ("result", &said.join(" "))],
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    if any_bad {
        crate::upkeep::told::after_a_command(p, true);
        std::process::exit(2);
    }
    if !kept.iter().all(|(_, k)| k.is_whole()) {
        std::process::exit(2);
    }
    Ok(())
}

/// The fields of a space-file change event that hold no text of a file: the engine keeps none, and
/// the view prints only these.
const EDIT_FIELDS: [&str; 7] = ["seq", "at", "kind", "space", "paths", "path", "hashes"];

/// The workspace log, each event with the space it names and a space-file change event with no text of
/// a file.
fn workspace_view(args: &Args, cx: &Cx) -> R<()> {
    let p = cx.project();
    let log = cx.workspace_log()?;
    let n = args
        .flag("tail")
        .and_then(|x| x.parse::<usize>().ok())
        .unwrap_or(log.events.len());
    let skip = log.events.len().saturating_sub(n);
    let evs: Vec<Value> = log
        .events
        .iter()
        .skip(skip)
        .map(|e| {
            let mut m = e.clone();
            if let Some(o) = m.as_object_mut() {
                if !o.contains_key("space") {
                    o.insert("space".into(), json!(""));
                }
                if o.get("kind")
                    .and_then(|k| k.as_str())
                    .is_some_and(|k| k.starts_with("space.edit."))
                {
                    o.retain(|k, _| EDIT_FIELDS.contains(&k.as_str()));
                } else {
                    for k in ["prev", "h"] {
                        o.remove(k);
                    }
                }
            }
            m
        })
        .collect();
    if args.has("json") {
        let evs: Vec<Value> = evs.iter().map(|e| unchecked(p, e)).collect();
        println!("{}", super::data_pretty(args, &json!(evs)));
    } else {
        super::print_context_line(args);
        for e in &evs {
            let line = serde_json::to_string(&cleaned(e)).unwrap_or_default();
            println!("{}", crate::reader::mark(p, &line));
        }
    }
    Ok(())
}

/// A value with the control characters of every name and text stripped, as a sentence of the terminal
/// is: a path an agent chose never carries an escape sequence to the screen.
fn cleaned(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(strings::clean(s)),
        Value::Array(a) => Value::Array(a.iter().map(cleaned).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (strings::clean(k), cleaned(x)))
                .collect(),
        ),
        other => other.clone(),
    }
}
