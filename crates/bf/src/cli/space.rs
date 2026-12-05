//! `bf space new|list|use|archive|unarchive` (C-2, S-13, J-4): the spaces of the workspace. Creating
//! and archiving take the human's quoted words; a session moves to a space only on words that name it.
//! `bf space edit` belongs to the space folders and is not built here.

use super::{out, start_dir, Args};
use crate::decisions::Named;
use crate::intents::{self, Registry};
use crate::refusal::{from_key, R};
use crate::session::Ctx;
use crate::spaces;
use crate::store::Project;
use crate::strings::{self, t};
use crate::summary::{self, SpaceRow};
use serde_json::{json, Value};

mod edit;
mod show;

pub(crate) fn cmd_space(args: &Args) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    if sub == "edit" {
        return edit::cmd_edit(args);
    }
    if sub == "show" {
        return show::cmd_show(args);
    }
    let p = Project::discover_workspace(&start_dir(args))?;
    // Opened for the workspace, the command still runs under the fence of a working copy (R-4).
    super::enforce_zone(&p, args)?;
    let ctx = args.context()?;
    let _ = crate::session::settle(&p, &ctx);
    match sub {
        "new" => cmd_new(args, &p, &ctx),
        "list" => cmd_list(args, &p, &ctx),
        "use" => cmd_use(args, &p, &ctx),
        "archive" => cmd_archive(args, &p, &ctx),
        "unarchive" => cmd_unarchive(args, &p, &ctx),
        _ => Err(from_key("cli.spaces.usage", &[])),
    }
}

fn name_arg(args: &Args) -> R<String> {
    match args.pos.get(2) {
        Some(n) if !n.is_empty() => Ok(n.clone()),
        _ => Err(from_key("cli.spaces.need_name", &[])),
    }
}

fn quote_of(args: &Args) -> String {
    args.flag("quote").unwrap_or("").to_string()
}

fn quote_line(said: &intents::Said) -> String {
    t("cli.decision.quote", &[("quote", &said.quote)])
}

fn cmd_new(args: &Args, p: &Project, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let c = spaces::create(p, ctx, &name, &quote_of(args))?;
    let shown: Vec<String> = c
        .folders
        .iter()
        .map(|f| match f.strip_prefix(&p.root) {
            Ok(_) => p.layout.root_relative(f),
            Err(_) => f.to_string_lossy().to_string(),
        })
        .collect();
    let v = json!({"created": {"space": name, "folders": shown},
        "quote": c.said.quote, "message": c.said.text});
    out(args, &v, || {
        let rows: Vec<Vec<String>> = shown.iter().map(|f| vec![f.clone()]).collect();
        [
            t("cli.spaces.created", &[("name", &name)]),
            quote_line(&c.said),
            strings::group(&t("cli.spaces.created.folders", &[]), &rows),
        ]
        .join("\n")
    });
    Ok(())
}

fn row_json(r: &SpaceRow, current: bool) -> Value {
    json!({
        "name": r.name, "archived": r.archived, "design": r.design, "building": r.building,
        "complete": r.complete, "cap": r.cap, "spend": r.spend, "spend_known": r.spend.is_some(),
        "policy_waits": r.policy_waits, "change_waits": r.change_waits, "current": current,
    })
}

fn cmd_list(args: &Args, p: &Project, ctx: &Ctx) -> R<()> {
    let all = args.has("all");
    let rows = summary::spaces(p)?;
    let current = |r: &SpaceRow| !ctx.no_space && ctx.space == r.name;
    let mut shown: Vec<&SpaceRow> = rows.iter().filter(|r| !r.archived).collect();
    if all {
        shown.extend(rows.iter().filter(|r| r.archived));
    }
    let v = json!({"spaces": shown.iter().map(|r| row_json(r, current(r))).collect::<Vec<_>>(),
        "all": all});
    out(args, &v, || {
        let mut table = vec![vec![
            String::new(),
            t("cli.spaces.col.name", &[]),
            t("cli.spaces.col.design", &[]),
            t("cli.spaces.col.building", &[]),
            t("cli.spaces.col.complete", &[]),
            t("cli.spaces.col.cap", &[]),
            t("cli.spaces.col.spend", &[]),
            String::new(),
        ]];
        for r in &shown {
            let mark = if current(r) {
                strings::state(
                    &t("cli.spaces.sign.current", &[]),
                    &t("cli.spaces.current", &[]),
                )
            } else {
                String::new()
            };
            let cap = match r.cap {
                Some(c) => format!("{c}"),
                None => t("cli.spaces.no_cap", &[]),
            };
            let spend = match r.spend {
                Some(s) => format!("{s}"),
                None => t("cli.spaces.spend_unknown", &[]),
            };
            let mut words: Vec<String> = Vec::new();
            if r.archived {
                words.push(t("cli.spaces.archived", &[]));
            }
            if r.policy_waits {
                words.push(t("cli.spaces.policy_waits", &[]));
            }
            if r.change_waits {
                words.push(t("cli.spaces.change_waits", &[]));
            }
            table.push(vec![
                mark,
                r.name.clone(),
                r.design.to_string(),
                r.building.to_string(),
                r.complete.to_string(),
                cap,
                spend,
                words.join(", "),
            ]);
        }
        [
            strings::group(&t("cli.spaces.heading", &[]), &table),
            t("cli.spaces.footer", &[("count", &shown.len().to_string())]),
        ]
        .join("\n")
    });
    Ok(())
}

