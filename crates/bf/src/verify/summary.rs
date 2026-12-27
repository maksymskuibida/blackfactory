//! What is known about the newest verification, for `bf verify show`, for the ledger and status views, and for
//! the page of the final gate. It reads what the log and the receipts say and what the deciding function
//! says; it decides nothing.

use crate::evidence::Receipt;
use crate::flow::decide::{decide, Ev, Standing};
use crate::flowcmd::events::VERIFY_STARTED;
use crate::flowcmd::gather::{gather, gather_any, Gathered, Want};
use crate::refusal::{err, R};
use crate::state::checks::{Book, Lack};
use crate::statecache::Cx;
use crate::strings::t;
use crate::util::rfc3339;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

/// One named receipt as the page tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub id: String,
    pub name: String,
    pub command: String,
    pub exit: Option<i64>,
    pub sealed: bool,
    /// The runs under the same name in the same verification that failed.
    pub failed: Vec<String>,
    /// What became of its check since, in words; empty while it stands.
    pub since: String,
}

/// One promise in the newest verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result_ {
    pub id: String,
    /// `None` when the verification says nothing about this promise.
    pub passed: Option<bool>,
    pub proven: bool,
    pub said: String,
    pub steps: String,
    pub proof: Vec<Proof>,
}

/// The newest verification that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub n: u64,
    pub asker: String,
    pub holder: String,
    pub current: bool,
    pub passing: bool,
    /// There was no promise, so nothing was verified.
    pub of_nothing: bool,
    /// When the holder's session first met the engine here; `None` when that is not known.
    pub first_seen: Option<u64>,
    /// (repository, commit, hash of files).
    pub content: Vec<(String, String, String)>,
    pub results: Vec<Result_>,
    /// What the checks could not see because it was not on the machine, in words.
    pub gaps: Vec<String>,
    /// What was missing at the start in a repository that no receipt of the record is about.
    pub gaps_at_start: Vec<String>,
    /// Every run of this verification that failed, whatever its name: the receipt, the name and the command.
    pub failed_runs: Vec<(String, String, String)>,
}

fn proof_of(id: &str, receipts: &[Receipt], checks: &Book) -> Proof {
    let found = receipts.iter().find(|r| r.id() == id);
    let text = |k: &str| {
        found
            .and_then(|r| r.v.get(k))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                other => other.to_string(),
            })
            .unwrap_or_default()
    };
    let failed_beside = |r: &Receipt| {
        let same = |k: &str| found.is_some_and(|f| f.v.get(k) == r.v.get(k));
        r.seal_ok
            && r.id() != id
            && r.v["exit"].as_i64() != Some(0)
            && ["check", "verification", "intent", "repo"]
                .into_iter()
                .all(same)
    };
    Proof {
        id: id.to_string(),
        name: text("check"),
        command: text("command"),
        exit: found.and_then(|r| r.v.get("exit")).and_then(|v| v.as_i64()),
        sealed: found.is_some_and(|r| r.seal_ok),
        failed: receipts
            .iter()
            .filter(|r| failed_beside(r))
            .map(|r| r.id().to_string())
            .collect(),
        since: match found.map(|r| checks.of_receipt(r)) {
            Some(Err(Lack::Gone)) => t("verify.final.check_gone", &[]),
            Some(Err(Lack::Contested)) => t("verify.final.check_contested", &[]),
            _ => String::new(),
        },
    }
}

/// The sealed receipts of the runs of verification `n` that did not end well.
fn failed_runs(n: u64, receipts: &[Receipt]) -> Vec<(String, String, String)> {
    let verification = name_of(n);
    let is_failed = |r: &&Receipt| {
        r.seal_ok
            && r.is_run()
            && r.v["verification"] == verification.as_str()
            && r.v["exit"].as_i64() != Some(0)
    };
    let command = |r: &Receipt| r.v["command"].as_str().unwrap_or("").to_string();
    let failed = receipts.iter().filter(is_failed);
    failed
        .map(|r| (r.id().to_string(), r.check().to_string(), command(r)))
        .collect()
}

