//! `bf record put|get|list`.

use super::{kind_arg, out, project, read_data_in, real_zone, Args};
use crate::refusal::{err, R};
use crate::statecache::Cx;
use crate::store::{s, str_list, Project};
use crate::{events, gates, run, schema, util};
use serde_json::{json, Value};
use std::fs;

mod batch;

/// The entry of `bf record`: until the dispatch of `cli.rs` builds the one context and hands it down
/// (C-66), it builds the command's own here, named in the pending list of U-215.
pub(crate) fn cmd_record(args: &Args) -> R<()> {
    let p = project(args)?;
    let mut cx = Cx::new(&p);
    record_with(args, &p, &mut cx)
}

fn record_with(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    match args.pos_at(1, &super::what("record_sub"))? {
        "put" => cmd_record_put(args, p, cx)?,
        "apply" => cmd_record_apply(args, p, cx)?,
        "remove" => cmd_record_remove(args, p, cx)?,
        "get" => {
            let id = args.pos_at(2, &super::what("record_id"))?;
            let rec = p.require_record(id)?;
            if args.has("json") {
                // `bf record put` accepts and ignores the two fields, so a record read here goes back.
                println!("{}", super::data_pretty(args, &rec));
            } else {
                super::print_context_line(args);
                print!("{}", toml::to_string_pretty(&rec)?);
            }
        }
        "list" => {
            let kind = match args.flag("kind") {
                Some(k) => Some(kind_arg(k)?),
                None => None,
            };
            let recs = cx.records(kind)?;
            out(args, &json!(recs), || {
                recs.iter()
                    .map(|r| format!("{} {}", s(r, "id"), s(r, "title")))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        _ => return Err(crate::refusal::from_key("cli.record.usage", &[])),
    }
    Ok(())
}

/// Take the lock that serialises ID allocation and record writes (two puts at once must not collide).
fn lock_records(p: &Project) -> R<fs::File> {
    fs::create_dir_all(p.dot_bf())?;
    let f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(p.dot_bf().join("records.lock"))?;
    f.lock().map_err(|e| {
        err(crate::strings::t(
            "cli.record.lock_failed",
            &[("error", &e.to_string())],
        ))
    })?;
    Ok(f)
}

/// The state of the log, refused when its chain or head is unsound (what `events::require_chain` does),
/// asked of the context.
fn sound_state(cx: &mut Cx) -> R<events::State> {
    let st = cx.state()?.clone();
    events::require_sound(&st)?;
    Ok(st)
}

/// The records on disk that still name the unit `id`: in `depends_on`, `after`, `unit`, `from` or `to`.
fn records_naming(cx: &mut Cx, id: &str) -> R<Vec<String>> {
    let mut named: Vec<String> = vec![];
    for r in cx.records(None)? {
        let rid = s(&r, "id");
        if rid == id {
            continue;
        }
        let hit = s(&r, "checkpoint") == id
            || str_list(&r, "depends_on").iter().any(|x| x == id)
            || str_list(&r, "after").iter().any(|x| x == id)
            || ["unit", "from", "to"].iter().any(|k| s(&r, k) == id);
        if hit {
            named.push(rid.to_string());
        }
    }
    named.sort();
    Ok(named)
}

/// `bf record remove <U-n>`: the one way a unit record leaves the plan (R-73, finding F-226). Only a unit,
/// only while an open plan repair names it (the rule that lets a put change a named record), never one
/// that has started, and never while a record on disk still names it. The record's file goes through the
/// store, as a put writes one; the narrowing lists the unit as removed, and a withdrawal puts it back.
fn cmd_record_remove(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    let id = args.pos_at(2, &super::what("unit_id"))?.to_string();
    let _lock = lock_records(p)?;
    let st = sound_state(cx)?;
    let refused = |stem: &str, vals: &[(&str, &str)]| -> crate::refusal::Fail {
        crate::refusal::from_key(stem, vals)
    };
    let is_unit = schema::kind_of_id(&id).is_some_and(|k| k.name == "unit");
    if schema::kind_of_id(&id).is_some_and(|k| k.name == "checkpoint") {
        return remove_drawn_checkpoint(args, p, cx, &st, &id);
    }
    if !is_unit {
        return Err(crate::refusal::from_key(
            "cli.record.remove.not_unit",
            &[("id", &id)],
        ));
    }
    if p.get_record(&id)?.is_none() {
        return Err(crate::refusal::from_key(
            "cli.record.remove.no_record",
            &[("id", &id)],
        ));
    }
    let Some(amend) = gates::waiting_repair_naming(&st, &id) else {
        return Err(crate::refusal::from_key(
            "cli.record.remove.no_repair",
            &[("id", &id)],
        ));
    };
    let state = st.unit_state(&id);
    if !state.is_empty() {
        return Err(refused(
            "cli.record.remove.started",
            &[("id", &id), ("state", state)],
        ));
    }
    let named = records_naming(cx, &id)?;
    if !named.is_empty() {
        return Err(crate::refusal::from_key(
            "cli.record.remove.named",
            &[("id", &id), ("records", &named.join(", "))],
        ));
    }
    let amend_id = amend.id.clone();
    p.remove_record(&id)?;
    p.write_guard()?;
    out(args, &json!({"removed": id, "amend": amend_id}), || {
        crate::strings::t(
            "cli.record.remove.done",
            &[("id", &id), ("amend", &amend_id)],
        )
    });
    Ok(())
}

/// `bf record remove <K-n>` for a checkpoint the open amendment drew: its file goes and the amendment
/// stops naming it, so the narrowing is void. An approved checkpoint, one a record or a held operation
/// still names, and the last ID of the amendment are refused.
fn remove_drawn_checkpoint(
    args: &Args,
    p: &Project,
    cx: &mut Cx,
    st: &crate::events::State,
    id: &str,
) -> R<()> {
    let fail = |stem: &str, vals: &[(&str, &str)]| crate::refusal::from_key(stem, vals);
    if p.get_record(id)?.is_none() {
        return Err(fail("cli.record.remove.cp_no_record", &[("id", id)]));
    }
    let Some(amend) = gates::named_by_waiting(st, id) else {
        return Err(fail("cli.record.remove.cp_no_amend", &[("id", id)]));
    };
    if gates::approved_entry(st, "plan", id).is_some_and(|(h, _)| h != "missing") {
        return Err(fail("cli.record.remove.cp_approved", &[("id", id)]));
    }
    // Held operations name checkpoints by the numbers earlier operations gave them, so any held
    // operation could stop applying once a record is gone.
    if !amend.ops.is_empty() {
        return Err(fail(
            "cli.record.remove.cp_held",
            &[("id", id), ("amend", &amend.id)],
        ));
    }
    let named = records_naming(cx, id)?;
    if !named.is_empty() {
        return Err(fail(
            "cli.record.remove.cp_named",
            &[("id", id), ("records", &named.join(", "))],
        ));
    }
    let rest: Vec<String> = amend.ids.iter().filter(|x| *x != id).cloned().collect();
    if rest.is_empty() {
        return Err(fail(
            "cli.record.remove.cp_last",
            &[("id", id), ("amend", &amend.id)],
        ));
    }
    let amend_id = amend.id.clone();
    let path = p.record_path(id)?;
    let before = fs::read(&path).ok();
    p.remove_record(id)?;
    if let Err(e) = gates::amend_revise(p, &rest) {
        crate::amend::undo_writes(p, &[(path, before)]);
        return Err(e);
    }
    out(
        args,
        &json!({"removed": id, "amend": amend_id, "ids": rest}),
        || {
            crate::strings::t(
                "cli.record.remove.cp_done",
                &[("id", id), ("amend", &amend_id)],
            )
        },
    );
    Ok(())
}

/// The intake line of a record put from a role (C-31, D-202): the parts its row of the table of artifacts
/// names must be there, whatever the file. A put with a token, or any put from a working copy, comes from a
/// role. A put from the main checkout with no token is the human's, and has no parts to check.
fn take_parts(p: &Project, kind: &schema::Kind, rec: &Value, by_role: bool) -> R<()> {
    if by_role {
        crate::artifacts::require(p, &crate::artifacts::record(kind.name), rec)?;
    }
    Ok(())
}

/// Reserve `count` IDs of `kind` under the records lock, so two agents that reserve at once each get
/// their own numbers (C-34). `bf id new` calls this; `lock_records` is called here and not changed.
pub(crate) fn reserve_ids_locked(p: &Project, kind: &schema::Kind, count: usize) -> R<Vec<String>> {
    let _lock = lock_records(p)?;
    p.reserve_ids(kind, count)
}

/// What one record's checks leave for the writer.
struct Checked {
    rec: Value,
    id: String,
    assigned: bool,
    made: Option<gates::Made>,
    accepted_by: Option<(u64, String)>,
    reset_open: bool,
}

/// A record read with `bf record get --json` carries the context's two fields; they are no part of the
/// record and are never stored (D-38).
fn strip_context(rec: &mut Value) {
    if let Some(m) = rec.as_object_mut() {
        if m.get("space").is_some_and(|v| v.is_string() || v.is_null())
            && m.get("intent")
                .is_some_and(|v| v.is_string() || v.is_null())
        {
            m.remove("space");
            m.remove("intent");
        }
    }
}

/// `bf record put [<kind>] --file <f> ...`: one file or many in one call (C-34, R-108); a `--dir` folder goes
/// through the batch of the folder.
fn cmd_record_put(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    if args.has("dir") || args.flag("dir").is_some() {
        return cmd_record_put_batch(args, p, cx);
    }
    batch::put(args, p, cx)
}

fn put_line(id: &str, assigned: bool, reset_open: bool) -> String {
    let mut t = crate::strings::t(
        if assigned {
            "cli.record.put_assigned"
        } else {
            "cli.record.put"
        },
        &[("id", id)],
    );
    if reset_open {
        t.push('\n');
        t.push_str(&crate::strings::t("cli.record.reset_open", &[("id", id)]));
    }
    t
}

/// Every check a put runs before it writes, for one record. `pre` is the state of the project when the
/// caller has loaded it already; `batch` holds every record of the batch it is put with (empty for a
/// single put), so a rule that looks at the other records of the project looks at those too.
#[allow(clippy::too_many_arguments)]
fn check_record(
    args: &Args,
    p: &Project,
    cx: &mut Cx,
    kind: &'static schema::Kind,
    mut rec: Value,
    mut assigned: bool,
    pre: Option<&events::State>,
    batch: &[Value],
    explicit: bool,
) -> R<Checked> {
    // A worker's only record is a new, open finding for a unit that is in review. Marking a finding
    // fixed or accepted is not a worker's to do.
    if let Some((_, zone_id)) = real_zone(p) {
        // At a checkpoint an auditor files only through its audit round (D-164): the report names it.
        // The UI/UX verifier files its findings on a checkpoint under its own token (R-51).
        let uiux_finding = kind.name == "finding"
            && run::holds_token(p, &format!("{zone_id}:uiux-verifier"), args.flag("token"));
        if zone_id.starts_with("K-") && matches!(kind.name, "finding" | "legal") && !uiux_finding {
            let role = if kind.name == "legal" {
                "legal-auditor"
            } else {
                "security-auditor"
            };
            return Err(crate::refusal::from_key(
                "ck_audit_records.refuse.record",
                &[
                    ("kind", kind.name),
                    ("k", &zone_id),
                    ("role", role),
                    ("check", &crate::ckaudit::checks_of_role(p, &zone_id, role)),
                ],
            ));
        }
        if matches!(kind.name, "threat" | "legal") {
            // A threat or a legal record is put only with the token of a role that writes that kind.
            let held = crate::roles::writers_of(kind.name)
                .iter()
                .any(|r| run::holds_token(p, &format!("{zone_id}:{r}"), args.flag("token")));
            if !held {
                return Err(crate::refusal::from_key(
                    "cli.record.token_kind",
                    &[
                        ("kind", kind.name),
                        ("writers", &crate::roles::writers_of(kind.name).join(" or ")),
                    ],
                ));
            }
        } else {
            let zst;
            let st = match pre {
                Some(s) => s,
                None => {
                    zst = cx.state()?.clone();
                    &zst
                }
            };
            let unit = s(&rec, "unit").to_string();
            let outcome = s(&rec, "outcome").to_string();
            // An auditor files a finding for its unit in any state once the unit has started; on a
            // checkpoint, for a started unit that the checkpoint comes after. The token says who is
            // speaking; a checkpoint's copy has no other way to file a finding.
            let in_checkpoint = zone_id.starts_with("K-");
            let holds_auditor = crate::roles::finding_auditors()
                .iter()
                .any(|r| run::holds_token(p, &format!("{zone_id}:{r}"), args.flag("token")));
            let its_unit = if in_checkpoint {
                cx.plan()?
                    .checkpoint(&zone_id)
                    .map(|k| str_list(k, "after").contains(&unit))
                    .unwrap_or(false)
            } else {
                unit == zone_id
            };
            let open = outcome.is_empty() || outcome == "open";
            let auditor = kind.name == "finding"
                && holds_auditor
                && open
                && !st.unit_state(&unit).is_empty()
                && its_unit;
            let worker = !in_checkpoint
                && kind.name == "finding"
                && st.unit_state(&unit) == "review"
                && open;
            if !auditor && !worker {
                return Err(crate::refusal::from_key(
                    "cli.record.worker_scope",
                    &[("kind", kind.name)],
                ));
            }
            // A finding put from a working copy is always new: it never replaces one that exists, whatever
            // its outcome.
            let taken = match rec.get("id").and_then(|v| v.as_str()) {
                Some(id) => p.get_record(id)?.is_some(),
                None => false,
            };
            if taken {
                return Err(crate::refusal::from_key(
                    "cli.record.finding_taken",
                    &[("id", s(&rec, "id"))],
                ));
            }
        }
    }
    if rec.get("kind").is_none() {
        rec["kind"] = json!(kind.name);
    }
    if rec.get("id").is_none() {
        rec["id"] = json!(p.next_id(kind)?);
        assigned = true;
    }
    schema::validate_or_refuse(kind, &rec)?;
    crate::layers::check_put_in(p, kind.name, &rec, batch)?;
    // A role puts its record with its token or from a working copy, and the table of artifacts names the
    // parts it holds (C-31, D-202): a batch and a change file are judged as a single put is.
    take_parts(
        p,
        kind,
        &rec,
        args.flag("token").is_some() || real_zone(p).is_some(),
    )?;
    let id = s(&rec, "id").to_string();
    let cst;
    let st = match pre {
        Some(s) => s,
        None => {
            cst = sound_state(cx)?;
            &cst
        }
    };
    let old = p.get_record(&id)?;
    // A finding of a gate or an amendment is put only as the review rules allow: never accepted by a
    // put, and only with the token of its review kind.
    if kind.name == "finding" {
        crate::checks::review::may_put_finding(p, st, &rec, old.as_ref(), args.flag("token"))?;
        // The finding on file is judged too: a finding of a design review holds its gate or amendment,
        // and what holds it (the gate, the amendment, a request for a stage review, the severity) is
        // changed or removed only with the token of the kind that filed it.
        if let Some(o) = old.as_ref() {
            let (og, oa) = (s(o, "gate"), s(o, "amendment"));
            let changed = ["gate", "amendment", "asks", "severity"]
                .iter()
                .any(|k| s(o, k) != s(&rec, k));
            let reviewed = if oa.is_empty() {
                crate::checks::review::GATES.contains(&og)
            } else {
                true
            };
            if changed && reviewed && p.policy.roles.tokens {
                let (subject, kind) = if oa.is_empty() {
                    (og.to_string(), og.to_string())
                } else {
                    (
                        oa.to_string(),
                        if og.is_empty() {
                            "amendment".to_string()
                        } else {
                            og.to_string()
                        },
                    )
                };
                if !crate::run::holds_token(
                    p,
                    &crate::checks::review::token_key(&subject, &kind),
                    args.flag("token"),
                ) {
                    return Err(crate::refusal::from_key(
                        "cli.record.finding_review",
                        &[
                            ("id", s(&rec, "id")),
                            ("subject", &subject),
                            ("kind", &kind),
                        ],
                    ));
                }
            }
        }
    }
    let mut accepted_by: Option<(u64, String)> = None;
    // A legal record is accepted by the human alone: not by a role that writes it, and from the main
    // checkout only with the words of a human message.
    if kind.name == "legal"
        && s(&rec, "outcome") == "accepted"
        && old.as_ref().map(|o| s(o, "outcome")) != Some("accepted")
    {
        if real_zone(p).is_some() {
            return Err(crate::refusal::from_key(
                "cli.record.legal_from_copy",
                &[("id", &id)],
            ));
        }
        // The human accepts a record that exists: a new record is never born accepted, and the step
        // that accepts changes nothing but the outcome.
        let Some(stored) = old.as_ref() else {
            return Err(crate::refusal::from_key(
                "cli.record.legal_born_accepted",
                &[("id", &id)],
            ));
        };
        let mut same = rec.clone();
        same["outcome"] = stored.get("outcome").cloned().unwrap_or(Value::Null);
        if &same != stored {
            return Err(crate::refusal::from_key(
                "cli.record.legal_changed",
                &[("id", &id)],
            ));
        }
        // Only a message written after the record's latest change counts: the human accepts what they
        // saw, not what it was before it was changed.
        let changed_at = old
            .as_ref()
            .and_then(|_| p.record_path(&id).ok())
            .and_then(|f| fs::metadata(f).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // A turn is stamped to the whole second; one at the same instant as the change, or in the
        // same second before it, counts as before the change.
        let after = st
            .turns
            .iter()
            .filter(|t| util::parse_rfc3339(&t.at) * 1000 <= changed_at)
            .map(|t| t.seq)
            .max()
            .unwrap_or(0);
        let every: Vec<String> = cx
            .records(Some(kind))?
            .iter()
            .map(|r| s(r, "id").to_string())
            .collect();
        accepted_by = Some(crate::decisions::decide_turn_in(
            p,
            st,
            after,
            events::Decide::Approve,
            crate::decisions::Kind::Finding,
            args.flag("quote").unwrap_or(""),
            crate::decisions::Judging::for_ids(std::slice::from_ref(&id), every),
        )?);
    }
    // Once a stage's gate is approved, its records change, and new ones appear, only by amendment.
    if let Some(stage) = gates::stage_of_kind(kind.name) {
        let changes = old.as_ref().map(|o| o != &rec).unwrap_or(true);
        if st.gate_passed(stage, None)
            && changes
            && !gates::amended(st, &id)
            && !gates::is_approved_content(st, &rec)
        {
            if old.is_none() {
                return Err(crate::refusal::from_key(
                    "cli.amend.new_record_late",
                    &[("id", &id), ("stage", stage)],
                ));
            }
            return Err(crate::refusal::from_key(
                "cli.amend.replace_gated",
                &[("id", &id), ("stage", stage)],
            ));
        }
    }
    if let Some(old) = &old {
        if old != &rec && !explicit && !args.has("replace") && kind.name != "finding" {
            return Err(crate::refusal::from_key(
                "cli.record.overwrite",
                &[("id", &id), ("title", s(old, "title")), ("kind", kind.name)],
            ));
        }
    }
    // A record of a design stage, or of an amendment that is not a plan repair, is accepted only with
    // the token of the designer the engine issued for it (R-67), unless the human lifted the rule.
    let made = gates::designer_accept(
        p,
        st,
        kind.name,
        &id,
        args.flag("token"),
        args.flag("model"),
    )?;
    // An accepted legal record that changes is no longer what the human accepted: it goes back to open.
    let mut reset_open = false;
    if kind.name == "legal" && accepted_by.is_none() && s(&rec, "outcome") == "accepted" {
        if let Some(old) = &old {
            if s(old, "outcome") == "accepted" && old != &rec {
                rec["outcome"] = json!("open");
                reset_open = true;
            }
        }
    }
    Ok(Checked {
        rec,
        id,
        assigned,
        made,
        accepted_by,
        reset_open,
    })
}

/// One record of a batch, read and given its kind and its ID, before its checks run.
struct Item {
    file: String,
    kind: &'static schema::Kind,
    rec: Value,
    assigned: bool,
    /// A change of a field made on purpose (`bf record apply`): the overwrite refusal of a put does not apply.
    explicit: bool,
}

/// `bf record put [<kind>] --dir <folder> --file <f> ...`: put every record of the folder (its `*.json`
/// files, not below it) and of each `--file`, in one call, one load of the project, one hold of the lock.
/// All or none: every record goes through the checks of a single put (with the rest of the batch counted
/// among the project's records, so records may link to each other in any order) and, if any is refused,
/// nothing is written and the refusal names each record at fault. The writes are made one file at a time,
/// each whole or not at all; if one fails, the files written so far are restored to what they were.
fn cmd_record_put_batch(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    let default_kind = match args.pos.get(2) {
        Some(k) => Some(kind_arg(k)?),
        None => None,
    };
    // A put from a working copy names the kind word, which is all the guard reads of it (TH-33).
    let in_copy = real_zone(p).is_some();
    if in_copy && default_kind.is_none() {
        return Err(crate::refusal::from_key("record_batch.copy_word", &[]));
    }
    let mut paths: Vec<(String, String)> = vec![];
    if args.has("dir") || args.flag("dir").is_some() {
        let dir = args.need("dir", &super::what("record_dir"))?;
        let safe = p.safe_input(std::path::Path::new(dir))?;
        let mut names: Vec<String> = fs::read_dir(&safe)
            .map_err(|e| {
                crate::refusal::from_key(
                    "cli.read_data.unreadable",
                    &[("path", dir), ("error", &e.to_string())],
                )
            })?
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        for n in names {
            paths.push((n.clone(), safe.join(&n).to_string_lossy().to_string()));
        }
    }
    for f in args.multi.get("file").into_iter().flatten() {
        paths.push((f.clone(), f.clone()));
    }
    if paths.is_empty() {
        return Err(crate::refusal::from_key("cli.record.batch_empty", &[]));
    }
    let _lock = lock_records(p)?;
    let st = sound_state(cx)?;
    let mut bad: Vec<(String, String, crate::refusal::Fail)> = vec![];
    let mut items: Vec<Item> = vec![];
    for (name, path) in &paths {
        let read = read_data_in(p, path).and_then(|mut rec| {
            strip_context(&mut rec);
            let named = rec.get("kind").and_then(|v| v.as_str());
            if let (true, Some(w), Some(own)) = (in_copy, default_kind, named) {
                if own != w.name {
                    return Err(crate::refusal::from_key(
                        "record_batch.copy_kind",
                        &[("file", name), ("kind", own), ("word", w.name)],
                    ));
                }
            }
            let kind = match named {
                Some(k) => kind_arg(k)?,
                None => match rec
                    .get("id")
                    .and_then(|v| v.as_str())
                    .and_then(schema::kind_of_id)
                {
                    Some(k) => k,
                    None => default_kind.ok_or_else(|| {
                        crate::refusal::from_key("cli.record.batch_no_kind", &[("file", name)])
                    })?,
                },
            };
            Ok((kind, rec))
        });
        match read {
            Ok((kind, rec)) => items.push(Item {
                file: name.clone(),
                kind,
                rec,
                assigned: false,
                explicit: false,
            }),
            Err(e) => bad.push((name.clone(), String::new(), e)),
        }
    }
    check_and_write(args, p, cx, &st, items, bad, paths.len(), vec![])
}

/// The checks and the write that every batch shares, a put of many files and a change file alike: an ID
/// twice is refused, a record with no ID is numbered, each record goes through the checks of a single put
/// (with the whole batch counted among the project's records), and, if any is refused, nothing is written
/// and the refusal names each one at fault. `total` is the number of entries the caller read and `bad`
/// the ones it already refused; `unchanged` are the IDs it skipped because they would not change.
#[allow(clippy::too_many_arguments)]
fn check_and_write(
    args: &Args,
    p: &Project,
    cx: &mut Cx,
    st: &events::State,
    items: Vec<Item>,
    mut bad: Vec<(String, String, crate::refusal::Fail)>,
    total: usize,
    unchanged: Vec<String>,
) -> R<()> {
    // An ID twice in the batch: every file that has it is refused.
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for it in &items {
        if let Some(id) = it.rec.get("id").and_then(|v| v.as_str()) {
            *seen.entry(id.to_string()).or_default() += 1;
        }
    }
    let mut keep: Vec<Item> = vec![];
    for it in items {
        let id = it.rec.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if seen.get(id).is_some_and(|n| *n > 1) {
            let id = id.to_string();
            let e = crate::refusal::from_key("cli.record.batch_twice", &[("id", &id)]);
            bad.push((it.file.clone(), id, e));
        } else {
            keep.push(it);
        }
    }
    // A record with no ID gets the next free number of its kind, skipping the numbers the batch names.
    let mut next: std::collections::HashMap<&str, u64> = Default::default();
    for it in keep.iter_mut() {
        if it.rec.get("id").is_none() {
            let n = next.entry(it.kind.prefix).or_insert_with(|| {
                p.next_id(it.kind)
                    .ok()
                    .and_then(|i| i.rsplit('-').next().and_then(|n| n.parse().ok()))
                    .unwrap_or(1)
            });
            while seen.contains_key(&format!("{}-{}", it.kind.prefix, n)) {
                *n += 1;
            }
            it.rec["id"] = json!(format!("{}-{}", it.kind.prefix, n));
            *n += 1;
            it.assigned = true;
        }
        if it.rec.get("kind").is_none() {
            it.rec["kind"] = json!(it.kind.name);
        }
    }
    let every: Vec<Value> = keep.iter().map(|i| i.rec.clone()).collect();
    let mut done: Vec<(String, Checked)> = vec![];
    for it in keep {
        let id = s(&it.rec, "id").to_string();
        let explicit = it.explicit;
        match check_record(
            args,
            p,
            cx,
            it.kind,
            it.rec,
            it.assigned,
            Some(st),
            &every,
            explicit,
        ) {
            // The human's acceptance of a legal record uses up the words of one message: one put each.
            Ok(c) if c.accepted_by.is_some() => bad.push((
                it.file,
                id.clone(),
                crate::refusal::from_key("cli.record.batch_accept", &[("id", &id)]),
            )),
            Ok(c) => done.push((it.file, c)),
            Err(e) => bad.push((it.file, id, e)),
        }
    }
    if !bad.is_empty() {
        let line = |(file, id, e): &(String, String, crate::refusal::Fail)| {
            let who = if id.is_empty() {
                file.clone()
            } else {
                format!("{file} ({id})")
            };
            let what = match e {
                crate::refusal::Fail::Refused(r) => {
                    format!("{}: {} {}", r.refused, r.because, r.do_this.join(" "))
                }
                crate::refusal::Fail::Error(m) => m.clone(),
            };
            crate::strings::t("cli.record.batch_line", &[("who", &who), ("what", &what)])
        };
        let lines: Vec<String> = bad.iter().map(line).collect();
        let applying = args.pos.get(1).map(|x| x.as_str()) == Some("apply");
        return Err(crate::refusal::from_key(
            if applying {
                "cli.record.apply_refused"
            } else {
                "cli.record.batch"
            },
            &[
                ("count", &total.to_string()),
                ("bad", &bad.len().to_string()),
                ("lines", &lines.join("\n")),
            ],
        ));
    }
    // Write. A failure restores every file already written to what it held before (or removes it).
    let mut before: Vec<(std::path::PathBuf, Option<Vec<u8>>)> = vec![];
    let written = (|| -> R<()> {
        for (_, c) in &done {
            let path = p.record_path(&c.id)?;
            before.push((path.clone(), fs::read(&path).ok()));
            p.write_record(&c.rec)?;
        }
        p.write_guard()?;
        let made: Vec<(&str, &str, &gates::Made)> = done
            .iter()
            .filter_map(|(_, c)| {
                c.made
                    .as_ref()
                    .map(|m| (c.id.as_str(), s(&c.rec, "kind"), m))
            })
            .collect();
        gates::designs_made(p, &made)?;
        Ok(())
    })();
    if let Err(e) = written {
        crate::amend::undo_writes(p, &before);
        let _ = p.write_guard();
        return Err(e);
    }
    let rows: Vec<Value> = done
        .iter()
        .map(|(_, c)| json!({"put": c.id, "assigned": c.assigned, "reset_to_open": c.reset_open}))
        .collect();
    if args.pos.get(1).map(|x| x.as_str()) == Some("apply") {
        let written: Vec<Value> = done
            .iter()
            .map(|(_, c)| json!({"id": c.id, "result": "written", "assigned": c.assigned, "reset_to_open": c.reset_open}))
            .chain(unchanged.iter().map(|id| json!({"id": id, "result": "unchanged"})))
            .collect();
        out(
            args,
            &json!({"applied": written, "written": done.len(), "unchanged": unchanged.len()}),
            || {
                let mut lines: Vec<String> = done
                    .iter()
                    .map(|(_, c)| apply_line(&c.id, "written", c.assigned, c.reset_open))
                    .chain(
                        unchanged
                            .iter()
                            .map(|id| apply_line(id, "unchanged", false, false)),
                    )
                    .collect();
                lines.push(crate::strings::t(
                    "cli.record.apply_done",
                    &[
                        ("count", &done.len().to_string()),
                        ("unchanged", &unchanged.len().to_string()),
                    ],
                ));
                lines.join("\n")
            },
        );
        return Ok(());
    }
    out(args, &json!({"put": rows, "count": done.len()}), || {
        let mut lines: Vec<String> = done
            .iter()
            .map(|(_, c)| put_line(&c.id, c.assigned, c.reset_open))
            .collect();
        lines.push(crate::strings::t(
            "cli.record.batch_done",
            &[("count", &done.len().to_string())],
        ));
        lines.join("\n")
    });
    Ok(())
}

fn apply_line(id: &str, result: &str, assigned: bool, reset_open: bool) -> String {
    let mut t = crate::strings::t(
        if assigned {
            "cli.record.apply_assigned"
        } else {
            "cli.record.apply_line"
        },
        &[("id", id), ("result", result)],
    );
    if reset_open {
        t.push('\n');
        t.push_str(&crate::strings::t("cli.record.reset_open", &[("id", id)]));
    }
    t
}

/// Replace `old` by `new` in one field of a record: a text field, or a list of texts (the text must be in
/// exactly one place of the whole list). Refuses what it cannot address, and says why.
fn replace_in_field(rec: &mut Value, field: &str, old: &str, new: &str) -> Result<(), String> {
    let t = |stem: &str, vals: &[(&str, &str)]| crate::strings::t(stem, vals);
    if old.is_empty() {
        return Err(t("cli.record.apply_why.empty_old", &[("field", field)]));
    }
    let Some(v) = rec.get_mut(field) else {
        return Err(t("cli.record.apply_why.no_field", &[("field", field)]));
    };
    let count_in = |text: &str| text.matches(old).count();
    match v {
        Value::String(text) => match count_in(text) {
            0 => Err(t("cli.record.apply_why.not_found", &[("field", field)])),
            1 => {
                *text = text.replacen(old, new, 1);
                Ok(())
            }
            n => Err(t(
                "cli.record.apply_why.several",
                &[("field", field), ("count", &n.to_string())],
            )),
        },
        Value::Array(list) if list.iter().all(|x| x.is_string()) => {
            let n: usize = list
                .iter()
                .map(|x| count_in(x.as_str().unwrap_or("")))
                .sum();
            match n {
                0 => Err(t("cli.record.apply_why.not_found", &[("field", field)])),
                1 => {
                    for x in list.iter_mut() {
                        let text = x.as_str().unwrap_or("").to_string();
                        if count_in(&text) == 1 {
                            *x = json!(text.replacen(old, new, 1));
                        }
                    }
                    Ok(())
                }
                n => Err(t(
                    "cli.record.apply_why.several",
                    &[("field", field), ("count", &n.to_string())],
                )),
            }
        }
        _ => Err(t("cli.record.apply_why.not_text", &[("field", field)])),
    }
}

/// `bf record apply --changes <file>`: change many records with one file and one command. The file is a
/// JSON list; each entry is `{"id", "set": {...}}`, `{"id", "replace": [{"field","old","new"}]}` or
/// `{"record": {...}}` (a new record or a whole replacement). The record each change starts from is the
/// one a put would replace: the record on file. Each resulting record then goes through the same checks
/// and the same write as a batch put; a change that leaves its record as it is is reported and not written.
fn cmd_record_apply(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    // A change file names no kind word, which is all the guard reads of a put from a working copy (TH-33).
    if real_zone(p).is_some() {
        return Err(crate::refusal::from_key("cli.record.apply_from_copy", &[]));
    }
    let path = args.need("changes", &super::what("record_changes"))?;
    let safe = p.safe_input(std::path::Path::new(path))?;
    let text = fs::read_to_string(&safe).map_err(|e| {
        crate::refusal::from_key(
            "cli.read_data.unreadable",
            &[("path", path), ("error", &e.to_string())],
        )
    })?;
    let doc: Value = serde_json::from_str(&text).map_err(|e| {
        crate::refusal::from_key(
            "cli.read_data.json",
            &[("path", path), ("error", &e.to_string())],
        )
    })?;
    let Some(list) = doc.as_array().filter(|l| !l.is_empty()) else {
        return Err(crate::refusal::from_key("cli.record.apply_not_list", &[]));
    };
    let _lock = lock_records(p)?;
    let st = sound_state(cx)?;
    let fail = |stem: &str, vals: &[(&str, &str)]| crate::refusal::from_key(stem, vals);
    let mut bad: Vec<(String, String, crate::refusal::Fail)> = vec![];
    let mut items: Vec<Item> = vec![];
    let mut unchanged: Vec<String> = vec![];
    // Each ID is named once: every change that names it twice is refused.
    let named = |c: &Value| -> String {
        c.get("id")
            .or_else(|| c.get("record").and_then(|r| r.get("id")))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for c in list {
        let id = named(c);
        if !id.is_empty() {
            *seen.entry(id).or_default() += 1;
        }
    }
    for (i, c) in list.iter().enumerate() {
        let label = crate::strings::t("cli.record.apply_label", &[("n", &(i + 1).to_string())]);
        let id = named(c);
        let why = |stem: &str, vals: &[(&str, &str)]| -> Fail { fail(stem, vals) };
        type Fail = crate::refusal::Fail;
        if !id.is_empty() && seen.get(&id).is_some_and(|n| *n > 1) {
            bad.push((
                label,
                id.clone(),
                why("cli.record.batch_twice", &[("id", &id)]),
            ));
            continue;
        }
        let Some(obj) = c.as_object() else {
            bad.push((label, id, why("cli.record.apply_shape", &[])));
            continue;
        };
        let keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
        let ok_shape = match keys.as_slice() {
            ["record"] => obj["record"].is_object(),
            ["id", "set"] | ["set", "id"] => obj["set"].is_object() && obj["id"].is_string(),
            ["id", "replace"] | ["replace", "id"] => {
                obj["replace"].is_array() && obj["id"].is_string()
            }
            _ => false,
        };
        if !ok_shape {
            bad.push((label, id, why("cli.record.apply_shape", &[])));
            continue;
        }
        // A whole record: as a file of a batch put, with its kind from `kind`, or from its ID.
        if let Some(r) = obj.get("record") {
            let mut rec = r.clone();
            strip_context(&mut rec);
            let kind = match rec.get("kind").and_then(|v| v.as_str()) {
                Some(k) => kind_arg(k),
                None => rec
                    .get("id")
                    .and_then(|v| v.as_str())
                    .and_then(schema::kind_of_id)
                    .ok_or_else(|| fail("cli.record.apply_no_kind", &[("change", &label)])),
            };
            match kind {
                Ok(kind) => {
                    if rec.get("kind").is_none() {
                        rec["kind"] = json!(kind.name);
                    }
                    if !id.is_empty() && p.get_record(&id)?.as_ref() == Some(&rec) {
                        unchanged.push(id);
                    } else {
                        items.push(Item {
                            file: label,
                            kind,
                            rec,
                            assigned: false,
                            explicit: false,
                        });
                    }
                }
                Err(e) => bad.push((label, id, e)),
            }
            continue;
        }
        // A change of fields of the record on file.
        let Some(cur) = p.get_record(&id)? else {
            bad.push((
                label,
                id.clone(),
                why("cli.record.apply_unknown", &[("id", &id)]),
            ));
            continue;
        };
        let mut rec = cur.clone();
        let mut problems: Vec<String> = vec![];
        if let Some(set) = obj.get("set").and_then(|v| v.as_object()) {
            for (k, v) in set {
                if matches!(k.as_str(), "id" | "kind") {
                    problems.push(crate::strings::t(
                        "cli.record.apply_why.fixed",
                        &[("field", k)],
                    ));
                } else {
                    rec[k.as_str()] = v.clone();
                }
            }
        }
        if let Some(reps) = obj.get("replace").and_then(|v| v.as_array()) {
            for (j, r) in reps.iter().enumerate() {
                let get = |k: &str| r.get(k).and_then(|v| v.as_str());
                let (Some(field), Some(old), Some(new)) = (get("field"), get("old"), get("new"))
                else {
                    problems.push(crate::strings::t(
                        "cli.record.apply_why.replace_shape",
                        &[("n", &(j + 1).to_string())],
                    ));
                    continue;
                };
                if let Err(m) = replace_in_field(&mut rec, field, old, new) {
                    problems.push(m);
                }
            }
        }
        if !problems.is_empty() {
            bad.push((
                label,
                id.clone(),
                crate::refusal::Fail::Error(problems.join("; ")),
            ));
            continue;
        }
        if rec == cur {
            unchanged.push(id);
            continue;
        }
        let kind = match kind_arg(s(&cur, "kind")) {
            Ok(k) => k,
            Err(e) => {
                bad.push((label, id, e));
                continue;
            }
        };
        items.push(Item {
            file: label,
            kind,
            rec,
            assigned: false,
            explicit: true,
        });
    }
    check_and_write(args, p, cx, &st, items, bad, list.len(), unchanged)
}
