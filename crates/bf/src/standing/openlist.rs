//! The open list and the notes of a gate page, made from what the deciding function says is true now.
//!
//! The function decides which lines the human has not covered ([`Standing::open_list`]) and which are notes.
//! This module only finds the words and the texts for them: the approved text of an edited promise from the
//! snapshot the human's word covered, the reason from the judge's verdict, the sentence of a decision from
//! the event that filed it. Every sentence comes from the strings.

use super::pagedata::Entry;
use crate::facts::gather::Gathered;
use crate::flow::decide::{ChangeKind, Ev, Note, Open, OpenChange, Standing};
use crate::state::flow::{Decoded, EntryText};
use crate::state::own_words;
use crate::state::snapshot::{take, Snap};
use crate::state::way::split;
use crate::store::accepted::is_raw;
use crate::strings::t;

/// The id of an open change as the lists show it.
pub const CHANGE_PREFIX: &str = "chg-";

/// The two lists of a page and the ids of the entries the page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub open: Vec<Entry>,
    pub notes: Vec<Entry>,
    /// The ids of the entries filed without the human that the open list shows: what the gate records as
    /// shown, so that the human's approval of the gate covers them.
    pub shown: Vec<String>,
    /// The edits of the policy on the open list whose text cannot be shown. No approval covers them.
    pub without_text: Vec<String>,
}

/// The text kept for a promise with this fingerprint: by a gate that was opened with it, newest first, or by the
/// word that approved it by id.
pub fn kept_text(log: &Decoded, id: &str, fp: &str) -> Option<String> {
    log.opened
        .iter()
        .rev()
        .flat_map(|o| o.snapshot.iter())
        .chain(log.approved_texts.iter().rev())
        .find(|s| s.id == id && s.fp == fp)
        .map(|s| s.text.clone())
}

/// The words that a changed promise had when it was approved, where the log holds them.
pub fn words_before(g: &Gathered, c: &OpenChange) -> Option<String> {
    let text = kept_text(&g.log, &c.id, c.approved.as_deref()?)?;
    (!text.trim().is_empty()).then_some(text)
}

/// The promises that the open list says are gone, with the words that they had.
pub fn removed_with_words(g: &Gathered, standing: &Standing) -> Vec<String> {
    let changes = standing.open_changes.iter();
    let removed = changes.filter(|c| c.kind == ChangeKind::Removed);
    let shown = removed.filter(|c| words_before(g, c).is_some());
    shown.map(|c| c.id.clone()).collect()
}

fn now_text(snap: &[Snap], id: &str, fp: Option<&str>) -> Option<String> {
    snap.iter()
        .find(|s| s.id == id && fp.is_none_or(|f| s.fp == f))
        .map(|s| s.text.clone())
}

fn verdict_for<'a>(
    log: &'a Decoded,
    id: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Option<&'a crate::state::flow::VerdictText> {
    log.verdicts
        .iter()
        .rev()
        .find(|v| v.id == id && Some(v.from.as_str()) == from && Some(v.to.as_str()) == to)
}

/// A change as a line of a page: both texts, the judge's reason, and what was filed about taking it back.
pub fn change_entry(g: &Gathered, now: &[Snap], c: &OpenChange) -> Entry {
    let judged = verdict_for(&g.log, &c.id, c.approved.as_deref(), c.now.as_deref()).is_some();
    let sentence = match c.kind {
        ChangeKind::Edited if !judged => t("flowcmd.entry.edited_strict", &[("id", &c.id)]),
        ChangeKind::Edited => t("flowcmd.entry.edited", &[("id", &c.id)]),
        ChangeKind::Added => t("flowcmd.entry.added", &[("id", &c.id)]),
        ChangeKind::Removed => t("flowcmd.entry.removed", &[("id", &c.id)]),
    };
    let was = c
        .approved
        .as_deref()
        .map(|fp| {
            let kept = kept_text(&g.log, &c.id, fp);
            kept.unwrap_or_else(|| t("flowcmd.entry.text_unknown", &[]))
        })
        .unwrap_or_default();
    let now_t = match c.kind {
        ChangeKind::Removed => t("flowcmd.entry.removed_now", &[]),
        _ => now_text(now, &c.id, c.now.as_deref())
            .or_else(|| kept_text(&g.log, &c.id, c.now.as_deref()?))
            .unwrap_or_default(),
    };
    let verdict = verdict_for(&g.log, &c.id, c.approved.as_deref(), c.now.as_deref());
    // How to take it back and what a redo costs, as filed for exactly this pair, newest first.
    let filed = g.log.filed.iter().rev().find(|f| {
        f.id == c.id
            && f.from == c.approved.as_deref().unwrap_or("")
            && f.to == c.now.as_deref().unwrap_or("")
    });
    let mut entry = Entry {
        id: format!("{CHANGE_PREFIX}{}", c.id),
        kind: "change".into(),
        sentence,
        parts: vec![
            ("was".into(), was),
            ("now".into(), now_t),
            (
                "why".into(),
                verdict.map(|v| v.why.clone()).unwrap_or_default(),
            ),
            (
                "who".into(),
                verdict.map(|v| v.by.clone()).unwrap_or_default(),
            ),
            (
                "undo".into(),
                filed.map(|f| f.undo.clone()).unwrap_or_default(),
            ),
            (
                "cost".into(),
                filed.map(|f| f.cost.clone()).unwrap_or_default(),
            ),
        ],
    };
    if c.redo {
        let asked = t("flowcmd.entry.redo_change", &[]);
        entry.parts.push(("state".into(), asked));
    }
    entry
}

