//! `bf verify start`: ask the deciding function whether a verification may start, then give out the
//! verifier's token and the brief. The function says every "no"; this module adds no rule.

use super::brief::{self, Line, State};
use super::checkout;
use super::content;
use crate::context::caller::Caller;
use crate::flow::decide::{answer, decide, Answer, ChangeKind, Content, Ev, Note, Standing, Try};
use crate::flow::fingerprint::{promise_set_hash, Promise};
use crate::flowcmd::events::{verify_started, VERIFY_STARTED};
use crate::flowcmd::gather::{gather, gather_log, Gathered, Want};
use crate::flowcmd::openlist::kept_text;
use crate::flowcmd::reasons::refusal;
use crate::flowcmd::snapshot::take;
use crate::flowcmd::token;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;

/// What `bf verify start` did.
#[derive(Clone, Debug)]
pub struct Started {
    pub n: u64,
    pub token: String,
    /// The brief, as text.
    pub brief: String,
    pub promises: usize,
    /// What the checkout of the checks will lack, in words.
    pub gaps: Vec<String>,
    /// The asker's folder holds files that are not committed.
    pub dirty: bool,
    /// A sentence for each folder on a commit that the trunk has gone on from. The command fills it in.
    pub old: Vec<String>,
}

pub fn start(cx: &mut Cx, caller: &Caller, dirs: &[String]) -> R<Started> {
    let p = cx.project().clone();
    let g = gather(cx, None, Want { content: false })?;
    let input = g.input();
    let who = caller.who();
    if let Answer::No(reasons) = answer(&input, &Try::StartVerify { asker: who.clone() }) {
        return Err(refusal(
            t("verify.start.refused", &[]),
            t("verify.start.worked_when", &[]),
            &reasons,
        ));
    }
    let places = content::places_of(&p, dirs)?;
    let at_start = content::started_content(&places)?;
    let gaps = checkout::gaps_of(&p, &at_start.repos)?;
    let lacks = at_start.repos.iter().zip(&gaps);
    let lacks: Vec<_> = lacks
        .map(|(r, gaps)| serde_json::json!({"repo": r.repo, "gaps": gaps}))
        .collect();
    let gaps = gaps.concat();
    let now = content::into_content(content::now(&places)?, true);
    let dirty = !at_start.same_as(&now);
    let standing = decide(&input);
    let snaps = take(&g.pages).map_err(|e| crate::flowcmd::gather::parse_refusal(&e))?;
    let lines: Vec<Line> = g
        .promises
        .iter()
        .map(|promise| Line {
            id: promise.id.clone(),
            text: snaps
                .iter()
                .find(|s| s.id == promise.id && s.fp == promise.fp)
                .map(|s| s.text.clone())
                .unwrap_or_else(|| promise.text.clone()),
            state: state_of(&g, &standing, promise),
        })
        .collect();
    let removed: Vec<(String, String)> = standing
        .open_changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Removed)
        .map(|c| {
            (
                c.id.clone(),
                approved_text(&g, &c.id, c.approved.as_deref()),
            )
        })
        .collect();
    let token = token::fresh()?;
    let mut payload = verify_started(0, &who, &at_start, &promise_set_hash(&g.promises));
    payload[crate::events::TOKEN_HASH] = serde_json::json!(token::hash(&token));
    payload["judge_mode"] = serde_json::json!(format!("{:?}", standing.mode).to_lowercase());
    payload["gaps"] = serde_json::json!(lacks);
    let n = append_numbered(cx, payload)?;
    crate::project::runs::forget_old_tokens(&p);
    checkout::sweep(&p, None);
    let intent = p.layout.intent.clone().unwrap_or_default();
    let book = super::checks::book(cx)?;
    let standing_checks = book.standing().map(|c| super::checks::said(&p, c));
    let checks: Vec<String> = standing_checks.collect();
    let brief = brief::text(&brief::Brief {
        n,
        intent: &intent,
        project: &p.root,
        content: &at_start,
        lines: &lines,
        removed: &removed,
        token: &token,
        gaps: &gaps,
        checks: &checks,
    });
    Ok(Started {
        n,
        token,
        brief,
        promises: lines.len(),
        gaps,
        dirty,
        old: Vec::new(),
    })
}

/// Append the start under the log's lock with the next number, so that two starts at once get two numbers.
fn append_numbered(cx: &mut Cx, mut payload: serde_json::Value) -> R<u64> {
    let mut log = crate::lock::guards::intent_log(cx, &t("verify.start.lock", &[]))?;
    let n = 1 + log
        .log_lines()?
        .iter()
        .filter(|e| e["kind"] == VERIFY_STARTED)
        .filter_map(|e| e["n"].as_u64())
        .max()
        .unwrap_or(0);
    payload["n"] = serde_json::json!(n);
    log.append(vec![crate::events::Item::new(VERIFY_STARTED, payload)])?;
    Ok(n)
}

/// The text the human's word covered for a promise, from the gate that kept it.
fn approved_text(g: &Gathered, id: &str, fp: Option<&str>) -> String {
    fp.and_then(|fp| kept_text(&g.log, id, fp))
        .unwrap_or_default()
}

/// How a promise stands against what the human approved, as the deciding function says it.
fn state_of(g: &Gathered, standing: &Standing, promise: &Promise) -> State {
    let approved = standing.approved.get(&promise.id);
    if approved == Some(&promise.fp) {
        return State::Approved;
    }
    let change = standing
        .open_changes
        .iter()
        .find(|c| c.id == promise.id && c.kind != ChangeKind::Removed);
    if let Some(c) = change {
        return match c.kind {
            ChangeKind::Added => State::Added,
            _ => State::Change {
                was: approved_text(g, &c.id, c.approved.as_deref()),
            },
        };
    }
    let is_fix = standing.notes.iter().any(|note| {
        matches!(note, Note::Fix { id, from, to }
            if *id == promise.id && Some(from) == approved && *to == promise.fp)
    });
    if is_fix {
        return State::Fix {
            was: approved_text(g, &promise.id, approved.map(String::as_str)),
        };
    }
    State::NotYet
}

/// The content that verification `n` was started for; `None` when none of that number was started.
pub fn started_as(cx: &mut Cx, n: u64) -> R<Option<Content>> {
    Ok(gather_log(cx)?
        .log
        .events
        .into_iter()
        .find_map(|e| match e {
            Ev::VerifyStarted { n: m, content, .. } if m == n => Some(content),
            _ => None,
        }))
}
