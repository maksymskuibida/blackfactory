//! One log written on two machines. Git never merges a log: the remote's lines stay as they are, byte for byte, and
//! the lines written here that the remote lacks go after them with new numbers and new seals. Numbers and ids that
//! name a moved line follow it, in every log ([`super::numbers`]).
//!
//! This module works on texts alone. It reads no file and calls no git, so [`super::sync`] can join before it moves
//! anything.

use super::numbers::{self, In, VERIFICATION};
use crate::events::head::PLACE_KEY;
use crate::events::{event_hash, FIRST_SEAL, LOG_JOINED, PUT_BEFORE};
use crate::flowcmd::events::put_before;
use crate::refusal::R;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The name of the workspace log, as the lines of other logs name it.
pub const WORKSPACE: &str = crate::events::head::WORKSPACE_WORD;

/// The field of a moved line with the ids it had before each sync that gave it another one, the oldest first.
pub const IDS_BEFORE: &str = "ids_before";

/// The whole lines of a log. A last line a killed process left half written is no line yet: the next
/// append takes it away. A blank line is none either: the engine reads past it, and it has no number.
pub fn lines(text: Option<&str>) -> Vec<&str> {
    let mut out: Vec<&str> = text
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).collect())
        .unwrap_or_default();
    let torn = |l: &&str| l.starts_with('{') && serde_json::from_str::<Value>(l).is_err();
    if out.last().is_some_and(torn) {
        out.pop();
    }
    out
}

/// The number of the first line of a log that does not end with one plain line break: the break is missing, a blank line
/// follows it, or it is one of another system. The engine writes no such line, and an editor does.
pub fn odd_end(text: &str) -> Option<u64> {
    let mut parts: Vec<&str> = text.split('\n').collect();
    let rest = parts.pop().unwrap_or("");
    let odd = |l: &&str| l.trim().is_empty() || l.ends_with('\r');
    let at = match parts.iter().position(odd) {
        Some(at) if parts[at].trim().is_empty() => at.max(1),
        Some(at) => at + 1,
        None if rest.is_empty() => return None,
        None if rest.trim().is_empty() => parts.len(),
        None => parts.len() + 1,
    };
    Some(at as u64)
}

/// How many lines two logs begin with together.
pub fn common(a: &[&str], b: &[&str]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// How many lines two logs begin with together when their seals are left out.
fn common_words(a: &[&str], b: &[&str]) -> usize {
    let bare = |l: &str| {
        let mut m = parsed(l)?;
        m.remove("h");
        m.remove("prev");
        Some(m)
    };
    let same = |(x, y): &(&&str, &&str)| x == y || bare(x).is_some_and(|m| Some(m) == bare(y));
    a.iter().zip(b).take_while(same).count()
}

/// The two texts of one log.
#[derive(Clone, Debug, Default)]
pub struct Pair {
    /// `space/intent`, or `workspace`.
    pub name: String,
    /// The name inside the seal of its lines. None for the flat place, whose lines hold no name.
    pub sealed_as: Option<String>,
    pub there: Option<String>,
    pub here: Option<String>,
    /// The text that both sides knew, when the human took the log of the remote in its place. The lines written here are
    /// those after it, and the remote's log stays as a whole.
    pub replaced: Option<String>,
}

/// A log after the join.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Log {
    pub name: String,
    pub text: String,
    /// How many lines both sides began with, and the seal of the last of them.
    pub common: (u64, String),
    /// How many lines the log holds now, and the seal of the last.
    pub head: (u64, String),
    /// How many lines written here were moved.
    pub moved: usize,
    /// The ids that changed: the old one and the new one.
    pub ids: Vec<(String, String)>,
    /// The sessions of the human's messages, when both sides hold some of different sessions.
    pub sessions: Vec<String>,
}

/// Why the logs were not joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A line written here has no good seal: it is given no new one.
    Seal { log: String, seq: u64 },
    /// The table of numbers does not know the kind of a line that has to move.
    Kind { log: String, seq: u64, kind: String },
}

fn parsed(line: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(line) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

fn text_at<'a>(m: &'a Map<String, Value>, key: &str) -> &'a str {
    m.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The seal a line had when it was first written.
fn first_seal(m: &Map<String, Value>) -> &str {
    match text_at(m, FIRST_SEAL) {
        "" => text_at(m, "h"),
        first => first,
    }
}

