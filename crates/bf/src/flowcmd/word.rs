//! `bf word`: one message of the human, with every act it carries, recorded once.
//!
//! The command finds the human's turn with the existing check of the engine (the message is the human's,
//! of this session, not used before, spoken after the engine asked), asks the deciding function whether the
//! acts take effect, and appends one `word.recorded` line. That line is the only way a human's word reaches
//! the flow: a message from another session, a note of the host, a report of an agent or the text of a hook
//! is no turn of the human, so no turn is found for it and nothing is recorded.
//!
//! The function decides what the acts do. This module only checks that what the human named exists (a gate
//! that was opened, a change that is open, an entry that is on the list) and that the acts have an effect,
//! by asking the function the same question with the word added.

mod acts;
mod asked;
mod build;
mod by_gate;
mod by_line;
mod effect;
mod elsewhere;
mod finding;
pub(super) mod later;
mod names;
pub(crate) mod press;
mod refusals;
mod removed;
mod sent;
pub(super) mod unseen;
mod whole;

pub(crate) use super::clauses::{says_keep, sentences_of};
use super::events::{reminder_given, MANIFEST, PAGE_HASH, REMINDER_GIVEN, WORD_RECORDED};
use super::gather::{append, gather_any, gather_log, Want};
use super::kept_page;
use super::said::Said;
use super::yes::{closed_beside, closed_lines};
use super::{declined, said};
pub(crate) use crate::decisions::acts::act_text;
use crate::events::Item;
use crate::flow::decide::{Act, NoWhy, Open, Outdated};
use crate::lock::guards;
use crate::refusal::{from_key, R};
use crate::rulefiles::list::{self as rules, joins};
use crate::rulefiles::quick;
pub use crate::standing::openlist::CHANGE_PREFIX;
use crate::standing::own;
use crate::state::own_words::{self, with_capital};
use crate::statecache::Cx;
use crate::strings::t;
pub(super) use acts::left_out_of;
pub use acts::open_change;
pub(super) use acts::refuse_entries;
use asked::{Asked, Message};
pub(super) use effect::refuse_without_text;
use effect::{
    gone_texts, newer_shown, refuse_later, refuse_renamed, unsealed_covered, without_text,
};
use names::{ids_ever, is_said, Names};
use refusals::refuse_seen_beyond;
use serde_json::{json, Value};

/// What one message of the human settles.
#[derive(Clone, Debug, Default)]
pub struct WordIn {
    /// The human's words, as they stand in the message.
    pub quote: String,
    /// A gate to approve and the promises the human leaves out of the approval.
    pub gate: Option<(String, Vec<String>)>,
    /// A gate that the message says no to, and why.
    pub turn_down: Option<(String, NoWhy)>,
    /// Open changes to approve, by id (a removed promise too).
    pub changes: Vec<String>,
    /// Entries of the list to keep as they are.
    pub keep: Vec<String>,
    /// Proposed changes of rule files that the human does not want. To close such an entry is to keep things as they are.
    pub decline: Vec<String>,
    /// Entries of the list to redo.
    pub redo: Vec<String>,
    /// The human says the open list was seen.
    pub seen: bool,
    /// The human allows the judge to be less strict.
    pub loosen_mode: bool,
    /// The human says they are away (`Some(true)`) or back (`Some(false)`).
    pub absent: Option<bool>,
    /// The session reads the yes to the design as one that lets the build wait. Words that say it themselves need no option.
    pub build_later: bool,
    /// The design gate whose build waits and that the human says to build.
    pub build: Option<String>,
    /// A design gate that is approved already and whose build is to wait from now on.
    pub hold: Option<String>,
}

impl WordIn {
    /// Whether the command names no act at all.
    pub fn settles_nothing(&self) -> bool {
        let none = |ids: &[String]| ids.is_empty();
        self.gate.is_none()
            && none(&self.changes)
            && none(&self.keep)
            && none(&self.redo)
            && !self.seen
            && !self.loosen_mode
            && self.absent.is_none()
            && self.build.is_none()
            && self.hold.is_none()
    }
}

