//! `bf record put|get|list`.

use super::{kind_arg, out, project, Args};
use crate::refusal::{err, R};
use crate::store::{s, str_list, Project};
use crate::{events, gates, schema};
use serde_json::{json, Value};
use std::fs;

mod batch;

pub(crate) fn cmd_record(args: &Args) -> R<()> {
    let p = project(args)?;
    match args.pos_at(1, &super::what("record_sub"))? {
        "put" => cmd_record_put(args, &p)?,
        "remove" => cmd_record_remove(args, &p)?,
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
            let recs = p.list_records(kind)?;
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

/// The records on disk that still name the unit `id`: in `depends_on`, `after`, `unit`, `from` or `to`.
fn records_naming(p: &Project, id: &str) -> R<Vec<String>> {
    let mut named: Vec<String> = vec![];
    for r in p.list_records(None)? {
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
fn cmd_record_remove(args: &Args, p: &Project) -> R<()> {
    let id = args.pos_at(2, &super::what("unit_id"))?.to_string();
    let _lock = lock_records(p)?;
    let st = events::require_chain(p)?;
    let refused = |stem: &str, vals: &[(&str, &str)]| -> crate::refusal::Fail {
        crate::refusal::from_key(stem, vals)
    };
    let is_unit = schema::kind_of_id(&id).is_some_and(|k| k.name == "unit");
    if schema::kind_of_id(&id).is_some_and(|k| k.name == "checkpoint") {
        return remove_drawn_checkpoint(args, p, &st, &id);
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
    let named = records_naming(p, &id)?;
    if !named.is_empty() {
        return Err(crate::refusal::from_key(
            "cli.record.remove.named",
            &[("id", &id), ("records", &named.join(", "))],
        ));
    }
    let amend_id = amend.id.clone();
    fs::remove_file(p.record_path(&id)?)?;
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
fn remove_drawn_checkpoint(args: &Args, p: &Project, st: &crate::events::State, id: &str) -> R<()> {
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
    let named = records_naming(p, id)?;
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
    fs::remove_file(&path)?;
    if let Err(e) = gates::amend_revise(p, &rest) {
        crate::amend::undo_writes(&[(path, before)]);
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

/// `bf record put [<kind>] --file <f> ...`: one file or many, in one call (C-34, R-108).
fn cmd_record_put(args: &Args, p: &Project) -> R<()> {
    batch::put(args, p)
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
