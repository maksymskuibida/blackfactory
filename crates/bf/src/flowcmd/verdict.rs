//! `bf verdict ask` and `bf verdict give` of the one flow: the judge's verdict on an edited promise.
//!
//! The deciding function says which edited promises need a verdict ([`Standing::needs_verdict`]) and that
//! a verdict counts only from a bound judge agent that is not the identity that asked. These commands
//! gather the facts, check who the caller is and write the events; they add no rule of the function's.
//!
//! The engine does not see who runs a command; the guard does. So the guard files a signed one-use pass
//! for each call of `bf verdict ask` (who asked, whatever the agent) and for each call of `bf verdict give`
//! that came from the judge's agent type (who answers), as for every command that needs its caller
//! (`guard::caller`). The command line takes the pass before anything else. `ask` records the
//! asker with the pairs it lists and issues a one-use token; `give` takes the token, the pass and the role
//! file, refuses the asker, checks that the items name exactly the pairs listed and that they are still
//! the pairs now, and writes one `verdict.given` for each item.
//!
//! [`Standing::needs_verdict`]: crate::flow::decide::Standing::needs_verdict

use super::events::{
    verdict_asked, verdict_given, verdict_refused, Asked, Pair, VERDICT_ASKED, VERDICT_GIVEN,
    VERDICT_REFUSED,
};
use super::gather::{gather, Gathered, Want};
use super::openlist::kept_text;
use super::reasons::refusal;
use super::snapshot::take;
use super::token;
use crate::events::{Item, TOKEN_HASH};
use crate::flow::decide::{decide, Reason, VerdictKind};
use crate::guard::caller::{Caller, Lack};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The identity of a caller: its session and, for an agent, its agent id.
pub fn who(session: &str, agent: &str) -> String {
    format!("{session}/{agent}")
}

/// Who a call of the judge's commands came from, or why nobody can say.
pub type Called = Result<Caller, Lack>;

/// Why there is no pass, as a sentence.
fn lack_text(lack: Lack) -> String {
    let key = match lack {
        Lack::None | Lack::NoSession | Lack::OtherCall => "flowcmd.verdict.pass.none",
        Lack::BadSignature => "flowcmd.verdict.pass.bad_signature",
        Lack::Stale => "flowcmd.verdict.pass.stale",
        Lack::Contested => "flowcmd.verdict.pass.contested",
    };
    t(key, &[])
}

/// The identity of the asker, or the refusal of an ask that nobody can be named for.
pub(crate) fn asker_of(caller: &Called) -> R<Caller> {
    caller.clone().map_err(|lack| {
        let step = match lack {
            Lack::Contested => "flowcmd.verdict.ask.step_again",
            _ => "flowcmd.verdict.ask.step",
        };
        refuse_owned(
            t("flowcmd.verdict.ask.refused", &[]),
            lack_text(lack),
            vec![t(step, &[])],
            t("flowcmd.verdict.ask.worked_when", &[]),
        )
    })
}

/// The judge that gives a verdict, or the refusal of anybody else.
pub(crate) fn judge_of(caller: &Called) -> R<Caller> {
    let judge = caller.clone().map_err(|lack| {
        let step = match lack {
            Lack::Contested => "flowcmd.verdict.give.step_again",
            _ => "flowcmd.verdict.give.step",
        };
        let mut refused = not_judge(lack_text(lack));
        if let Fail::Refused(r) = &mut refused {
            r.do_this.push(t(step, &[]));
        }
        refused
    })?;
    if judge.agent_type != crate::judge::ROLE || judge.agent.is_empty() {
        return Err(not_judge(t("flowcmd.verdict.pass.not_judge", &[])));
    }
    Ok(judge)
}

// ---- ask ----

/// One edited promise the judge is to look at: both texts and the pair of fingerprints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskItem {
    pub id: String,
    pub from: String,
    pub to: String,
    /// The text the human approved, as the gate kept it.
    pub was: String,
    /// The text now.
    pub now: String,
}

/// What `bf verdict ask` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskDone {
    pub token: String,
    pub items: Vec<AskItem>,
}

