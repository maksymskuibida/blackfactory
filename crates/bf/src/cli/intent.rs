//! `bf intent new|list|use|archive|unarchive`: the intents of the workspace. Creating
//! and archiving take the human's quoted words; listing decides nothing and needs none.

use super::{out, start_dir, Args};
use crate::cli::context_of;
use crate::decisions::Named;
use crate::hook::MakeCx;
use crate::intents::{self, Registry, Said, State};
use crate::refusal::{from_key, R};
use crate::session::Ctx;
use crate::standing::left_behind;
use crate::standing::stage::{Derived, BUILD};
use crate::standing::summary::{self, IntentRow};
use crate::statecache::Cx;
use crate::store::layout::DEFAULT_SPACE;
use crate::store::Project;
use crate::strings::{self, t};
use serde_json::{json, Value};

pub(crate) fn cmd_intent(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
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
        _ => Err(from_key("cli.intents.usage", &[])),
    }
}

fn name_arg(args: &Args) -> R<String> {
    match args.pos.get(2) {
        Some(n) if !n.is_empty() => Ok(n.clone()),
        _ => Err(from_key("cli.intents.need_name", &[])),
    }
}

fn quote_of(args: &Args) -> String {
    args.flag("quote").unwrap_or("").to_string()
}

pub(crate) fn state_text(s: State) -> String {
    strings::state(
        &t(&format!("cli.intents.sign.{}", s.word()), &[]),
        &t(&format!("cli.intent.state.{}", s.word()), &[]),
    )
}

/// The state of a row, with what stands beside it when nothing was checked.
fn state_of(r: &IntentRow) -> String {
    let state = match is_build_held(r.state, &r.waits) {
        true => t("cli.intent.state.build_waits", &[]),
        false => state_text(r.state),
    };
    match r.nothing_checked {
        true => t("cli.intents.nothing_checked", &[("state", &state)]),
        false => state,
    }
}

/// Whether the design is approved and its build waits for the human's word.
fn is_build_held(state: State, waits: &[String]) -> bool {
    state == State::Building && waits.iter().any(|kind| kind == BUILD)
}

/// How far an intent is, and what comes next in it.
fn state_and_step(d: &Derived) -> (String, String) {
    if is_build_held(d.state, &d.waits) {
        let of = [
            "cli.intent.state.build_waits",
            "cli.intents.step.build_waits",
        ];
        return (t(of[0], &[]), t(of[1], &[]));
    }
    let step = t(&format!("cli.intents.step.{}", d.state.word()), &[]);
    (state_text(d.state), step)
}

fn quote_line(said: &Said) -> String {
    t("cli.decision.quote", &[("quote", &said.quote)])
}

/// The space the command acts in: the flag, else the session's space, else the default.
fn space_of(args: &Args, ctx: &Ctx) -> String {
    match args.flag("space") {
        Some(s) => s.to_string(),
        None if ctx.no_space => DEFAULT_SPACE.to_string(),
        None => ctx.space.clone(),
    }
}

fn cmd_new(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let space = space_of(args, ctx);
    let make_current = !args.has("do-not-make-current");
    let kept = if make_current {
        None
    } else {
        crate::session::workspace_current_cx(cx)?
    };
    let c = intents::create(cx, ctx, &space, &name, &quote_of(args), make_current)?;
    let moved = ctx.session_id.is_some();
    if moved {
        intents::move_session_cx(cx, ctx, &space, Some(&name), &c.said)?;
    } else {
        c.said.release();
    }
    let v = json!({
        "created": {"space": space, "intent": name, "state": "design"},
        "quote": c.said.quote,
        "message": c.said.text,
        "idea_written": c.wrote_idea,
        "not_included": c.not_included.iter()
            .map(|(s, i, st)| json!({"space": s, "intent": i, "state": st})).collect::<Vec<_>>(),
        "session_moved": moved,
        "current": make_current,
        "current_kept": kept.as_ref().map(|(s, i)| json!({"space": s, "intent": i})),
    });
    out(args, &v, || {
        let mut lines = vec![
            t(
                "cli.intents.created.flow",
                &[("name", &name), ("space", &space)],
            ),
            quote_line(&c.said),
        ];
        if !c.not_included.is_empty() {
            let rows: Vec<Vec<String>> = c
                .not_included
                .iter()
                .map(|(s, i, st)| {
                    vec![
                        s.clone(),
                        i.clone(),
                        t(&format!("cli.intent.state.{st}"), &[]),
                    ]
                })
                .collect();
            lines.push(strings::group(
                &t("cli.intents.created.not_included", &[]),
                &rows,
            ));
        }
        if moved {
            lines.push(t("cli.intents.created.session_now", &[("name", &name)]));
        }
        if make_current {
            lines.push(t("cli.intents.created.current", &[("name", &name)]));
        } else if let Some((_, i)) = &kept {
            lines.push(t(
                "cli.intents.created.current_kept",
                &[("name", &name), ("current", i)],
            ));
        } else {
            lines.push(t(
                "cli.intents.created.current_kept.none",
                &[("name", &name)],
            ));
        }
        // The one flow gives no directive: the human's words and the checklist say what comes next.
        lines.join("\n")
    });
    Ok(())
}

