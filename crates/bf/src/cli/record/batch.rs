//! `bf record put [<kind>] --file <a> --file <b> ...`: the put of many files in one call (C-34, R-108,
//! TH-33). A single put is the same code with one file.
//!
//! The call runs in two phases under one call of `lock_records` and one ask of the command's context for
//! the sound state of the log (and, for a put from a working copy, one ask for the replayed state):
//!
//! - the check phase runs, for each file, every check a put of that file alone makes, and refuses two
//!   files of one ID; a refusal names the file and its field, and nothing is written;
//! - the write phase writes every record, then the guard table once, then the trace each record needs
//!   (`gates::design_made`, the accept of a legal record) in file order.
//!
//! A put from a working copy names the kind word, and every file is of that kind, so the guard, which
//! judges such a put by its kind word, still sees what the call carries (TH-33).

use super::{lock_records, take_parts};
use crate::cli::{kind_arg, out, read_data_in, real_zone, what, Args};
use crate::events::{self, State};
use crate::gates::{self, Made};
use crate::refusal::{from_key, Fail, R};
use crate::schema::{self, Kind};
use crate::statecache::Cx;
use crate::store::{s, str_list, Project};
use crate::{run, strings, util};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// The calls the put makes of the two functions it takes once, counted where it calls them, for a test
/// build to read (R-108 acceptance 4). `lock_records`, `lock.rs` and `events.rs` stay as they are.
#[cfg(feature = "test_seam")]
mod seam {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    pub static LOCKS: AtomicUsize = AtomicUsize::new(0);
    pub static CHAINS: AtomicUsize = AtomicUsize::new(0);
    pub static REPLAYS: AtomicUsize = AtomicUsize::new(0);

    /// Write the counts to the file `BF_TEST_PUT_STATS` names, when it is set.
    pub fn write() {
        if let Some(path) = std::env::var_os("BF_TEST_PUT_STATS") {
            let v = serde_json::json!({
                "locks": LOCKS.load(Relaxed),
                "chains": CHAINS.load(Relaxed),
                "replays": REPLAYS.load(Relaxed),
            });
            let _ = std::fs::write(path, v.to_string());
        }
    }
}

/// The one call of `lock_records` of a put.
fn take_lock(p: &Project) -> R<fs::File> {
    #[cfg(feature = "test_seam")]
    seam::LOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    lock_records(p)
}

/// The one ask of the sound state of the log (what `events::require_chain` does) of a put, made of the
/// command's context.
fn read_chain(cx: &mut Cx) -> R<State> {
    #[cfg(feature = "test_seam")]
    seam::CHAINS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    super::sound_state(cx)
}

/// The one ask of the replayed state of a put from a working copy, made of the command's context.
fn read_replay(cx: &mut Cx) -> R<State> {
    #[cfg(feature = "test_seam")]
    seam::REPLAYS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(cx.state()?.clone())
}

/// One file read and given its kind, before the lock is taken.
struct Draft {
    file: String,
    kind: &'static Kind,
    rec: Value,
}

/// One file that passed every check, ready to write.
struct Checked {
    kind: &'static Kind,
    rec: Value,
    id: String,
    assigned: bool,
    made: Option<Made>,
    accepted_by: Option<(u64, String)>,
    reset_open: bool,
}

/// What one record put came to.
struct Done {
    id: String,
    assigned: bool,
    reset_open: bool,
}

pub(super) fn put(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    let r = put_all(args, p, cx);
    #[cfg(feature = "test_seam")]
    seam::write();
    r
}

/// A refusal of one file of a call of many names that file; a call of one file keeps the refusal as it is.
fn in_file(many: bool, file: &str, e: Fail) -> Fail {
    match e {
        Fail::Refused(mut r) if many => {
            r.refused = strings::t(
                "record_batch.in_file",
                &[("file", file), ("refused", &r.refused)],
            );
            Fail::Refused(r)
        }
        other => other,
    }
}