/// The fingerprint of a promise now.
fn fp_now<'a>(g: &'a Gathered, id: &str) -> Option<&'a str> {
    g.promises
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.fp.as_str())
}

/// `bf verdict ask`: list the edited promises that need a verdict, record who asked with the pairs, and
/// issue the judge's one-use token for them.
pub fn ask(cx: &mut Cx, caller: &Called) -> R<AskDone> {
    let asker = asker_of(caller)?;
    let g = gather(cx, None, Want::default())?;
    let st = decide(&g.input());
    if st.needs_verdict.is_empty() {
        return Err(from_key("flowcmd.verdict.ask.none", &[]));
    }
    let p = cx.project().clone();
    let now = take(&g.pages).map_err(|e| super::gather::parse_refusal(&e))?;
    let mut items = Vec::new();
    for id in &st.needs_verdict {
        let (Some(from), Some(to)) = (st.approved.get(id), fp_now(&g, id)) else {
            continue;
        };
        items.push(AskItem {
            id: id.clone(),
            from: from.clone(),
            to: to.to_string(),
            was: kept_text(&g.log, id, from)
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| from_key("flowcmd.verdict.ask.no_text", &[("id", id)]))?,
            now: now
                .iter()
                .find(|s| &s.id == id)
                .map(|s| s.text.clone())
                .unwrap_or_default(),
        });
    }
    let pairs: Vec<Pair> = items
        .iter()
        .map(|i| Pair {
            id: i.id.clone(),
            from: i.from.clone(),
            to: i.to.clone(),
        })
        .collect();
    // One turn at a time: the token of an earlier ask ends with this line.
    let token = token::fresh()?;
    let mut line = verdict_asked(&who(&asker.session, &asker.agent), &pairs);
    line[TOKEN_HASH] = json!(token::hash(&token));
    super::gather::append(cx, vec![(VERDICT_ASKED.to_string(), line)])?;
    crate::run::forget_old_tokens(&p);
    crate::guardtable::write(cx)?;
    Ok(AskDone { token, items })
}

/// The words `bf verdict ask` prints.
pub fn ask_text(a: &AskDone) -> String {
    let head = if a.items.len() == 1 {
        "flowcmd.verdict.ask.head_one"
    } else {
        "flowcmd.verdict.ask.head"
    };
    let mut lines = vec![t(
        head,
        &[("count", &a.items.len().to_string()), ("token", &a.token)],
    )];
    for i in &a.items {
        lines.push(t(
            "flowcmd.verdict.ask.item",
            &[("id", &i.id), ("from", &i.from), ("to", &i.to)],
        ));
        lines.push(t("flowcmd.verdict.ask.was", &[("text", &i.was)]));
        lines.push(t("flowcmd.verdict.ask.now", &[("text", &i.now)]));
    }
    lines.push(t("flowcmd.verdict.ask.next", &[("token", &a.token)]));
    lines.join("\n")
}

// ---- give ----

/// One answer of the judge, from a line `- N-7 | fix | One sentence why.`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiveItem {
    pub id: String,
    pub kind: VerdictKind,
    pub why: String,
}

/// Read the judge's answers. Blank lines are left out; every other line is one answer.
pub fn parse_items(text: &str) -> R<Vec<GiveItem>> {
    let mut out: Vec<GiveItem> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let bad = || from_key("flowcmd.verdict.item.bad", &[("line", line)]);
        let rest = line.strip_prefix("- ").ok_or_else(bad)?;
        let parts: Vec<&str> = rest.splitn(3, '|').map(str::trim).collect();
        let [id, answer, why] = parts.as_slice() else {
            return Err(bad());
        };
        if id.is_empty() {
            return Err(bad());
        }
        let kind = match *answer {
            "fix" => VerdictKind::Fix,
            "change" => VerdictKind::Change,
            other => {
                return Err(from_key(
                    "flowcmd.verdict.item.answer",
                    &[("id", id), ("answer", other)],
                ))
            }
        };
        if why.is_empty() {
            return Err(from_key("flowcmd.verdict.item.no_reason", &[("id", id)]));
        }
        if out.iter().any(|i| i.id == *id) {
            return Err(from_key("flowcmd.verdict.item.twice", &[("id", id)]));
        }
        out.push(GiveItem {
            id: id.to_string(),
            kind,
            why: why.to_string(),
        });
    }
    if out.is_empty() {
        return Err(from_key("flowcmd.verdict.item.none", &[]));
    }
    Ok(out)
}

