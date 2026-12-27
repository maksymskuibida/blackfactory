//! `bf check add|drop|list|ask|decline`: the checks of an intent by name. `bf check security` is in `security_cmd`. Who may register one is asked of
//! `around::setters`, and what the engine takes as one of `verify::checks`.

use super::{out, Args};
use crate::around::setters::{said_by, Asker};
use crate::guard::no_to;
use crate::refusal::{from_key, R};
use crate::state::checks::{Answer, Book, Check};
use crate::statecache::Cx;
use crate::strings::t;
use crate::verify::checks::{self, Named};
use crate::verify::tokens;
use serde_json::{json, Value};

pub(crate) fn cmd_check(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // Who asks is taken first: a pass that a refused command leaves behind would name its caller to the next one.
    match args.pos.get(1).map(String::as_str).unwrap_or("") {
        "add" => {
            let by = Asker::of(&p, args).may_register(cx)?;
            let line = checks::add(cx, &named(args), &by, &no_to)?;
            crate::around::duties::renew_quick(cx);
            say(args, &line, "checks.added");
        }
        "drop" => {
            let by = Asker::of(&p, args).may_register(cx)?;
            checks::drop(cx, name(args), why(args), &by)?;
            crate::around::duties::renew_quick(cx);
            say(args, &json!({"name": name(args)}), "checks.dropped");
        }
        "decline" => {
            let by = Asker::of(&p, args).may_register(cx)?;
            checks::decline(cx, name(args), why(args), &by)?;
            say(args, &json!({"name": name(args)}), "checks.declined");
        }
        "ask" => {
            let by = Asker::of(&p, args).by();
            let n = args.flag("token").and_then(|token| tokens::n_of(&p, token));
            let Some(n) = n else {
                crate::state::fold::require_sound(cx.state()?)?;
                return Err(from_key("checks.no.token", &[]));
            };
            let line = checks::ask(cx, n, &named(args), &by, &no_to)?;
            say(args, &line, "checks.asked");
        }
        "list" => list(args, cx)?,
        "security" => super::security_cmd::cmd_security(args, cx)?,
        other => return Err(from_key("checks.no.sub", &[("given", other)])),
    }
    Ok(())
}

fn name(args: &Args) -> &str {
    args.pos.get(2).map(String::as_str).unwrap_or("")
}

fn why(args: &Args) -> &str {
    args.flag("why").unwrap_or("")
}

fn named(args: &Args) -> Named<'_> {
    Named {
        name: name(args),
        repo: args.flag("repo"),
        argv: &args.rest,
        why: why(args),
    }
}

fn say(args: &Args, value: &Value, key: &str) {
    out(args, value, || t(key, &[("name", name(args))]));
}

/// `bf check list`: what stands, what was taken off and what a verifier asked for.
fn list(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let book = checks::book(cx)?;
    let value = json!({
        "checks": book.standing().map(|c| {
            let mut v = json_of(c);
            v["contested"] = json!(book.contested().contains(&c.name.as_str()));
            v
        }).collect::<Vec<_>>(),
        "off": book.all.iter().filter_map(|(c, off)| {
            let off = off.as_ref()?;
            let mut v = json_of(c);
            v["off"] = json!({"why": off.why, "by": off.by, "at": off.at});
            Some(v)
        }).collect::<Vec<_>>(),
        "asked": wishes_json(&book),
        "checked": crate::reader::holds_key(&p),
    });
    out(args, &value, || {
        let mut lines = Vec::new();
        for c in book.standing() {
            let by = [("said", checks::said(&p, c)), ("why", c.why.clone())];
            let by = by
                .into_iter()
                .chain([("by", said_by(&c.by, false)), ("at", c.at.clone())]);
            lines.push(filled("checks.list.line", by.collect()));
        }
        for name in book.contested() {
            lines.push(t("checks.next.contested", &[("name", name)]));
        }
        for (c, off) in &book.all {
            let Some(off) = off else { continue };
            let of = [("said", checks::said(&p, c)), ("why", off.why.clone())];
            let of = of
                .into_iter()
                .chain([("by", said_by(&off.by, false)), ("at", off.at.clone())]);
            lines.push(filled("checks.list.off", of.collect()));
        }
        for e in checks::wishes_not_met(&p, &book) {
            let part = |name: &str| {
                let found = e.parts.iter().find(|(n, _)| n == name);
                found.map_or(String::new(), |(_, text)| text.clone())
            };
            let of = vec![
                ("said", e.sentence.clone()),
                ("why", part("why")),
                ("state", part("state")),
            ];
            lines.push(filled("checks.list.asked", of));
        }
        if lines.is_empty() {
            lines.push(t("checks.none", &[]));
        }
        let lines: Vec<String> = lines.iter().map(|l| crate::reader::mark(&p, l)).collect();
        lines.join("\n")
    });
    Ok(())
}

fn filled(key: &str, values: Vec<(&str, String)>) -> String {
    let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
    t(key, &values)
}

fn json_of(c: &Check) -> Value {
    json!({"name": c.name, "repo": c.repo, "argv": c.argv, "why": c.why, "by": c.by, "at": c.at})
}

fn wishes_json(book: &Book) -> Vec<Value> {
    let one = |w: &crate::state::checks::Wish| {
        let mut v = json_of(&w.check);
        v["verification"] = json!(["V", &w.n.to_string()].join("-"));
        v["answer"] = match &w.answer {
            Answer::Open => json!("open"),
            Answer::Registered { same, .. } => json!({"registered": true, "same": same}),
            Answer::Declined { off, later } => {
                json!({"declined": off.why, "registered_later": later})
            }
        };
        v
    };
    book.wishes.iter().map(one).collect()
}