/// Both texts of a change of a rule file as they are, line breaks included: the human's Keep may put them in force.
fn rule_texts(e: &Entry) -> Vec<String> {
    let lines = |text: &str| text.lines().map(|l| format!("    {l}")).collect::<Vec<_>>();
    [("was", "rulefiles.text.was"), ("now", "rulefiles.text.now")]
        .into_iter()
        .filter_map(|(name, key)| Some((key, &e.parts.iter().find(|(n, _)| n == name)?.1)))
        .flat_map(|(key, text)| std::iter::once(t(key, &[("id", &e.id)])).chain(lines(text)))
        .collect()
}

/// How many lines of a fold a list in the terminal shows. Of a longer one it shows the name.
const LINES_OF_A_FOLD: usize = 12;

/// The folds of an entry, for a list in the terminal: a short one whole, and of a long one where the files are and how many.
fn folds_shown(parts: &[(String, String)]) -> Vec<String> {
    let folds = parts.iter().filter(|(name, _)| name == "fold");
    let shown = folds.flat_map(|(_, text)| {
        let n = match text.lines().count() {
            n if n <= LINES_OF_A_FOLD => n,
            _ => 1,
        };
        text.lines().take(n)
    });
    shown.map(|x| ["    ", x].concat()).collect()
}

/// Both texts of an open change, for a list in the terminal, that the text of an edit of the policy is missing, and the folds of
/// any other entry.
pub fn both_texts(e: &Entry) -> Vec<String> {
    if e.kind == "rules" {
        return rule_texts(e);
    }
    let of = |name: &str| e.parts.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let Some(id) = e.id.strip_prefix(CHANGE_PREFIX) else {
        let gone = t("flowcmd.entry.policy_gone", &[]);
        return match of("now").filter(|text| e.kind == "policy" && text.starts_with(&gone)) {
            Some(text) => vec![t(
                "flowcmd.entry.without_text",
                &[
                    ("what", &own_words::at_start(&e.id)),
                    ("id", &e.id),
                    ("text", text),
                ],
            )],
            None => folds_shown(&e.parts),
        };
    };
    [
        ("was", "flowcmd.entry.text_was"),
        ("now", "flowcmd.entry.text_now"),
    ]
    .into_iter()
    .filter_map(|(name, key)| {
        let text = of(name).filter(|v| !v.is_empty())?;
        Some(t(key, &[("id", id), ("text", text)]))
    })
    .collect()
}

/// What an edit of the policy file changed: only the section on the way of building, or anything else.
fn policy_sentence(e: &EntryText) -> String {
    let rest = |text: &str| split(text).0.trim().to_string();
    let only_way = !e.was.is_empty() && !e.now.is_empty() && rest(&e.was) == rest(&e.now);
    match only_way {
        true => t("flowcmd.entry.policy_way", &[]),
        false => t("flowcmd.entry.policy", &[]),
    }
}

/// Whether an entry is about an edit of the policy whose text cannot be shown.
pub fn is_without_text(e: &EntryText) -> bool {
    e.kind == "policy" && is_raw(Some(&e.now))
}

/// A text of the policy as the human reads it. One that is not there to show, or that is empty, is said to be so: beside
/// the text before, a missing one would pass for no change.
fn policy_text(text: &str, empty: &str) -> String {
    match text {
        _ if is_raw(Some(text)) => t("flowcmd.entry.policy_gone", &[]),
        _ if text.trim().is_empty() => t(empty, &[]),
        _ => text.to_string(),
    }
}