/// What `bf verdict give` wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub fixes: Vec<String>,
    pub changes: Vec<String>,
}

pub(crate) fn give_refusal(reasons: &[Reason]) -> Fail {
    refusal(
        t("flowcmd.verdict.give.refused", &[]),
        t("flowcmd.verdict.give.worked_when", &[]),
        reasons,
    )
}

pub(crate) fn not_judge(why: String) -> Fail {
    refuse_owned(
        t("flowcmd.verdict.give.refused", &[]),
        why,
        vec![t("flowcmd.verdict.give.not_judge_step", &[])],
        t("flowcmd.verdict.give.worked_when", &[]),
    )
}

/// Whether a line ends the ask with that number: a verdict given after it, or a refused try of it.
fn closes(e: &Value, ask: u64) -> bool {
    e["kind"] == VERDICT_GIVEN || (e["kind"] == VERDICT_REFUSED && e["ask"].as_u64() == Some(ask))
}

/// The number of the open ask whose token the caller holds. `ended` says what the last archive ended.
fn open_ask(lines: &[Value], ended: &token::Ended, token: &str) -> Option<u64> {
    token::open_ask(lines, VERDICT_ASKED, closes, token).filter(|ask| !ended.is_over(ask))?["seq"]
        .as_u64()
}

/// The key of the judge's token, when the log of the intent in hand holds the open ask it was given out for. It does not
/// look at whether the log verifies: the command says "no" to a damaged one itself.
pub fn named_in(p: &Project, token: &str) -> Option<String> {
    if !token::may_be_in(p, token) {
        return None;
    }
    let log = crate::events::load_whole(p, crate::events::Place::Intent).ok()?;
    let ended = token::ended_by_archive(p, &log.events);
    open_ask(&log.events, &ended, token).map(|ask| format!("verdict-{ask}:judge"))
}

/// `bf verdict give --token T --file F`: the judge's answer for each pair the ask listed. The guard's pass, the
/// role file and the identity are checked first, then the items. Then one `verdict.given` for each item.
///
/// A token is one try. A refused one writes no verdict and is written down as `verdict.refused` with its reason.
/// That line ends the token too: a try that left no trace could be repeated until it passes.
pub fn give(cx: &mut Cx, caller: &Called, token: &str, items: &str) -> R<Given> {
    let g = gather(cx, None, Want::default())?;
    let p = cx.project().clone();
    let log = cx.log_lines()?;
    let ended = token::ended_by_archive(&p, &log);
    let no_token = || give_refusal(&[Reason::NoToken]);
    let seq = open_ask(&log, &ended, token).ok_or_else(no_token)?;
    let asked = g.log.asked.iter().find(|a| a.seq == seq);
    let asked = asked.ok_or_else(no_token)?;
    let judged = judged(&p, &g, asked, caller, items);
    let lines = match &judged {
        Ok((_, lines)) => lines.clone(),
        Err(e) => {
            let line = verdict_refused(asked, &reason_of(e));
            vec![(VERDICT_REFUSED.to_string(), line)]
        }
    };
    {
        // Two tries at once are one: the ask is looked at again under the lock of the log.
        let mut log = crate::lock::guards::intent_log(cx, &t("flowcmd.verdict.give.lock", &[]))?;
        if open_ask(&log.log_lines()?, &ended, token) != Some(seq) {
            return Err(no_token());
        }
        log.append(lines.iter().map(|(k, v)| Item::new(k, v.clone())).collect())?;
    }
    judged.map(|(given, _)| given).map_err(with_new_ask)
}

/// Why a try was refused, in one text.
pub(crate) fn reason_of(e: &Fail) -> String {
    match e {
        Fail::Refused(r) => r.because.clone(),
        other => other.to_string(),
    }
}

/// The refusal with the step that a new try needs: the token is gone.
pub(crate) fn with_new_ask(e: Fail) -> Fail {
    match e {
        Fail::Refused(mut r) => {
            r.do_this.push(t("flowcmd.verdict.give.new_ask", &[]));
            Fail::Refused(r)
        }
        other => other,
    }
}