/// What `bf word` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordDone {
    pub turn: u64,
    pub acts: Vec<Act>,
    /// The reminder to show the list first was handed over with this word.
    pub reminder: bool,
    /// What the word said was seen and what came after the message: these stay open.
    pub came_later: Vec<String>,
    /// Proposed rules that the gate or the list had shown and that these words do not answer: these stay open.
    pub rules_left: declined::Left,
    /// Promises of the gate that it does not approve, because a list or another page showed a newer text of them.
    pub newer_shown: Vec<String>,
    /// Edits of the policy that this word leaves open, because no page and no list could show their text.
    pub without_text: Vec<String>,
    /// What the approval of a gate or the list as seen closed besides it, each with its id and its first line.
    pub closed: Vec<(String, String)>,
    /// The promises that it lets go beside a gate, each with the sentence that it had.
    pub gone: Vec<(String, String)>,
    /// Entries the word keeps that the human asked to redo before: the redo stands until it is recorded.
    pub redo_stands: Vec<String>,
    /// What the command named and the message says no to, each with the word: these stay as they were.
    pub left: Vec<(String, String)>,
    /// Entries on which the human left the decision to the session.
    pub handed: Vec<String>,
    /// The lines of the message that were counted for no entry, word for word.
    pub uncounted: Vec<String>,
    /// The words that were taken, the message they stand in, and the caution.
    pub said: Said,
    /// The word is for a final gate, and the gate does not count: why.
    pub outdated: Option<Outdated>,
    /// The yes is about an article, and what stood on it could not be kept: nothing can be compared with it later.
    pub page_not_kept: bool,
    /// The message was sent with Done from a question page.
    pub by_done: bool,
    /// The lines around the answers that the engine does not know as the app's.
    pub new_lines: Vec<String>,
}

/// The word with the ids of the entries as they were filed. A page shows an entry as `list.D-1` when a record
/// of the page holds an item `D-1`, and the human names what the page shows.
fn as_filed(w: &WordIn) -> WordIn {
    let filed = |ids: &[String]| -> Vec<String> {
        ids.iter()
            .map(|id| id.strip_prefix("list.").unwrap_or(id).to_string())
            .collect()
    };
    WordIn {
        keep: filed(&[&w.keep[..], &w.decline].concat()),
        decline: filed(&w.decline),
        redo: filed(&w.redo),
        ..w.clone()
    }
}

/// Leave out of the judged words the question that ends them, where a line above it answers something: "D-1: keep." and
/// "D-2: is that right?" on two lines answer D-1.
fn leave_question(w: &mut WordIn) -> bool {
    let is_asked =
        w.quote.trim().ends_with('?') && by_line::is_by_id(w) && !w.keep.iter().any(|id| joins(id));
    match is_asked
        .then(|| by_line::before_question(&w.quote))
        .flatten()
    {
        Some(before) => {
            w.quote = before;
            true
        }
        None => false,
    }
}

/// Refuse a yes to a gate of an intent to which an old run was not moved to the end.
fn refuse_half_moved(cx: &mut Cx, acts: &[Act]) -> R<()> {
    let approves = |a: &Act| match a {
        Act::ApproveGate { gate, .. } => Some(gate.clone()),
        _ => None,
    };
    match acts.iter().find_map(approves) {
        Some(gate) => super::gate::refuse_half_moved(cx, &gate),
        None => Ok(()),
    }
}