fn put_all(args: &Args, p: &Project, cx: &mut Cx) -> R<()> {
    let files: Vec<String> = match args.multi.get("file") {
        Some(v) if !v.is_empty() => v.clone(),
        _ => vec![args.need("file", &what("record_file"))?.to_string()],
    };
    let many = files.len() > 1;
    let word = match args.pos.get(2) {
        Some(w) => Some(kind_arg(w)?),
        None => None,
    };
    let zone = real_zone(p);
    // A put from a working copy names the kind word, which is all the guard reads of it (TH-33).
    if zone.is_some() && word.is_none() {
        return Err(from_key("record_batch.copy_word", &[]));
    }
    let mut drafts = Vec::with_capacity(files.len());
    for file in &files {
        let mut rec = read_data_in(p, file).map_err(|e| in_file(many, file, e))?;
        // A record read with `bf record get --json` carries the context's two fields; they are no
        // part of the record and are never stored (D-38).
        if let Some(m) = rec.as_object_mut() {
            if m.get("space").is_some_and(|v| v.is_string() || v.is_null())
                && m.get("intent")
                    .is_some_and(|v| v.is_string() || v.is_null())
            {
                m.remove("space");
                m.remove("intent");
            }
        }
        let kind = kind_of(zone.is_some(), word, file, &rec).map_err(|e| in_file(many, file, e))?;
        drafts.push(Draft {
            file: file.clone(),
            kind,
            rec,
        });
    }
    let _lock = take_lock(p)?;
    let chain = read_chain(cx)?;
    let mut run = Run {
        args,
        p,
        cx,
        zone,
        chain,
        replayed: None,
        seen: HashMap::new(),
        disk_next: HashMap::new(),
        high: HashMap::new(),
        layers_holder: None,
        accepts: 0,
    };
    let mut checked = Vec::with_capacity(drafts.len());
    for d in drafts {
        let file = d.file.clone();
        checked.push(run.check(d).map_err(|e| in_file(many, &file, e))?);
    }
    let done = run.write(checked)?;
    report(args, &done);
    Ok(())
}

/// The kind of one file: the kind word when one is given, else the file's own `kind`, else the prefix of
/// its ID. A put from a working copy takes only files of the kind word.
fn kind_of(
    in_copy: bool,
    word: Option<&'static Kind>,
    file: &str,
    rec: &Value,
) -> R<&'static Kind> {
    let own = rec.get("kind").and_then(|v| v.as_str());
    if let Some(w) = word {
        if in_copy && own.is_some_and(|k| k != w.name) {
            return Err(from_key(
                "record_batch.copy_kind",
                &[
                    ("file", file),
                    ("kind", own.unwrap_or("")),
                    ("word", w.name),
                ],
            ));
        }
        return Ok(w);
    }
    if let Some(k) = own {
        return kind_arg(k);
    }
    match schema::kind_of_id(s(rec, "id")) {
        Some(k) => Ok(k),
        None => Err(from_key("record_batch.no_kind", &[("file", file)])),
    }
}

/// The state one call holds across its files.
struct Run<'a> {
    args: &'a Args,
    p: &'a Project,
    cx: &'a mut Cx,
    zone: Option<(&'static str, String)>,
    chain: State,
    /// The replay a put from a working copy makes once, when its first file needs it.
    replayed: Option<State>,
    /// The file each ID of this call is taken from.
    seen: HashMap<String, String>,
    /// The next free number of each prefix on disk, read once.
    disk_next: HashMap<String, u32>,
    /// The highest number of each prefix that a file of this call holds.
    high: HashMap<String, u32>,
    /// The decision of this call that holds `layers`.
    layers_holder: Option<String>,
    /// How many files of this call accept a legal record.
    accepts: usize,
}