/// The verdicts of one try and the lines that record them, or why the try is refused.
fn judged(
    p: &Project,
    g: &Gathered,
    asked: &Asked,
    caller: &Called,
    items: &str,
) -> R<(Given, Vec<(String, Value)>)> {
    let judge = judge_of(caller)?;
    if let Some(why) = crate::judge::role_file_problem(p) {
        return Err(not_judge(why));
    }
    let by = who(&judge.session, &judge.agent);
    if by == asked.asker {
        return Err(give_refusal(&[Reason::SameIdentity]));
    }
    let answers = parse_items(items)?;
    let listed: BTreeSet<&str> = asked.items.iter().map(|i| i.id.as_str()).collect();
    if let Some(a) = answers.iter().find(|a| !listed.contains(a.id.as_str())) {
        return Err(from_key("flowcmd.verdict.item.outside", &[("id", &a.id)]));
    }
    if let Some(i) = asked
        .items
        .iter()
        .find(|i| !answers.iter().any(|a| a.id == i.id))
    {
        return Err(from_key("flowcmd.verdict.item.left_out", &[("id", &i.id)]));
    }
    // A pair is current while the approved text and the text now are the ones the ask listed.
    let st = decide(&g.input());
    let stale: Vec<&str> = asked
        .items
        .iter()
        .filter(|i| {
            st.approved.get(&i.id).map(|f| f.as_str()) != Some(i.from.as_str())
                || fp_now(g, &i.id) != Some(i.to.as_str())
        })
        .map(|i| i.id.as_str())
        .collect();
    if !stale.is_empty() {
        return Err(from_key(
            "flowcmd.verdict.give.stale",
            &[("ids", &stale.join(", "))],
        ));
    }
    let mut lines = Vec::new();
    let mut given = Given {
        fixes: Vec::new(),
        changes: Vec::new(),
    };
    for i in &asked.items {
        let Some(a) = answers.iter().find(|a| a.id == i.id) else {
            continue;
        };
        match a.kind {
            VerdictKind::Fix => given.fixes.push(i.id.clone()),
            VerdictKind::Change => given.changes.push(i.id.clone()),
        }
        lines.push((
            VERDICT_GIVEN.to_string(),
            verdict_given(&i.id, &i.from, &i.to, a.kind, &by, true, &a.why),
        ));
    }
    Ok((given, lines))
}

/// The words `bf verdict give` prints.
pub fn given_text(g: &Given) -> String {
    let mut lines = vec![t("flowcmd.verdict.give.line", &[])];
    for (key, ids) in [
        ("flowcmd.verdict.give.fixes", &g.fixes),
        ("flowcmd.verdict.give.changes", &g.changes),
    ] {
        if !ids.is_empty() {
            lines.push(t(key, &[("ids", &ids.join(", "))]));
        }
    }
    lines.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_one_answer_with_an_id_a_fix_or_change_and_a_reason() {
        let got =
            parse_items("\n- N-1 | fix | A typo was mended.\n- N-2 | change | The limit moved.\n")
                .unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].kind, VerdictKind::Fix);
        assert_eq!(got[1].why, "The limit moved.");
        for (text, word) in [
            ("N-1 | fix | No dash.", "N-1"),
            ("- N-1 | maybe | Unsure.", "maybe"),
            ("- N-1 | fix |   ", "N-1"),
            ("- N-1 | fix | One.\n- N-1 | change | Two.", "N-1"),
            ("- N-1 | fix", "N-1"),
        ] {
            match parse_items(text) {
                Err(Fail::Refused(r)) => {
                    assert!(
                        r.refused.contains(word) || r.because.contains(word),
                        "{text}"
                    )
                }
                other => panic!("{text}: a refusal was expected, got {other:?}"),
            }
        }
        assert!(parse_items("  \n").is_err());
    }

    #[test]
    fn the_identity_names_the_session_and_the_agent() {
        assert_eq!(who("s1", ""), "s1/");
        assert_ne!(who("s1", ""), who("s1", "a1"));
    }
}
