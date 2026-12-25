//! The mark on a message of the human that a decision used, and the locks that a decision holds.

use crate::events;
use crate::lock::guards;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use serde_json::json;

/// The log a decision's message lies in and its number, with its words.
#[derive(Clone, Debug)]
pub struct Said {
    pub log: String,
    pub seq: u64,
    pub text: String,
    /// The question the message answers, when it was picked in a question box.
    pub question: String,
    pub quote: String,
    /// The kind of decision the message was taken for and the thing it decides, as its mark holds
    /// them (D-52).
    pub decision: String,
    pub thing: String,
    /// The hash its mark holds: of the thing's listed content when the decision rests on one, else of the
    /// message's text.
    pub hash: String,
    /// The locks of the log the message lies in, held until the decision's event is written, so the check
    /// that no decision cites the message and the event that cites it are one step (D-50, D-52).
    pub hold: Hold,
}

/// The locks a decision holds from its judge to its last event, and no longer: the decision lets them go
/// with `Said::release` right after that event, so the rest of the command (its print) holds none, and a
/// hook message sent meanwhile is recorded within its wait. Dropped with the decision's words when no
/// release came (a refusal).
#[derive(Clone)]
pub struct Hold(std::rc::Rc<std::cell::RefCell<Option<guards::Decision>>>);

impl Hold {
    pub(crate) fn new(held: guards::Decision) -> Hold {
        Hold(std::rc::Rc::new(std::cell::RefCell::new(Some(held))))
    }
}

impl Said {
    /// Let the decision's locks go: the check that no decision cites the message and the event that
    /// cites it were one step, and the decision's last event is written (D-50, D-52).
    pub fn release(&self) {
        let held = self.hold.0.borrow_mut().take();
        drop(held);
    }
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hold")
    }
}

/// The log a message lies in, as the scope that appends to it and the project that holds it.
fn scope_and_project(p: &Project, log: &str) -> R<(events::Scope, Project)> {
    Ok(match log.split_once('/') {
        Some((space, intent)) => (
            events::Scope::Intent {
                space: space.to_string(),
                intent: intent.to_string(),
            },
            p.clone().with_intent(space, intent)?,
        ),
        None => (events::Scope::Workspace, p.clone()),
    })
}

/// Hold the locks of the log a place's messages lie in: the workspace lock, then the intent's log lock.
pub(crate) fn hold_log_of(
    cx: &mut Cx,
    place: &Option<(String, Option<String>)>,
) -> R<guards::Decision> {
    let own = match place {
        Some((space, Some(intent))) => Some(cx.project().clone().with_intent(space, intent)?),
        _ => None,
    };
    locks_of(cx, own.as_ref())
}

fn locks_of(cx: &mut Cx, own: Option<&Project>) -> R<guards::Decision> {
    guards::decision(
        cx,
        own,
        &crate::strings::t("lock.step.write_workspace_log", &[]),
        &crate::strings::t("lock.step.write_run_log", &[]),
    )
}

/// Mark the message a decision of the registry, a tie or a move used, in the log the message lies in, before
/// the decision itself is written (D-52). The mark holds the kind of decision, the thing and the hash of
/// the message. The replay of that log reads it, so no other decision in that log can take the same
/// words. The check and the write are one step under the log's lock: words another decision used are
/// refused, and the same decision's own mark is found and kept, so a resend after a refusal completes
/// the decision and one message holds one mark.
pub fn mark_used(
    p: &Project,
    log: &str,
    seq: u64,
    decision: &str,
    thing: &str,
    content: &str,
) -> R<()> {
    mark_used_cx(&mut Cx::uncached(p), log, seq, decision, thing, content)
}

/// The same for a command that has its context.
pub fn mark_used_cx(
    cx: &mut Cx,
    log: &str,
    seq: u64,
    decision: &str,
    thing: &str,
    content: &str,
) -> R<()> {
    let p = &cx.project().clone();
    let (scope, q) = scope_and_project(p, log)?;
    let of_intent = matches!(scope, events::Scope::Intent { .. });
    let _held = locks_of(cx, of_intent.then_some(&q))?;
    let l = match of_intent {
        true => cx.at(&q).log()?,
        false => cx.workspace_log()?,
    };
    let words = p.policy.human.words();
    let st = crate::state::fold::replay_log_with(&l, &words);
    // A message the log does not hold has no hash; the mark is written as it was before.
    let turn = st.turns.iter().find(|t| t.seq == seq);
    let hash = if !content.is_empty() {
        content.to_string()
    } else {
        turn.map(|t| crate::util::sha256_hex(t.text.as_bytes()))
            .unwrap_or_default()
    };
    if turn.is_some_and(|t| t.used) {
        let mine = (decision.to_string(), thing.to_string(), hash);
        if st.marked_first.get(&seq) == Some(&mine) {
            return Ok(());
        }
        return Err(from_key("decisions.quote_used", &[]));
    }
    crate::context::record::append_to(
        p,
        &scope,
        events::Event::new(
            "message.used",
            json!({"turn": seq, "decision": decision, "thing": thing, "hash": hash}),
        ),
    )?;
    Ok(())
}