/// Record one message of the human.
pub fn record(cx: &mut Cx, w: &WordIn) -> R<WordDone> {
    let mut filed = as_filed(w);
    build::sort(cx, &mut filed)?;
    let quote = filed.quote.trim().to_string();
    let asked_too = leave_question(&mut filed);
    let w = &filed;
    whole::refuse_no_to_gate(cx, w)?;
    let mut asked = Asked::of(cx, w)?;
    refuse_half_moved(cx, &asked.acts)?;
    let mut m = match asked.message(cx, w) {
        Ok(m) => m,
        Err(no) => return Err(press::said_of_page(cx, w, &asked.lines)?.unwrap_or(no)),
    };
    let all_ids = ids_ever(&asked.g, &asked.before, &asked.others);
    let files = rules::FileNames::of(cx.project());
    let names = Names::of(&asked.g, &asked.before, &asked.others, files);
    let human = &cx.project().policy.human;
    press::judge(&m, w, &asked.lines, (&all_ids, &names), human)?;
    asked.refuse_not_the_last_word(cx, w, &m)?;
    if let Some((gate, _)) = &w.gate {
        m.lets_wait |= asked.newer_lets_wait(cx, gate, m.turn)?;
    }
    asked.acts.extend(build::waits(&asked.acts, &m));
    refuse_renamed(&asked.acts, &asked.lines, &cx.workspace_lines()?, m.turn)?;
    let read = asked.read_by_line(cx, &mut filed, &m, &all_ids, &names)?;
    let w = &filed;
    if asked_too && !read.by_line {
        return Err(from_key("flowcmd.word.ends_asking", &[]));
    }
    press::refuse_part(&m, w)?;
    let human = cx.project().policy.human.clone();
    removed::refuse_more_than_a_yes(&asked, &m, &asked.reader(&all_ids, &names, &human))?;
    asked.judge(cx, w, &m, &read, &all_ids, &names)?;
    elsewhere::refuse_carried(cx, &asked, &asked.acts, &m)?;
    elsewhere::refuse_named(cx, &asked, &m)?;
    elsewhere::refuse_unnamed_after_a_guess(cx, &asked, &m)?;
    removed::cover(&mut asked, &m)?;

    // A press on the page of a gate is about that gate alone.
    if !m.picked && !m.is_press {
        let reader = asked.reader(&all_ids, &names, &human);
        let noes = asked.noes_beside(&reader, &m.text, m.turn);
        asked.acts.extend(noes);
    }

    asked.mark_named(&names, &m.text);
    let (acts, before) = (&asked.acts, &asked.before);
    let workspace = cx.workspace_lines()?;
    let mut unsealed = unsealed_covered(acts, before, &asked.lines, &workspace, m.turn);
    let by_done = m.by_done;
    let unread = match w.seen {
        true => unseen::by_the_list(cx, &asked, &unsealed, m.turn),
        false => Default::default(),
    };
    unsealed.retain(|id| !unread.contains(id));
    let recorded = unseen::recorded(&asked, m.turn, &unread);
    let rules_left = declined::left_open(cx, w, &mut unsealed, m.said_there(&asked.lines))?;
    let then = asked.standing_of(&recorded, m.turn);
    let gone = gone_texts(&asked.g);
    refuse_later(acts, &then, &unsealed, &gone)?;
    build::refuse_older(acts, &then)?;
    asked.refuse_from_elsewhere(cx, w, m.turn)?;
    later::refuse_older_yes(cx, w, &asked, &m, &all_ids, &names)?;
    let redo_asked = then.redo_asked.iter().filter(|id| w.keep.contains(id));
    let redo_stands: Vec<String> = redo_asked.cloned().collect();
    // What the human said was seen is the list as it stood when they spoke.
    let mut came_later: Vec<String> = Vec::new();
    if w.seen {
        came_later = declined::still_open(acts, before, &then, &unsealed);
        let closed = declined::closed_as_seen(
            (cx.project(), &asked.lines),
            before,
            &came_later,
            &rules_left,
            &gone,
            w,
        )?;
        refuse_seen_beyond(&read.text, acts, &asked.g, &closed, &all_ids, &names)?;
    }
    unseen::refuse(cx, &asked, m.turn)?;
    unseen::refuse_unread(cx, &asked, m.turn)?;
    came_later.retain(|id| !rules_left.contains(id));
    let mut without_text = without_text(acts, &asked.lines, &then);
    let (missing, came_later) = came_later.into_iter().partition(|id| gone.contains(id));
    let missing: Vec<String> = missing;
    without_text.extend(missing);
    without_text.sort();
    without_text.dedup();
    let said = Said {
        turn: m.turn,
        quote,
        caution: declined::caution(cx.project(), &m.about, acts, &|c, id| {
            is_said(&names, c, id)
        }),
        message: m.whole.clone(),
        question: m.question.clone(),
    };
    let outdated = w.gate.as_ref().and_then(|(name, _)| {
        let info = then.gates.iter().find(|i| &i.name == name);
        info?.outdated.clone()
    });
    // The reminder is due when this word ends the absent flag and something is left on the list, the lines
    // without a seal included.
    let is_left = |o: &Open| matches!(o, Open::Entry(id) if joins(id) && !unsealed.contains(id));
    let left = !then.open_list.is_empty() || before.open_list.iter().any(is_left);
    let reminder = then.back == Some(m.turn) && left;
    let mut payload = asked.payload(&m, &said, &recorded, outdated.as_ref(), &unsealed);
    if by_done {
        payload["sent_with_done"] = json!(true);
    }
    let (kept, mut not_kept) = match &w.gate {
        Some((gate, _)) => page_of_yes(cx, gate, &asked, &m, &mut payload),
        None => (None, false),
    };
    if asked_too {
        payload["judged"] = json!(w.quote);
    }
    let mut items = vec![Item::new(WORD_RECORDED, payload)];
    if reminder {
        items.push(Item::new(REMINDER_GIVEN, reminder_given(m.turn)));
    }
    let finishes = finding::approved_final(w, &then);
    write(cx, (w, finishes), &asked, &m, items, &unsealed)?;
    if let (Some((gate, _)), Some(text)) = (&w.gate, kept) {
        not_kept = !kept_page::keep_approved(cx.project(), gate, &text);
    }
    Ok(WordDone {
        turn: m.turn,
        closed: closed_beside(&asked.g, acts, before, &then, &unsealed),
        gone: removed::let_go(&asked),
        reminder,
        came_later,
        rules_left,
        without_text,
        newer_shown: newer_shown(acts, &asked.g, &then),
        redo_stands,
        left: read.left.into_iter().collect(),
        handed: read.handed,
        uncounted: read.uncounted,
        outdated,
        page_not_kept: not_kept,
        by_done,
        new_lines: m.new_lines.clone(),
        said,
        acts: asked.acts,
    })
}

