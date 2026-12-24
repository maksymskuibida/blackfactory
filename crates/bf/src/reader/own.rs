//! The files of lines without a seal: `from/<who>.<machine>.jsonl` in the intent's folder, one JSON object a
//! line. These lines are no events. The deciding function never sees them: every machine adds them to the open
//! list and to the cleanup list after that function ran. A line without a seal never closes a sealed entry.

use crate::around::cleanup::{self, Entry, State};
use crate::flow::decide::{decide, in_ranges, Ev, Note, Open, Reminder, Standing};
use crate::flowcmd::events::{
    put_before, EntryText, GATE_OPENED, LIST_SHOWN, PAGE_PUBLISHED, WORD_RECORDED,
};
use crate::flowcmd::gather::Gathered;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// The format version of a line. A line of another version is skipped, and the list says so.
const VERSION: u64 = 1;

/// The start of the id of everything a line without a seal adds.
pub const PREFIX: &str = crate::flowcmd::events::UNSEALED;

pub const DECISION: &str = "decision.added";

/// One line of an own file.
#[derive(Clone, Debug)]
pub struct Line {
    /// Made from the file and the line's own text, so a line that is edited counts as a new one.
    pub id: String,
    pub act: String,
    pub who: String,
    pub machine: String,
    pub data: Value,
}

impl Line {
    fn text(&self, key: &str) -> String {
        self.data
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

/// Every line of every own file, in the order of file name and line, and what was left out.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    pub lines: Vec<Line>,
    /// How many lines have a format version this engine does not read.
    pub skipped: usize,
    /// The names of the files that hold something no engine can read.
    pub damaged: Vec<String>,
}

impl Lines {
    /// The sentences on what was left out: none when every line was read.
    pub fn left_out(&self) -> Vec<String> {
        left_out(self.skipped, &self.damaged)
    }
}

/// The folder of the own files of the intent in hand. A session that works on no intent writes beside the
/// project's own files.
fn folder(p: &Project) -> PathBuf {
    match p.layout.has_intent() {
        true => p.layout.intent_git().join("from"),
        false => p.layout.workspace_git().join("from"),
    }
}

/// Only letters, digits, dots, hyphens and underscores; anything else is a hyphen.
fn plain(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() {
        NOBODY.into()
    } else {
        s
    }
}

/// The identity of everybody whose session the engine does not know.
const NOBODY: &str = "unknown";

/// Whether two lines have one speaker, each given as its identity and its machine. A name that stands for everybody
/// the engine does not know is one speaker only on one machine.
pub fn same_speaker(a: (&str, &str), b: (&str, &str)) -> bool {
    a.0 == b.0 && (a.0 != NOBODY || a.1 == b.1)
}

/// The identity of the session or agent that speaks, as the engine names it elsewhere.
pub fn identity(session: Option<&str>) -> String {
    let named = session
        .map(str::to_string)
        .or_else(|| std::env::var("CLAUDE_CODE_SESSION_ID").ok())
        .or_else(|| std::env::var("CLAUDE_SESSION_ID").ok())
        .unwrap_or_default();
    plain(&named)
}

/// The random id this machine keeps in the project's local folder, so two clones never write one file.
pub fn machine(p: &Project) -> R<String> {
    let dir = crate::store::layout::workspace_bf(&p.root);
    let file = dir.join("machine-id");
    if let Ok(s) = fs::read_to_string(&file) {
        if !s.trim().is_empty() {
            return Ok(plain(s.trim()));
        }
    }
    fs::create_dir_all(&dir)?;
    let id = util::random_hex(4)?;
    fs::write(&file, format!("{id}\n"))?;
    Ok(id)
}

fn id_of(file: &str, line: &str) -> String {
    let hash = util::sha256_hex(format!("{file}\n{line}").as_bytes());
    format!("{PREFIX}{}", &hash[..8])
}

/// Add a line to this session's own file and return its id.
pub fn write(p: &Project, who: &str, act: &str, data: Value) -> R<String> {
    let machine = machine(p)?;
    let name = format!("{who}.{machine}.jsonl");
    let line = serde_json::to_string(&json!({
        "v": VERSION,
        "act": act,
        "at": util::now(),
        "who": who,
        "machine": machine,
        "data": data,
    }))?;
    let dir = folder(p);
    fs::create_dir_all(&dir)?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(&name))?;
    writeln!(f, "{line}")?;
    Ok(id_of(&name, &line))
}

/// Read every own file of the intent in hand.
pub fn read(p: &Project) -> Lines {
    read_in(&folder(p))
}

