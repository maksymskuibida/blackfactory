//! `bf space new|list|use|archive|unarchive` (C-2, S-13, J-4): the spaces of the workspace. Creating
//! and archiving take the human's quoted words; a session moves to a space only on words that name it.
//! `bf space edit` belongs to the space folders and is not built here.

use super::{out, start_dir, Args};
use crate::cli::context_of;
use crate::decisions::Named;
use crate::hook::MakeCx;
use crate::intents;
use crate::refusal::{from_key, R};
use crate::session::Ctx;
use crate::spaces;
use crate::standing::summary::{self, SpaceRow};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{self, t};
use serde_json::{json, Value};

mod edit;
mod show;

pub(crate) fn cmd_space(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    if sub == "edit" {
        return edit::cmd_edit(args, make_cx);
    }
    if sub == "show" {
        return show::cmd_show(args, make_cx);
    }
    let p = Project::discover_workspace(&start_dir(args))?;
    let ctx = context_of(args)?;
    let _ = crate::session::settle(&p, &ctx);
    let cx = &mut make_cx(&p);
    match sub {
        "new" => cmd_new(args, cx, &ctx),
        "list" => cmd_list(args, cx, &ctx),
        "use" => cmd_use(args, cx, &ctx),
        "archive" => cmd_archive(args, cx, &ctx),
        "unarchive" => cmd_unarchive(args, cx, &ctx),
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

fn cmd_new(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
    let name = name_arg(args)?;
    let c = spaces::create(cx, ctx, &name, &quote_of(args))?;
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
        "complete": r.complete, "change_waits": r.change_waits, "current": current,
    })
}

fn cmd_list(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
    let all = args.has("all");
    let rows = summary::spaces(cx)?;
    let current = |r: &SpaceRow| !ctx.no_space && ctx.space == r.name;
    let mut shown: Vec<&SpaceRow> = rows.iter().filter(|r| !r.archived).collect();
    if all {
        shown.extend(rows.iter().filter(|r| r.archived));
    }
    let v = json!({"spaces": shown.iter().map(|r| row_json(r, current(r))).collect::<Vec<_>>(),
        "all": all, "checked": crate::reader::holds_key(p)});
    out(args, &v, || {
        let mut table = vec![vec![
            String::new(),
            t("cli.spaces.col.name", &[]),
            t("cli.spaces.col.design", &[]),
            t("cli.spaces.col.building", &[]),
            t("cli.spaces.col.complete", &[]),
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
            let mut words: Vec<String> = Vec::new();
            if r.archived {
                words.push(t("cli.spaces.archived", &[]));
            }
            if r.change_waits {
                words.push(t("cli.spaces.change_waits", &[]));
            }
            if crate::reader::is_reader(p) {
                words.push(t("reader.unchecked", &[]));
            }
            table.push(vec![
                mark,
                r.name.clone(),
                r.design.to_string(),
                r.building.to_string(),
                r.complete.to_string(),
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

fn cmd_use(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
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
    let reg = cx.registry_now()?.clone();
    match reg.spaces.get(&name) {
        None => return Err(from_key("cli.spaces.unknown", &[("name", &name)])),
        Some(s) if s.archived => {
            return Err(from_key("cli.spaces.use_archived", &[("name", &name)]))
        }
        _ => {}
    }
    let before = intents::session_place(p, ctx)?;
    let quote = quote_of(args);
    let said = intents::judge_move_cx(cx, ctx, &Named::space(&name), &name, &quote)?;
    // A move to a space has no intent, so the session's call takes it on words only.
    intents::move_session_cx(cx, ctx, &name, None, &said)?;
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

fn cmd_archive(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let said = spaces::archive(cx, ctx, &name, &quote_of(args))?;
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

fn cmd_unarchive(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let said = spaces::unarchive(cx, ctx, &name, &quote_of(args))?;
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