fn row_json(r: &IntentRow, current: bool, workspace_current: bool) -> Value {
    json!({
        "space": r.space, "name": r.name, "state": r.state.word(),
        "archived": r.archived, "waits": r.waits, "nothing_checked": r.nothing_checked, "current": current,
        "workspace_current": workspace_current,
    })
}

fn waits_text(r: &IntentRow) -> String {
    if r.waits.is_empty() {
        return t("cli.intents.waits.nothing", &[]);
    }
    waits_words(&r.waits).join(", ")
}

/// What an intent waits for, in words, by the kinds of it.
pub(crate) fn waits_words(kinds: &[String]) -> Vec<String> {
    kinds
        .iter()
        .map(|k| {
            let w = t(&format!("cli.intents.waits.kind.{k}"), &[]);
            if w.is_empty() {
                t("cli.intents.waits.other", &[])
            } else {
                w
            }
        })
        .collect()
}

fn cmd_list(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
    let all = args.has("all");
    let all_spaces = args.has("all-spaces");
    // The workspace's current intent, the one a command with no session id acts on. It is asked before the list: a
    // renewal looks at every summary the context holds.
    let ws_current = crate::session::workspace_current_cx(cx)?;
    let rows = summary::list(cx)?;
    let here = (!ctx.no_space).then(|| ctx.space.clone());
    let is_current = |r: &IntentRow| {
        !all && !r.archived
            && here.as_deref() == Some(r.space.as_str())
            && ctx.intent.as_deref() == Some(r.name.as_str())
    };
    let is_ws_current = |r: &IntentRow| {
        !r.archived
            && ws_current
                .as_ref()
                .is_some_and(|(s, i)| *s == r.space && *i == r.name)
    };
    let shown: Vec<&IntentRow> = rows
        .iter()
        .filter(|r| all || !r.archived)
        // A session tied to nothing is in no space: it is shown the open intents of every space.
        .filter(|r| all_spaces || here.is_none() || here.as_deref() == Some(r.space.as_str()))
        .collect();
    let archived_total = rows.iter().filter(|r| r.archived).count();
    let v = json!({
        "intents": shown.iter().map(|r| row_json(r, is_current(r), is_ws_current(r))).collect::<Vec<_>>(),
        "all": all, "all_spaces": all_spaces, "archived": archived_total,
        "checked": crate::reader::holds_key(p),
    });
    out(args, &v, || {
        let mut parts: Vec<String> = Vec::new();
        if shown.is_empty() {
            if ctx.no_space && archived_total > 0 && !all {
                parts.push(t(
                    "cli.intents.all_archived",
                    &[("count", &archived_total.to_string())],
                ));
            } else {
                parts.push(t("cli.intents.none", &[]));
            }
        } else {
            let mut spaces: Vec<&str> = shown.iter().map(|r| r.space.as_str()).collect();
            spaces.dedup();
            for sp in spaces {
                let mut table = vec![vec![
                    String::new(),
                    t("cli.intents.col.name", &[]),
                    t("cli.intents.col.state", &[]),
                    t("cli.intents.col.waits", &[]),
                ]];
                if all_spaces {
                    table[0].insert(1, t("cli.intents.col.space", &[]));
                }
                for r in shown.iter().filter(|r| r.space == sp) {
                    let mut mark = if is_current(r) {
                        strings::state(
                            &t("cli.intents.sign.current", &[]),
                            &t("cli.intents.current", &[]),
                        )
                    } else {
                        String::new()
                    };
                    if is_ws_current(r) {
                        let w = t("cli.intents.workspace_current", &[]);
                        mark = if mark.is_empty() {
                            w
                        } else {
                            format!("{mark} {w}")
                        };
                    }
                    let state = if r.archived {
                        t(
                            "cli.intents.state_archived_form",
                            &[
                                ("state", &state_of(r)),
                                ("word", &t("cli.intent.state.archived", &[])),
                            ],
                        )
                    } else {
                        state_of(r)
                    };
                    let of_the_log = |cell: String| crate::reader::mark(p, &cell);
                    let (state, waits) = (of_the_log(state), of_the_log(waits_text(r)));
                    let mut row = vec![mark, r.name.clone(), state, waits];
                    if all_spaces {
                        row.insert(1, r.space.clone());
                    }
                    table.push(row);
                }
                let heading = if all_spaces {
                    t("cli.intents.heading_space", &[("space", sp)])
                } else {
                    t("cli.intents.heading", &[])
                };
                parts.push(strings::group(&heading, &table));
            }
        }
        parts.push(t(
            "cli.intents.footer",
            &[("count", &shown.len().to_string())],
        ));
        parts.join("\n")
    });
    Ok(())
}