/// The lines of every own file of the project, whichever intent it lies with.
pub fn read_all(p: &Project) -> Vec<Line> {
    let mut folders = BTreeSet::from([p.layout.workspace_git().join("from")]);
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if let Ok(l) = p.layout.with_intent(&space, &intent) {
            folders.insert(l.intent_git().join("from"));
        }
    }
    folders.iter().flat_map(|f| read_in(f).lines).collect()
}

fn read_in(folder: &std::path::Path) -> Lines {
    let mut out = Lines::default();
    let Ok(dir) = fs::read_dir(folder) else {
        return out;
    };
    let mut files: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    for file in files {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let bytes = fs::read(&file);
        // One bad byte costs the line it stands in at most, and the file is named.
        let text = String::from_utf8_lossy(bytes.as_deref().unwrap_or_default());
        let mut damaged = bytes.is_err() || matches!(text, std::borrow::Cow::Owned(_));
        for raw in text.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
                damaged = true;
                continue;
            };
            if parsed["v"].as_u64() != Some(VERSION) {
                out.skipped += 1;
                continue;
            }
            let s = |k: &str| parsed[k].as_str().unwrap_or("").to_string();
            out.lines.push(Line {
                id: id_of(&name, raw),
                act: s("act"),
                who: s("who"),
                machine: s("machine"),
                data: parsed["data"].clone(),
            });
        }
        if damaged {
            out.damaged.push(name);
        }
    }
    out
}

/// Where the lines without a seal and the entries about rule files were put in front of the human, and what a moved
/// message did not know of it.
#[derive(Default)]
pub struct Seen {
    /// The places of the lines that showed each id: a list, or the page of a gate, which shows it once the page has a
    /// link.
    at: BTreeMap<String, Vec<u64>>,
    /// The lines that a sync put before a message, by the place of the message.
    unknown: BTreeMap<u64, Vec<(u64, u64)>>,
}

impl Seen {
    pub fn of(log: &[Value]) -> Seen {
        let mut out = Seen::default();
        // The place of the newest opening of each gate, with what its page shows.
        let mut on_page: BTreeMap<String, (u64, Value)> = BTreeMap::new();
        let text = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
        for e in log {
            let at = e["seq"].as_u64().unwrap_or(u64::MAX);
            let ids = match e["kind"].as_str() {
                Some("human.turn") => {
                    let unknown = put_before(e);
                    if !unknown.is_empty() {
                        out.unknown.insert(at, unknown);
                    }
                    continue;
                }
                Some(GATE_OPENED) => {
                    let page = ["gate", &text(e, "gate")].join("-");
                    on_page.insert(page, (at, e["shown"].clone()));
                    continue;
                }
                Some(PAGE_PUBLISHED) => {
                    let name = text(e, "name");
                    // The page of an opening that the line did not know is another one.
                    let hides = put_before(e);
                    if on_page
                        .get(&name)
                        .is_some_and(|(at, _)| in_ranges(&hides, *at))
                    {
                        continue;
                    }
                    // A page that is linked again still shows what it showed.
                    on_page.get(&name).cloned().unwrap_or_default().1
                }
                Some(LIST_SHOWN) => e["unsealed"].clone(),
                _ => continue,
            };
            for id in ids.as_array().into_iter().flatten() {
                if let Some(id) = id.as_str().filter(|i| crate::rulefiles::list::joins(i)) {
                    out.at.entry(id.to_string()).or_default().push(at);
                }
            }
        }
        out
    }

    /// Whether any line showed the id.
    pub fn ever(&self, id: &str) -> bool {
        self.at.contains_key(id)
    }

    /// Whether the id was shown before the message at `turn` where the human could see it. `also` are the lines that
    /// the word did not know.
    pub fn before(&self, id: &str, turn: u64, also: &[(u64, u64)]) -> bool {
        self.last_before(id, turn, also).is_some()
    }

    /// The last line that showed the id before the message at `turn`, as [`Self::before`] counts them.
    pub fn last_before(&self, id: &str, turn: u64, also: &[(u64, u64)]) -> Option<u64> {
        let unknown = self.unknown.get(&turn).map_or(&[][..], Vec::as_slice);
        let places = self.at.get(id)?.iter().copied();
        let known =
            places.filter(|at| *at < turn && !in_ranges(unknown, *at) && !in_ranges(also, *at));
        known.max()
    }
}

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

fn left_out(skipped: usize, damaged: &[String]) -> Vec<String> {
    let n = skipped.to_string();
    let version = (skipped > 0).then(|| t("reader.unsealed.skipped", &[("n", &n)]));
    let files = damaged.join(", ");
    let bad = (!damaged.is_empty()).then(|| t("reader.unsealed.damaged", &[("files", &files)]));
    version.into_iter().chain(bad).collect()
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
