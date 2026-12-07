//! The reports of the new roles, their tokens and the brief of a checkpoint's verifier.

use super::*;
use crate::strings;

/// One of the five new roles reports with its own token; the unit's state does not move. The design
/// stage (`design`) and an amendment (`A-n`, its designer) need no run and no plan; a unit or a checkpoint needs a run. A role reports only
/// on a subject at its stage.
pub(crate) fn role_report(
    p: &Project,
    subject: &str,
    result: &str,
    r: &str,
    note: &str,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    let st = events::require_chain(p)?;
    let outside_run = subject == crate::roles::DESIGN || crate::roles::is_amendment(subject);
    if !outside_run {
        need_run(&st)?;
    }
    if !["built", "blocked"].contains(&result) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_roles.role_report.1",
                &[("result", result), ("r", r)],
            ),
            strings::t("sweep_core.run_roles.role_report.2", &[]),
            &[&strings::t("sweep_core.run_roles.role_report.3", &[])],
            strings::t("sweep_core.run_roles.role_report.4", &[]),
        ));
    }
    crate::roles::check_subject(p, subject, r)?;
    // The fix designer of a checkpoint reports its design with the word (R-64): a report with no word is
    // refused, and the report with one goes through `ckfix::design::report`.
    if r == crate::ckfix::design::ROLE && subject.starts_with("K-") {
        return Err(crate::refusal::from_key(
            "fix_design.no_flag",
            &[("k", subject)],
        ));
    }
    if p.policy.roles.tokens {
        let key = check_token(p, subject, r, token)?;
        spend_token(p, &key)?;
    }
    let mut ev = json!({"unit": subject, "result": result, "role": r, "note": note, "cost": if cost < 0.0 { Value::Null } else { json!(cost) }});
    // The security expert's design report binds to the threat records it read.
    if r == "security-expert" && subject == crate::roles::DESIGN {
        ev["threats_hash"] = json!(crate::enforce::threats_hash(p)?);
    }
    events::append(p, "unit.role-report", ev)?;
    // The audit a reviewer asked for ends with the auditor's report, built or blocked (D-117).
    if r == expert::ROLE && st.unit_state(subject) == "review" {
        expert::close(p, subject, (result == "blocked").then_some(note))?;
    }
    let state = if outside_run {
        String::new()
    } else {
        st.unit_state(subject).to_string()
    };
    Ok(json!({"unit": subject, "result": result, "state": state, "role": r}))
}

/// `bf report <A-n> --stage <stage> --role <role> --result built|blocked --token T`: the report of a
/// stage agent of a split amendment. Its token is `<A-n>:<role>:<stage>`; it works outside a run.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stage_report(
    p: &Project,
    subject: &str,
    stage: &str,
    result: &str,
    r: &str,
    note: &str,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    use crate::roles::design::{is_reviewing_role, splits, stage_roles};
    let what = format!("report {subject} at the stage `{stage}` as {r}");
    if !crate::roles::is_amendment(subject) {
        return Err(refuse(
            what,
            "`--stage` is the report of a stage agent, and only an amendment (`A-n`) has stages",
            &["Report on the amendment with `--stage`, or leave `--stage` out for a unit, a checkpoint or the design stage."],
            "The command prints the report.",
        ));
    }
    let _ = events::require_chain(p)?;
    if !["built", "blocked"].contains(&result) {
        return Err(refuse(
            format!("report {result} as {r}"),
            "a stage agent reports `built` (done) or `blocked`",
            &["Use --result built or --result blocked."],
            "The command prints the report.",
        ));
    }
    crate::roles::get(r).ok_or_else(|| crate::roles::unknown(r))?;
    crate::roles::open_non_repair_amendment(p, subject)?;
    if !crate::roles::design::STAGES.contains(&stage) {
        return Err(refuse(
            what,
            format!(
                "a stage is one of {}",
                crate::roles::design::STAGES.join(", ")
            ),
            &["Use `--stage` with the stage you were given."],
            "The command prints the report.",
        ));
    }
    if !stage_roles(stage).contains(&r) {
        return Err(refuse(
            what,
            format!(
                "the stage `{stage}` is worked by {}, not by `{r}`",
                stage_roles(stage).join(" or ")
            ),
            &["Use `--role` with the role of your directive."],
            "The command prints the report.",
        ));
    }
    if !is_reviewing_role(r) && !splits(p, subject)?.contains_key(stage) {
        return Err(refuse(
            what,
            format!("the split of {subject} did not name the stage `{stage}`"),
            &["The general designer splits with `bf review split <A-n> --stage <stage>=<ID,ID> --token <token>`."],
            "The command prints the report.",
        ));
    }
    if p.policy.roles.tokens {
        let key = format!("{subject}:{r}:{stage}");
        if !holds_token(p, &key, token) {
            return Err(refuse(
                what,
                format!("a stage report needs the stage token of {r} for {stage} of {subject}; none, or the wrong one, was given"),
                &["Use the token issued by `bf review token --subject <A-n> --stage <stage> --role <role>`, with `--token`."],
                "The command prints the report.",
            ));
        }
        spend_token(p, &key)?;
    }
    events::append(
        p,
        "unit.role-report",
        json!({"unit": subject, "result": result, "role": r, "stage": stage, "note": note, "cost": cost.max(0.0)}),
    )?;
    Ok(json!({"unit": subject, "result": result, "state": "", "role": r, "stage": stage}))
}