/// Put into the line of a yes which page it was about: the text of the article that has to be kept, and whether it could not
/// be found.
fn page_of_yes(
    cx: &Cx,
    gate: &str,
    asked: &Asked,
    m: &Message,
    payload: &mut Value,
) -> (Option<String>, bool) {
    if let Some(page) = press::article_of(m, gate, &asked.lines) {
        payload[PAGE_HASH] = json!(page);
    }
    // Wherever the yes was given, it is about the article of its round.
    let press = m.is_press.then_some(m.text.as_str());
    let Some(article) = kept_page::article_at(&asked.lines, gate, m.turn, press) else {
        return (None, false);
    };
    let hash = kept_page::hash_in(article).unwrap_or_default();
    let kept = kept_page::linked_text(cx.project(), gate, &hash);
    payload[MANIFEST] = json!(kept.as_ref().map_or("", |_| &hash));
    let is_lost = kept.is_none();
    (kept, is_lost)
}

/// Append the word, with the reminder that it makes due, and settle what it says of the rule files. `finishes`: the final gate
/// that it approves. The findings are read under the lock of the append, so none that another session records slips between.
fn write(
    cx: &mut Cx,
    (w, finishes): (&WordIn, Option<&str>),
    asked: &Asked,
    m: &Message,
    items: Vec<Item>,
    unsealed: &[String],
) -> R<()> {
    let stored = {
        let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
        if let Some(gate) = finishes {
            finding::refuse_late(&mut log, gate)?;
        }
        log.append(items)?
    };
    let seq = stored.first().and_then(|e| e["seq"].as_u64()).unwrap_or(0);
    if !cx.state()?.human_words.contains(&seq) {
        return Err(from_key("flowcmd.word.not_taken", &[]));
    }
    let is_message = |l: &&Value| l["seq"].as_u64() == Some(m.turn);
    let message = asked.lines.iter().find(is_message);
    let word = rules::Word {
        covered: unsealed,
        kept: &w.keep,
        turn: m.turn,
        at: message.map(quick::said_at).unwrap_or_default(),
        session: m.session.clone(),
        word: seq,
    };
    rules::settle_word(cx.project(), &word)
}

/// Whether the reminder to show the open list first is due, for the hook of a typed message that ended the
/// absent flag. It is recorded as given, so that it is given once. What is open without a seal counts too.
pub fn list_first(cx: &mut Cx) -> R<bool> {
    let mut g = gather_any(cx, Want::default()).or_else(|_| gather_log(cx))?;
    let Some(due) = own::standing(cx, &mut g)?.reminder else {
        return Ok(false);
    };
    append(
        cx,
        vec![(REMINDER_GIVEN.to_string(), reminder_given(due.turn))],
    )?;
    Ok(true)
}

/// What the session is told of lines around the answers that Done sent, which the engine does not know as the app's.
pub fn new_lines_text(lines: &[String]) -> Option<String> {
    let shown = || lines.iter().map(|l| format!("> {l}")).collect::<Vec<_>>();
    (!lines.is_empty()).then(|| {
        t(
            "flowcmd.word.done.new_lines",
            &[("lines", &shown().join("\n"))],
        )
    })
}

