//! One message of the human settles several named findings at once (R-30, D-13, D-25, S-18).
//!
//! `bf checkpoint finding --message --accept <ids> --decline <ids> --reason <why> --fix-findings <ids>
//! --quote <words>`: each id says its review, `K-1/r1.2` (a checkpoint review), `K-1/f1.2` (the review of
//! a fix) or `F-3` (a design review or an amendment's review), with an optional `<intent>:` before it.
//! Every refusal any step can give is run before the first decision is written, then the decisions are
//! taken one after the other, each by the command that always took it, all citing the one message: the
//! events carry the message's log position as `batch`, which the replay reads as leave to use it again
//! for that batch only.

use crate::checks::review as rules;
use crate::decisions::{self, Batch, Named};
use crate::events::{self, Decide};
use crate::refusal::{from_key, R};
use crate::store::{s, Project};
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
enum Fate {
    Accepted,
    Declined,
    Fix,
}

impl Fate {
    fn word(self) -> &'static str {
        match self {
            Fate::Accepted => "accepted",
            Fate::Declined => "declined",
            Fate::Fix => "fix",
        }
    }
}

/// Where a named finding lies.
#[derive(Clone, Debug)]
enum Place {
    /// A finding of a checkpoint review: the checkpoint and the word `r<round>.<number>`.
    Review { k: String },
    /// A finding of a fix's review: the checkpoint and (round, number).
    FixReview { k: String, round: u32, index: u32 },
    /// A finding record of a design review or of an amendment's review.
    Record,
}

#[derive(Clone, Debug)]
struct Pick {
    shown: String,
    plain: String,
    fate: Fate,
    place: Place,
}

fn words(list: &str) -> Vec<String> {
    list.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.to_string())
        .collect()
}

