//! `bf space edit` (D-65, S-14): the edit copy of a space's files, the listing of its change, the
//! acceptance on the human's own words and the drop. The commands run only in a session tied to the space
//! and no intent that carries no conductor mark, never in a working copy and never with a role token.

use super::super::{out, start_dir, token_place, Args};
use crate::cli::context_of;
use crate::events;
use crate::hook::MakeCx;
use crate::refusal::{from_key, Refusal, R};
use crate::session::{Ctx, Named};
use crate::spacefiles::edit;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{self, t};
use serde_json::{json, Value};

pub(crate) fn cmd_edit(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    if !matches!(sub, "" | "diff" | "accept" | "drop") {
        return Err(from_key("cli.refusal.space_edit.usage", &[]));
    }
    let p = Project::discover_workspace(&start_dir(args))?;
    let ctx = session_of(&p, args)?;
    let space = ctx.space.clone();
    let cx = &mut make_cx(&p);
    match sub {
        "" => make(args, cx, &space),
        "diff" => diff(args, cx, &space),
        "accept" => accept(args, cx, &ctx, &space),
        _ => drop_copy(args, cx, &space),
    }
}

/// The session of the call, or the refusal that says why it may not change a space's files.
fn session_of(_p: &Project, args: &Args) -> R<Ctx> {
    if args.flag("token").is_some() || token_place(args).is_some() {
        return Err(from_key("cli.refusal.space_edit.wrong_session", &[]));
    }
    let ctx = context_of(args)?;
    if ctx.intent.is_some() {
        return Err(from_key("cli.refusal.space_edit.wrong_session", &[]));
    }
    if ctx.session_id.is_none() || ctx.no_space || ctx.named != Named::Session {
        return Err(from_key("cli.refusal.space_edit.no_space", &[]));
    }
    if ctx.conductor {
        return Err(from_key("cli.refusal.space_edit.conductor_mark", &[]));
    }
    Ok(ctx)
}

fn make(args: &Args, cx: &mut Cx, space: &str) -> R<()> {
    let v = edit::make_copy(cx, space)?;
    out(args, &v, || {
        let first = if v["made"] == true {
            t(
                "cli.space_edit.made",
                &[
                    ("path", v["path"].as_str().unwrap_or("")),
                    ("count", &v["count"].to_string()),
                ],
            )
        } else {
            let listed = if v["listed"] == true {
                t("cli.space_edit.exists.listed", &[])
            } else {
                t("cli.space_edit.exists.not_listed", &[])
            };
            t(
                "cli.space_edit.exists",
                &[("at", v["at"].as_str().unwrap_or("")), ("listed", &listed)],
            )
        };
        [
            first,
            t("cli.space_edit.made.note", &[]),
            t("cli.space_edit.next", &[]),
            not_put_back_group(&v),
        ]
        .join("\n")
        .trim_end()
        .to_string()
    });
    Ok(())
}

/// The writes that the look could not undo, each as the refusal it is.
fn not_put_back_group(v: &Value) -> String {
    let all = v["not_put_back"].as_array().into_iter().flatten();
    all.filter_map(Refusal::from_json)
        .map(|r| r.text())
        .collect()
}

fn put_back_group(v: &Value) -> String {
    let rows = v["put_back"].as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return String::new();
    }
    let rows: Vec<Vec<String>> = rows.iter().map(|r| vec![edit::row_line(r)]).collect();
    format!(
        "{}{}\n",
        strings::group(&t("cli.put_back.heading", &[]), &rows),
        t("cli.put_back.note", &[])
    )
}

fn building_group(v: &Value) -> String {
    let names: Vec<String> = v["building"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        return format!(
            "{}\n{}\n",
            t("cli.space_edit.diff.building.heading", &[]),
            t("cli.space_edit.diff.building.none", &[])
        );
    }
    let rows: Vec<Vec<String>> = names.iter().map(|n| vec![n.clone()]).collect();
    format!(
        "{}{}\n",
        strings::group(&t("cli.space_edit.diff.building.heading", &[]), &rows),
        t("cli.space_edit.diff.building.note", &[])
    )
}