/// The words `bf word` prints: what was recorded, then the reminder when one is due.
pub fn done_text(d: &WordDone) -> String {
    let join = |v: &[String]| v.join(", ");
    let mut lines = vec![t(
        "flowcmd.word.done.recorded",
        &[("turn", &d.turn.to_string())],
    )];
    if d.by_done {
        lines.push(t("flowcmd.word.done.sent", &[]));
    }
    lines.extend(new_lines_text(&d.new_lines));
    lines.extend(said::lines(&d.said));
    if !d.left.is_empty() {
        // A change of a promise can be among them, and only the entries are the engine's own.
        let is_entry = |id: &String| {
            let mut acts = d.acts.iter();
            acts.any(|a| matches!(a, Act::LeaveOpen { entries } if entries.contains(id)))
        };
        let of = |(id, word): &(String, String)| {
            let said = match is_entry(id) {
                true => own_words::entry(id),
                false => id.clone(),
            };
            t(
                "flowcmd.word.done.left_one",
                &[("id", &said), ("word", word)],
            )
        };
        let ids: Vec<String> = d.left.iter().map(of).collect();
        lines.push(t("flowcmd.word.done.left", &[("ids", &join(&ids))]));
    }
    if !d.handed.is_empty() {
        let ids = own_words::entries(&d.handed);
        lines.push(t("flowcmd.word.done.handed", &[("ids", &ids)]));
    }
    for a in &d.acts {
        lines.push(match a {
            // Said above, with the reason.
            Act::LeaveOpen { .. } if !d.left.is_empty() => continue,
            Act::ApproveGate { gate, .. } if d.outdated.is_some() => {
                said::outdated_line(gate, &d.outdated.clone().unwrap_or_default())
            }
            Act::Keep { entries, named } => {
                let kept: Vec<String> = entries
                    .iter()
                    .filter(|e| !d.redo_stands.contains(e))
                    .cloned()
                    .collect();
                if kept.is_empty() {
                    continue;
                }
                act_text(&Act::Keep {
                    entries: kept,
                    named: named.clone(),
                })
            }
            other => act_text(other),
        });
    }
    if !d.gone.is_empty() {
        lines.push(t("flowcmd.word.done.gone", &[]));
        lines.extend(d.gone.iter().map(|(id, was)| {
            t(
                "flowcmd.word.done.closed_one",
                &[("entry", id), ("line", was)],
            )
        }));
        lines.push(t("flowcmd.word.done.gone_back", &[]));
    }
    lines.extend(closed_lines(&d.closed));
    if !d.redo_stands.is_empty() {
        lines.push(t(
            "flowcmd.word.done.redo_stands",
            &[("ids", &with_capital(&own_words::entries(&d.redo_stands)))],
        ));
    }
    if !d.newer_shown.is_empty() {
        lines.push(t(
            "flowcmd.word.done.newer_shown",
            &[("ids", &join(&d.newer_shown))],
        ));
    }
    let without_text = d.without_text.iter();
    lines.extend(without_text.map(|id| {
        let said = own_words::entry(id);
        t(
            "flowcmd.word.done.without_text",
            &[("entry", &said), ("id", id)],
        )
    }));
    if !d.came_later.is_empty() {
        lines.push(t(
            "flowcmd.word.done.came_later",
            &[("ids", &own_words::entries(&d.came_later))],
        ));
    }
    lines.extend(d.rules_left.lines());
    lines.extend(uncounted_lines(d));
    if d.page_not_kept {
        lines.push(t("flowcmd.kept_page.not_kept", &[]));
    }
    if d.reminder {
        lines.push(t("flowcmd.word.done.reminder", &[]));
    }
    lines.join("\n")
}