/// The space an intent name lies in for a `use`: the flag, else the session's space when it has one,
/// else the only space with an intent of that name.
fn use_space(args: &Args, ctx: &Ctx, reg: &Registry, name: &str) -> R<String> {
    if let Some(s) = args.flag("space") {
        return Ok(s.to_string());
    }
    if !ctx.no_space && reg.intent(&ctx.space, name).is_some() {
        return Ok(ctx.space.clone());
    }
    let lies: Vec<String> = reg
        .intents
        .keys()
        .filter(|(_, i)| i == name)
        .map(|(s, _)| s.clone())
        .collect();
    match lies.len() {
        0 => Err(from_key("cli.intents.unknown_name", &[("name", name)])),
        1 => Ok(lies[0].clone()),
        _ => Err(from_key(
            "cli.intents.needs_space",
            &[("name", name), ("spaces", &lies.join(", "))],
        )),
    }
}

fn cmd_use(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
    let name = name_arg(args)?;
    let no_id = ctx.session_id.is_none();
    // A command with no session id sets the current intent only on the words of a message with no
    // session id: with no quote it is refused under its own key.
    if no_id && quote_of(args).trim().is_empty() {
        return Err(from_key(
            "cli.refusal.use_no_id_no_words",
            &[("name", &name)],
        ));
    }
    let reg = cx.registry_now()?.clone();
    let space = use_space(args, ctx, &reg, &name)?;
    match reg.intent(&space, &name) {
        None => {
            return Err(from_key(
                "cli.intents.unknown",
                &[("space", &space), ("name", &name)],
            ))
        }
        Some(i) if i.archived => {
            return Err(from_key(
                "cli.intents.use_archived",
                &[("space", &space), ("name", &name)],
            ))
        }
        _ => {}
    }
    if no_id {
        return use_no_id(args, cx, ctx, &space, &name);
    }
    let before = intents::session_place(p, ctx)?;
    // Every tie takes the human's own words, in every session: nothing is written without them.
    let quote = quote_of(args);
    if quote.trim().is_empty() {
        let to = format!("{space} {name}");
        return Err(match &before {
            Some((s, Some(i))) => from_key(
                "cli.refusal.move_no_words",
                &[("on", &format!("{s} {i}")), ("to", &to)],
            ),
            _ => from_key("cli.refusal.tie_no_words", &[("to", &to), ("name", &name)]),
        });
    }
    let tied = super::tie::tie(args, cx, ctx, (&space, &name), &quote)?;
    let (said, by_meaning) = (tied.said, tied.by_meaning);
    let d = left_behind::told(cx, &space, &name)?;
    let left = before.clone().and_then(|(s, i)| i.map(|i| (s, i)));
    let v = json!({
        "intent": name, "space": space, "state": d.state.word(),
        "left": left.as_ref().map(|(s, i)| json!({"space": s, "intent": i})),
        "quote": said.quote, "message": said.text, "by_meaning": by_meaning,
    });
    out(args, &v, || {
        let (st, step) = state_and_step(&d);
        // The one flow gives no directive: its lines hold no next step.
        let mut lines = Vec::new();
        match &left {
            Some((ls, li)) if *ls != space => lines.push(t(
                "cli.intents.switched.space.flow",
                &[
                    ("from_space", ls),
                    ("from", li),
                    ("space", &space),
                    ("name", &name),
                    ("state", &st),
                    ("step", &step),
                ],
            )),
            Some((_, li)) => lines.push(t(
                "cli.intents.switched.flow",
                &[
                    ("from", li),
                    ("name", &name),
                    ("state", &st),
                    ("step", &step),
                ],
            )),
            None => lines.push(t(
                "cli.intents.tied.flow",
                &[
                    ("space", &space),
                    ("name", &name),
                    ("state", &st),
                    ("step", &step),
                ],
            )),
        }
        lines.push(quote_line(&said));
        if by_meaning {
            lines.push(t("cli.intents.by_meaning", &[("name", &name)]));
        }
        lines.join("\n")
    });
    Ok(())
}

