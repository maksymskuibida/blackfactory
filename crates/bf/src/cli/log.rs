//! `bf log`.

use super::{out, project_unchecked, Args};
use crate::events;
use crate::refusal::{from_key, R};
use crate::strings;
use serde_json::{json, Value};

pub(crate) fn cmd_log(args: &Args) -> R<()> {
    super::refuse_no_intent(args)?;
    let p = project_unchecked(args)?;
    if args.has("verify") && args.has("all") {
        return verify_all(args, &p);
    }
    // A session tied to a space and to no intent reads the workspace log (D-49, D-51, D-65).
    let outside = args
        .ctx
        .as_ref()
        .is_some_and(|c| c.intent.is_none() && !c.from_flags());
    if outside && !args.has("verify") && !args.has("whole") {
        return workspace_view(args, &p);
    }
    if args.has("verify") {
        // The whole check: the closed parts, the snapshot files and every link, for the intent's log
        // and for the workspace log (C-48).
        let log = events::load_whole(&p, events::Place::Intent)?;
        let ws = if p.workspace_log_path().is_file() {
            Some(events::load_whole(&p, events::Place::Workspace)?)
        } else {
            None
        };
        let bad = |l: &events::Log| !l.chain_ok || l.head_error.is_some();
        let error = |l: &events::Log| l.chain_error.clone().or(l.head_error.clone());
        let ok = !bad(&log) && !ws.as_ref().is_some_and(bad);
        let first_bad = if bad(&log) {
            Some(&log)
        } else {
            ws.as_ref().filter(|l| bad(l))
        };
        let v = json!({"chain_ok": ok, "events": log.events.len(),
            "workspace_events": ws.as_ref().map(|l| l.events.len()),
            "error": first_bad.and_then(error)});
        out(args, &v, || match first_bad {
            None => strings::t(
                "cli.log.verify.ok",
                &[("events", &log.events.len().to_string())],
            ),
            Some(l) => strings::t(
                "cli.log.verify.broken",
                &[("error", &error(l).unwrap_or_default())],
            ),
        });
        if !ok {
            std::process::exit(2);
        }
        return Ok(());
    }
    let log = events::load_log(&p)?;
    // One event whole, with every field, over several lines (R-52).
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
                println!("{}", super::data_pretty(args, e));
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
        // An event is printed whole only with its flag (S-26).
        let short: Vec<Value> = evs
            .iter()
            .map(|e| crate::amend::shorten_event(e).0)
            .collect();
        println!("{}", super::data_pretty(args, &json!(short)));
    } else {
        super::print_context_line(args);
        let mut shortened = false;
        for e in evs {
            let (mut m, cut) = crate::amend::shorten_event(e);
            if let Some(o) = m.as_object_mut() {
                for k in ["prev", "h", "snapshot", "impact"] {
                    o.remove(k);
                }
            }
            if cut {
                shortened = true;
            }
            println!("{}", crate::amend::event_line(&m, cut));
        }
        if shortened {
            println!("{}", strings::t("cli.log.whole_hint", &[]));
        }
    }
    Ok(())
}

/// `bf log --verify --all`: every intent's log and the workspace log, each against its own head.
fn verify_all(args: &Args, p: &crate::store::Project) -> R<()> {
    let mut rows: Vec<(String, events::Log)> = Vec::new();
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        let q = p.clone().with_intent(&space, &intent)?;
        rows.push((
            format!("{space}/{intent}"),
            events::load_whole(&q, events::Place::Intent)?,
        ));
    }
    if p.workspace_log_path().is_file() {
        rows.push((
            events::head::WORKSPACE_WORD.to_string(),
            events::load_whole(p, events::Place::Workspace)?,
        ));
    }
    let bad = |l: &events::Log| !l.chain_ok || l.head_error.is_some();
    let v = json!(rows
        .iter()
        .map(
            |(n, l)| json!({"place": n, "chain_ok": !bad(l), "events": l.events.len(),
            "error": l.chain_error.clone().or(l.head_error.clone())})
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
                strings::t("cli.log.verify.place", &[("place", n), ("result", &r)])
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    if any_bad {
        std::process::exit(2);
    }
    Ok(())
}

/// The fields of a space-file change event that hold no text of a file: the engine keeps none, and
/// the view prints only these.
const EDIT_FIELDS: [&str; 7] = ["seq", "at", "kind", "space", "paths", "path", "hashes"];

/// The workspace log, each event with the space it names and a space-file change event with no text of
/// a file.
fn workspace_view(args: &Args, p: &crate::store::Project) -> R<()> {
    let log = events::load_workspace_log(p)?;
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
        println!("{}", super::data_pretty(args, &json!(evs)));
    } else {
        super::print_context_line(args);
        for e in &evs {
            println!("{}", serde_json::to_string(&cleaned(e)).unwrap_or_default());
        }
    }
    Ok(())
}

/// A value with the control characters of every name and text stripped, as a sentence of the terminal
/// is (C-12, TH-16): a path an agent chose never carries an escape sequence to the screen.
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