/// A role's token ends with the run it was issued in: starting or stopping a run drops every token
/// of the new roles (a design-stage token is dropped when the first run starts).
pub(crate) fn drop_role_tokens(p: &Project) -> R<()> {
    let _tl = crate::lock::tokens(p)?;
    let mut v = read_tokens(p);
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| {
            !k.split_once(':')
                .map(|(_, r)| crate::roles::is_new_role(r))
                .unwrap_or(false)
        });
    }
    util::atomic_write(&p.tokens_path(), serde_json::to_string(&v)?.as_bytes())?;
    Ok(())
}

pub(crate) fn brief_checkpoint(p: &Project, k: &str, role: &str) -> R<PathBuf> {
    if crate::roles::is_new_role(role) {
        return crate::roles::brief(p, k, role);
    }
    if matches!(role, "builder" | "reviewer") {
        if let Some(so) = events::replay(p)?.sync_open.filter(|o| o.checkpoint == k) {
            return brief_sync(p, &so, role);
        }
        if let Some(f) = events::replay(p)?.ck_fix.filter(|f| f.checkpoint == k) {
            return crate::ckfix::brief(p, &f, role);
        }
    }
    if role == "reviewer" {
        return crate::ckreview::brief(p, k);
    }
    if role != "verifier" {
        return Err(refuse(
            strings::t(
                "sweep_core.run_roles.brief_checkpoint.1",
                &[("k", k), ("role", role)],
            ),
            strings::t("sweep_core.run_roles.brief_checkpoint.2", &[]),
            &[&strings::t("sweep_core.run_roles.brief_checkpoint.3", &[])],
            strings::t("sweep_core.run_roles.brief_checkpoint.4", &[]),
        ));
    }
    if crate::ckreview::round_is_open(p, k) {
        return Err(crate::refusal::refuse_owned(
            crate::strings::t("ck_order.verifier.what", &[("k", k)]),
            crate::strings::t("ck_order.verifier.why", &[("k", k)]),
            vec![crate::strings::t("ck_order.verifier.step", &[("k", k)])],
            crate::strings::t("ck_order.verifier.check", &[("k", k)]),
        ));
    }
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(refuse(
            strings::t("sweep_core.run_roles.brief_checkpoint.5", &[("k", k)]),
            strings::t("sweep_core.run_roles.brief_checkpoint.6", &[]),
            &[&strings::t("sweep_core.run_roles.brief_checkpoint.7", &[])],
            strings::t("sweep_core.run_roles.brief_checkpoint.8", &[]),
        ));
    };
    let mut md = strings::t(
        "sweep_core.run_roles.brief_checkpoint.9",
        &[("k", k), ("v2", s(kr, "title"))],
    );
    md.push_str(&strings::t("sweep_core.run_roles.brief_checkpoint.10", &[]));
    for id in str_list(kr, "proves") {
        if let Some(r) = p.get_record(&id)? {
            md.push_str(&format!("### {} {}\n\n", id, s(&r, "title")));
            if !s(&r, "text").is_empty() {
                md.push_str(&format!("{}\n\n", s(&r, "text")));
            }
            for a in str_list(&r, "acceptance") {
                md.push_str(&strings::t(
                    "sweep_core.run_roles.brief_checkpoint.11",
                    &[("a", &a.to_string())],
                ));
            }
            md.push('\n');
        }
    }
    md.push_str(&strings::t("sweep_core.brief.checks_head", &[]));
    let wc = p.work_dir().join(k);
    for cid in str_list(kr, "checks") {
        if let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) {
            let cmd = match c.get("command") {
                Some(Value::String(x)) => x.clone(),
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => String::new(),
            };
            md.push_str(&strings::t(
                "sweep_core.run_roles.brief_checkpoint.16",
                &[
                    ("cid", &cid.to_string()),
                    ("v2", s(c, "title")),
                    ("v3", &str_list(c, "proves").join(", ").to_string()),
                ],
            ));
            if s(c, "how") == "command" {
                md.push_str(&strings::t(
                    "sweep_core.run_roles.brief_checkpoint.12",
                    &[
                        ("cid", &cid.to_string()),
                        ("cmd", &cmd.to_string()),
                        ("display", &wc.display().to_string()),
                    ],
                ));
            } else {
                md.push_str(&strings::t(
                    "sweep_core.run_roles.brief_checkpoint.13",
                    &[
                        ("v1", s(c, "how")),
                        ("cid", &cid.to_string()),
                        ("display", &wc.display().to_string()),
                    ],
                ));
            }
        }
    }
    if !s(kr, "human_step").is_empty() {
        md.push_str(&strings::t_raw(
            "sweep_core.run_roles.brief_checkpoint.14",
            &[("v1", s(kr, "human_step"))],
        ));
    }
    md.push_str(&strings::t(
        "sweep_core.run_roles.brief_checkpoint.15",
        &[("display", &wc.display().to_string())],
    ));
    md.push_str(&crate::spacefiles::brief_sections(p, "verifier"));
    let path = p.briefs_dir().join(format!("{k}-verifier.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}