fn diff(args: &Args, cx: &mut Cx, space: &str) -> R<()> {
    let v = edit::diff(cx, space)?;
    out(args, &v, || {
        if v["none"] == true {
            return [
                t("cli.space_edit.diff.none", &[]),
                not_put_back_group(&v),
                put_back_group(&v),
            ]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        }
        let mut s = format!(
            "{}\n",
            strings::clean(&t("cli.space_edit.diff.heading", &[]))
        );
        for f in v["files"].as_array().cloned().unwrap_or_default() {
            let path = f["path"].as_str().unwrap_or("");
            let word = t(
                &format!(
                    "cli.space_edit.kind.{}",
                    f["word"].as_str().unwrap_or("changed")
                ),
                &[],
            );
            s.push_str(&format!("{}: {}\n", strings::clean(path), word));
            if f["read"] == false {
                s.push_str(&format!(
                    "  {}\n",
                    t(
                        "cli.space_edit.diff.not_read",
                        &[
                            ("path", path),
                            ("old", &f["old_size"].to_string()),
                            ("new", &f["new_size"].to_string()),
                        ],
                    )
                ));
                continue;
            }
            for l in f["lines"].as_array().cloned().unwrap_or_default() {
                let head = if l["sign"] == "-" {
                    t("cli.space_edit.diff.removed", &[])
                } else {
                    t("cli.space_edit.diff.added", &[])
                };
                s.push_str(&format!("  {head} {}\n", l["text"].as_str().unwrap_or("")));
            }
        }
        s.push('\n');
        s.push_str(&building_group(&v));
        for group in [not_put_back_group(&v), put_back_group(&v)] {
            if !group.is_empty() {
                s.push('\n');
                s.push_str(&group);
            }
        }
        s.push('\n');
        if v["relisted"] == true {
            s.push_str(&t("cli.space_edit.diff.relisted", &[]));
            s.push('\n');
        }
        if v["still_listed"] == true {
            s.push_str(&t(
                "cli.space_edit.diff.still_listed",
                &[("at", v["at"].as_str().unwrap_or(""))],
            ));
            s.push('\n');
        }
        s.push_str(&t("cli.space_edit.diff.footer", &[]));
        s
    });
    Ok(())
}

fn accept(args: &Args, cx: &mut Cx, ctx: &Ctx, space: &str) -> R<()> {
    let quote = args.flag("quote").unwrap_or("");
    let p = cx.project();
    // Before the pass is spent.
    events::require_writable(p, events::Place::Workspace)?;
    crate::context::caller::take(p, args)?;
    let v = edit::accept(cx, ctx, space, quote)?;
    out(args, &v, || {
        let rows: Vec<Vec<String>> = v["files"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|f| {
                vec![
                    f["path"].as_str().unwrap_or("").to_string(),
                    t(
                        &format!(
                            "cli.space_edit.kind.{}",
                            f["word"].as_str().unwrap_or("changed")
                        ),
                        &[],
                    ),
                ]
            })
            .collect();
        let building: Vec<String> = v["building"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let building = if building.is_empty() {
            t("cli.space_edit.accepted.none_building", &[])
        } else {
            building.join(", ")
        };
        [
            t("cli.space_edit.accepted", &[("space", space)]),
            t(
                "cli.decision.quote",
                &[("quote", v["quote"].as_str().unwrap_or(""))],
            ),
            strings::group(&t("cli.space_edit.accepted.files", &[]), &rows),
            t(
                "cli.space_edit.accepted.building_note",
                &[("intents", &building)],
            ),
            t("cli.space_edit.accepted.done", &[]),
        ]
        .join("\n")
    });
    Ok(())
}

fn drop_copy(args: &Args, cx: &mut Cx, space: &str) -> R<()> {
    let v = edit::drop_copy(cx, space)?;
    out(args, &json!(v), || {
        if v["dropped"] == true {
            t("cli.space_edit.dropped", &[])
        } else {
            t("cli.space_edit.drop.none", &[])
        }
    });
    Ok(())
}
