//! `bf brief`: the brief a worker is given.

use super::*;
use crate::strings;

pub mod head;

/// The engine writes a unit's brief itself at the state change that needs it. When it cannot, the
/// command still succeeds, an older brief of that role is removed, and the answer says so.
pub(crate) fn write_brief(p: &Project, unit: &str, role: &str) -> Option<String> {
    match brief(p, unit, role) {
        Ok(_) => None,
        Err(_) => {
            let _ = std::fs::remove_file(p.briefs_dir().join(format!("{unit}-{role}.md")));
            let note = strings::t(
                "sweep_core.run_brief.write_brief.2",
                &[("role", role), ("unit", unit)],
            );
            eprintln!(
                "{}",
                strings::t(
                    "sweep_core.run_brief.write_brief.1",
                    &[("note", &note.to_string())]
                )
            );
            Some(note)
        }
    }
}

/// The brief again when the cut of an earlier report left it unwritten; nothing when it stands.
pub(crate) fn write_brief_if_missing(p: &Project, unit: &str, role: &str) -> Option<String> {
    let st = events::replay(p).ok()?;
    if written(p, &st, unit, role) && p.briefs_dir().join(format!("{unit}-{role}.md")).exists() {
        return None;
    }
    write_brief(p, unit, role)
}

/// `bf brief <K> --role <role> --check <X>` is an audit of the checkpoint; without `--check` nothing changes.
pub fn brief_checked(p: &Project, unit: &str, role: &str, check: Option<&str>) -> R<PathBuf> {
    match check {
        Some(c) if unit.starts_with("K-") => {
            let path = crate::ckaudit::brief(p, unit, role, c)?;
            stamp_place(p, &path)?;
            head::stamp(p, &format!("{unit}:audit:{c}"))?;
            Ok(path)
        }
        _ => brief(p, unit, role),
    }
}

/// Write the brief, then record the event that says the engine wrote it (R-50): a reviewer's report is
/// judged against that event, so a file put at the brief's path by another hand never counts.
pub fn brief(p: &Project, unit: &str, role: &str) -> R<PathBuf> {
    // A look at the files in force comes before a brief is written (H-11, T-15).
    crate::spacefiles::look_quiet(p);
    let path = brief_file(p, unit, role)?;
    stamp_place(p, &path)?;
    head::stamp(p, &format!("{unit}:{role}"))?;
    let piece = events::replay(p)
        .map(|st| piece_of(p, &st, unit))
        .unwrap_or_default();
    // The size and the layers of the rule section the brief carries (R-22, T-11).
    let facts = crate::spacefiles::layers::brief_facts_of(p, unit, role);
    let mut data = json!({"subject": unit, "role": role, "piece": piece, "brief": format!("{unit}-{role}.md")});
    if let (Some(d), Some(f)) = (data.as_object_mut(), facts.as_object()) {
        d.extend(f.clone());
    }
    events::append(p, "brief.written", data)?;
    Ok(path)
}

/// Every brief names its space and its intent right after its title (it lies in its intent's own
/// folder). Written once: a brief that already names them is left as it is.
pub(crate) fn stamp_place(p: &Project, path: &Path) -> R<()> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(());
    };
    let line = crate::strings::t(
        "briefs_roles.place",
        &[("space", p.space()), ("intent", p.intent())],
    );
    let Some((first, rest)) = text.split_once('\n') else {
        return Ok(());
    };
    if rest.trim_start().starts_with(&line) {
        return Ok(());
    }
    util::atomic_write(path, format!("{first}\n\n{line}\n{rest}").as_bytes())?;
    Ok(())
}

/// Whether a path pattern of a check's `needs` and a file or pattern of the content under review
/// name some of the same files.
fn touches(need: &str, entry: &str) -> bool {
    util::path_matches(need, entry) || util::path_matches(entry, need)
}

