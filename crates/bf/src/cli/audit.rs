//! `bf audit`: each decision the human's words made, for the session's intent or, with `--space` and no
//! intent, for a space (D-41, S-21).

use super::{out, project, Args};
use crate::decisions::audit::{rows, Scope};
use crate::refusal::{from_key, R};
use crate::strings::t;
use serde_json::{json, Value};

pub(crate) fn cmd_audit(args: &Args) -> R<()> {
    let p = project(args)?;
    let ctx = args.context()?;
    let space_only = args.flag("space").is_some() && args.flag("intent").is_none();
    let scope = match (&ctx.intent, space_only) {
        (Some(i), false) => Scope::Intent {
            space: ctx.space.clone(),
            intent: i.clone(),
        },
        (_, true) | (None, _) => Scope::Space {
            space: ctx.space.clone(),
        },
    };
    if args.flag("space").is_some_and(|s| s.is_empty()) {
        return Err(from_key("cli.audit.no_space", &[]));
    }
    // An intent or a space that does not exist is refused (S-20).
    let known = crate::store::layout::intents_of(&p.root);
    match &scope {
        Scope::Intent { space, intent } => {
            if !known.iter().any(|(s, i)| s == space && i == intent) {
                return Err(from_key(
                    "cli.audit.unknown_intent",
                    &[("space", space), ("intent", intent)],
                ));
            }
        }
        Scope::Space { space } => {
            let has_dir = crate::store::layout::workspace_git(&p.root)
                .join("spaces")
                .join(space)
                .is_dir();
            if space != crate::store::layout::DEFAULT_SPACE
                && !has_dir
                && !known.iter().any(|(s, _)| s == space)
            {
                return Err(from_key("cli.audit.unknown_space", &[("space", space)]));
            }
        }
    }
    let log = crate::events::load_log(&p)?;
    let ws = workspace_events(&p);
    let mut list = match &scope {
        // The intent's own log, and the switches of a session that went to or came from no intent,
        // which lie in the workspace log.
        Scope::Intent { .. } => {
            let mut l = rows(&log.events, &scope);
            l.extend(rows(&ws, &scope).into_iter().filter(|r| {
                r["kind"] == "session.switched"
                    || r["kind"].as_str().is_some_and(|k| k.starts_with("intent."))
            }));
            l
        }
        // The decisions of a space lie in the workspace log; today's engine still writes some to the
        // log of the intent in hand.
        Scope::Space { .. } => {
            let mut l = rows(&ws, &scope);
            l.extend(rows(&log.events, &scope));
            l
        }
    };
    list.sort_by(|a, b| b["day"].as_str().cmp(&a["day"].as_str()));
    // The first intent of a project made by today's engine was created by no message (R-9).
    if matches!(scope, Scope::Intent { .. }) && p.layout.is_flat() {
        let day = log
            .events
            .first()
            .and_then(|e| e["at"].as_str())
            .map(|a| a.chars().take(10).collect::<String>())
            .unwrap_or_default();
        list.push(json!({
            "kind": "intent.created", "day": day, "ids": [], "quote": "", "message": "",
            "no_message": true,
        }));
    }
    let context = match &scope {
        Scope::Intent { space, intent } => t(
            "cli.audit.context.intent",
            &[("space", space), ("intent", intent)],
        ),
        Scope::Space { space } => t("cli.audit.context.space", &[("space", space)]),
    };
    let data = json!({"context": context, "decisions": list});
    out(args, &data, || text(&context, &list));
    Ok(())
}

/// The events of the workspace log, read as they lie (the view only reads). A workspace with no log
/// of its own yet holds none; its decisions lie in the one log until the per-intent logs land.
fn workspace_events(p: &crate::store::Project) -> Vec<Value> {
    std::fs::read_to_string(p.workspace_log_path())
        .map(|t| {
            t.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn text(context: &str, list: &[Value]) -> String {
    let mut s = format!("{context}\n");
    if list.is_empty() {
        s.push_str(&t("cli.audit.none", &[]));
        s.push('\n');
        return s;
    }
    for r in list {
        let kind = r["kind"].as_str().unwrap_or("");
        let label = {
            let l = t(&format!("cli.audit.kind.{kind}"), &[]);
            if l.is_empty() {
                t("cli.audit.kind.other", &[("kind", kind)])
            } else {
                l
            }
        };
        s.push_str(&format!(
            "\n{} {}\n",
            r["day"].as_str().unwrap_or(""),
            label
        ));
        if r["no_message"] == true {
            s.push_str(&t("cli.audit.no_message", &[]));
            s.push('\n');
            continue;
        }
        if kind == "session.switched" {
            s.push_str(&t(
                "cli.audit.switched",
                &[
                    ("from_space", r["from_space"].as_str().unwrap_or("")),
                    ("from_intent", r["from_intent"].as_str().unwrap_or("")),
                    ("to_space", r["to_space"].as_str().unwrap_or("")),
                    ("to_intent", r["to_intent"].as_str().unwrap_or("")),
                ],
            ));
            s.push('\n');
        } else {
            let ids: Vec<&str> = r["ids"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            if !ids.is_empty() {
                s.push_str(&t("cli.audit.ids", &[("ids", &ids.join(", "))]));
                s.push('\n');
            }
            if let Some(fate) = r["fate"].as_str() {
                let what = match fate {
                    "accepted" => t("cli.findings.accepted", &[]),
                    "declined" => t(
                        "cli.findings.declined",
                        &[("reason", r["reason"].as_str().unwrap_or(""))],
                    ),
                    _ => t("cli.findings.to_fix", &[]),
                };
                s.push_str(&t(
                    "cli.findings.audit.what",
                    &[("id", &ids.join(", ")), ("what", &what)],
                ));
                s.push('\n');
                // What the human gave with an accept, beside the outcome (R-109); an accept made before the
                // change holds neither and adds nothing.
                if fate == "accepted" {
                    s.push_str(&crate::unitaccept::why::block_of_stored(
                        r["reason"].as_str().unwrap_or(""),
                    ));
                }
            }
            if let Some(read) = r["read_as"].as_array() {
                let read: Vec<&str> = read.iter().filter_map(|x| x.as_str()).collect();
                if !read.is_empty() {
                    s.push_str(&t("cli.audit.read_as", &[("ids", &read.join(", "))]));
                    s.push('\n');
                }
            }
        }
        if let Some(w) = r["wording"].as_str() {
            s.push_str(&t("cli.audit.wording", &[("wording", w)]));
            s.push('\n');
        }
        if let Some(w) = r["earlier"].as_str() {
            s.push_str(&t("cli.audit.earlier", &[("wording", w)]));
            s.push('\n');
        }
        s.push_str(&t(
            "cli.audit.quote",
            &[("quote", r["quote"].as_str().unwrap_or(""))],
        ));
        s.push('\n');
        s.push_str(&t("cli.audit.message", &[]));
        s.push('\n');
        for line in r["message"].as_str().unwrap_or("").lines() {
            s.push_str("  ");
            s.push_str(line);
            s.push('\n');
        }
    }
    s
}