/// The number of the first line after the first `from` ones that this key did not seal in this place, if any.
pub fn bad_seal(key: &str, sealed_as: Option<&str>, all: &[&str], from: usize) -> Option<u64> {
    let mut prev = match from {
        0 => String::new(),
        n => all
            .get(n - 1)
            .and_then(|l| parsed(l))
            .map_or(String::new(), |m| text_at(&m, "h").to_string()),
    };
    for (i, line) in all.iter().enumerate().skip(from) {
        let seq = i as u64 + 1;
        let Some(m) = parsed(line) else {
            return Some(seq);
        };
        let good = m.get("seq").and_then(Value::as_u64) == Some(seq)
            && text_at(&m, "prev") == prev
            && m.get(PLACE_KEY).and_then(Value::as_str) == sealed_as
            && text_at(&m, "h") == event_hash(key, &prev, &m);
        if !good {
            return Some(seq);
        }
        prev = text_at(&m, "h").to_string();
    }
    None
}

/// The numbers as ranges, in order.
fn ranges(numbers: &BTreeSet<u64>) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    for n in numbers {
        match out.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => out.push((*n, *n)),
        }
    }
    out
}

/// The ids that change, by the letter and the old number. The ids of the hook table and of the proposals are counted
/// in the workspace log and named in every log; the others belong to the log they are counted in.
type Ids = HashMap<(String, String, u64), u64>;

/// The keys of the cleanup list that somebody chose on both sides, by the log and the old key.
type Keys = HashMap<(String, String), String>;

/// One log while it is joined.
struct Side<'a> {
    pair: &'a Pair,
    there: Vec<&'a str>,
    here: Vec<&'a str>,
    /// How many lines both sides begin with, as they are written.
    common: usize,
    /// How many of the remote's lines, and of the lines here, both sides knew. Both are `common` but where the human took
    /// the remote's log in the place of the one that both knew.
    known_there: usize,
    known_here: usize,
    /// The remote's new lines and the ones written here, parsed.
    theirs: Vec<Map<String, Value>>,
    ours: Vec<Map<String, Value>>,
    /// The number each line written here gets: the next free one, or that of the line of the remote that is a copy of
    /// it.
    now: BTreeMap<u64, u64>,
    /// The lines written here that the remote holds already.
    copies: BTreeSet<u64>,
    /// The remote's lines that the lines written here did not know.
    unknown: BTreeSet<u64>,
}