/// The checks of the checkpoints after `checkpoint` whose `needs` name a path pattern that touches
/// one of `content` (files or patterns), with the content entries each touches (R-61, D-60). A check
/// with no path pattern in `needs` is listed by no brief. An entry of `needs` that is a check ID
/// (`X-n`) orders checks (D-59) and is no path.
pub(crate) fn later_checks(
    pl: &plan::Plan,
    checkpoint: &str,
    content: &[String],
) -> Vec<(String, String, String, Vec<String>)> {
    let mine = pl
        .checkpoints
        .iter()
        .position(|k| s(k, "id") == checkpoint)
        .map(|i| i + 1)
        .unwrap_or(pl.checkpoints.len());
    let mut out = Vec::new();
    for k in pl.checkpoints.iter().skip(mine) {
        let kid = s(k, "id");
        let mut ids = str_list(k, "checks");
        for u in pl.units.iter().filter(|u| s(u, "checkpoint") == kid) {
            for c in pl.unit_checks(s(u, "id")) {
                ids.push(s(c, "id").to_string());
            }
        }
        for c in pl
            .checks
            .iter()
            .filter(|c| ids.iter().any(|i| i == s(c, "id")))
        {
            let needs: Vec<String> = crate::checks::path_needs(c);
            let hit: Vec<String> = content
                .iter()
                .filter(|e| needs.iter().any(|n| touches(n, e)))
                .cloned()
                .collect();
            if hit.is_empty() {
                continue;
            }
            let cmd = match c.get("command") {
                Some(Value::String(x)) => x.clone(),
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => String::new(),
            };
            let row = (s(c, "id").to_string(), kid.to_string(), cmd, hit);
            if !out
                .iter()
                .any(|r: &(String, String, String, Vec<String>)| r.0 == row.0)
            {
                out.push(row);
            }
        }
    }
    out
}

/// The section of a review's or a fix's brief that lists those later checks; empty when none touches
/// the content (R-61).
pub(crate) fn later_checks_md(pl: &plan::Plan, checkpoint: &str, content: &[String]) -> String {
    let rows = later_checks(pl, checkpoint, content);
    if rows.is_empty() {
        return String::new();
    }
    let mut md = format!(
        "## {}\n\n{}\n\n",
        crate::strings::t("briefs_roles.later.title", &[]),
        crate::strings::t("briefs_roles.later.intro", &[])
    );
    for (id, k, cmd, files) in rows {
        md.push_str(&format!(
            "{}\n",
            crate::strings::t(
                "briefs_roles.later.item",
                &[
                    ("check", &id),
                    ("checkpoint", &k),
                    ("command", &cmd),
                    ("files", &files.join(", ")),
                ]
            )
        ));
    }
    md.push('\n');
    md
}

/// The findings already filed for the units named, one section, for a reviewer's brief (R-40).
pub(crate) fn findings_filed_md(p: &Project, units: &[String]) -> R<String> {
    let all = p.list_records(schema::kind_by_name("finding"))?;
    let mine: Vec<&Value> = all
        .iter()
        .filter(|f| units.iter().any(|u| u == s(f, "unit")))
        .collect();
    if mine.is_empty() {
        return Ok(String::new());
    }
    let mut md = format!(
        "## {}\n\n",
        crate::strings::t("briefs_roles.findings.title", &[])
    );
    for f in mine {
        md.push_str(&format!(
            "{}\n",
            crate::strings::t_raw(
                "briefs_roles.findings.item",
                &[
                    ("id", s(f, "id")),
                    ("severity", s(f, "severity")),
                    ("title", s(f, "title")),
                    ("where", s(f, "where")),
                    ("action", s(f, "action")),
                    ("outcome", s(f, "outcome")),
                ]
            )
        ));
        // What the human gave with an accept, beside the outcome (R-109).
        md.push_str(&crate::unitaccept::why::block_of_record(f));
    }
    md.push('\n');
    Ok(md)
}

/// The piece of work a brief belongs to: a unit's review round, or the sync or fix a checkpoint's brief
/// is for, or the open round of a checkpoint's plain review. Empty for a checkpoint with none of these.
pub(crate) fn piece_of(p: &Project, st: &State, unit: &str) -> String {
    if unit.starts_with("K-") {
        if let Some(o) = st.sync_open.as_ref().filter(|o| o.checkpoint == unit) {
            return format!("sync-{}-{}", o.open_seq, o.rounds);
        }
        if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == unit) {
            return format!("fix-{}-{}", f.open_seq, f.rounds);
        }
        return crate::ckreview::rounds(p, unit)
            .ok()
            .and_then(|rs| {
                crate::ckreview::open_round(&rs, "").map(|r| format!("review-{}", r.round))
            })
            .unwrap_or_default();
    }
    format!(
        "round-{}",
        st.units.get(unit).map(|u| u.rounds).unwrap_or(0)
    )
}

