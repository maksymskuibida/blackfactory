//! The human asks for checks of an open checkpoint to run again (`--person-asked`). One command covers every
//! kind of check a role or a command settles: the checkpoint review, each audit, command checks and the other
//! checks an agent judges. The engine takes the request whatever the check's state: a passing receipt, a
//! round already reported at this content, findings ended, the limit of reviews reached, the checkpoint
//! parked or not. There is no limit on how often the human asks; each ask takes words of a new message.
//!
//! From the request on, the check's earlier receipts and earlier rounds at that content no longer settle it,
//! until a result recorded after the request exists. `bf next` then offers the check's normal directive,
//! marked as asked by the person. A round opened this way does not count against the limit of reviews and
//! never parks the checkpoint for the limit. While a fix, a sync or a round of the same check is open, the
//! request is still taken and applies when that work ends.

use crate::checks::CHECKPOINT_REVIEW;
use crate::ckreview;
use crate::events::{self, State};
use crate::evidence;
use crate::plan::{self, Plan};
use crate::refusal::{refuse_owned, R};
use crate::run;
use crate::store::{s, str_list, Project};
use crate::strings::t;
use serde_json::{json, Value};

/// Who settles a check of a checkpoint, as a request to run it again sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettledBy {
    /// The checkpoint reviewer's round (`checkpoint-review`).
    Review,
    /// An auditor's round.
    Audit,
    /// The verifier: a command check, or an agent check that is neither the review nor an audit.
    Verifier,
    /// An agent check of the design stage's review family (a design-stage review a checkpoint lists): settled
    /// at its design stage, so no checkpoint directive runs it and the verifier is never offered it.
    Other,
    /// Only the human's approval of the checkpoint-step gate: nothing runs.
    Human,
}

/// Who settles `check` of `k`.
pub fn settled_by(pl: &Plan, k: &str, check: &str) -> SettledBy {
    let Some(c) = pl.checks.iter().find(|c| s(c, "id") == check) else {
        return SettledBy::Other;
    };
    match s(c, "how") {
        "human" => SettledBy::Human,
        "command" => SettledBy::Verifier,
        _ if s(c, "named") == CHECKPOINT_REVIEW => SettledBy::Review,
        _ if crate::ckaudit::is_source(pl, k, check) => SettledBy::Audit,
        _ => match crate::checks::by_name(s(c, "named")) {
            Some(n) if n.family == crate::checks::Family::Review => SettledBy::Other,
            _ => SettledBy::Verifier,
        },
    }
}

/// Whether the verifier can settle `check` of `k` with a receipt (`run-checkpoint-checks` names only these):
/// a command check or an agent check that is neither the review nor an audit. A check only the human's gate
/// settles is not one, and neither is a design review: it is settled at its design stage, so a receipt at
/// the checkpoint's content is one nobody can write.
pub fn verifier_settles(pl: &Plan, k: &str, check: &str) -> bool {
    settled_by(pl, k, check) == SettledBy::Verifier
}

/// Whether the human switched `check` off for the run.
pub fn is_off(st: &State, pl: &Plan, check: &str) -> bool {
    pl.checks
        .iter()
        .any(|c| s(c, "id") == check && crate::enforce::is_off(st, c))
}

/// The bound the words of a request must come after: the checkpoint's previous request, and the start of
/// its first unit, as for the human's own findings (`bf checkpoint finding <K> --human`).
pub fn words_bound(st: &State, k: &str) -> u64 {
    let prev = st
        .ck_reruns
        .iter()
        .filter(|r| r.checkpoint == k)
        .map(|r| r.seq)
        .max()
        .unwrap_or(0);
    // A skip of the checkpoint's checks also used up the words before it.
    let skipped = st
        .check_accepts
        .iter()
        .filter(|((c, _), a)| c == k && a.skipped)
        .map(|(_, a)| a.seq)
        .max()
        .unwrap_or(0);
    let prev = prev.max(skipped);
    prev.max(crate::ckhuman::words_floor(st, k).unwrap_or(0))
}

/// The command the conductor runs for the human's request, with the check ids filled in.
pub fn command(k: &str, ids: &str) -> String {
    t("rerun.command", &[("k", k), ("ids", ids)])
}

fn stop(what: &str, because: String, step: String, k: &str) -> crate::refusal::Fail {
    refuse_owned(
        what.to_string(),
        because,
        vec![step],
        t("rerun.worked", &[("k", k)]),
    )
}