/// The newest verification that counts, with what its record says of each promise. `raw` is the log as
/// written, for the words and receipts that the typed events do not carry.
pub fn of(
    g: &Gathered,
    standing: &Standing,
    raw: &[Value],
    receipts: &[Receipt],
) -> Option<Summary> {
    let v = standing.verification.as_ref()?;
    let n = v.n;
    let (content, items) = g.log.events.iter().rev().find_map(|e| match e {
        Ev::VerifyRecorded {
            n: m,
            content,
            items,
            ..
        } if *m == n => Some((content, items)),
        _ => None,
    })?;
    let line = raw
        .iter()
        .rev()
        .find(|e| e["kind"] == "verify.recorded" && e["n"].as_u64() == Some(n));
    let written = |id: &str| -> Option<&Value> {
        line?
            .get("items")?
            .as_array()?
            .iter()
            .find(|i| i["id"].as_str() == Some(id))
    };
    let checks = crate::state::checks::fold(raw);
    let results = g
        .promises
        .iter()
        .map(|p| {
            let item = items.iter().find(|i| i.id == p.id);
            let w = written(&p.id);
            let text = |k: &str| {
                w.and_then(|w| w[k].as_str())
                    .unwrap_or_default()
                    .to_string()
            };
            Result_ {
                id: p.id.clone(),
                passed: item.map(|i| i.pass),
                proven: item.is_some_and(|i| i.receipts_ok),
                said: text("said"),
                steps: text("steps"),
                proof: w
                    .and_then(|w| w["receipts"].as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .map(|id| proof_of(id, receipts, &checks))
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect();
    // Each receipt says it for its run. The start says it for a repository that nothing was run in.
    let named: HashSet<&str> = line
        .and_then(|l| l["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|i| i["receipts"].as_array())
        .flatten()
        .filter_map(|x| x.as_str())
        .collect();
    let named = |r: &&Receipt| r.seal_ok && named.contains(r.id());
    let runs: Vec<&Receipt> = receipts.iter().filter(named).collect();
    let gaps = runs.iter().filter_map(|r| r.v["gaps"].as_str());
    let gaps: BTreeSet<&str> = gaps.flat_map(|x| x.split("; ")).collect();
    let started = raw
        .iter()
        .find(|e| e["kind"] == VERIFY_STARTED && e["n"].as_u64() == Some(n));
    let at_start = started.and_then(|e| e["gaps"].as_array());
    let not_run = |of: &&Value| runs.iter().all(|r| r.v["repo"] != of["repo"]);
    let at_start = at_start.into_iter().flatten().filter(not_run);
    let at_start = at_start.filter_map(|of| of["gaps"].as_array()).flatten();
    let at_start = at_start.filter_map(|x| x.as_str());
    Some(Summary {
        n,
        asker: v.asker.clone(),
        holder: v.holder.clone(),
        current: v.current,
        passing: v.passing,
        of_nothing: v.of_nothing,
        first_seen: line.and_then(|l| l["first_seen"].as_u64()),
        content: content
            .repos
            .iter()
            .map(|r| (r.repo.clone(), r.commit.clone(), r.files_hash.clone()))
            .collect(),
        results,
        gaps: gaps
            .into_iter()
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect(),
        gaps_at_start: at_start.map(str::to_string).collect(),
        failed_runs: failed_runs(n, receipts),
    })
}

/// Gather the facts as they are now and give the newest verification that counts.
pub fn current(cx: &mut Cx) -> R<Option<Summary>> {
    let g = gather_any(cx, Want { content: true })?;
    summed(cx, &g)
}

fn summed(cx: &mut Cx, g: &Gathered) -> R<Option<Summary>> {
    let standing = decide(&g.input());
    let raw = cx.log_lines()?;
    cx.renew()?;
    let receipts = cx.receipts()?;
    Ok(of(g, &standing, &raw, &receipts))
}

/// The number in the name of a verification: `V-3` or `3`.
pub fn number(asked: &str) -> Option<u64> {
    asked.strip_prefix("V-").unwrap_or(asked).parse().ok()
}

/// The verification named `V-n`, whether or not a newer one counts: the deciding function is asked with the
/// records of the other verifications left out.
pub fn numbered(cx: &mut Cx, asked: &str) -> R<Summary> {
    let n = number(asked);
    let mut g = gather(cx, None, Want { content: true })?;
    let started = |e: &Ev| matches!(e, Ev::VerifyStarted { n: m, .. } if Some(*m) == n);
    let is_started = g.log.events.iter().any(started);
    let recorded = |e: &Ev| matches!(e, Ev::VerifyRecorded { n: m, .. } if Some(*m) == n);
    let gone = |e: &Ev| matches!(e, Ev::VerifyAbandoned { n: m, .. } if Some(*m) == n);
    let is_abandoned = g.log.events.iter().any(gone);
    let is_recorded = g.log.events.iter().any(recorded);
    g.log
        .events
        .retain(|e| !matches!(e, Ev::VerifyRecorded { .. }) || recorded(e));
    let why = match (is_started, is_recorded) {
        (false, _) => "verify.show.not_started",
        (true, false) if is_abandoned => "verify.show.abandoned",
        (true, false) => "verify.show.not_recorded",
        (true, true) => match summed(cx, &g)? {
            Some(found) => return Ok(found),
            None => "verify.show.not_counted",
        },
    };
    Err(err(t(why, &[("asked", asked)])))
}

/// The name of a verification.
pub fn name(s: &Summary) -> String {
    name_of(s.n)
}

fn name_of(n: u64) -> String {
    ["V", &n.to_string()].join("-")
}

/// What the checks could not see, as one sentence for the top of the page; empty when nothing was missing.
pub(crate) fn caution(s: &Summary) -> String {
    let said = |key: &str, gaps: &[String]| match gaps.is_empty() {
        true => None,
        false => Some(t(key, &[("gaps", &gaps.join("; "))])),
    };
    let ran = said("verify.final.gaps", &s.gaps);
    let all = ran
        .into_iter()
        .chain(said("verify.final.gaps_at_start", &s.gaps_at_start));
    all.collect::<Vec<_>>().join(" ")
}

/// The words of `bf verify show`.
pub fn text(s: Option<&Summary>) -> String {
    let Some(s) = s else {
        return t("verify.show.none", &[]);
    };
    let state = t(
        if s.current {
            "verify.final.current"
        } else {
            "verify.final.stale"
        },
        &[],
    );
    let verdict = t(
        if s.passing && s.of_nothing {
            "verify.show.nothing"
        } else if s.passing {
            "verify.show.passing"
        } else {
            "verify.show.not_passing"
        },
        &[],
    );
    let mut lines = vec![t(
        "verify.show.line",
        &[
            ("n", &s.n.to_string()),
            ("state", &state),
            ("verdict", &verdict),
            ("holder", &s.holder),
            ("asker", &s.asker),
        ],
    )];
    for r in &s.results {
        lines.push(t(
            "verify.show.item",
            &[
                ("id", &r.id),
                ("result", &result_word(r)),
                ("said", &r.said),
            ],
        ));
    }
    lines.push(first_seen_line(s));
    lines.join("\n")
}

/// The summary as the views read it.
pub fn json(s: Option<&Summary>) -> Value {
    let Some(s) = s else {
        return json!({"verification": null});
    };
    json!({
        "verification": format!("V-{}", s.n),
        "asker": s.asker,
        "holder": s.holder,
        "current": s.current,
        "passing": s.passing,
        "of_nothing": s.of_nothing,
        "first_seen": s.first_seen,
        "gaps": s.gaps,
        "gaps_at_start": s.gaps_at_start,
        "failed_runs": s.failed_runs.iter().map(|(id, name, command)| json!({
            "id": id, "name": name, "command": command,
        })).collect::<Vec<_>>(),
        "content": s.content.iter().map(|(repo, commit, files)| json!({
            "repo": repo, "commit": commit, "files_hash": files,
        })).collect::<Vec<_>>(),
        "results": s.results.iter().map(|r| json!({
            "id": r.id, "passed": r.passed, "proven": r.proven, "said": r.said, "steps": r.steps,
            "receipts": r.proof.iter().map(|p| json!({
                "id": p.id, "name": p.name, "command": p.command, "exit": p.exit, "sealed": p.sealed, "failed_runs": p.failed,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn first_seen_line(s: &Summary) -> String {
    match s.first_seen {
        Some(secs) => t("verify.final.first_seen", &[("when", &rfc3339(secs))]),
        None => t("verify.final.first_seen_unknown", &[]),
    }
}

pub(crate) fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

pub(crate) fn proof_line(p: &Proof) -> String {
    let exit = p.exit.map_or_else(|| "?".to_string(), |e| e.to_string());
    let sealed = t(
        if p.sealed {
            "verify.final.sealed"
        } else {
            "verify.final.not_sealed"
        },
        &[],
    );
    let mut line = t(
        "verify.final.proof",
        &[
            ("id", &p.id),
            ("name", &p.name),
            ("command", &p.command),
            ("exit", &exit),
            ("sealed", &sealed),
        ],
    );
    if !p.since.is_empty() {
        line.push(' ');
        line.push_str(&p.since);
    }
    if !p.failed.is_empty() {
        let failed = [("name", p.name.as_str()), ("ids", &p.failed.join(", "))];
        line.push(' ');
        line.push_str(&t("verify.final.failed_runs", &failed));
    }
    line
}

/// The word for the result of one promise.
pub(crate) fn result_word(r: &Result_) -> String {
    t(
        match (r.passed, r.proven) {
            (None, _) => "verify.show.unchecked",
            (Some(true), true) => "verify.show.pass",
            (Some(true), false) => "verify.show.unproven",
            (Some(false), _) => "verify.show.fail",
        },
        &[],
    )
}