/// Whether the engine wrote the reviewer's brief for the piece of work now open.
pub(crate) fn written(p: &Project, st: &State, unit: &str, role: &str) -> bool {
    let piece = piece_of(p, st, unit);
    if unit.starts_with("K-") && piece.is_empty() {
        return false;
    }
    let Ok(log) = events::load_log(p) else {
        return false;
    };
    log.events
        .iter()
        .rev()
        .find(|e| e["kind"] == "brief.written" && e["subject"] == unit && e["role"] == role)
        .map(|e| s(e, "piece") == piece)
        .unwrap_or(false)
}

/// The refusal of a reviewer's report while the engine has not written that reviewer's brief.
pub(crate) fn brief_missing(unit: &str, result: &str) -> crate::refusal::Fail {
    crate::refusal::from_key(
        "cli.report.brief_missing",
        &[("unit", unit), ("result", result)],
    )
}

fn brief_file(p: &Project, unit: &str, role: &str) -> R<PathBuf> {
    if unit.starts_with("K-") {
        return brief_checkpoint(p, unit, role);
    }
    if crate::roles::is_new_role(role) {
        return crate::roles::brief(p, unit, role);
    }
    if !["builder", "reviewer", "verifier"].contains(&role) {
        return Err(refuse(
            strings::t("sweep_core.run_brief.brief_file.1", &[("role", role)]),
            strings::t("sweep_core.run_brief.brief_file.2", &[]),
            &[&strings::t("sweep_core.run_brief.brief_file.3", &[])],
            strings::t("sweep_core.run_brief.brief_file.4", &[]),
        ));
    }
    let pl = plan::load(p)?;
    let Some(u) = pl.unit(unit) else {
        return Err(refuse(
            strings::t("sweep_core.run_brief.brief_file.5", &[("unit", unit)]),
            strings::t("sweep_core.run_brief.brief_file.6", &[]),
            &[&strings::t("sweep_core.run_brief.brief_file.7", &[])],
            strings::t("sweep_core.run_brief.brief_file.8", &[]),
        ));
    };
    let st = events::replay(p)?;
    // A unit sent back to work whose folder is gone (it landed and was cleaned up) has its copy again.
    if matches!(role, "builder" | "reviewer")
        && matches!(
            st.unit_state(unit),
            "running" | "fixing" | "review" | "reviewed"
        )
        && !p.work_dir().join(unit).join(".git").exists()
    {
        cleanup::ensure_unit_copy(p, unit)?;
    }
    if role == "reviewer" && crate::scope::open_request(&st, unit).is_some() {
        return crate::scope::brief_review(p, unit);
    }
    let mut md = String::new();
    md.push_str(&strings::t(
        "sweep_core.run_brief.brief_file.30",
        &[("unit", unit), ("role", role)],
    ));
    if let Some(r) = crate::scope::reconsider::open_retry(&st, unit).filter(|_| role == "builder") {
        md.push_str(&retry_md(p, unit, &r));
    } else if role == "builder" && crate::scope::reconsider::request_from(&st, unit) {
        // The note of the blocked report itself, not the last note of any kind.
        let note = events::load_log(p)
            .ok()
            .and_then(|l| {
                l.events
                    .iter()
                    .rev()
                    .find(|e| e["kind"] == "unit.report" && e["unit"] == unit)
                    .map(|e| s(e, "note").trim().to_string())
            })
            .unwrap_or_default();
        let said = if note.is_empty() {
            String::new()
        } else {
            strings::t_raw(
                "sweep_core.run_brief.brief_file.9",
                &[("note", &note.to_string())],
            )
        };
        let list = crate::strings::t("run.brief.rule.list_recommended", &[]);
        md.push_str(&strings::t_raw(
            "sweep_core.run_brief.brief_file.10",
            &[
                ("said", &said.to_string()),
                ("list", &list.to_string()),
                ("unit", unit),
            ],
        ));
    }
    md.push_str(&strings::t(
        "sweep_core.run_brief.brief_file.31",
        &[("v1", s(u, "title"))],
    ));
    if !s(u, "text").is_empty() {
        md.push_str(&format!("{}\n\n", s(u, "text")));
    }
    md.push_str(&strings::t("sweep_core.run_brief.brief_file.11", &[]));
    for id in str_list(u, "delivers") {
        if let Some(r) = p.get_record(&id)? {
            md.push_str(&format!("### {} {}\n\n", id, s(&r, "title")));
            if !s(&r, "text").is_empty() {
                md.push_str(&format!("{}\n\n", s(&r, "text")));
            }
            for a in str_list(&r, "acceptance") {
                md.push_str(&strings::t(
                    "sweep_core.run_brief.brief_file.12",
                    &[("a", &a.to_string())],
                ));
            }
            md.push('\n');
        }
    }
    let received: Vec<&Value> = pl.handoffs.iter().filter(|h| s(h, "to") == unit).collect();
    if !received.is_empty() {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.13", &[]));
        for h in received {
            // A handoff changed by an amendment the human has not approved is a draft: it has no force.
            if let Some(a) = crate::gates::unapproved_change(&st, h) {
                md.push_str(&strings::t_raw(
                    "run_brief.handoff_draft",
                    &[("line", &crate::gates::draft_line(&st, s(h, "id"), &a))],
                ));
                continue;
            }
            md.push_str(&strings::t_raw(
                "sweep_core.run_brief.brief_file.32",
                &[
                    ("v1", s(h, "id")),
                    ("v2", s(h, "thing")),
                    ("v3", s(h, "from")),
                    ("v4", s(h, "contract")),
                ],
            ));
        }
        md.push('\n');
    }
    let given: Vec<&Value> = pl
        .handoffs
        .iter()
        .filter(|h| s(h, "from") == unit)
        .collect();
    if !given.is_empty() {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.14", &[]));
        for h in given {
            // A handoff changed by an amendment the human has not approved is a draft: it has no force.
            if let Some(a) = crate::gates::unapproved_change(&st, h) {
                md.push_str(&strings::t_raw(
                    "run_brief.handoff_draft",
                    &[("line", &crate::gates::draft_line(&st, s(h, "id"), &a))],
                ));
                continue;
            }
            md.push_str(&strings::t_raw(
                "sweep_core.run_brief.brief_file.33",
                &[
                    ("v1", s(h, "id")),
                    ("v2", s(h, "thing")),
                    ("v3", s(h, "to")),
                    ("v4", s(h, "contract")),
                ],
            ));
        }
        md.push('\n');
    }
    md.push_str(&strings::t("sweep_core.brief.checks_head", &[]));
    for c in pl.unit_checks(unit) {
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
            "sweep_core.run_brief.brief_file.15",
            &[
                ("v1", s(c, "id")),
                ("v2", s(c, "title")),
                ("cmd", &cmd.to_string()),
                ("v4", s(c, "id")),
                ("unit", unit),
                ("cmd_2", &cmd.to_string()),
            ],
        ));
    }
    // The checks every unit must pass: the engine attaches them, and the unit cannot land without them.
    let (attached, _, _) = crate::checks::attached_for_unit(p, &pl, &st, unit);
    for (a, line) in attached
        .iter()
        .zip(crate::checks::attached_lines(p, &pl, &st, unit))
    {
        md.push_str(&strings::t(
            "sweep_core.run_brief.brief_file.16",
            &[
                ("line", &line.to_string()),
                ("id", &a.id().to_string()),
                ("unit", unit),
                ("command_line", &a.command_line().to_string()),
            ],
        ));
    }
    md.push('\n');
    if role != "verifier" {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.17", &[]));
        if let Some(sec) = outside_md(p, &st, u, unit, role) {
            md.push_str(&sec);
        }
        md.push_str(&strings::t(
            "sweep_core.run_brief.brief_file.18",
            &[("v1", &p.work_dir().join(unit).display().to_string())],
        ));
        if p.workspace {
            if let Ok(r) = p.repo_of_unit(u) {
                md.push_str(&strings::t(
                    "sweep_core.run_brief.brief_file.19",
                    &[
                        ("name", &r.name.to_string()),
                        ("display", &r.path.display().to_string()),
                    ],
                ));
            }
        }
        md.push_str(&format!(
            "{}:\n",
            crate::strings::t("run.brief.files_heading", &[])
        ));
        for f in crate::scope::unit_files(&st, u) {
            md.push_str(&format!("- `{f}`\n"));
        }
        md.push('\n');
        if role == "builder" {
            md.push_str(&format!(
                "{}\n\n",
                crate::strings::t("briefs_roles.owns.hint", &[("unit", unit)])
            ));
        }
        md.push_str(&crate::scope::undo_md(&st, unit));
        if role == "reviewer" {
            md.push_str(&crate::scope::grants_md_unit(&st, unit));
        }
    } else {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.20", &[]));
    }
    if let Some(a) = st
        .units
        .get(unit)
        .map(|x| x.reopened_by.clone())
        .filter(|a| !a.is_empty())
    {
        md.push_str(&strings::t(
            "sweep_core.run_brief.brief_file.21",
            &[("a", &a.to_string())],
        ));
    }
    let qs = p.list_records(schema::kind_by_name("question"))?;
    let asked: Vec<&Value> = qs.iter().filter(|q| s(q, "unit") == unit).collect();
    if !asked.is_empty() {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.22", &[]));
        for q in asked {
            match q.get("answer") {
                Some(_) => md.push_str(&strings::t_raw(
                    "sweep_core.run_brief.brief_file.34",
                    &[
                        ("v1", s(q, "id")),
                        ("v2", s(q, "title")),
                        ("v3", &crate::store::answer_text(q).to_string()),
                    ],
                )),
                None => md.push_str(&strings::t(
                    "sweep_core.run_brief.brief_file.23",
                    &[("v1", s(q, "id")), ("v2", s(q, "title"))],
                )),
            }
        }
        md.push('\n');
    }
    let fs_all = p.list_records(schema::kind_by_name("finding"))?;
    let mine: Vec<&Value> = fs_all.iter().filter(|f| s(f, "unit") == unit).collect();
    if !mine.is_empty() {
        md.push_str(&strings::t("sweep_core.brief.findings_head", &[]));
        for f in mine {
            md.push_str(&strings::t_raw(
                "sweep_core.run_brief.brief_file.35",
                &[
                    ("v1", s(f, "id")),
                    ("v2", s(f, "severity")),
                    ("v3", s(f, "title")),
                    ("v4", s(f, "where")),
                    ("v5", s(f, "action")),
                    ("v6", s(f, "outcome")),
                ],
            ));
            md.push_str(&crate::unitaccept::why::block_of_record(f));
        }
        md.push('\n');
    }
    if role == "reviewer" {
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.24", &[]));
        for r in evidence::load_receipts(p)? {
            if pl.unit_checks(unit).iter().any(|c| s(c, "id") == r.check())
                || (r.check().starts_with(crate::checks::ATTACHED_PREFIX)
                    && s(&r.v, "unit") == unit)
            {
                md.push_str(&strings::t(
                    "sweep_core.run_brief.brief_file.36",
                    &[
                        ("id", r.id()),
                        ("check", r.check()),
                        ("seal_ok", &r.seal_ok.to_string()),
                        ("v4", &r.v["exit"].to_string()),
                        ("content", r.content()),
                    ],
                ));
            }
        }
        md.push('\n');
    }
    if role == "reviewer" {
        md.push_str(&builder_claim_md(p, unit));
    }
    if role == "reviewer" {
        let wc = p.work_dir().join(unit);
        let prior: Vec<Value> = st
            .units
            .get(unit)
            .map(|x| {
                // The round an accept adds is not a review round the reviewer filed.
                x.review_rounds
                    .iter()
                    .filter(|r| r["accepted"] != true)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        md.push_str(&strings::t(
            "sweep_core.run_brief.brief_file.25",
            &[("v1", &(prior.len() + 1).to_string())],
        ));
        let taken = unit_sync::taken_in(p, unit);
        if !taken.is_empty() {
            md.push_str(&format!(
                "### {}\n\n{}\n\n",
                crate::strings::t("unit_sync.review.taken.title", &[]),
                crate::strings::t("unit_sync.review.taken.body", &[])
            ));
            for f in &taken {
                md.push_str(&format!(
                    "{}\n",
                    crate::strings::t("autosync.brief.file", &[("path", f)])
                ));
            }
            md.push('\n');
        }
        let capped = |d: &str| -> String {
            let lines: Vec<&str> = d.lines().collect();
            if lines.len() > 400 {
                format!(
                    "{}\n{}",
                    lines[..400].join("\n"),
                    crate::strings::t(
                        "land_conflict.review.more",
                        &[("count", &(lines.len() - 400).to_string())]
                    )
                )
            } else {
                d.to_string()
            }
        };
        let resolution = |files: &[String], d: &str| -> String {
            format!(
                "### {}\n\n{}\n\n```diff\n{}\n```\n\n",
                crate::strings::t("land_conflict.review.title", &[]),
                crate::strings::t(
                    "land_conflict.review.intro",
                    &[("files", &files.join(", "))]
                ),
                capped(d)
            )
        };
        match prior.last() {
            None => {
                md.push_str(&format!(
                    "{}\n\n",
                    crate::strings::t("unit_sync.review.first", &[])
                ));
                if !taken.is_empty() {
                    if let Some((files, d)) = unit_sync::resolution_diff(p, unit) {
                        md.push_str(&resolution(&files, &d));
                    }
                }
            }
            Some(l) => {
                md.push_str(&strings::t("sweep_core.run_brief.brief_file.26", &[]));
                let head = l["head"].as_str().unwrap_or("");
                let round = l["round"].to_string();
                let res = unit_sync::resolution_diff(p, unit);
                if !taken.is_empty() {
                    if let Some((files, d)) = &res {
                        md.push_str(&resolution(files, d));
                    }
                    if !head.is_empty() {
                        let own = unit_sync::own_files(p, unit);
                        let d = if own.is_empty() {
                            String::new()
                        } else {
                            let mut args = vec!["diff", head, "--"];
                            args.extend(own.iter().map(|f| f.as_str()));
                            gitx::must(&wc, &args).unwrap_or_default()
                        };
                        md.push_str(&format!(
                            "### {}\n\n```diff\n{}\n```\n\n",
                            crate::strings::t("unit_sync.review.since_own", &[("round", &round)]),
                            capped(&d)
                        ));
                    }
                } else if let Some((files, d)) = &res {
                    md.push_str(&resolution(files, d));
                } else if !head.is_empty() {
                    let d = gitx::must(&wc, &["diff", head]).unwrap_or_default();
                    md.push_str(&format!(
                        "### {}\n\n```diff\n{}\n```\n\n",
                        crate::strings::t("unit_sync.review.since", &[("round", &round)]),
                        capped(&d)
                    ));
                }
            }
        }
        md.push_str(&strings::t("sweep_core.run_brief.brief_file.27", &[]));
    }
    if role == "reviewer" {
        let content = unit_content(p, &st, u, unit);
        md.push_str(&later_checks_md(&pl, s(u, "checkpoint"), &content));
    }
    if role == "builder" {
        md.push_str(&unblock::brief_md(p, &st, unit));
        md.push_str(&unit_sync::brief_md(p, unit));
        md.push_str(&crate::sandbox::compile_cache::lines::builder_block(
            p, unit,
        ));
    }
    // The places where a space's layers, the code knowledge and the learning loop reach a brief; each
    // adds nothing until its unit lands (H-12, H-17, H-26).
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    md.push_str(&crate::knowledge::brief_section(p, role));
    md.push_str(&crate::knowledge::writer_brief(p, role));
    md.push_str(&crate::rules::proposer_brief(p, role));
    md.push_str(&strings::t("sweep_core.brief.limits_head", &[]));
    md.push_str(&strings::t(
        "sweep_core.run_brief.brief_file.28",
        &[
            ("max_rounds", &p.policy.limits.max_rounds.to_string()),
            (
                "v2",
                &st.units
                    .get(unit)
                    .map(|x| x.rounds)
                    .unwrap_or(0)
                    .to_string(),
            ),
            ("idle_minutes", &p.policy.limits.idle_minutes.to_string()),
        ],
    ));
    let rule_list = crate::strings::t("run.brief.rule.list_recommended", &[]);
    md.push_str(&strings::t(
        "sweep_core.run_brief.brief_file.29",
        &[
            ("v1", &p.work_dir().join(unit).display().to_string()),
            ("rule_list", &rule_list),
            ("unit", unit),
        ],
    ));
    md.push_str(&format!(
        "- {}\n",
        crate::strings::t("cli.evidence.brief.rule.checks_engine", &[])
    ));
    if role == "reviewer" {
        md.push_str(&format!(
            "- {}\n",
            crate::strings::t("cli.evidence.brief.rule.reviewer_receipts", &[])
        ));
    }
    let path = p.briefs_dir().join(format!("{unit}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// The section of a builder's brief for an open retry: each file to correct with the reviewer's
/// words, its round and the rounds left, the needed files to ask for again and the command.
fn retry_md(p: &Project, unit: &str, r: &Value) -> String {
    use crate::strings::t;
    let lim = crate::scope::retry::limit(p);
    let mut md = format!(
        "## {}\n\n{}\n\n",
        t("scope.retry.brief.title", &[]),
        t("scope.retry.brief.intro", &[])
    );
    let mut needed = String::new();
    for f in r["files"].as_array().into_iter().flatten() {
        let path = s(f, "path");
        if s(f, "verdict") == "needed" {
            needed.push_str(&format!(
                "{}\n",
                t("scope.retry.brief.needed_file", &[("path", path)])
            ));
            continue;
        }
        let round = f["round"].as_u64().unwrap_or(1) as u32;
        md.push_str(&format!(
            "{}\n",
            t(
                "scope.retry.brief.file",
                &[
                    ("path", path),
                    (
                        "why",
                        &s(f, "why").split_whitespace().collect::<Vec<_>>().join(" ")
                    ),
                    (
                        "must",
                        &s(f, "must")
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                    ("round", &round.to_string()),
                    ("limit", &lim.to_string()),
                    ("left", &lim.saturating_sub(round).to_string()),
                ]
            )
        ));
    }
    md.push('\n');
    if !needed.is_empty() {
        md.push_str(&format!(
            "{}\n\n{needed}\n",
            t("scope.retry.brief.needed_title", &[])
        ));
    }
    md.push_str(&format!(
        "{}\n\n{}\n\n",
        t("scope.retry.brief.command", &[("unit", unit)]),
        t("scope.retry.brief.plain", &[])
    ));
    md
}

/// The content of a unit under review: the entries of its file list and the files its working copy
/// changed since the base.
fn unit_content(p: &Project, st: &events::State, u: &Value, unit: &str) -> Vec<String> {
    let mut v = crate::scope::unit_files(st, u);
    let wc = p.work_dir().join(unit);
    if wc.exists() {
        let ck = p.checkpoint_branch(s(u, "checkpoint"));
        let base = gitx::must(&wc, &["merge-base", &ck, "HEAD"])
            .ok()
            .map(|b| b.trim().to_string())
            .filter(|b| !b.is_empty())
            .or_else(|| {
                st.units
                    .get(unit)
                    .map(|x| x.base_commit.clone())
                    .filter(|b| !b.is_empty())
            });
        if let Some(base) = base {
            for o in crate::outside::changed(&wc, &base, "", &[]) {
                if !v.contains(&o.path) {
                    v.push(o.path);
                }
            }
        }
    }
    v
}

/// The files changed outside the unit's list, for the reviewer's and the builder's brief.
fn outside_md(
    p: &Project,
    st: &events::State,
    u: &Value,
    unit: &str,
    role: &str,
) -> Option<String> {
    if !["builder", "reviewer"].contains(&role) {
        return None;
    }
    let wc = p.work_dir().join(unit);
    if !wc.exists() {
        return None;
    }
    let ck = p.checkpoint_branch(s(u, "checkpoint"));
    let base = gitx::must(&wc, &["merge-base", &ck, "HEAD"])
        .ok()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .or_else(|| {
            st.units
                .get(unit)
                .map(|x| x.base_commit.clone())
                .filter(|b| !b.is_empty())
        })?;
    let items = crate::outside::changed(&wc, &base, "", &crate::scope::unit_files(st, u));
    Some(crate::outside::section(&items, role))
}

/// The builder's latest report of the unit, as a claim to check.
fn builder_claim_md(p: &Project, unit: &str) -> String {
    let Ok(l) = events::load_log(p) else {
        return String::new();
    };
    l.events
        .iter()
        .rev()
        .find(|e| e["kind"] == "unit.report" && e["unit"] == unit && e["role"] == "builder")
        .map(|e| crate::outside::claim(s(e, "result"), s(e, "note")))
        .unwrap_or_default()
}