impl<'a> Side<'a> {
    fn new(pair: &'a Pair, key: &str) -> Result<Side<'a>, Stop> {
        let (there, here) = (lines(pair.there.as_deref()), lines(pair.here.as_deref()));
        let common = common(&there, &here);
        let (known_there, known_here) = match pair.replaced.as_deref() {
            Some(old) => {
                let old = lines(Some(old));
                (common_words(&there, &old), old.len().min(here.len()))
            }
            None => (common, common),
        };
        // A line that was changed by hand must not come out of this with a good seal.
        if let Some(seq) = bad_seal(key, pair.sealed_as.as_deref(), &here, known_here) {
            let log = pair.name.clone();
            return Err(Stop::Seal { log, seq });
        }
        let new = |all: &[&str], from: usize| {
            all[from..]
                .iter()
                .map(|l| parsed(l).unwrap_or_default())
                .collect()
        };
        let (theirs, ours): (Vec<_>, Vec<_>) = (new(&there, known_there), new(&here, known_here));
        let known: HashMap<&str, u64> = theirs
            .iter()
            .enumerate()
            .map(|(i, m)| (first_seal(m), (known_there + i) as u64 + 1))
            .collect();
        let mut next = there.len() as u64;
        let (mut now, mut copies) = (BTreeMap::new(), BTreeSet::new());
        let mut unknown: BTreeSet<u64> = (known_there as u64 + 1..=there.len() as u64).collect();
        for (i, m) in ours.iter().enumerate() {
            let was = (known_here + i) as u64 + 1;
            match known.get(first_seal(m)) {
                Some(at) => {
                    copies.insert(was);
                    unknown.remove(at);
                    now.insert(was, *at);
                }
                None => {
                    next += 1;
                    now.insert(was, next);
                }
            }
        }
        Ok(Side {
            pair,
            there,
            here,
            common,
            known_there,
            known_here,
            theirs,
            ours,
            now,
            copies,
            unknown,
        })
    }

    /// The lines written here with their old numbers, without the ones the remote holds.
    fn kept(&self) -> impl Iterator<Item = (u64, &Map<String, Value>)> {
        let numbered = self.ours.iter().enumerate();
        numbered
            .map(|(i, m)| ((self.known_here + i) as u64 + 1, m))
            .filter(|(was, _)| !self.copies.contains(was))
    }

    /// The new number of a line, or its own when it did not move.
    fn number(&self, was: u64) -> u64 {
        self.now.get(&was).copied().unwrap_or(was)
    }

    /// The new ids of what the lines written here count.
    fn count_ids(&self, ids: &mut Ids, changed: &mut Vec<(String, String)>) {
        let counted = |m: &Map<String, Value>| numbers::counted(&Value::Object(m.clone()));
        let mut used: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
        let mut last: BTreeMap<&str, u64> = BTreeMap::new();
        let old = self.there[..self.known_there]
            .iter()
            .filter_map(|l| parsed(l))
            .filter_map(|m| counted(&m));
        for (letter, n) in old.chain(self.theirs.iter().filter_map(counted)) {
            used.entry(letter).or_default().insert(n);
        }
        let ours = self.ours.iter().filter_map(counted);
        for (letter, n) in ours.chain(used.iter().flat_map(|(l, v)| v.iter().map(|n| (*l, *n)))) {
            let top = last.entry(letter).or_default();
            *top = (*top).max(n);
        }
        for (i, m) in self.ours.iter().enumerate() {
            let Some((letter, n)) = counted(m) else {
                continue;
            };
            let was = (self.known_here + i) as u64 + 1;
            let new = if self.copies.contains(&was) {
                // The remote's copy of the line may have another id already.
                let copy = self.number(was) as usize - self.known_there - 1;
                let new = counted(&self.theirs[copy]).map_or(n, |c| c.1);
                if new != n {
                    changed.push((format!("{letter}-{n}"), format!("{letter}-{new}")));
                }
                new
            } else if used.get(letter).is_some_and(|u| u.contains(&n)) {
                let top = last.entry(letter).or_default();
                *top += 1;
                changed.push((format!("{letter}-{n}"), format!("{letter}-{top}")));
                *top
            } else {
                n
            };
            if new != n {
                ids.insert((self.pair.name.clone(), letter.to_string(), n), new);
            }
        }
    }

    /// The new keys of the entries of the cleanup list whose key somebody chose here and on the other machine too.
    fn chosen_keys(&self, keys: &mut Keys, changed: &mut Vec<(String, String)>) {
        let chosen = |m: &Map<String, Value>| {
            let line = Value::Object(m.clone());
            let key = numbers::key_added(&line)?.to_string();
            numbers::counted(&line).is_none().then_some(key)
        };
        let there = self.there.iter().filter_map(|l| parsed(l));
        let there: BTreeSet<String> = there.filter_map(|m| chosen(&m)).collect();
        let mut used = there.clone();
        used.extend(self.ours.iter().filter_map(chosen));
        for (i, m) in self.ours.iter().enumerate() {
            let Some(key) = chosen(m) else {
                continue;
            };
            let was = (self.known_here + i) as u64 + 1;
            let new = if self.copies.contains(&was) {
                let copy = self.number(was) as usize - self.known_there - 1;
                chosen(&self.theirs[copy]).unwrap_or_else(|| key.clone())
            } else if there.contains(&key) {
                numbers::free_key(&key, &used)
            } else {
                continue;
            };
            if new != key {
                used.insert(new.clone());
                changed.push((key.clone(), new.clone()));
                keys.insert((self.pair.name.clone(), key), new);
            }
        }
    }

    /// Whether anything of the remote stands between what both began with and the lines written here.
    fn parted(&self) -> bool {
        self.there.len() > self.known_there && self.here.len() > self.known_here
    }
}

/// The new number behind an id that a line of the log `log` names.
fn renamed(ids: &Ids, log: &str, letter: &str, n: u64) -> Option<u64> {
    let of = |log: &str| ids.get(&(log.to_string(), letter.to_string(), n)).copied();
    of(log).or_else(|| of(WORKSPACE).filter(|_| matches!(letter, "H" | "RP")))
}

/// Move every number of a line. `log` is the log the line lies in.
fn move_numbers(
    line: &mut Value,
    log: &str,
    sides: &BTreeMap<&str, Side>,
    ids: &Ids,
    keys: &Keys,
) -> bool {
    let Some(row) = line["kind"].as_str().and_then(numbers::row_of) else {
        return false;
    };
    let number = |of: &str, n: u64| sides.get(of).map_or(n, |s| s.number(n));
    for (path, place) in row.lines {
        let of = match place {
            In::Own => log.to_string(),
            In::Workspace => WORKSPACE.to_string(),
            In::Named(path) => match path.split('.').fold(&*line, |v, k| &v[k]).as_str() {
                None | Some("") => log.to_string(),
                Some(named) => named.to_string(),
            },
            In::OfIntent => {
                let part = |k: &str| line[k].as_str().unwrap_or("").to_string();
                [part("space"), part("intent")].join("/")
            }
        };
        numbers::each_at(line, path, &mut |v| {
            if let Some(n) = v.as_u64() {
                *v = json!(number(&of, n));
            }
        });
    }
    let own = row.counted.map(|(_, field)| field);
    for path in own.iter().chain(row.names) {
        let is_key = numbers::holds_key(row.kind, path);
        numbers::each_at(line, path, &mut |v| {
            let chosen = v.as_str().filter(|_| is_key);
            let chosen = chosen.and_then(|k| keys.get(&(log.to_string(), k.to_string())));
            if let Some(new) = chosen {
                *v = json!(new);
                return;
            }
            let new = match v.as_u64() {
                Some(n) => renamed(ids, log, VERIFICATION, n).map(|n| json!(n)),
                None => v.as_str().and_then(numbers::split).and_then(|(letter, n)| {
                    let new = renamed(ids, log, letter, n)?;
                    Some(json!(format!("{letter}-{new}")))
                }),
            };
            if let Some(new) = new {
                *v = new;
            }
        });
    }
    true
}

/// The text of a log that grows line by line.
struct Out {
    text: String,
    count: u64,
    last: String,
}

impl Out {
    fn of(raw: &[&str]) -> Out {
        let last = raw.last().and_then(|l| parsed(l)).unwrap_or_default();
        Out {
            text: raw.iter().map(|l| format!("{l}\n")).collect(),
            count: raw.len() as u64,
            last: text_at(&last, "h").to_string(),
        }
    }