impl Run<'_> {
    /// The check phase for one file: every check a put of it alone makes.
    fn check(&mut self, d: Draft) -> R<Checked> {
        let (args, p) = (self.args, self.p);
        let Draft {
            file,
            kind,
            mut rec,
        } = d;
        // A worker's only record is a new, open finding for a unit that is in review. Marking a finding
        // fixed or accepted is not a worker's to do.
        if let Some((_, zone_id)) = self.zone.clone() {
            self.copy_rules(kind, &rec, &zone_id)?;
        }
        if rec.get("kind").is_none() {
            rec["kind"] = json!(kind.name);
        }
        let mut assigned = false;
        if rec.get("id").is_none() {
            rec["id"] = json!(self.number(kind)?);
            assigned = true;
        }
        schema::validate_or_refuse(kind, &rec)?;
        crate::layers::check_put(p, kind.name, &rec)?;
        let id = s(&rec, "id").to_string();
        if let Some((_, n)) = schema::parse_id(&id) {
            let h = self.high.entry(kind.prefix.to_string()).or_insert(0);
            *h = (*h).max(n);
        }
        if let Some(other) = self.seen.insert(id.clone(), file.clone()) {
            return Err(from_key(
                "record_batch.same_id",
                &[("id", &id), ("file", &file), ("other", &other)],
            ));
        }
        if kind.name == "decision" && rec.get("layers").is_some() {
            // The put of each file alone finds the other holder on disk; two of one call are found here.
            if let Some(first) = self.layers_holder.replace(id.clone()) {
                return Err(from_key(
                    "cli.layers.second",
                    &[("id", &id), ("other", &first)],
                ));
            }
        }
        // A role puts its record with its token or from a working copy, and the table of artifacts names
        // the parts it holds.
        take_parts(
            p,
            kind,
            &rec,
            args.flag("token").is_some() || self.zone.is_some(),
        )?;
        let st = &self.chain;
        let old = p.get_record(&id)?;
        // A finding of a gate or an amendment is put only as the review rules allow: never accepted by a
        // put, and only with the token of its review kind.
        if kind.name == "finding" {
            crate::checks::review::may_put_finding(p, st, &rec, old.as_ref(), args.flag("token"))?;
            // The finding on file is judged too: a finding of a design review holds its gate or amendment,
            // and what holds it (the gate, the amendment, a request for a stage review, the severity) is
            // changed or removed only with the token of the kind that filed it.
            if let Some(o) = old.as_ref() {
                finding_on_file(p, args.flag("token"), o, &rec)?;
            }
        }
        let mut accepted_by: Option<(u64, String)> = None;
        // A legal record is accepted by the human alone: not by a role that writes it, and from the main
        // checkout only with the words of a human message.
        if kind.name == "legal"
            && s(&rec, "outcome") == "accepted"
            && old.as_ref().map(|o| s(o, "outcome")) != Some("accepted")
        {
            if self.zone.is_some() {
                return Err(from_key("cli.record.legal_from_copy", &[("id", &id)]));
            }
            // A message accepts one record and is used up with it, so a second acceptance of the call
            // would be refused after the first was written.
            self.accepts += 1;
            if self.accepts > 1 {
                return Err(from_key("record_batch.legal_accept_twice", &[("id", &id)]));
            }
            accepted_by = Some(legal_accept(
                args,
                p,
                &mut *self.cx,
                &self.chain,
                &id,
                old.as_ref(),
                &rec,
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
                    return Err(from_key(
                        "cli.amend.new_record_late",
                        &[("id", &id), ("stage", stage)],
                    ));
                }
                return Err(from_key(
                    "cli.amend.replace_gated",
                    &[("id", &id), ("stage", stage)],
                ));
            }
        }
        if let Some(old) = &old {
            if old != &rec && !args.has("replace") && kind.name != "finding" {
                return Err(from_key(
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
            kind,
            rec,
            id,
            assigned,
            made,
            accepted_by,
            reset_open,
        })
    }

    /// The number a record with no ID takes in the check phase: after every number on disk, in the
    /// reserved list and in an earlier file of this call, so no two files of the call take one.
    fn number(&mut self, kind: &'static Kind) -> R<String> {
        let disk = match self.disk_next.get(kind.prefix) {
            Some(n) => *n,
            None => {
                let n = schema::parse_id(&self.p.next_id(kind)?)
                    .map(|x| x.1)
                    .unwrap_or(1);
                self.disk_next.insert(kind.prefix.to_string(), n);
                n
            }
        };
        let after = self.high.get(kind.prefix).map(|h| h + 1).unwrap_or(0);
        Ok(format!("{}-{}", kind.prefix, disk.max(after)))
    }

    /// The rules of what a working copy and its token may put, by this file's own kind.
    fn copy_rules(&mut self, kind: &'static Kind, rec: &Value, zone_id: &str) -> R<()> {
        let (args, p) = (self.args, self.p);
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
            return Err(from_key(
                "ck_audit_records.refuse.record",
                &[
                    ("kind", kind.name),
                    ("k", zone_id),
                    ("role", role),
                    ("check", &crate::ckaudit::checks_of_role(p, zone_id, role)),
                ],
            ));
        }
        if matches!(kind.name, "threat" | "legal") {
            // A threat or a legal record is put only with the token of a role that writes that kind.
            let held = crate::roles::writers_of(kind.name)
                .iter()
                .any(|r| run::holds_token(p, &format!("{zone_id}:{r}"), args.flag("token")));
            if !held {
                return Err(from_key(
                    "cli.record.token_kind",
                    &[
                        ("kind", kind.name),
                        ("writers", &crate::roles::writers_of(kind.name).join(" or ")),
                    ],
                ));
            }
            return Ok(());
        }
        let st = match &mut self.replayed {
            Some(st) => st,
            slot => slot.insert(read_replay(self.cx)?),
        };
        let unit = s(rec, "unit").to_string();
        let outcome = s(rec, "outcome").to_string();
        // An auditor files a finding for its unit in any state once the unit has started; on a
        // checkpoint, for a started unit that the checkpoint comes after. The token says who is
        // speaking; a checkpoint's copy has no other way to file a finding.
        let in_checkpoint = zone_id.starts_with("K-");
        let holds_auditor = crate::roles::finding_auditors()
            .iter()
            .any(|r| run::holds_token(p, &format!("{zone_id}:{r}"), args.flag("token")));
        let its_unit = if in_checkpoint {
            self.cx
                .plan()?
                .checkpoint(zone_id)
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
        let worker =
            !in_checkpoint && kind.name == "finding" && st.unit_state(&unit) == "review" && open;
        if !auditor && !worker {
            return Err(from_key("cli.record.worker_scope", &[("kind", kind.name)]));
        }
        // A finding put from a working copy is always new: it never replaces one that exists, whatever
        // its outcome.
        let taken = match rec.get("id").and_then(|v| v.as_str()) {
            Some(id) => p.get_record(id)?.is_some(),
            None => false,
        };
        if taken {
            return Err(from_key(
                "cli.record.finding_taken",
                &[("id", s(rec, "id"))],
            ));
        }
        Ok(())
    }

    /// The write phase: every record, then the guard table once, then the trace each record needs in
    /// file order. A record that cannot be written puts back the ones written before it.
    fn write(&mut self, checked: Vec<Checked>) -> R<Vec<Done>> {
        let (args, p) = (self.args, self.p);
        let mut undo: Vec<(PathBuf, Option<Vec<u8>>)> = vec![];
        let mut done = Vec::with_capacity(checked.len());
        let mut traces = Vec::with_capacity(checked.len());
        for c in checked {
            let Checked {
                kind,
                mut rec,
                id,
                assigned,
                made,
                accepted_by,
                reset_open,
            } = c;
            let wrote = (|| -> R<(String, PathBuf, Option<Vec<u8>>)> {
                let before = p.record_path(&id).ok().and_then(|f| fs::read(f).ok());
                if assigned {
                    // The number the check phase chose is taken with `create_new`; when another command
                    // took it meanwhile, the next free one is, so records put at the same moment each
                    // keep their own file.
                    if p.write_record_new(&rec)? {
                        return Ok((id.clone(), p.record_path(&id)?, None));
                    }
                    let n = p.write_numbered(kind, &mut rec)?;
                    let path = p.record_path(&n)?;
                    return Ok((n, path, None));
                }
                p.write_record(&rec)?;
                Ok((id.clone(), p.record_path(&id)?, before))
            })();
            match wrote {
                Ok((id, path, before)) => {
                    undo.push((path, before));
                    traces.push((id.clone(), kind, made, accepted_by));
                    done.push(Done {
                        id,
                        assigned,
                        reset_open,
                    });
                }
                Err(e) => {
                    crate::amend::undo_writes(p, &undo);
                    return Err(e);
                }
            }
        }
        if let Err(e) = p.write_guard() {
            crate::amend::undo_writes(p, &undo);
            return Err(e);
        }
        for (id, kind, made, accepted_by) in traces {
            if let Some(m) = &made {
                gates::design_made(p, &id, kind.name, m)?;
            }
            if let Some((turn, message)) = accepted_by {
                // The acceptance leaves a trace: the record, the human's message and the words taken
                // from it. The message is used up.
                events::append(
                    p,
                    "legal.accept",
                    json!({"record": id, "turn": turn, "message": message,
                        "quote": args.flag("quote").unwrap_or("").trim(), "read_as": [id]}),
                )?;
            }
        }
        Ok(done)
    }
}

/// The human's words that accept a legal record that exists, and the turn they are in.
#[allow(clippy::too_many_arguments)]
fn legal_accept(
    args: &Args,
    p: &Project,
    cx: &mut Cx,
    chain: &State,
    id: &str,
    old: Option<&Value>,
    rec: &Value,
) -> R<(u64, String)> {
    // The human accepts a record that exists: a new record is never born accepted, and the step
    // that accepts changes nothing but the outcome.
    let Some(stored) = old else {
        return Err(from_key("cli.record.legal_born_accepted", &[("id", id)]));
    };
    let mut same = rec.clone();
    same["outcome"] = stored.get("outcome").cloned().unwrap_or(Value::Null);
    if &same != stored {
        return Err(from_key("cli.record.legal_changed", &[("id", id)]));
    }
    // Only a message written after the record's latest change counts: the human accepts what they
    // saw, not what it was before it was changed.
    let changed_at = p
        .record_path(id)
        .ok()
        .and_then(|f| fs::metadata(f).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    // A turn is stamped to the whole second; one at the same instant as the change, or in the
    // same second before it, counts as before the change.
    let after = chain
        .turns
        .iter()
        .filter(|t| util::parse_rfc3339(&t.at) * 1000 <= changed_at)
        .map(|t| t.seq)
        .max()
        .unwrap_or(0);
    let legal = schema::kind_by_name("legal");
    let every: Vec<String> = cx
        .records(legal)?
        .iter()
        .map(|r| s(r, "id").to_string())
        .collect();
    crate::decisions::decide_turn_in(
        p,
        chain,
        after,
        events::Decide::Approve,
        crate::decisions::Kind::Finding,
        args.flag("quote").unwrap_or(""),
        crate::decisions::Judging::for_ids(&[id.to_string()], every),
    )
}

/// The finding on file is judged too: what holds a finding of a design review (its gate, its amendment,
/// a request for a stage review, its severity) is changed or removed only with the token of the kind
/// that filed it.
fn finding_on_file(p: &Project, token: Option<&str>, o: &Value, rec: &Value) -> R<()> {
    let (og, oa) = (s(o, "gate"), s(o, "amendment"));
    let changed = ["gate", "amendment", "asks", "severity"]
        .iter()
        .any(|k| s(o, k) != s(rec, k));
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
        if !run::holds_token(p, &crate::checks::review::token_key(&subject, &kind), token) {
            return Err(from_key(
                "cli.record.finding_review",
                &[("id", s(rec, "id")), ("subject", &subject), ("kind", &kind)],
            ));
        }
    }
    Ok(())
}

/// What the call prints: the one line of a put of one file as it always was, and for many files the list
/// of what each came to.
fn report(args: &Args, done: &[Done]) {
    let line = |d: &Done| {
        let mut t = strings::t(
            if d.assigned {
                "cli.record.put_assigned"
            } else {
                "cli.record.put"
            },
            &[("id", &d.id)],
        );
        if d.reset_open {
            t.push('\n');
            t.push_str(&strings::t("cli.record.reset_open", &[("id", &d.id)]));
        }
        t
    };
    if let [one] = done {
        out(
            args,
            &json!({"put": one.id, "assigned": one.assigned, "reset_to_open": one.reset_open}),
            || line(one),
        );
        return;
    }
    let ids: Vec<&str> = done.iter().map(|d| d.id.as_str()).collect();
    let records: Vec<Value> = done
        .iter()
        .map(|d| json!({"id": d.id, "assigned": d.assigned, "reset_to_open": d.reset_open}))
        .collect();
    out(args, &json!({"put": ids, "records": records}), || {
        let mut lines: Vec<String> = done.iter().map(line).collect();
        lines.push(strings::t(
            "record_batch.put_many",
            &[("count", &done.len().to_string())],
        ));
        lines.join("\n")
    });
}