/// A switch with no session id: the words are a message with no session id in the current intent's
/// log, or in the workspace log when none is current, where they must be an answer after the notice.
/// It sets the workspace's current intent and moves no session.
fn use_no_id(args: &Args, cx: &mut Cx, ctx: &Ctx, space: &str, name: &str) -> R<()> {
    let quote = quote_of(args);
    // The words are judged where a message with no session id lies now: the current intent's log, or
    // the workspace log when none is current, whatever a flag of this call names.
    let mut at = ctx.clone();
    let current = crate::session::workspace_current_cx(cx)?;
    match &current {
        Some((s, i)) => {
            at.space = s.clone();
            at.intent = Some(i.clone());
        }
        None => at.intent = None,
    }
    let said = intents::judge_move_cx(cx, &at, &Named::id(name), space, &quote)?;
    {
        let mut held =
            crate::lock::guards::workspace(cx, &t("lock.step.write_workspace_log", &[]))?;
        crate::context::ties::set_cx(
            held.cx(),
            Some((space, name)),
            crate::context::ties::Source::Words(&said, name),
        )?;
        said.release();
    }
    let v = json!({
        "current": {"space": space, "intent": name},
        "left": current.as_ref().map(|(s, i)| json!({"space": s, "intent": i})),
        "quote": said.quote, "message": said.text,
    });
    out(args, &v, || {
        [
            t(
                "cli.intents.current_set",
                &[("name", name), ("space", space)],
            ),
            quote_line(&said),
        ]
        .join("\n")
    });
    Ok(())
}

fn cmd_archive(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let name = name_arg(args)?;
    let reg = cx.registry_now()?.clone();
    let space = use_space(args, ctx, &reg, &name)?;
    let mut cleared = false;
    let said = intents::archive(cx, ctx, &space, &name, &quote_of(args), &mut cleared)?;
    let v = json!({"archived": {"space": space, "intent": name}, "quote": said.quote,
        "message": said.text, "current_cleared": cleared});
    out(args, &v, || {
        let mut lines = vec![
            t(
                "cli.intents.archived",
                &[("name", &name), ("space", &space)],
            ),
            quote_line(&said),
        ];
        if cleared {
            lines.push(t("cli.intents.archived.no_current", &[]));
        }
        lines.join("\n")
    });
    Ok(())
}

fn cmd_unarchive(args: &Args, cx: &mut Cx, ctx: &Ctx) -> R<()> {
    let p = &cx.project().clone();
    let name = name_arg(args)?;
    let (space, said) = intents::unarchive(cx, ctx, args.flag("space"), &name, &quote_of(args))?;
    let tied_nothing = ctx.session_id.is_some()
        && intents::session_place(p, ctx)?.is_none_or(|(_, i)| i.is_none())
        && (ctx.no_space || ctx.intent.is_none());
    if tied_nothing {
        intents::move_session_cx(cx, ctx, &space, Some(&name), &said)?;
    } else {
        said.release();
    }
    let d = left_behind::told(cx, &space, &name)?;
    let v = json!({"unarchived": {"space": space, "intent": name, "state": d.state.word()},
        "quote": said.quote, "message": said.text, "session_moved": tied_nothing});
    out(args, &v, || {
        let mut lines = vec![
            t(
                "cli.intents.unarchived",
                &[("name", &name), ("space", &space)],
            ),
            quote_line(&said),
        ];
        if tied_nothing {
            let (state, step) = state_and_step(&d);
            lines.push(t(
                "cli.intents.unarchived.session_now.flow",
                &[("name", &name), ("state", &state), ("step", &step)],
            ));
        }
        lines.join("\n")
    });
    Ok(())
}