    fn seal(&mut self, key: &str, mut m: Map<String, Value>) -> R<()> {
        m.remove("h");
        m.insert("seq".into(), json!(self.count + 1));
        m.insert("prev".into(), json!(self.last));
        let h = event_hash(key, &self.last, &m);
        m.insert("h".into(), json!(h));
        self.text
            .push_str(&serde_json::to_string(&Value::Object(m))?);
        self.text.push('\n');
        self.count += 1;
        self.last = h;
        Ok(())
    }
}

fn sessions_of<'a>(lines: impl Iterator<Item = &'a Map<String, Value>>) -> BTreeSet<&'a str> {
    lines
        .filter(|m| text_at(m, "kind") == "human.turn")
        .map(|m| text_at(m, "session"))
        .collect()
}

/// Join the logs that both sides wrote, and carry the numbers they name into the others. The answer holds the logs
/// whose lines here got another text; a log that is not in it stands as the longer side has it.
///
/// The remote's lines were checked by the caller. The ones written here are checked before they are sealed again.
pub fn join(key: &str, pairs: &[Pair]) -> R<Result<Vec<Log>, Stop>> {
    let mut sides: BTreeMap<&str, Side> = BTreeMap::new();
    for pair in pairs {
        match Side::new(pair, key) {
            Ok(side) => sides.insert(&pair.name, side),
            Err(stop) => return Ok(Err(stop)),
        };
    }
    if !sides.values().any(Side::parted) {
        return Ok(Ok(Vec::new()));
    }
    let (mut ids, mut keys) = (Ids::new(), Keys::new());
    let mut changed: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for (name, side) in &sides {
        let changed = changed.entry(name).or_default();
        side.count_ids(&mut ids, changed);
        side.chosen_keys(&mut keys, changed);
    }

    let mut out: Vec<Log> = Vec::new();
    for (name, side) in &sides {
        let mut log = Out::of(&side.there);
        let (mut moved, mut differs) = (0, side.there.len() > side.known_there);
        for (was, m) in side.kept() {
            let mut line = Value::Object(m.clone());
            if !move_numbers(&mut line, name, &sides, &ids, &keys) {
                return Ok(Err(Stop::Kind {
                    log: name.to_string(),
                    seq: was,
                    kind: text_at(m, "kind").to_string(),
                }));
            }
            let old = Value::Object(m.clone());
            let had = match (numbers::counted(&old), numbers::counted(&line)) {
                (Some((letter, old)), Some((_, new))) => {
                    (old != new).then(|| format!("{letter}-{old}"))
                }
                _ => numbers::key_added(&old)
                    .filter(|key| numbers::key_added(&line) != Some(key))
                    .map(str::to_string),
            };
            if let Some(had) = had {
                let mut before = line[IDS_BEFORE].as_array().cloned().unwrap_or_default();
                before.push(json!(had));
                line[IDS_BEFORE] = json!(before);
            }
            let mut unknown = side.unknown.clone();
            for (from, to) in put_before(&line) {
                unknown.extend((from..=to).map(|n| side.number(n)));
            }
            if !unknown.is_empty() {
                let list = ranges(&unknown);
                let list: Vec<Value> = list
                    .iter()
                    .map(|(a, b)| json!({"from": a, "to": b}))
                    .collect();
                line[PUT_BEFORE] = json!(list);
            }
            let same = !differs && line == Value::Object(m.clone());
            if same {
                log.text.push_str(side.here[was as usize - 1]);
                log.text.push('\n');
                log.count += 1;
                log.last = text_at(m, "h").to_string();
                continue;
            }
            differs = true;
            line[FIRST_SEAL] = json!(first_seal(m));
            if let Value::Object(line) = line {
                log.seal(key, line)?;
            }
            moved += 1;
        }
        let theirs = side
            .theirs
            .iter()
            .enumerate()
            .filter(|(i, _)| side.unknown.contains(&((side.known_there + i) as u64 + 1)))
            .map(|(_, m)| m);
        let (a, b) = (
            sessions_of(theirs),
            sessions_of(side.kept().map(|(_, m)| m)),
        );
        let both: Vec<String> = match a.is_empty() || b.is_empty() || a == b || *name == WORKSPACE {
            true => Vec::new(),
            false => a.union(&b).map(|s| s.to_string()).collect(),
        };
        if !both.is_empty() {
            let first = side.there.len() as u64 + 1;
            let mut line = Map::new();
            line.insert("at".into(), json!(util::now()));
            line.insert("kind".into(), json!(LOG_JOINED));
            line.insert("sessions".into(), json!(both));
            line.insert("first".into(), json!(first));
            line.insert("last".into(), json!(log.count));
            if let Some(name) = &side.pair.sealed_as {
                line.insert(PLACE_KEY.into(), json!(name));
            }
            log.seal(key, line)?;
        }
        if side.here.len() > side.known_here && differs {
            out.push(Log {
                name: name.to_string(),
                common: Out::of(&side.there[..side.common]).at(),
                head: log.at(),
                text: log.text,
                moved,
                ids: changed.remove(name).unwrap_or_default(),
                sessions: both,
            });
        }
    }
    Ok(Ok(out))
}

