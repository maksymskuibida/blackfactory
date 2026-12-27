//! `bf verify record`: take the verifier's results file, gather the facts about it (who, the folders, the
//! receipts), ask the deciding function and write what it allows. A failing verification is always
//! recorded. The function says every "no"; this module adds no rule.

use super::checkout;
use super::content::{self, Place};
use super::kept;
use super::proof::{self, Wanted};
use super::results::{self, Said};
use super::tokens;
use crate::context::caller::Caller;
use crate::evidence::Receipt;
use crate::flow::decide::{answer, decide, Answer, Content, Ev, Input, Reason, Try};
use crate::flow::fingerprint::{promise_set_hash, Promise};
use crate::flowcmd::events::{verify_recorded, CHECKS, VERIFY_ABANDONED, VERIFY_RECORDED};
use crate::flowcmd::gather::{gather, Want};
use crate::flowcmd::reasons::refusal;
use crate::flowcmd::token;
use crate::refusal::{err, from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::json;
use std::path::Path;

/// What the verifier handed in.
pub struct Handed<'a> {
    pub token: &'a str,
    pub file: &'a Path,
    /// The folders: `NAME=PATH` for a repository, or one bare `PATH` when the project has one repository.
    pub dirs: &'a [String],
}

/// What `bf verify record` did.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub n: u64,
    pub items: usize,
    /// The ids that did not pass with their proof.
    pub failed: Vec<String>,
    /// One sentence for each thing that keeps the verification from passing.
    pub why: Vec<String>,
    /// One sentence for each thing that is wrong with the receipts and the evidence of the intent.
    pub kept: Vec<String>,
    /// Every promise passed with sealed receipts or steps.
    pub passing: bool,
    /// There was no promise, so nothing was verified.
    pub of_nothing: bool,
    /// The recorded content is the one now and the promises are the ones now.
    pub current: bool,
    /// Each repository with the commit it ran on.
    pub commits: Vec<(String, String)>,
}

/// The folders the verifier named, as repositories. A project with one repository may leave the folder out;
/// with several every one is named, so that no main checkout is taken for the verifier's by accident.
fn places(p: &Project, dirs: &[String]) -> R<Vec<Place>> {
    if p.repos.len() > 1 {
        let named = content::named_dirs(p, dirs)?;
        let missing: Vec<&str> = p
            .repos
            .iter()
            .filter(|r| !named.iter().any(|o| o.repo == r.name))
            .map(|r| r.name.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(from_key(
                "verify.record.missing_repos",
                &[("repos", &missing.join(", "))],
            ));
        }
    }
    content::places_of(p, dirs)
}

/// The "no" for a token of verification `n` that is not held any more: it was used, the verification was given up, or a
/// newer start took it.
fn token_gone(lines: &[serde_json::Value], n: u64) -> Fail {
    let recorded = lines
        .iter()
        .any(|e| e["kind"] == VERIFY_RECORDED && e["n"].as_u64() == Some(n));
    if recorded {
        return refused(n, &[Reason::AlreadyRecorded]);
    }
    let given_up = lines
        .iter()
        .any(|e| e["kind"] == VERIFY_ABANDONED && e["n"].as_u64() == Some(n));
    from_key(
        match given_up {
            true => "verify.record.given_up",
            false => "verify.record.superseded",
        },
        &[("verification", &format!("V-{n}"))],
    )
}

fn refused(n: u64, reasons: &[Reason]) -> Fail {
    refusal(
        t("verify.record.refused", &[("n", &n.to_string())]),
        t("verify.record.worked_when", &[]),
        reasons,
    )
}