/// `bf checkpoint check <K> --rerun <X-ids> --person-asked --quote "<their words>"`.
pub fn request(
    p: &Project,
    k: &str,
    spec: &str,
    person_asked: bool,
    quote: &str,
    in_copy: bool,
) -> R<Value> {
    let what = t("rerun.what", &[("k", k)]);
    if !person_asked {
        return Err(stop(
            &what,
            t("rerun.because.flag", &[]),
            t("rerun.step.flag", &[("k", k)]),
            k,
        ));
    }
    if in_copy {
        return Err(stop(
            &what,
            t("rerun.because.copy", &[]),
            t("rerun.step.copy", &[]),
            k,
        ));
    }
    let _lock = crate::lock::engine(p, &what)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(stop(
            &what,
            t("rerun.because.unknown", &[("k", k)]),
            t("rerun.step.unknown", &[]),
            k,
        ));
    };
    if st.closed.contains_key(k) {
        return Err(stop(
            &what,
            t("rerun.because.closed", &[("k", k)]),
            t("rerun.step.closed", &[]),
            k,
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    for id in spec
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
    {
        if !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    }
    if ids.is_empty() {
        return Err(stop(
            &what,
            t("rerun.because.none", &[]),
            t("rerun.step.none", &[("k", k)]),
            k,
        ));
    }
    let listed = str_list(kr, "checks");
    let mut sources: Vec<String> = Vec::new();
    for id in &ids {
        if !listed.iter().any(|c| c == id) {
            return Err(stop(
                &what,
                t("rerun.because.not_listed", &[("k", k), ("id", id)]),
                t("rerun.step.not_listed", &[("k", k)]),
                k,
            ));
        }
        match settled_by(&pl, k, id) {
            SettledBy::Human => {
                return Err(stop(
                    &what,
                    t("rerun.because.human", &[("k", k), ("id", id)]),
                    t("rerun.step.human", &[("k", k)]),
                    k,
                ))
            }
            SettledBy::Other => {
                return Err(stop(
                    &what,
                    t("rerun.because.design", &[("k", k), ("id", id)]),
                    t("rerun.step.design", &[("id", id)]),
                    k,
                ))
            }
            SettledBy::Review => sources.push(String::new()),
            SettledBy::Audit => sources.push(id.clone()),
            SettledBy::Verifier => {}
        }
    }
    // A checkpoint with no working copy has run nothing yet: nothing is recorded and the words stay unused.
    let content = if p.work_dir().join(k).is_dir() {
        ckreview::cp_content(p, k).unwrap_or_default()
    } else {
        String::new()
    };
    if content.is_empty() {
        return Ok(json!({"checkpoint": k, "checks": ids, "recorded": false,
            "notes": [t("rerun.not_yet", &[("k", k)])]}));
    }
    // One message asks once: the words come after the checkpoint's previous request.
    let bound = words_bound(&st, k);
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    events::append(
        p,
        "checkpoint.check.rerun",
        json!({"checkpoint": k, "checks": ids, "sources": sources, "content": content,
            "receipt_floor": evidence::highest_receipt_number(p), "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    let st = events::require_chain(p)?;
    let notes = waits_notes(&st, &pl, k, &ids);
    Ok(
        json!({"checkpoint": k, "checks": ids, "recorded": true, "content": content, "quote": quote.trim(), "notes": notes}),
    )
}

/// What the request waits for before it runs, one sentence each: a check switched off, a fix or a sync open.
fn waits_notes(st: &State, pl: &Plan, k: &str, ids: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for id in ids {
        if is_off(st, pl, id) {
            out.push(off_line(pl, id));
        }
    }
    if st.ck_fix.as_ref().is_some_and(|f| f.checkpoint == k) {
        out.push(t("rerun.note.fix", &[("k", k)]));
    }
    if st.sync_open.as_ref().is_some_and(|o| o.checkpoint == k) {
        out.push(t("rerun.note.sync", &[("k", k)]));
    }
    out
}

/// The sentence for a requested check that is switched off: not run, and how it runs again.
fn off_line(pl: &Plan, id: &str) -> String {
    let name = pl
        .checks
        .iter()
        .find(|c| s(c, "id") == id)
        .map(|c| s(c, "named").to_string())
        .unwrap_or_default();
    t("rerun.note.off", &[("id", id), ("name", &name)])
}

/// Whether the request for `check` of `k` at `content` still waits for a result recorded after it. A check
/// switched off for the run waits for nothing; the request applies again once it is switched on.
pub fn pending(
    st: &State,
    pl: &Plan,
    receipts: &[evidence::Receipt],
    rs: &[ckreview::Round],
    k: &str,
    check: &str,
    content: &str,
) -> bool {
    let Some(q) = events::rerun_of(st, k, check, content) else {
        return false;
    };
    if is_off(st, pl, check) {
        return false;
    }
    let ran = |source: &str| {
        rs.iter().any(|r| {
            r.source == source
                && r.content == content
                && ckreview::reported(r)
                && r.open_seq > q.seq
        })
    };
    match settled_by(pl, k, check) {
        SettledBy::Review => !ran(""),
        SettledBy::Audit => !ran(check),
        _ => {
            evidence::satisfied_at(receipts, check, content).is_none()
                && evidence::accepted_at(st, k, check, content).is_none()
        }
    }
}

/// The close's gaps for the checks the human asked to run again that a verifier or another agent settles
/// and that have no result recorded after the request at `content`.
pub fn close_gaps(
    p: &Project,
    st: &State,
    pl: &Plan,
    receipts: &[evidence::Receipt],
    k: &str,
    content: &str,
) -> R<Vec<String>> {
    Ok(close_pending_ids(p, st, pl, receipts, k, content)?
        .iter()
        .filter_map(|c| {
            events::rerun_of(st, k, c, content)
                .map(|q| t("rerun.close.pending", &[("id", c), ("quote", &q.quote)]))
        })
        .collect())
}

/// The checks of `k` that `close_gaps` names: a request the verifier settles, with no result since, for a
/// check that is not switched off.
pub fn close_pending_ids(
    p: &Project,
    st: &State,
    pl: &Plan,
    receipts: &[evidence::Receipt],
    k: &str,
    content: &str,
) -> R<Vec<String>> {
    let Some(kr) = pl.checkpoint(k) else {
        return Ok(vec![]);
    };
    let rs = ckreview::rounds(p, k)?;
    Ok(str_list(kr, "checks")
        .into_iter()
        .filter(|c| settled_by(pl, k, c) == SettledBy::Verifier)
        .filter(|c| pending(st, pl, receipts, &rs, k, c, content))
        .collect())
}

/// The human's requests for each open checkpoint, for `bf status`, the checkpoint page and the close: each
/// with the checks, the words, the content and whether a result recorded after it exists for every check.
pub fn status_json(p: &Project, st: &State, pl: &Plan) -> Value {
    let receipts = evidence::load_receipts(p).unwrap_or_default();
    let mut out = Vec::new();
    for kr in &pl.checkpoints {
        let k = s(kr, "id");
        if st.closed.contains_key(k) {
            continue;
        }
        out.extend(of_checkpoint(p, st, pl, &receipts, k));
    }
    json!(out)
}

/// The requests of one checkpoint, as `status_json` gives them.
pub fn of_checkpoint(
    p: &Project,
    st: &State,
    pl: &Plan,
    receipts: &[evidence::Receipt],
    k: &str,
) -> Vec<Value> {
    let content = ckreview::cp_content(p, k).unwrap_or_default();
    let rs = ckreview::rounds(p, k).unwrap_or_default();
    st.ck_reruns
        .iter()
        .filter(|r| r.checkpoint == k)
        .map(|r| {
            let here = r.content == content;
            // Each check: replaced by a later request at the same content, switched off, waiting, or ran.
            let of = |c: &String| -> &str {
                if events::rerun_of(st, k, c, &content).is_some_and(|q| q.seq != r.seq) {
                    "replaced"
                } else if is_off(st, pl, c) {
                    "off"
                } else if pending(st, pl, receipts, &rs, k, c, &content) {
                    "waiting"
                } else {
                    "ran"
                }
            };
            let states: Vec<&str> = r.checks.iter().map(of).collect();
            let state = if !here {
                "content_changed"
            } else if states.contains(&"waiting") {
                "waiting"
            } else if states.contains(&"off") {
                "off"
            } else if states.iter().all(|x| *x == "replaced") {
                "replaced"
            } else {
                "ran"
            };
            let off: Vec<String> = r
                .checks
                .iter()
                .filter(|c| here && is_off(st, pl, c))
                .map(|c| off_line(pl, c))
                .collect();
            let checks = r.checks.join(", ");
            json!({"checkpoint": k, "checks": r.checks, "quote": r.quote, "turn": r.turn, "seq": r.seq,
                "at": r.at, "content": r.content, "state": state, "off": off,
                "line": t(&format!("rerun.status.{state}"), &[("k", k), ("checks", &checks), ("quote", &r.quote)])})
        })
        .collect()
}

/// The check records of `k` that a request may name for the required checks `names`: listed by `k`, settled
/// neither by the human's gate nor at the design stage, in the order the checkpoint lists them.
pub fn ids_for(pl: &Plan, k: &str, names: &[String]) -> Vec<String> {
    let Some(kr) = pl.checkpoint(k) else {
        return vec![];
    };
    str_list(kr, "checks")
        .into_iter()
        .filter(|id| {
            pl.checks.iter().any(|c| {
                s(c, "id") == id
                    && names.iter().any(|n| n == s(c, "named"))
                    && !matches!(settled_by(pl, k, id), SettledBy::Human | SettledBy::Other)
            })
        })
        .collect()
}

/// The ways out for required checks of `k` that have no passing receipt: first the person-asked run again,
/// then the accept of a marked check where the engine allows it, then the switch off for the run.
pub fn way_out(
    st: &State,
    pl: &Plan,
    receipts: &[evidence::Receipt],
    k: &str,
    content: &str,
    unproven: &[String],
) -> Vec<String> {
    let mut steps = Vec::new();
    let ids = ids_for(pl, k, unproven);
    if !ids.is_empty() {
        steps.push(t("rerun.step.rerun", &[("k", k), ("ids", &ids.join(","))]));
    }
    let marked: Vec<String> = ids
        .iter()
        .filter(|id| evidence::standing_unaccepted(st, receipts, k, id, content).is_some())
        .cloned()
        .collect();
    if !marked.is_empty() {
        steps.push(t(
            "rerun.step.accept",
            &[("k", k), ("ids", &marked.join(","))],
        ));
    }
    steps.extend(crate::enforce::way_out_steps(st, unproven));
    steps
}

/// The required checks of the checkpoint `kr` that no one settles at `content`: (the named check, the record
/// ids). A check with an id in `covered` (offered to the verifier or an auditor now) is not one, nor a check
/// the checkpoint-step gate can prove through a human record. Empty while an open finding holds the close,
/// since that finding has its own way on.
pub fn stuck(
    p: &Project,
    pl: &Plan,
    st: &State,
    receipts: &[evidence::Receipt],
    kr: &Value,
    content: &str,
    covered: &[String],
) -> R<Vec<(String, Vec<String>)>> {
    let k = s(kr, "id");
    if !ckreview::close_held_by(p, st, k)?.is_empty() {
        return Ok(vec![]);
    }
    let listed = str_list(kr, "checks");
    let (_, unproven) = crate::enforce::checkpoint_gaps(p, pl, st, receipts, kr, content)?;
    Ok(unproven
        .into_iter()
        .filter(|n| {
            !pl.checks.iter().any(|c| {
                s(c, "named") == n
                    && listed.iter().any(|x| x == s(c, "id"))
                    && s(c, "how") == "human"
            })
        })
        .filter_map(|n| {
            let ids = ids_for(pl, k, std::slice::from_ref(&n));
            (!ids.is_empty() && !ids.iter().any(|i| covered.contains(i))).then_some((n, ids))
        })
        .collect())
}

/// The one human directive of a dead end (`decide-check`): the required checks no one settles now, and the
/// ways out in order.
pub fn stuck_directive(
    p: &Project,
    pl: &Plan,
    st: &State,
    receipts: &[evidence::Receipt],
    kr: &Value,
    content: &str,
    stuck: &[(String, Vec<String>)],
) -> R<Value> {
    let _ = p;
    let k = s(kr, "id");
    let ids: Vec<String> = stuck.iter().flat_map(|(_, i)| i.clone()).collect();
    let names: Vec<String> = stuck.iter().map(|(n, _)| n.clone()).collect();
    let checks: Vec<Value> = ids
        .iter()
        .map(|id| match evidence::standing_unaccepted(st, receipts, k, id, content) {
            Some(r) => json!({"check": id, "outcome": r.outcome().unwrap_or(""), "reason": s(&r.v, "reason")}),
            None => json!({"check": id, "outcome": "", "reason": ""}),
        })
        .collect();
    let gaps: Vec<String> = stuck
        .iter()
        .map(|(n, i)| t("rerun.stuck.gap", &[("name", n), ("ids", &i.join(" or "))]))
        .collect();
    let rerun = command(k, &ids.join(","));
    let mut d = json!({"action": "decide-check", "checkpoint": k, "checks": checks,
        "gaps": gaps,
        "rerun_command": rerun,
        "steps": way_out(st, pl, receipts, k, content, &names),
        "note": t("rerun.stuck.note", &[("k", k), ("checks", &ids.join(", "))])});
    if checks.iter().any(|c| c["outcome"] != "") {
        d["accept_command"] = json!(t("rerun.accept_command", &[("k", k)]));
    }
    Ok(crate::waits::directive(
        crate::waits::Kind::Check,
        "stuck",
        k,
        &rerun,
        d,
    ))
}