/// The longer of two texts of one log, one of which begins with the other. Both sides changed it, so git may see a
/// conflict where there is none. None when they are the same.
pub fn longer(name: &str, there: &str, here: &str) -> Option<Log> {
    let (a, b) = (lines(Some(there)), lines(Some(here)));
    let both = common(&a, &b);
    if a.len() == b.len() || both < a.len().min(b.len()) {
        return None;
    }
    let whole = Out::of(if a.len() > b.len() { &a } else { &b });
    Some(Log {
        name: name.to_string(),
        common: Out::of(&a[..both]).at(),
        head: whole.at(),
        text: whole.text,
        ..Log::default()
    })
}

/// The log `new`, which goes in the place of `old` as a whole.
pub fn instead(name: &str, old: &str, new: &str) -> Log {
    let (a, b) = (lines(Some(old)), lines(Some(new)));
    let whole = Out::of(&b);
    Log {
        name: name.to_string(),
        common: Out::of(&b[..common(&a, &b)]).at(),
        head: whole.at(),
        text: whole.text,
        ..Log::default()
    }
}

/// A log with one more line of this kind at its end, sealed in its place.
pub fn with_line(
    key: &str,
    sealed_as: Option<&str>,
    text: &str,
    kind: &str,
    data: Value,
) -> R<(String, (u64, String))> {
    let raw = lines(Some(text));
    let mut log = Out::of(&raw);
    let mut line = data.as_object().cloned().unwrap_or_default();
    line.insert("at".into(), json!(util::now()));
    line.insert("kind".into(), json!(kind));
    if let Some(name) = sealed_as {
        line.insert(PLACE_KEY.into(), json!(name));
    }
    log.seal(key, line)?;
    let at = log.at();
    Ok((log.text, at))
}

impl Out {
    fn at(&self) -> (u64, String) {
        (self.count, self.last.clone())
    }
}
