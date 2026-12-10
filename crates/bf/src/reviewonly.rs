//! A checkpoint that rests IDs on a design review alone. A design review (`idea-review`, `requirements-review`,
//! `architecture-review`, `plan-review`, `amendment-review`) judges the records of a design stage or of an
//! amendment and is settled there, under its own token. It gets no receipt at a checkpoint's content, so an ID
//! that only such a check proves can never be proven when the checkpoint closes, and nobody can settle it:
//! the verifier has no named agent check to attach, no audit round exists for a review, and the amendment's
//! token attaches only while the amendment is open.
//!
//! The plan check refuses the shape, `bf doctor` names it in a plan that already has it, `bf next` never gives
//! the check to the verifier, and the close says what to add. One rule serves all four: `only_proof`.

use crate::checks;
use crate::events::State;
use crate::plan::Plan;
use crate::store::{s, str_list};
use crate::strings::t;
use serde_json::Value;

/// One open checkpoint that lists design reviews as the only proof of some of its IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewOnly {
    pub checkpoint: String,
    /// The IDs that only design reviews prove, in the order the checkpoint proves them.
    pub ids: Vec<String>,
    /// The review checks that are their only proof, each as `X-78 (amendment-review)`.
    pub checks: Vec<String>,
}

/// The check records that are the only proof of `id` at `k`: every check the checkpoint lists that proves it
/// and is not switched off is a design review. Empty when another check proves it, when every check that proves
/// it is switched off (the close waives it then), or when no check proves it. An ID an approved amendment
/// waived is the caller's to skip (`proofs` does).
pub fn only_proof(pl: &Plan, st: Option<&State>, k: &Value, id: &str) -> Vec<String> {
    let listed = str_list(k, "checks");
    let on: Vec<&Value> = pl
        .checks
        .iter()
        .filter(|c| {
            listed.iter().any(|x| x == s(c, "id")) && str_list(c, "proves").iter().any(|x| x == id)
        })
        .filter(|c| !st.is_some_and(|st| crate::enforce::is_off(st, c)))
        .collect();
    if on.is_empty() || !on.iter().all(|c| checks::is_design_review(s(c, "named"))) {
        return vec![];
    }
    on.iter().map(|c| s(c, "id").to_string()).collect()
}

/// `X-78 (amendment-review)`: a check and the name it carries.
pub fn label(pl: &Plan, check: &str) -> String {
    format!("{check} ({})", crate::ckaudit::named_of(pl, check))
}

/// The checks of `only_proof`, joined for a sentence.
pub fn labels(pl: &Plan, checks: &[String]) -> String {
    checks
        .iter()
        .map(|c| label(pl, c))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every open checkpoint of the plan that rests IDs on design reviews alone. A closed checkpoint is left out:
/// it cannot be repaired, and it closed.
pub fn proofs(pl: &Plan, st: Option<&State>) -> Vec<ReviewOnly> {
    let waived = st.map(crate::gates::waived_ids).unwrap_or_default();
    let mut out = Vec::new();
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        if st.is_some_and(|st| st.closed.contains_key(kid)) {
            continue;
        }
        let mut found = ReviewOnly {
            checkpoint: kid.to_string(),
            ids: vec![],
            checks: vec![],
        };
        for id in str_list(k, "proves") {
            if waived.contains_key(&id) {
                continue;
            }
            let only = only_proof(pl, st, k, &id);
            if only.is_empty() {
                continue;
            }
            found.ids.push(id);
            for c in only {
                let l = label(pl, &c);
                if !found.checks.contains(&l) {
                    found.checks.push(l);
                }
            }
        }
        if !found.ids.is_empty() {
            out.push(found);
        }
    }
    out
}

/// The plan problems: one for each checkpoint that rests IDs on design reviews alone.
pub fn problems(pl: &Plan, st: Option<&State>) -> Vec<String> {
    proofs(pl, st)
        .iter()
        .map(|r| {
            t(
                "review_only.plan.problem",
                &[
                    ("checkpoint", &r.checkpoint),
                    ("ids", &r.ids.join(", ")),
                    ("checks", &r.checks.join(", ")),
                ],
            )
        })
        .collect()
}

/// The doctor's reading: whether no open checkpoint has the shape, and the note, which names each one and
/// the repair to make.
pub fn doctor(pl: &Plan, st: &State) -> (bool, String) {
    let found = proofs(pl, Some(st));
    if found.is_empty() {
        return (true, t("review_only.doctor.none", &[]));
    }
    let lines: Vec<String> = found
        .iter()
        .map(|r| {
            t(
                "review_only.doctor.line",
                &[
                    ("checkpoint", &r.checkpoint),
                    ("ids", &r.ids.join(", ")),
                    ("checks", &r.checks.join(", ")),
                ],
            )
        })
        .collect();
    (false, lines.join("; "))
}

/// The gap line for `id` of `k`, which only `checks` prove: what `bf next` and the close say instead of
/// asking for a receipt no one can write.
pub fn gap(pl: &Plan, id: &str, checks: &[String]) -> String {
    t(
        "review_only.gap",
        &[("id", id), ("checks", &labels(pl, checks))],
    )
}

/// The one step that mends it, for the IDs `ids` of `k`.
pub fn step(k: &str, ids: &[String]) -> String {
    t(
        "review_only.step",
        &[("checkpoint", k), ("ids", &ids.join(", "))],
    )
}
