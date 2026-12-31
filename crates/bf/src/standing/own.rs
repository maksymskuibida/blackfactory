//! What the lines without a seal add to the open list and to the cleanup list, after the deciding function ran.
//! The lines are read in `facts::own_lines`. A line without a seal never closes a sealed entry.

pub use crate::facts::own_lines::{
    identity, machine, read, read_all, same_speaker, write, Line, Lines, DECISION, PREFIX,
};

use crate::facts::gather::Gathered;
use crate::facts::own_lines::{plain, NOBODY};
use crate::flow::decide::{decide, Ev, Note, Open, Reminder, Standing};
use crate::refusal::R;
use crate::rulefiles::seen::Seen;
use crate::standing::cleanup::{self, Entry, State};
use crate::state::flow::{put_before, EntryText, WORD_RECORDED};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The ids that the human's words have covered: every id a word of the human recorded as seen that was shown
/// before the human spoke, or that their own words name. The id is made from the line, so words from before the line
/// cannot hold it.
pub fn covered(log: &[Value], human: &BTreeSet<u64>) -> BTreeSet<String> {
    let seen = Seen::of(log);
    let mut out = BTreeSet::new();
    for e in log.iter().filter(|e| e["kind"] == WORD_RECORDED) {
        if !e["seq"].as_u64().is_some_and(|s| human.contains(&s)) {
            continue;
        }
        let (turn, unknown) = (e["turn"].as_u64().unwrap_or(0), put_before(e));
        let kept = e["acts"].as_array().into_iter().flatten();
        let by_name: BTreeSet<&str> = kept
            .filter(|a| a["act"] == "keep")
            .flat_map(|a| a["named"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        let ids = e["unsealed"].as_array().into_iter().flatten();
        let ids = ids.filter_map(Value::as_str);
        out.extend(
            ids.filter(|id| seen.before(id, turn, &unknown) || by_name.contains(id))
                .map(str::to_string),
        );
    }
    out
}

/// The ids of the important decisions of every line without a seal.
pub fn decision_ids(p: &Project) -> Vec<String> {
    read(p)
        .lines
        .iter()
        .filter(|l| l.act == DECISION && l.data["important"].as_bool().unwrap_or(false))
        .map(|l| l.id.clone())
        .collect()
}

/// A thing in the middle of a line, with who said it and that it has no seal.
pub fn named(what: &str, who: &str) -> String {
    t("reader.unsealed.named", &[("what", what), ("who", who)])
}

/// The words that say who said a thing and that it has no seal.
fn said_by(what: &str, who: &str) -> String {
    t("reader.unsealed.line", &[("what", what), ("who", who)])
}

/// Add the decisions without a seal that no word of the human covers to the open list or the notes, the entries
/// about the rule files of the project to the open list, and the
/// cleanup entries without a seal that are left to what keeps the intent from being finished.
pub fn join(cx: &mut Cx, g: &mut Gathered, st: &mut Standing) -> R<()> {
    let p = cx.project().clone();
    let own = read(&p);
    let log = match own.lines.is_empty() {
        true => Vec::new(),
        false => cx.log_lines()?,
    };
    if !own.lines.is_empty() {
        let human = cx.state()?.human_words.clone();
        add_decisions(&own, &covered(&log, &human), g, st);
    }
    crate::rulefiles::list::join(&p, g, st);
    crate::rulefiles::fill_policy_texts(&p, g.log.entries.values_mut());
    if st.reminder.is_none() && !st.open_list.is_empty() {
        st.reminder = st.back.map(|turn| Reminder { turn });
    }
    if own.lines.is_empty() {
        return Ok(());
    }
    let left: Vec<String> = cleanup_list(&sealed_cleanup(&log), &log, &own)
        .entries
        .into_iter()
        .filter(|e| e.key.starts_with(PREFIX) && e.state == State::Left)
        .map(|e| e.key)
        .collect();
    if !left.is_empty() {
        st.cleanup_left.extend(left);
        st.finished = false;
    }
    Ok(())
}

/// What the deciding function says of the facts, with the lines without a seal joined after it ran.
pub fn standing(cx: &mut Cx, g: &mut Gathered) -> R<Standing> {
    let mut st = decide(&g.input());
    join(cx, g, &mut st)?;
    st.half_moved = super::old_runs::half_moved_here(cx.project());
    Ok(st)
}

/// The cleanup list of the intent as every machine shows it.
pub fn all_cleanup(p: &Project, log: &[Value]) -> Vec<Entry> {
    whole_cleanup(p, log).entries
}

fn add_decisions(own: &Lines, covered: &BTreeSet<String>, g: &mut Gathered, st: &mut Standing) {
    for line in own.lines.iter().filter(|l| l.act == DECISION) {
        // An entry the human asked to redo is known to the function through their word: it says where the
        // entry stands, and only the text comes from here.
        let decided = g
            .log
            .events
            .iter()
            .any(|e| matches!(e, Ev::Decision { id, .. } if id == &line.id));
        if !decided && covered.contains(&line.id) {
            continue;
        }
        g.log.entries.insert(line.id.clone(), decision_text(line));
        if decided {
            continue;
        }
        if line.data["important"].as_bool().unwrap_or(false) {
            st.open_list.push(Open::Entry(line.id.clone()));
        } else {
            st.notes.push(Note::Decision(line.id.clone()));
        }
    }
}

/// The sealed cleanup entries of the log.
pub fn sealed_cleanup(log: &[Value]) -> Vec<Entry> {
    let pairs: Vec<(String, Value)> = log
        .iter()
        .filter_map(|e| Some((e["kind"].as_str()?.to_string(), e.clone())))
        .collect();
    cleanup::fold(&pairs)
}

/// The cleanup list with the lines without a seal, and what those lines tried that changes nothing.
#[derive(Debug, Default)]
pub struct CleanupList {
    pub entries: Vec<Entry>,
    /// (key, who) of each line that tried to close what it may not close.
    pub ignored: Vec<(String, String)>,
    /// The entries without a seal whose thing is on this machine or on the remote, by key.
    pub places: BTreeMap<String, (String, String)>,
}

/// Join the sealed entries and the lines. A line closes an entry only when a line of the same speaker added
/// it. A sealed event of the key machine closes an entry without a seal.
pub fn cleanup_list(sealed: &[Entry], log: &[Value], own: &Lines) -> CleanupList {
    let mut out = CleanupList {
        entries: sealed.to_vec(),
        ..CleanupList::default()
    };
    for line in own.lines.iter().filter(|l| l.act == cleanup::ADDED) {
        out.places
            .insert(line.id.clone(), (line.machine.clone(), line.text("place")));
        out.entries.push(Entry {
            key: line.id.clone(),
            kind: line.text("thing"),
            target: line.text("target"),
            who: line.who.clone(),
            why: line.text("why"),
            state: State::Left,
            stays_why: String::new(),
            machine: String::new(),
            remote: false,
        });
    }
    for line in own
        .lines
        .iter()
        .filter(|l| l.act == cleanup::REMOVED || l.act == cleanup::STAYS)
    {
        let key = line.text("key");
        let of = out.places.get(&key).map_or("", |(machine, _)| machine);
        let own = |e: &&mut Entry| {
            e.key == key
                && key.starts_with(PREFIX)
                && same_speaker((&e.who, of), (&line.who, &line.machine))
        };
        match out.entries.iter_mut().find(own) {
            Some(e) => close(e, &line.act, &line.text("why")),
            None => out.ignored.push((key, line.who.clone())),
        }
    }
    for ev in log {
        let kind = ev["kind"].as_str().unwrap_or("");
        let key = ev["key"].as_str().unwrap_or("");
        if !key.starts_with(PREFIX) || (kind != cleanup::REMOVED && kind != cleanup::STAYS) {
            continue;
        }
        if let Some(e) = out.entries.iter_mut().find(|e| e.key == key) {
            close(e, kind, ev["why"].as_str().unwrap_or(""));
        }
    }
    out
}

/// The important decisions without a seal that a word of the human covered, with their words.
pub fn covered_decisions(cx: &mut Cx) -> R<Vec<(String, EntryText)>> {
    let own = read(&cx.project().clone());
    if own.lines.is_empty() {
        return Ok(Vec::new());
    }
    let log = cx.log_lines()?;
    let covered = covered(&log, &cx.state()?.human_words);
    Ok(own
        .lines
        .iter()
        .filter(|l| l.act == DECISION && covered.contains(&l.id))
        .filter(|l| l.data["important"].as_bool().unwrap_or(false))
        .map(|l| (l.id.clone(), decision_text(l)))
        .collect())
}

fn decision_text(line: &Line) -> EntryText {
    // The name that the speaker gave, beside the identity that the engine wrote.
    let given = line.text("who");
    let who = match given.trim() {
        "" => line.who.clone(),
        name if plain(name) == line.who => line.who.clone(),
        name if line.who == NOBODY => name.to_string(),
        name => t(
            "reader.unsealed.for",
            &[("named", name), ("who", &line.who)],
        ),
    };
    EntryText {
        kind: "decision".into(),
        what: said_by(&line.text("what"), &who),
        why: line.text("why"),
        undo: line.text("undo"),
        cost: line.text("redo_cost"),
        who,
        ..EntryText::default()
    }
}

/// A line of the list with who said it, where the thing is and that it has no seal; a sealed line on a reader
/// says that it was not checked.
pub fn row_words(p: &Project, list: &CleanupList, e: &Entry, line: String) -> String {
    let Some((where_it_is, place)) = list.places.get(&e.key) else {
        let line = match elsewhere(p, list, e) {
            _ if e.remote => t("reader.cleanup.on_remote", &[("line", &line)]),
            true if !e.machine.is_empty() => t("reader.cleanup.on_another", &[("line", &line)]),
            _ => line,
        };
        return crate::reader::mark(p, &line);
    };
    let place = if place == "remote" {
        t("reader.cleanup.remote", &[])
    } else if machine(p).is_ok_and(|mine| &mine == where_it_is) {
        t("reader.cleanup.here", &[])
    } else {
        t("reader.cleanup.there", &[("machine", where_it_is)])
    };
    t(
        "reader.cleanup.unsealed",
        &[("line", &line), ("who", &e.who), ("place", &place)],
    )
}

/// Whether the entry's thing is not on this machine, so no path of it can be looked at here. A sealed entry
/// that names no machine is taken for one of the machine that holds the key.
pub fn elsewhere(p: &Project, list: &CleanupList, e: &Entry) -> bool {
    let other = |id: &str| machine(p).map_or(true, |mine| mine != id);
    match list.places.get(&e.key) {
        Some((id, place)) => place == "remote" || other(id),
        None if e.remote => true,
        None if !e.machine.is_empty() => other(&e.machine),
        None => crate::reader::is_reader(p),
    }
}

/// The list as it stands, from the sealed events and the lines of every machine.
pub fn whole_cleanup(p: &Project, log: &[Value]) -> CleanupList {
    cleanup_list(&sealed_cleanup(log), log, &read(p))
}

fn close(e: &mut Entry, act: &str, why: &str) {
    if act == cleanup::STAYS {
        e.state = State::Stays;
        e.stays_why = why.to_string();
    } else {
        e.state = State::Done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(id: &str, act: &str, who: &str, data: Value) -> Line {
        Line {
            id: id.into(),
            act: act.into(),
            who: who.into(),
            machine: "m".into(),
            data,
        }
    }

    #[test]
    fn a_line_closes_only_what_its_own_identity_added_and_never_a_sealed_entry() {
        let sealed = vec![Entry {
            key: "C-1".into(),
            kind: "build".into(),
            target: "t".into(),
            who: "a".into(),
            why: "w".into(),
            state: State::Left,
            stays_why: String::new(),
            machine: String::new(),
            remote: false,
        }];
        let own = Lines {
            lines: vec![
                line("from-1", cleanup::ADDED, "a", json!({"thing": "other"})),
                line("from-2", cleanup::ADDED, "a", json!({"thing": "other"})),
                line("x1", cleanup::REMOVED, "a", json!({"key": "from-1"})),
                line("x2", cleanup::REMOVED, "b", json!({"key": "from-2"})),
                line("x3", cleanup::REMOVED, "a", json!({"key": "C-1"})),
            ],
            ..Lines::default()
        };
        let got = cleanup_list(&sealed, &[], &own);
        let state = |k: &str| got.entries.iter().find(|e| e.key == k).unwrap().state;
        assert_eq!(state("from-1"), State::Done);
        assert_eq!(state("from-2"), State::Left);
        assert_eq!(state("C-1"), State::Left);
        assert_eq!(got.ignored.len(), 2);
        // The key machine's sealed event closes an entry of another identity.
        let log = [json!({"kind": cleanup::REMOVED, "key": "from-2", "why": "gone"})];
        let got = cleanup_list(&sealed, &log, &own);
        assert!(got
            .entries
            .iter()
            .any(|e| e.key == "from-2" && e.state == State::Done));
    }

    #[test]
    fn only_the_humans_words_cover_a_line_and_a_new_line_stays_open() {
        let log = [
            json!({"kind": "gate.opened", "seq": 0, "gate": "g", "shown": ["from-a", "from-b", "D-1"]}),
            json!({"kind": "page.published", "seq": 1, "name": "gate-g"}),
            json!({"kind": "word.recorded", "seq": 3, "turn": 2, "unsealed": ["from-a", "from-c"]}),
            json!({"kind": "word.recorded", "seq": 4, "turn": 2, "unsealed": ["from-b"]}),
            json!({"kind": "list.shown", "seq": 5, "unsealed": ["from-c"]}),
        ];
        let human: BTreeSet<u64> = [3].into_iter().collect();
        let got = covered(&log, &human);
        // `from-b` was in a word that is not the human's, `from-c` was shown only after the human spoke.
        assert_eq!(got.into_iter().collect::<Vec<_>>(), ["from-a"]);
    }
}