fn cmd_use(args: &Args, p: &Project, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    // Every move to a space takes the human's own words, in every session (D-51).
    if ctx.session_id.is_none() {
        return Err(from_key("cli.refusal.space_use_no_id", &[("name", &name)]));
    }
    if quote_of(args).trim().is_empty() {
        return Err(from_key(
            "cli.refusal.space_use_no_words",
            &[("name", &name)],
        ));
    }
    let reg = Registry::load(p)?;
    match reg.spaces.get(&name) {
        None => return Err(from_key("cli.spaces.unknown", &[("name", &name)])),
        Some(s) if s.archived => {
            return Err(from_key("cli.spaces.use_archived", &[("name", &name)]))
        }
        _ => {}
    }
    let before = intents::session_place(p, ctx)?;
    let quote = quote_of(args);
    let said = intents::judge_move(p, ctx, &Named::space(&name), &name, &quote)?;
    // A move to a space has no intent, so the session's call takes it on words only.
    intents::move_session(p, ctx, &name, None, &said)?;
    let open: Vec<String> = reg
        .of_space(&name)
        .into_iter()
        .filter(|(_, i)| !i.archived)
        .map(|(n, _)| n)
        .collect();
    let conductor = ctx.conductor;
    let v = json!({"space": name, "intents": open, "quote": said.quote, "message": said.text});
    out(args, &v, || {
        let left = match &before {
            Some((s, Some(i))) => t(
                "cli.spaces.switched.left_intent",
                &[("space", s), ("intent", i)],
            ),
            Some((s, None)) => t("cli.spaces.switched.left_space", &[("space", s)]),
            None => t("cli.spaces.switched.left_nothing", &[]),
        };
        let mut lines = vec![t(
            "cli.spaces.switched",
            &[("left", &left), ("space", &name)],
        )];
        lines.push(quote_line(&said));
        if open.is_empty() {
            lines.push(t("cli.spaces.switched.none", &[]));
        } else {
            let rows: Vec<Vec<String>> = open.iter().map(|i| vec![i.clone()]).collect();
            lines.push(strings::group(
                &t("cli.spaces.switched.intents", &[]),
                &rows,
            ));
        }
        lines.push(t("cli.spaces.switched.choose", &[]));
        lines.push(if conductor {
            t("cli.spaces.switched.conductor_mark", &[])
        } else {
            t("cli.spaces.switched.no_intent", &[])
        });
        lines.join("\n")
    });
    Ok(())
}

fn cmd_archive(args: &Args, p: &Project, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let said = spaces::archive(p, ctx, &name, &quote_of(args))?;
    let v = json!({"archived": {"space": name}, "quote": said.quote, "message": said.text});
    out(args, &v, || {
        [
            t("cli.spaces.archived_done", &[("name", &name)]),
            quote_line(&said),
        ]
        .join("\n")
    });
    Ok(())
}

fn cmd_unarchive(args: &Args, p: &Project, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let said = spaces::unarchive(p, ctx, &name, &quote_of(args))?;
    let v = json!({"unarchived": {"space": name}, "quote": said.quote, "message": said.text});
    out(args, &v, || {
        [
            t("cli.spaces.unarchived", &[("name", &name)]),
            quote_line(&said),
        ]
        .join("\n")
    });
    Ok(())
}