fn pair(word: &str) -> Option<(u32, u32)> {
    let (a, b) = word.split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn parse(p: &Project, word: &str, fate: Fate) -> R<Pick> {
    let bad = || from_key("findings_message.refuse.bad_id", &[("id", word)]);
    let mut rest = word;
    if let Some((intent, tail)) = word.split_once(':') {
        if intent != p.intent() {
            return Err(from_key(
                "findings_message.refuse.other_intent",
                &[("id", word), ("intent", intent)],
            ));
        }
        rest = tail;
    }
    if rest.starts_with("F-") && rest.len() > 2 {
        return Ok(Pick {
            shown: rest.to_string(),
            plain: rest.to_string(),
            fate,
            place: Place::Record,
        });
    }
    let (k, tail) = rest.split_once('/').ok_or_else(bad)?;
    if !k.starts_with("K-") {
        return Err(bad());
    }
    if let Some(w) = tail.strip_prefix('r').filter(|w| pair(w).is_some()) {
        return Ok(Pick {
            shown: format!("{k}/r{w}"),
            plain: format!("r{w}"),
            fate,
            place: Place::Review { k: k.to_string() },
        });
    }
    if let Some((round, index)) = tail.strip_prefix('f').and_then(pair) {
        return Ok(Pick {
            shown: format!("{k}/f{round}.{index}"),
            plain: format!("f{round}.{index}"),
            fate,
            place: Place::FixReview {
                k: k.to_string(),
                round,
                index,
            },
        });
    }
    Err(bad())
}

fn weight(sev: &str) -> String {
    match sev {
        "critical" | "high" | "medium" | "low" => t(&format!("cli.weight.{sev}"), &[]),
        _ => t("cli.weight.unknown", &[]),
    }
}

fn blocking_weight(sev: &str) -> bool {
    matches!(sev, "critical" | "high" | "medium")
}

/// The ways the human may write an id that says its review: `K-1/r1.2` and `K-1 r1.2`.
fn aliases(id: &str) -> Vec<String> {
    match id.split_once('/') {
        Some((k, rest)) => vec![id.to_string(), format!("{k} {rest}")],
        None => vec![id.to_string()],
    }
}

/// Every finding of the intent a message could name, by an id that says its review.
fn every_id(p: &Project, st: &events::State, plan: &crate::plan::Plan) -> R<Vec<String>> {
    let mut every: Vec<String> = Vec::new();
    for c in &plan.checkpoints {
        let k = s(c, "id");
        if k.is_empty() {
            continue;
        }
        for r in crate::ckreview::rounds(p, k)? {
            every.extend((1..=r.findings.len()).map(|i| format!("{k}/r{}.{i}", r.round)));
        }
    }
    if let Some(f) = &st.ck_fix {
        for (id, _) in crate::ckfix::open_ids(f) {
            every.push(format!("{}/{id}", f.checkpoint));
        }
    }
    every.extend(
        p.list_records(crate::schema::kind_by_name("finding"))?
            .iter()
            .map(|r| s(r, "id").to_string())
            .filter(|id| !id.is_empty()),
    );
    Ok(every)
}

fn spec_of(list: &[&Pick]) -> String {
    list.iter()
        .map(|x| x.plain.clone())
        .collect::<Vec<_>>()
        .join(",")
}

fn fix_pairs(list: &[&Pick]) -> Vec<(u32, u32)> {
    list.iter()
        .filter_map(|x| match x.place {
            Place::FixReview { round, index, .. } => Some((round, index)),
            _ => None,
        })
        .collect()
}

/// The names the open fix of `k` gives the fix-review findings of `list`, as `settle_fix` takes them.
fn fix_names(p: &Project, k: &str, list: &[&Pick]) -> R<Vec<String>> {
    let st = events::replay(p)?;
    let open = st.ck_fix.as_ref().filter(|f| f.checkpoint == k);
    Ok(fix_pairs(list)
        .into_iter()
        .map(|pair| {
            open.and_then(|f| crate::ckfix::id_of(f, pair.0, pair.1))
                .unwrap_or_else(|| format!("f{}.{}", pair.0, pair.1))
        })
        .collect())
}

/// Settle the findings the command names with the one message `quote` holds.
pub fn settle(
    p: &Project,
    accept: &str,
    decline: &str,
    reason: &str,
    follow_up: &str,
    fix: &str,
    quote: &str,
) -> R<Value> {
    let mut picks: Vec<Pick> = Vec::new();
    for (list, fate) in [
        (accept, Fate::Accepted),
        (decline, Fate::Declined),
        (fix, Fate::Fix),
    ] {
        for w in words(list) {
            let pick = parse(p, &w, fate)?;
            if picks.iter().any(|x| x.shown == pick.shown) {
                return Err(from_key(
                    "findings_message.refuse.twice",
                    &[("id", &pick.shown)],
                ));
            }
            picks.push(pick);
        }
    }
    if picks.is_empty() {
        return Err(from_key("findings_message.refuse.empty", &[]));
    }
    if quote.trim().is_empty() {
        return Err(from_key("findings_message.refuse.quote", &[]));
    }
    if picks.iter().any(|x| x.fate == Fate::Declined) && reason.trim().is_empty() {
        return Err(from_key("findings_message.refuse.reason", &[]));
    }
    // A finding of a fix's review is accepted or sent to its fix; one of a design review or an amendment's
    // review is accepted only.
    for x in &picks {
        let open = matches!(
            (x.fate, &x.place),
            (Fate::Accepted, _) | (_, Place::Review { .. }) | (Fate::Fix, Place::FixReview { .. })
        );
        if !open {
            return Err(from_key(
                "findings_message.refuse.accept_only",
                &[("id", &x.shown)],
            ));
        }
    }
    // The checks of every finding before the first one is settled: a finding that is not open, one the
    // engine had not asked about, a hold and a pick to a fix while a fix is open each refuse the whole.
    let mut bound = 0u64;
    let mut weights: BTreeMap<String, String> = BTreeMap::new();
    let mut by_review: BTreeMap<(String, Fate), Vec<&Pick>> = BTreeMap::new();
    let mut fixes: BTreeMap<String, Vec<&Pick>> = BTreeMap::new();
    let mut fix_adds: BTreeMap<String, Vec<&Pick>> = BTreeMap::new();
    let mut records: Vec<&Pick> = Vec::new();
    for x in &picks {
        match &x.place {
            Place::Review { k, .. } => by_review.entry((k.clone(), x.fate)).or_default().push(x),
            Place::FixReview { k, .. } if x.fate == Fate::Fix => {
                fix_adds.entry(k.clone()).or_default().push(x)
            }
            Place::FixReview { k, .. } => fixes.entry(k.clone()).or_default().push(x),
            Place::Record => records.push(x),
        }
    }
    let plan = crate::plan::load(p)?;
    let ks: Vec<String> = by_review
        .keys()
        .map(|(k, _)| k.clone())
        .chain(fixes.keys().cloned())
        .chain(fix_adds.keys().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for k in &ks {
        if plan.checkpoint(k).is_none() {
            return Err(from_key(
                "findings_message.refuse.unknown_checkpoint",
                &[("k", k)],
            ));
        }
    }
    let fix_ks: BTreeSet<&String> = by_review
        .iter()
        .filter(|((_, f), _)| *f == Fate::Fix)
        .map(|((k, _), _)| k)
        .chain(fix_adds.keys())
        .collect();
    if fix_ks.len() > 1 {
        return Err(from_key("findings_message.refuse.fix_many", &[]));
    }
    // For each pick to a fix: the log position its words must come after, and whether a blocking finding
    // is in it, so that the words that open or widen the fix are judged now.
    let mut fix_checks: Vec<(String, u64, bool)> = Vec::new();
    for ((k, fate), list) in &by_review {
        let (b, named) = crate::ckreview::message_check(p, k, &spec_of(list), fate.word())?;
        bound = bound.max(b);
        if *fate == Fate::Fix {
            crate::ckfix::check_clean(p, &plan, k)?;
            fix_checks.push((k.clone(), b, named.iter().any(|x| blocking_weight(&x.1))));
        }
        for (id, sev) in named {
            weights.insert(format!("{k}/{id}"), sev);
        }
    }
    for (k, list) in &fixes {
        let (b, named) = crate::accept::message_check_fix(p, k, &fix_pairs(list))?;
        bound = bound.max(b);
        for (id, sev) in named {
            weights.insert(format!("{k}/{id}"), sev);
        }
    }
    for (k, list) in &fix_adds {
        let (b, named) = crate::accept::message_check_fix(p, k, &fix_pairs(list))?;
        bound = bound.max(b);
        fix_checks.push((k.clone(), b, true));
        for (id, sev) in named {
            weights.insert(format!("{k}/{id}"), sev);
        }
    }
    let mut subjects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !records.is_empty() {
        let ids: Vec<String> = records.iter().map(|x| x.plain.clone()).collect();
        let (b, _) = rules::accept_bound(p, &ids)?;
        bound = bound.max(b);
        for id in &ids {
            let rec = p.require_record(id)?;
            weights.insert(id.clone(), s(&rec, "severity").to_string());
            let subject = if s(&rec, "amendment").is_empty() {
                s(&rec, "gate").to_string()
            } else {
                s(&rec, "amendment").to_string()
            };
            subjects.entry(subject).or_default().push(id.clone());
        }
    }
    // What the human gave with the accepts of the message, one reason or follow-up for all of them, checked
    // before anything is written (D-205). A message that only declines or sends to a fix needs none.
    let why = if picks.iter().any(|x| x.fate == Fate::Accepted) {
        Some(crate::unitaccept::why::read(
            p,
            &t("accept_why.form.message", &[]),
            reason,
            follow_up,
        )?)
    } else {
        None
    };
    // The words: every id of the message is what they are read as, every other finding of the intent is
    // one they may not name instead (D-52, TH-6). Each id says its review, so a finding of another
    // checkpoint with the same number is another finding.
    let read_as: Vec<String> = picks.iter().map(|x| x.shown.clone()).collect();
    let picked_plain: BTreeSet<&str> = picks.iter().map(|x| x.plain.as_str()).collect();
    let st = events::require_chain(p)?;
    let every = every_id(p, &st, &plan)?;
    let plain_of = |q: &str| q.split_once('/').map(|(_, w)| w.to_string());
    // The plain number stands for a finding only where no other finding of the intent has it too.
    let ambiguous = |plain: &str| {
        every
            .iter()
            .filter(|q| plain_of(q).as_deref() == Some(plain))
            .count()
            > 1
    };
    let read_named: Vec<Named> = picks
        .iter()
        .map(|x| {
            let mut alts = aliases(&x.shown);
            alts.retain(|a| *a != x.shown);
            if x.plain != x.shown && !ambiguous(&x.plain) {
                alts.push(x.plain.clone());
            }
            Named::id_with(&x.shown, alts)
        })
        .collect();
    let mut others: Vec<Named> = Vec::new();
    for q in &every {
        if read_as.contains(q) {
            continue;
        }
        let mut alts = aliases(q);
        alts.retain(|a| a != q);
        if let Some(plain) = plain_of(q) {
            if !picked_plain.contains(plain.as_str()) {
                alts.push(plain);
            }
        }
        others.push(Named::id_with(q, alts));
    }
    let judging = || decisions::Judging {
        read_as: read_named.clone(),
        others: others.clone(),
        ..decisions::Judging::default()
    };
    // The words that open or widen a fix are judged before anything is written.
    for (_, b, blocking) in &fix_checks {
        if *blocking {
            decisions::decide_turn_in(
                p,
                &st,
                *b,
                Decide::Approve,
                decisions::Kind::Fix,
                quote,
                judging(),
            )?;
        }
    }
    let (turn, _) = decisions::decide_turn_in(
        p,
        &st,
        bound,
        Decide::Approve,
        decisions::Kind::Finding,
        quote,
        judging(),
    )?;
    let batch = Batch {
        turn,
        read_as: read_as.clone(),
        read_named,
        others,
    };
    let mut done: Vec<Value> = Vec::new();
    let result = decisions::with_batch(batch, || -> R<()> {
        // The findings of design reviews and amendments' reviews, one event for each subject.
        for (subject, ids) in &subjects {
            let turn = rules::check_accept(p, ids, quote)?;
            events::append(
                p,
                rules::ACCEPT_EVENT,
                json!({"subject": subject, "ids": ids, "turn": turn, "quote": quote.trim(),
                       "reason": why.as_ref().map(|w| w.stored()).unwrap_or_default(), "read_as": ids}),
            )?;
            for id in ids {
                let mut rec = p.require_record(id)?;
                rec["outcome"] = json!("accepted");
                if let Some(w) = &why {
                    w.keep(&mut rec);
                }
                p.write_record(&rec)?;
            }
            p.write_guard()?;
        }
        // The findings of fixes' reviews.
        for (k, list) in &fixes {
            let _lock = crate::lock::engine(p, &t("findings_message.lock.settle", &[("k", k)]))?;
            let stored = why.as_ref().map(|w| w.stored()).unwrap_or_default();
            let v = crate::accept::settle_fix(p, k, &fix_names(p, k, list)?, quote, &stored)?;
            done.push(json!({"checkpoint": k, "result": v}));
        }
        // Accepts and declines of checkpoint reviews, then the pick to a fix last: a fix open for the
        // pick is no hold for the decisions that went before it.
        for ((k, fate), list) in &by_review {
            if *fate == Fate::Fix {
                continue;
            }
            let v = crate::ckreview::settle(
                p,
                k,
                &spec_of(list),
                fate.word(),
                reason,
                if *fate == Fate::Declined {
                    ""
                } else {
                    follow_up
                },
                quote,
            )?;
            done.push(json!({"checkpoint": k, "result": v}));
        }
        for ((k, fate), list) in &by_review {
            if *fate != Fate::Fix {
                continue;
            }
            let v = crate::ckreview::fix_chosen(p, k, &spec_of(list), quote)?;
            done.push(json!({"checkpoint": k, "result": v}));
        }
        for (k, list) in &fix_adds {
            let v = crate::ckreview::fix_chosen(p, k, &fix_names(p, k, list)?.join(","), quote)?;
            done.push(json!({"checkpoint": k, "result": v}));
        }
        Ok(())
    });
    result?;
    p.write_guard()?;
    let st = events::require_chain(p)?;
    let mut rows: Vec<Value> = Vec::new();
    for x in &picks {
        let sev = weights.get(&x.shown).cloned().unwrap_or_default();
        let sev = if sev.is_empty() {
            weights.get(&x.plain).cloned().unwrap_or_default()
        } else {
            sev
        };
        rows.push(json!({
            "id": x.shown,
            "weight": sev,
            "fate": match x.fate { Fate::Accepted => "accepted", Fate::Declined => "declined", Fate::Fix => "to_fix" },
            "reason": if x.fate == Fate::Declined { reason.trim() } else { "" },
            "accept_reason": if x.fate == Fate::Accepted { why.as_ref().map(|w| w.reason.clone()).unwrap_or_default() } else { String::new() },
            "follow_up": if x.fate == Fate::Accepted { why.as_ref().map(|w| w.follow_up.clone()).unwrap_or_default() } else { String::new() },
        }));
    }
    // What each checkpoint waits for now: the open findings that stop it from closing.
    let mut now: Vec<Value> = Vec::new();
    for k in &ks {
        let rs = crate::ckreview::rounds(p, k)?;
        let open = crate::ckreview::open_blocking(&st, k, &rs).len();
        now.push(json!({"checkpoint": k, "open": open}));
    }
    // A finding that left an open fix is named once, with the line of the checkpoint's fix once.
    let mut left: BTreeMap<String, bool> = BTreeMap::new();
    for d in &done {
        let r = &d["result"];
        if r.get("fix_open").is_some() {
            let k = d["checkpoint"].as_str().unwrap_or("").to_string();
            let last = r["fix_ended"] == true || r["phase"] == "review";
            let e = left.entry(k).or_insert(false);
            *e = *e || last;
        }
    }
    let mut left_fix: Vec<Value> = Vec::new();
    for (k, last) in left {
        let ids: Vec<&str> = picks
            .iter()
            .filter(|x| {
                matches!(&x.place, Place::Review { k: pk } if *pk == k) && x.fate != Fate::Fix
            })
            .map(|x| x.shown.as_str())
            .collect();
        if ids.is_empty() {
            continue;
        }
        left_fix.push(json!({"checkpoint": k, "ids": ids.join(", "), "last": last}));
    }
    let words_named_ids = picks.iter().all(|x| {
        quote.contains(&x.shown)
            || match &x.place {
                Place::Review { k } | Place::FixReview { k, .. } => {
                    quote.contains(k.as_str()) && quote.contains(&x.plain)
                }
                Place::Record => false,
            }
    });
    let ctx = p.space().to_string();
    Ok(json!({
        "space": ctx, "intent": p.intent(), "settled": rows,
        "read_as": picks.iter().map(|x| x.shown.clone()).collect::<Vec<_>>(),
        "quote": quote.trim(), "turn": turn, "now": now, "left_fix": left_fix,
        "words_named_ids": words_named_ids,
        "done": done,
    }))
}

/// The lines of the command's output (S-18).
pub fn text(v: &Value) -> String {
    let named_ids = v["words_named_ids"] == true;
    let mut out = vec![t(
        "cli.findings.context",
        &[("intent", s(v, "intent")), ("space", s(v, "space"))],
    )];
    for r in v["settled"].as_array().into_iter().flatten() {
        let what = match s(r, "fate") {
            "accepted" => {
                let mut what = t("cli.findings.accepted", &[]);
                for l in crate::unitaccept::why::lines(s(r, "accept_reason"), s(r, "follow_up")) {
                    what.push_str(&t("cli.findings.accepted_why", &[("line", &l)]));
                }
                what
            }
            "declined" => t("cli.findings.declined", &[("reason", s(r, "reason"))]),
            _ => t("cli.findings.to_fix", &[]),
        };
        out.push(t(
            "cli.findings.row",
            &[
                ("id", s(r, "id")),
                ("weight", &weight(s(r, "weight"))),
                ("what", &what),
            ],
        ));
    }
    for l in v["left_fix"].as_array().into_iter().flatten() {
        out.push(t(
            "cli.findings.left_fix",
            &[("id", s(l, "ids")), ("k", s(l, "checkpoint"))],
        ));
        if l["last"] == true {
            out.push(t("cli.findings.last_decided", &[("k", s(l, "checkpoint"))]));
        }
    }
    if !named_ids {
        let ids: Vec<&str> = v["read_as"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
            .collect();
        out.push(t("cli.findings.read_as", &[("ids", &ids.join(", "))]));
    }
    out.push(t("cli.decision.quote", &[("quote", s(v, "quote"))]));
    for n in v["now"].as_array().into_iter().flatten() {
        out.push(t(
            "cli.findings.now",
            &[
                ("k", s(n, "checkpoint")),
                ("open", &n["open"].as_u64().unwrap_or(0).to_string()),
            ],
        ));
    }
    out.join("\n")
}
