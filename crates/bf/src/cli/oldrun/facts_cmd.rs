//! `bf oldrun facts`: what the human approved and said in an old run.

use super::super::{out, Args};
use super::outside::not_looked;
use super::{facts_of, run_of};
use crate::oldrun::{check, facts, idea, narrow, on_main, outside_git, plan_fields};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;
use std::path::Path;

/// Print the facts: all of them, or those of the ids and the kind named.
pub(super) fn cmd_facts(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let mut f = facts_of(cx, &run, &space, &intent, &log)?;
    let asked = narrow::Asked {
        ids: args.pos.get(3..).unwrap_or_default().to_vec(),
        kind: args.flag("kind").map(str::to_string),
    };
    if asked.all() {
        on_main::fill(&mut f.units.landed, &p.repos);
        let (outside, where_to_look) = not_looked(&run);
        let mut v = facts::to_json(&f);
        let of_plan = plan_fields::of_run(&f);
        v["outside_git"] = outside;
        v["plan_fields"] = serde_json::json!(of_plan);
        out(args, &v, || {
            let mut said = overview(&run, &f, &log);
            if !of_plan.is_empty() {
                said.push(t("oldrun.plan_fields.facts", &[]));
                said.extend(of_plan.iter().map(plan_fields::Sum::line));
            }
            said.extend(outside_git::gone_line(&f));
            said.push(where_to_look);
            said.join("\n")
        });
        return Ok(());
    }
    let mut some = asked.of(&f);
    on_main::fill(&mut some.units.landed, &p.repos);
    let missing = asked.missing(&some);
    let no_kind = narrow::no_kind(&f, &asked);
    out(
        args,
        &narrow::to_json(&some, &asked, &missing, &no_kind),
        || {
            let mut said = narrowed(&some);
            said.extend(idea::lost(&some, &log));
            said.extend(not_found(&run, &f, &asked, &missing, narrow::empty(&some)));
            if !no_kind.is_empty() {
                let ids = no_kind.join(", ");
                said.push(t("oldrun.facts.kind_unknown", &[("ids", &ids)]));
            }
            said.extend(unread(&f));
            said.join("\n")
        },
    );
    Ok(())
}

/// The sums, and what a person has to know before they read on.
fn overview(run: &str, f: &facts::Facts, log: &Path) -> Vec<String> {
    let mut said = vec![t(
        "oldrun.facts.said",
        &[
            ("run", run),
            ("approved", &f.approved.len().to_string()),
            ("answers", &f.answers.len().to_string()),
            ("findings", &f.findings.len().to_string()),
            ("unrecorded", &f.unrecorded.len().to_string()),
        ],
    )];
    let landed = |on: &str| -> String {
        let units = f.units.landed.iter().filter(|u| u.on_main == on);
        units
            .map(|u| u.unit.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (off, unknown) = (landed("no"), landed("unknown"));
    if !off.is_empty() {
        said.push(t("oldrun.facts.off_main", &[("units", &off)]));
    }
    if !unknown.is_empty() {
        said.push(t("oldrun.facts.main_unknown", &[("units", &unknown)]));
    }
    for h in f.checkpoints.human_steps.iter().filter(|h| h.waits()) {
        said.push(if h.step.is_empty() {
            t(
                "oldrun.facts.human_stop",
                &[("checkpoint", &h.checkpoint), ("why", &h.why)],
            )
        } else {
            t(
                "oldrun.facts.human_step",
                &[("checkpoint", &h.checkpoint), ("step", &h.step)],
            )
        });
    }
    said.extend(idea::lost(f, log));
    said.extend(unread(f));
    said.extend(f.by_hand.iter().map(check::by_hand_line));
    let questions = facts::questions_without_record(f);
    if !questions.is_empty() {
        let questions = questions.join(", ");
        said.push(t("oldrun.no_record", &[("questions", &questions)]));
    }
    said
}

/// What of the old run cannot be read. It is said with every reading, because a newer text may be in it.
fn unread(f: &facts::Facts) -> Vec<String> {
    let mut said = Vec::new();
    let lines = f.unread.iter().filter(|x| x.what == "line").count();
    if lines > 0 {
        said.push(t("oldrun.facts.unreadable", &[("n", &lines.to_string())]));
    }
    said.extend(f.unread.iter().map(check::unread_line));
    said
}

/// Each list that holds something, under its heading.
fn narrowed(f: &facts::Facts) -> Vec<String> {
    let mut said = Vec::new();
    for (name, entries) in narrow::lists(f) {
        said.push(heading(name));
        said.extend(entries.iter().flat_map(narrow::entry_lines));
    }
    said
}

fn heading(list: &str) -> String {
    match list {
        "approved" => t("oldrun.facts.list.approved", &[]),
        "changed_by_judge" => t("oldrun.facts.list.changed_by_judge", &[]),
        "dropped" => t("oldrun.facts.list.dropped", &[]),
        "texts" => t("oldrun.facts.list.texts", &[]),
        "gates" => t("oldrun.facts.list.gates", &[]),
        "amendments" => t("oldrun.facts.list.amendments", &[]),
        "decisions" => t("oldrun.facts.list.decisions", &[]),
        "answers" => t("oldrun.facts.list.answers", &[]),
        "rules" => t("oldrun.facts.list.rules", &[]),
        "by_hand" => t("oldrun.facts.list.by_hand", &[]),
        "findings" => t("oldrun.facts.list.findings", &[]),
        "units" => t("oldrun.facts.list.units", &[]),
        "checkpoints" => t("oldrun.facts.list.checkpoints", &[]),
        _ => t("oldrun.facts.list.judged", &[]),
    }
}

/// The ids and the kind the run has nothing of.
fn not_found(
    run: &str,
    f: &facts::Facts,
    asked: &narrow::Asked,
    missing: &[String],
    empty: bool,
) -> Vec<String> {
    let of_kind = |id: &String| match &asked.kind {
        Some(kind) => t(
            "oldrun.facts.no_id_of_kind",
            &[("run", run), ("id", id), ("kind", kind)],
        ),
        None => t("oldrun.facts.no_id", &[("run", run), ("id", id)]),
    };
    let mut said: Vec<String> = missing.iter().map(of_kind).collect();
    if let Some(kind) = asked
        .kind
        .as_ref()
        .filter(|_| asked.ids.is_empty() && empty)
    {
        let kinds = narrow::kinds(f).join(", ");
        said.push(t(
            "oldrun.facts.no_kind",
            &[("run", run), ("kind", kind), ("kinds", &kinds)],
        ));
    }
    said
}