pub fn record(cx: &mut Cx, caller: &Caller, handed: &Handed) -> R<Recorded> {
    let p = cx.project().clone();
    let text = std::fs::read_to_string(handed.file).map_err(|e| {
        err(t(
            "verify.record.no_file",
            &[
                ("file", &handed.file.display().to_string()),
                ("e", &e.to_string()),
            ],
        ))
    })?;
    let file_name = handed.file.display().to_string();
    let said = results::read(&file_name, &text).map_err(|e| results::fail(&e))?;
    let places = places(&p, handed.dirs)?;
    let folder = content::folder_content(&places)?;
    let g = gather(cx, None, Want { content: false })?;
    let asker_of = |n: u64| {
        let asked = g.log.events.iter().find_map(|e| match e {
            Ev::VerifyStarted { n: m, asker, .. } if *m == n => Some(asker.clone()),
            _ => None,
        });
        asked.unwrap_or_default()
    };
    let started: Vec<(u64, &Content)> = g
        .log
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::VerifyStarted { n, content, .. } => Some((*n, content)),
            _ => None,
        })
        .collect();
    // The token names the verification. A token that names none still gets the function's answer, about
    // the newest verification started, so the "no" is the function's.
    let lines = cx.log_lines()?;
    let ended = token::ended_by_archive(&p, &lines);
    let by_token = tokens::open_in(&lines, &ended, handed.token);
    if by_token.is_none() {
        if let Some(gone) = tokens::issued_for(&lines, handed.token) {
            return Err(token_gone(&lines, gone));
        }
    }
    let n = by_token
        .or_else(|| started.iter().map(|(n, _)| *n).max())
        .unwrap_or(0);
    let holds = by_token.is_some();
    let who = caller.who();
    let input = Input {
        events: &g.log.events,
        promises: &g.promises,
        content: &folder,
        mode: g.mode,
    };
    let attempt = Try::RecordVerify {
        n,
        holder: who.clone(),
        holds_token: holds,
        folder: folder.clone(),
    };
    if let Answer::No(reasons) = answer(&input, &attempt) {
        return Err(refused(n, &reasons));
    }
    let start_content = started
        .iter()
        .find(|(m, _)| *m == n)
        .map_or_else(|| folder.clone(), |(_, c)| (*c).clone());
    let verification = format!("V-{n}");
    let intent = p.layout.intent.clone().unwrap_or_default();
    let asker = asker_of(n);
    // The receipts are read, the token is looked at again, and the line that ends it is written, all under the lock of the log: two
    // records at once are one.
    let (receipts, items, checks) = {
        let mut log = crate::lock::guards::intent_log(cx, &t("verify.record.lock", &[]))?;
        let lines = log.log_lines()?;
        if tokens::open_in(&lines, &ended, handed.token) != Some(n) {
            return Err(token_gone(&lines, n));
        }
        let receipts = log.receipts()?;
        let checks = crate::state::checks::fold(&lines);
        let wanted = Wanted {
            intent: &intent,
            verification: &verification,
            content: &start_content,
            checks: &checks,
            holder: &who,
            asker: &asker,
        };
        let items = proof::items(&said, &wanted, &receipts);
        let set_hash = promise_set_hash(&g.promises);
        let mut payload = verify_recorded(n, &who, true, &folder, &set_hash, &items);
        payload["items"] = json!(said
            .iter()
            .zip(&items)
            .map(|(s, i)| json!({
                "id": i.id, "pass": i.pass, "receipts_ok": i.receipts_ok,
                "said": s.sentence, "receipts": s.receipts, "steps": s.steps,
            }))
            .collect::<Vec<_>>());
        payload[CHECKS] = json!(proof::lines_counted(&said, &wanted, &receipts));
        payload["first_seen"] = match crate::session::files::read(&p, &caller.session) {
            Ok(Some(f)) if f.first_seen > 0 => json!(f.first_seen),
            _ => json!("unknown"),
        };
        payload["agent_type"] = json!(caller.agent_type);
        log.append(vec![crate::events::Item::new(VERIFY_RECORDED, payload)])?;
        (receipts, items, checks)
    };
    let wanted = Wanted {
        intent: &intent,
        verification: &verification,
        content: &start_content,
        checks: &checks,
        holder: &who,
        asker: &asker,
    };
    checkout::over(&p, n);
    let after = gather(cx, None, Want { content: false })?;
    let standing = decide(&Input {
        events: &after.log.events,
        promises: &after.promises,
        content: &folder,
        mode: after.mode,
    });
    let state = standing.verification;
    let kept = kept::look(&p, &cx.log_lines()?, &receipts).sentences();
    let commits = start_content.repos.iter();
    let commits = commits.map(|r| (r.repo.clone(), r.commit.clone()));
    Ok(Recorded {
        n,
        commits: commits.collect(),
        why: reasons(&said, &g.promises, &wanted, &receipts),
        kept,
        items: items.len(),
        failed: items
            .iter()
            .filter(|i| !(i.pass && i.receipts_ok))
            .map(|i| i.id.clone())
            .collect(),
        passing: state.as_ref().is_some_and(|v| v.n == n && v.passing),
        of_nothing: state.as_ref().is_some_and(|v| v.n == n && v.of_nothing),
        current: state.as_ref().is_some_and(|v| v.n == n && v.current),
    })
}

/// Why the results do not pass, one sentence for each thing: a promise without exactly one item, an id that is
/// no promise, a proof that does not count. An item the verifier failed says it itself.
fn reasons(
    said: &[Said],
    promises: &[Promise],
    wanted: &Wanted,
    receipts: &[Receipt],
) -> Vec<String> {
    let mut why = Vec::new();
    for p in promises {
        let key = match said.iter().filter(|s| s.id == p.id).count() {
            0 => "verify.record.why.missing",
            1 => continue,
            _ => "verify.record.why.repeated",
        };
        why.push(t(key, &[("id", &p.id)]));
    }
    for s in said {
        if !promises.iter().any(|p| p.id == s.id) {
            why.push(t("verify.record.why.unknown", &[("id", &s.id)]));
        }
        if !s.pass {
            why.push(t(
                "verify.record.why.failed",
                &[("id", &s.id), ("said", &s.sentence)],
            ));
        }
        if s.receipts.is_empty() && s.steps.trim().is_empty() {
            why.push(t("verify.record.why.no_proof", &[("id", &s.id)]));
        }
        for r in &s.receipts {
            if let Some(fault) = proof::fault_of(r, s.pass, wanted, receipts) {
                why.push(t(fault.key(), &[("id", &s.id), ("receipt", r)]));
            }
        }
    }
    why
}