/// An entry filed without the human as a line of a page.
pub fn filed_entry(id: &str, text: Option<&EntryText>, redo: bool) -> Entry {
    let default = EntryText::default();
    let e = text.unwrap_or(&default);
    let sentence = if e.kind == "policy" {
        policy_sentence(e)
    } else {
        e.what.clone()
    };
    let mut parts = vec![
        ("why".to_string(), e.why.clone()),
        ("who".to_string(), e.who.clone()),
        ("undo".to_string(), e.undo.clone()),
        ("cost".to_string(), e.cost.clone()),
    ];
    // An empty policy is a text too: without a word about it the human would be asked about nothing.
    if e.kind == "policy" || !(e.was.is_empty() && e.now.is_empty()) {
        let policy_now = || policy_text(&e.now, "flowcmd.entry.policy_empty");
        let (before, was, now) = match e.kind.as_str() {
            // The human may not have answered the last edit of the policy, so its text is not called approved. The first
            // edit has no text before it.
            "policy" if e.was.is_empty() => ("before", String::new(), policy_now()),
            "policy" => {
                let was = policy_text(&e.was, "flowcmd.entry.policy_was_empty");
                ("before", was, policy_now())
            }
            _ => ("was", e.was.clone(), e.now.clone()),
        };
        parts.insert(0, (before.to_string(), was));
        parts.insert(1, ("now".to_string(), now));
    }
    if redo {
        parts.push(("state".into(), t("flowcmd.entry.redo_asked", &[])));
    }
    parts.extend(e.folds.iter().map(|x| ("fold".to_string(), x.clone())));
    Entry {
        id: id.to_string(),
        kind: if e.kind.is_empty() {
            "decision".into()
        } else {
            e.kind.clone()
        },
        sentence,
        parts,
    }
}

/// Name the newest edit of the policy on the list beside each text that cannot be shown, when that one can be.
fn name_later_edit(g: &Gathered, open: &mut [Entry]) {
    let edits = g.log.events.iter().filter_map(|e| match e {
        Ev::PolicyEdited { id } => Some(id.clone()),
        _ => None,
    });
    let gone = t("flowcmd.entry.policy_gone", &[]);
    let shows = |e: &Entry| e.parts.iter().any(|(n, v)| n == "now" && *v != gone);
    let on_list: Vec<String> = edits
        .filter(|id| open.iter().any(|e| e.id == *id))
        .collect();
    let Some(last) = on_list.last() else {
        return;
    };
    if !open.iter().any(|e| e.id == *last && shows(e)) {
        return;
    }
    for e in open.iter_mut().filter(|e| on_list.contains(&e.id)) {
        for (_, text) in e.parts.iter_mut().filter(|(n, v)| n == "now" && *v == gone) {
            *text = t(
                "flowcmd.entry.policy_later",
                &[("text", &gone), ("id", last)],
            );
        }
    }
}