/// The lines that were counted for no entry, and how an answer is taken back.
fn uncounted_lines(d: &WordDone) -> Vec<String> {
    if d.uncounted.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![t("flowcmd.word.done.uncounted", &[])];
    lines.extend(d.uncounted.iter().cloned());
    let kept = d.acts.iter().filter_map(|a| match a {
        Act::Keep { entries, .. } => Some(entries.join(",")),
        _ => None,
    });
    let closed = d.closed.iter().map(|(id, _)| id.clone());
    let ids: Vec<String> = kept.chain(closed).collect();
    if !ids.is_empty() {
        let ids = ids.join(",");
        lines.push(t("flowcmd.word.done.undo", &[("ids", &ids)]));
    }
    if d.acts
        .iter()
        .any(|a| matches!(a, Act::ApproveChanges { .. }))
    {
        lines.push(t("flowcmd.word.done.undo_change", &[]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::refusals::refusals_in;
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_sentences_are_those_the_quoted_words_touch() {
        let text = "Approve the plan, N-1.2 looks great: yes. Keep the guesses!";
        let first = "Approve the plan, N-1.2 looks great: yes";
        assert_eq!(sentences_of(text, "yes"), [first]);
        assert_eq!(sentences_of(text, "the guesses"), [" Keep the guesses"]);
        assert_eq!(sentences_of(text, text).len(), 2);
        assert_eq!(sentences_of("Go", "Go"), ["Go"]);
        assert!(sentences_of("Go", "Stop").is_empty());
        assert_eq!(
            sentences_of("Так, N-2 добре. Ні", "добре"),
            ["Так, N-2 добре"]
        );
        assert_eq!(sentences_of("N-2:\nyes", "yes"), ["N-2:\nyes"]);
        assert_eq!(sentences_of("Fine\nyes", "yes"), ["yes"]);
        assert_eq!(sentences_of("N-1 yes,\nN-2 no", "N-1 yes"), ["N-1 yes,"]);
        let clauses: Vec<&str> = super::super::clauses::split_at(first, ",;:")
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        assert_eq!(clauses, ["Approve the plan", " N-1.2 looks great", " yes"]);
    }

    #[test]
    fn a_word_that_joins_ids_names_its_ends_and_an_id_with_a_dash_stays_whole() {
        let ids = ["N-1", "N-2", "N-3", "N-1.2", "N-1-2", "R2-1", "R2-2"];
        let ids = ids.map(String::from);
        let names = Names::new(ids.iter(), Default::default());
        for (text, named) in [
            ("N-1/N-2 are fine", &["N-1", "N-2"][..]),
            ("(N-1/N-2)", &["N-1", "N-2"]),
            ("N-1/3 are fine", &["N-1", "N-3"]),
            ("N-1-N-3 are fine", &["N-1", "N-3"]),
            ("N-1–N-3, yes", &["N-1", "N-3"]),
            ("N-1/9 are fine", &["N-1"]),
            ("R2-1/R2-2 are fine", &["R2-1", "R2-2"]),
            ("R2-1/2 are fine", &["R2-1", "R2-2"]),
            ("N-1-2 is fine", &["N-1-2"]),
            ("chg-N-1 is fine", &["N-1"]),
            ("list.N-2 is fine", &["N-2"]),
            ("N-1.2 is fine", &["N-1.2"]),
            ("N-2—yes", &["N-2"]),
            ("N-9/N-2 are fine", &["N-2"]),
            ("see docs/N-2/a.md", &[]),
        ] {
            let got: Vec<&String> = ids.iter().filter(|id| is_said(&names, text, id)).collect();
            assert_eq!(got, named, "{text}");
        }
    }

    #[test]
    fn a_clause_of_ids_alone_stands_beside_the_word_of_refusal_next_to_it() {
        let ids: BTreeSet<String> = ["N-1", "N-2", "N-3"].map(String::from).into();
        let names = Names::new(ids.iter(), Default::default());
        let human = crate::policy::HumanPol::default();
        for (text, beside) in [
            ("N-1, N-2: no", &["N-1", "N-2"][..]),
            ("N-1 and N-2: not ready", &["N-1", "N-2"]),
            ("Yes, but redo N-1, N-2", &["N-1", "N-2"]),
            ("Yes, but redo N-1, N-2 and N-3.", &["N-1", "N-2", "N-3"]),
            ("Yes, but not yet: N-1", &["N-1"]),
            ("N-1 is fine, N-2 not", &["N-2"]),
            ("N-1 yes, N-2 no", &["N-2"]),
            ("Yes, N-1. No", &["N-1"]),
            ("No, look at N-1", &[]),
        ] {
            let found = refusals_in(text, &ids, &names, &human, false);
            assert_eq!(found.len(), 1, "{text}");
            let got: Vec<&String> = ids
                .iter()
                .filter(|id| is_said(&names, &found[0].text, id))
                .collect();
            assert_eq!(got, beside, "{text}");
        }
    }
}