/// The open list and the notes the standing says, with their words.
pub fn lists(g: &Gathered, st: &Standing) -> Lists {
    let now = take(&g.pages).unwrap_or_default();
    let mut out = Lists::default();
    for item in &st.open_list {
        match item {
            Open::Change(id) => {
                if let Some(c) = st.open_changes.iter().find(|c| &c.id == id) {
                    out.open.push(change_entry(g, &now, c));
                }
            }
            Open::Entry(id) => {
                let text = g.log.entries.get(id);
                out.open.push(filed_entry(id, text, false));
                match text.is_some_and(is_without_text) {
                    true => out.without_text.push(id.clone()),
                    false => out.shown.push(id.clone()),
                }
            }
            Open::Redo(id) => {
                out.open.push(filed_entry(id, g.log.entries.get(id), true));
                out.shown.push(id.clone());
            }
        }
    }
    name_later_edit(g, &mut out.open);
    for note in &st.notes {
        match note {
            Note::Fix { id, from, to } => {
                let verdict = verdict_for(&g.log, id, Some(from), Some(to));
                // Two fixes can end in one text, so both texts are in the id.
                let short = [from, to].map(|fp| fp.chars().take(6).collect::<String>());
                let short = short.concat();
                out.notes.push(Entry {
                    id: format!("fix-{id}-{short}"),
                    kind: "fix".into(),
                    sentence: t("flowcmd.entry.fix", &[("id", id)]),
                    parts: vec![
                        (
                            "was".into(),
                            kept_text(&g.log, id, from).unwrap_or_default(),
                        ),
                        (
                            "now".into(),
                            now_text(&now, id, Some(to)).unwrap_or_default(),
                        ),
                        (
                            "why".into(),
                            verdict.map(|v| v.why.clone()).unwrap_or_default(),
                        ),
                        (
                            "who".into(),
                            verdict.map(|v| v.by.clone()).unwrap_or_default(),
                        ),
                    ],
                });
            }
            Note::Decision(id) => out
                .notes
                .push(filed_entry(id, g.log.entries.get(id), false)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::gather::parse_records;
    use crate::flow::decide::{decide, Act, Content, GateKind, JudgeMode, VerdictKind};
    use crate::state::flow::{Opened, VerdictText};

    const V1: &str = "# R\n\n- N-1 | promise | One.\n  more: detail\n- N-2 | promise | Two.\n";
    const V2: &str =
        "# R\n\n- N-1 | promise | One, changed.\n  more: detail\n- N-3 | promise | Three.\n";

    fn gathered(text_now: &str) -> Gathered {
        let (old_pages, _) = parse_records(&[("r".into(), V1.into())]).unwrap();
        let old = take(&old_pages).unwrap();
        let (pages, promises) = parse_records(&[("r".into(), text_now.into())]).unwrap();
        let now = take(&pages).unwrap();
        let fp = |snap: &[Snap], id: &str| snap.iter().find(|s| s.id == id).map(|s| s.fp.clone());
        let mut log = Decoded::default();
        log.opened.push(Opened {
            gate: "g".into(),
            kind: GateKind::Design,
            snapshot: old.clone(),
            page_data_hash: String::new(),
        });
        log.events = vec![
            Ev::GateOpened {
                gate: "g".into(),
                kind: GateKind::Design,
                snapshot: old.iter().map(|s| (s.id.clone(), s.fp.clone())).collect(),
                shown: vec![],
            },
            Ev::PageLinked { gate: "g".into() },
            Ev::Word {
                turn: 1,
                human: true,
                acts: vec![Act::ApproveGate {
                    gate: "g".into(),
                    except: vec![],
                }],
            },
        ];
        if let (Some(from), Some(to)) = (fp(&old, "N-1"), fp(&now, "N-1")) {
            if from != to {
                log.events.push(Ev::Verdict {
                    id: "N-1".into(),
                    from: from.clone(),
                    to: to.clone(),
                    kind: VerdictKind::Change,
                    by_judge: true,
                });
                log.verdicts.push(VerdictText {
                    id: "N-1".into(),
                    from,
                    to,
                    why: "The meaning changed.".into(),
                    by: "judge-1".into(),
                });
            }
        }
        log.events.push(Ev::Decision {
            id: "D-1".into(),
            important: true,
        });
        log.entries.insert(
            "D-1".into(),
            EntryText {
                kind: "decision".into(),
                what: "Chose the small plan.".into(),
                why: "It is cheaper.".into(),
                undo: "Go back to the big plan.".into(),
                cost: "A day.".into(),
                who: "session-1".into(),
                ..EntryText::default()
            },
        );
        Gathered {
            log,
            pages,
            records: vec![("r".into(), text_now.into())],
            promises,
            content: Content {
                repos: vec![],
                clean: false,
            },
            mode: JudgeMode::Normal,
        }
    }

    #[test]
    fn a_change_shows_what_was_approved_what_it_is_now_and_why_and_a_decision_shows_its_facts() {
        let g = gathered(V2);
        let st = decide(&g.input());
        let l = lists(&g, &st);
        let ids: Vec<&str> = l.open.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["chg-N-1", "chg-N-3", "chg-N-2", "D-1"]);
        let part = |e: &Entry, n: &str| {
            e.parts
                .iter()
                .find(|(k, _)| k == n)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let edited = &l.open[0];
        assert!(part(edited, "was").contains("- N-1 | promise | One."));
        assert!(part(edited, "now").contains("One, changed."));
        assert_eq!(part(edited, "why"), "The meaning changed.");
        assert_eq!(part(edited, "who"), "judge-1");
        assert!(l.open[1].sentence.contains("new promise"));
        assert!(l.open[2].sentence.contains("gone"));
        assert_eq!(part(&l.open[2], "now"), "Removed.");
        let d = &l.open[3];
        assert_eq!(d.sentence, "Chose the small plan.");
        assert_eq!(part(d, "cost"), "A day.");
        assert_eq!(l.shown, ["D-1"]);
        assert!(l.notes.is_empty());
    }

    #[test]
    fn a_fix_is_a_note_with_both_texts_and_the_reason() {
        let mut g = gathered(V2);
        // The judge says the edit is only a better wording.
        for ev in &mut g.log.events {
            if let Ev::Verdict { kind, .. } = ev {
                *kind = VerdictKind::Fix;
            }
        }
        let st = decide(&g.input());
        let l = lists(&g, &st);
        assert!(l.open.iter().all(|e| e.id != "chg-N-1"));
        let fix = l.notes.iter().find(|e| e.kind == "fix").unwrap();
        assert!(fix.id.starts_with("fix-N-1-"));
        assert!(fix
            .parts
            .iter()
            .any(|(k, v)| k == "was" && v.contains("One.")));
        assert!(fix
            .parts
            .iter()
            .any(|(k, v)| k == "now" && v.contains("changed")));
    }
}
