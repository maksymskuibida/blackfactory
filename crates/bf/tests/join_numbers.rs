//! The join of two logs on texts alone: every number and every counted id in a moved line follows the line it names.

use bf::events::event_hash;
use bf::flow::decide::{Act, Ev};
use bf::flowcmd::events::{decision_added, decode, word_recorded};
use bf::remote::join::{bad_seal, join, Pair, Stop, WORKSPACE};
use bf::remote::numbers::{self, In, Row, TABLE};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const KEY: &str = "k";
const INTENT: &str = "default/work";

/// The text of a log of these lines, after the lines of `on`.
fn log(name: &str, on: &str, lines: &[Value]) -> String {
    let mut text = on.to_string();
    for line in lines {
        let last: Value = text.lines().last().map_or(Value::Null, |l| serde_json::from_str(l).unwrap());
        let prev = last["h"].as_str().unwrap_or("").to_string();
        let mut m = line.as_object().unwrap().clone();
        m.insert("seq".into(), json!(text.lines().count() + 1));
        m.insert("prev".into(), json!(prev));
        m.insert("_in".into(), json!(name));
        let h = event_hash(KEY, &prev, &m);
        m.insert("h".into(), json!(h));
        text.push_str(&format!("{}\n", Value::Object(m)));
    }
    text
}

fn pair(name: &str, there: &str, here: &str) -> Pair {
    Pair {
        name: name.into(),
        sealed_as: Some(name.into()),
        there: Some(there.into()),
        here: Some(here.into()),
        replaced: None,
    }
}

fn parsed(text: &str) -> Vec<Value> {
    text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn line(kind: &str, mut data: Value) -> Value {
    data["kind"] = json!(kind);
    data
}

/// Put `value` at a path of the table.
fn put(at: &mut Value, path: &str, value: Value) {
    let (first, rest) = path.split_once('.').map_or((path, None), |(a, b)| (a, Some(b)));
    let (name, list) = first.strip_suffix("[]").map_or((first, false), |n| (n, true));
    let mut slot = &mut at[name];
    if list {
        if !slot.is_array() {
            *slot = json!([Value::Null]);
        }
        slot = &mut slot[0];
    }
    match rest {
        Some(rest) => {
            if slot.is_null() {
                *slot = json!({});
            }
            put(slot, rest, value)
        }
        None => *slot = value,
    }
}

fn values(v: &Value, path: &str) -> Vec<Value> {
    let mut out = Vec::new();
    numbers::each_at(&mut v.clone(), path, &mut |x| out.push(x.clone()));
    out
}

/// The kinds that count an id, each with the letter, and a line of it that has the number `n`.
fn counting(letter: &str, n: u64) -> Value {
    let row = TABLE.iter().find(|r| r.counted.is_some_and(|c| c.0 == letter)).unwrap();
    let mut v = line(row.kind, json!({}));
    put(&mut v, row.counted.unwrap().1, id(letter, n));
    v
}

fn id(letter: &str, n: u64) -> Value {
    match letter {
        numbers::VERIFICATION => json!(n),
        _ => json!(format!("{letter}-{n}")),
    }
}

/// The letters whose ids are counted in the workspace log.
const OF_THE_WORKSPACE: [&str; 2] = ["H", "RP"];

/// One line of a kind, with every number of a line at `at` and every id at 1.
fn full(row: &Row, at: u64, letter: &str) -> Value {
    let mut v = line(row.kind, json!({}));
    for (path, place) in row.lines {
        match place {
            In::Named(field) => put(&mut v, field, json!(INTENT)),
            In::OfIntent => (v["space"], v["intent"]) = (json!("default"), json!("work")),
            In::Own | In::Workspace => {}
        }
        put(&mut v, path, json!(at));
    }
    for path in row.names {
        put(&mut v, path, if *path == "n" { json!(1) } else { id(letter, 1) });
    }
    v
}

#[test]
fn every_number_inside_a_line_moves_with_it() {
    let letters: BTreeSet<&str> = TABLE.iter().filter_map(|r| r.counted.map(|c| c.0)).collect();
    // The other machine wrote two lines in each log and counted one id of every letter.
    let split = |of_workspace: bool| -> Vec<&str> {
        letters.iter().copied().filter(|l| OF_THE_WORKSPACE.contains(l) == of_workspace).collect()
    };
    let counted = |of: &[&str]| -> Vec<Value> { of.iter().map(|l| counting(l, 1)).collect() };
    for row in TABLE {
        for name in [INTENT, WORKSPACE] {
            for letter in &letters {
                let bases = [INTENT, WORKSPACE].map(|n| log(n, "", &[line("human.turn.rejected", json!({}))]));
                let mut pairs = Vec::new();
                let mut moved_by = Vec::new();
                for (log_name, base) in [INTENT, WORKSPACE].iter().zip(&bases) {
                    let ids = counted(&split(*log_name == WORKSPACE));
                    let there = log(log_name, base, &ids);
                    // Here the same ids were counted, and then the line in question names the line 2 of each log.
                    let mut ours = ids.clone();
                    if *log_name == name {
                        ours.push(full(row, 2, letter));
                    }
                    let mut stamped = ours.clone();
                    stamped.iter_mut().for_each(|l| l["on"] = json!("here"));
                    let here = log(log_name, base, &stamped);
                    moved_by.push(ids.len() as u64);
                    pairs.push(pair(log_name, &there, &here));
                }
                let logs = join(KEY, &pairs).unwrap().unwrap();
                let of = |n: &str| logs.iter().find(|l| l.name == n).unwrap();
                for l in &logs {
                    let all: Vec<&str> = l.text.lines().collect();
                    assert_eq!(bad_seal(KEY, Some(&l.name), &all, 0), None, "{}", row.kind);
                    assert_eq!(l.head.0 as usize, all.len());
                }
                let is = parsed(&of(name).text).into_iter().rfind(|l| l["kind"] == row.kind && l["on"] == "here");
                let is = is.unwrap();
                let shift = |n: &str| moved_by[usize::from(n == WORKSPACE)];
                for (path, place) in row.lines {
                    let target = match place {
                        In::Own => name,
                        In::Workspace => WORKSPACE,
                        In::Named(_) | In::OfIntent => INTENT,
                    };
                    let want = json!(2 + shift(target));
                    assert_eq!(values(&is, path), [want], "{} {path} in {name}", row.kind);
                }
                for path in row.names {
                    let letter = if *path == "n" { numbers::VERIFICATION } else { letter };
                    let known = name == INTENT || OF_THE_WORKSPACE.contains(&letter);
                    let want = if known { 2 } else { 1 };
                    let want = match values(&is, path)[0].as_u64() {
                        Some(_) => json!(want),
                        None => json!(format!("{letter}-{want}")),
                    };
                    if letter != numbers::VERIFICATION || *path == "n" {
                        assert_eq!(values(&is, path), [want], "{} {path} in {name}", row.kind);
                    }
                }
                if let Some((letter, path)) = row.counted {
                    let first = parsed(&of(name).text);
                    let ids: Vec<Value> = first
                        .iter()
                        .filter(|l| l["kind"] == row.kind)
                        .flat_map(|l| values(l, path))
                        .collect();
                    let own = OF_THE_WORKSPACE.contains(&letter) == (name == WORKSPACE);
                    if own {
                        assert_eq!(ids[..2], [id(letter, 1), id(letter, 2)], "{}", row.kind);
                    }
                }
            }
        }
    }
}

/// An abandoned verification stands on the open list as `V-n`, so a word about it follows its number.
#[test]
fn a_word_that_names_an_entry_follows_its_number() {
    let word = word_recorded(1, "Keep D-1", 0, &[Act::Keep { entries: vec!["D-1".into()], named: vec!["D-1".into()] }]);
    let base = log(INTENT, "", &[line("human.turn.rejected", json!({}))]);
    let there = log(INTENT, &base, &[counting("D", 1)]);
    let mut ours = counting("D", 1);
    ours["on"] = json!("here");
    let here = log(INTENT, &base, &[ours, line("word.recorded", word)]);
    let logs = join(KEY, &[pair(INTENT, &there, &here)]).unwrap().unwrap();
    let moved = parsed(&logs[0].text).into_iter().find(|l| l["kind"] == "word.recorded").unwrap();
    assert_eq!(moved["acts"][0]["entries"], json!(["D-2"]));
    assert_eq!(moved["acts"][0]["named"], json!(["D-2"]));
}

/// The note that closes an entry about files closes the same one after two machines' logs are joined.
#[test]
fn a_note_that_settles_an_entry_follows_its_number() {
    let entry = |what: &str, id: &str| {
        let mut data = decision_added(id, true, what, "y", "u", "c", "s");
        data["outside_git"] = json!({"run": "default/first", "files": [what]});
        line("decision.added", data)
    };
    let mut note = decision_added("D-2", false, "w", "y", "", "", "s");
    note["outside_git"] = json!({"run": "default/first", "settles": ["D-1"]});
    let base = log(INTENT, "", &[line("human.turn.rejected", json!({}))]);
    let there = log(INTENT, &base, &[entry("theirs", "D-1")]);
    let here = log(INTENT, &base, &[entry("ours", "D-1"), line("decision.added", note)]);
    let joined = join(KEY, &[pair(INTENT, &there, &here)]).unwrap().unwrap();
    let lines = parsed(&joined[0].text);
    let of = |what: &str| lines.iter().find(|l| l["what"] == what).unwrap();
    // The entry got a new number here, and the note names it by that one.
    let moved = of("ours")["id"].clone();
    assert_eq!(of("theirs")["id"], "D-1");
    assert_ne!(moved, "D-1");
    assert_eq!(of("w")["outside_git"]["settles"], json!([moved]));
    let settled = decode(&lines).events.into_iter().filter_map(|e| match e {
        Ev::Settled { entry } => Some(entry),
        _ => None,
    });
    assert_eq!(settled.collect::<Vec<_>>(), [moved.as_str().unwrap()]);
}

#[test]
fn an_entry_about_a_verification_follows_its_number() {
    let base = log(INTENT, "", &[line("intent.begun", json!({}))]);
    let start = |who: &str| line("verify.started", json!({"n": 1, "asker": who}));
    let word = line("word.recorded", json!({"turn": 1, "acts": [{"act": "keep", "entries": ["V-1", "mine"]}]}));
    let there = log(INTENT, &base, &[start("there")]);
    let here = log(INTENT, &base, &[start("here"), word]);
    let logs = join(KEY, &[pair(INTENT, &there, &here)]).unwrap().unwrap();
    let last = parsed(&logs[0].text).pop().unwrap();
    assert_eq!(last["acts"][0]["entries"], json!(["V-2", "mine"]));
    assert_eq!(logs[0].ids, [("V-1".to_string(), "V-2".to_string())]);
}

#[test]
fn a_line_the_other_side_holds_already_is_left_out_and_its_numbers_lead_to_the_copy() {
    let base = log(INTENT, "", &[line("intent.begun", json!({}))]);
    let decision = |what: &str, id: &str| line("decision.added", json!({"id": id, "what": what}));
    let there = log(INTENT, &base, &[decision("there", "D-1")]);
    let mine = [decision("here", "D-1"), line("human.turn", json!({"text": "keep it", "session": "s"}))];
    let here = log(INTENT, &base, &mine);
    let first = join(KEY, &[pair(INTENT, &there, &here)]).unwrap().unwrap().remove(0);
    // The machine that wrote them goes on without having seen the join.
    let word = json!({"turn": 3, "after": 0, "acts": [{"act": "keep", "entries": ["D-1"]}]});
    let on = log(INTENT, &here, &[line("word.recorded", word)]);
    let second = join(KEY, &[pair(INTENT, &first.text, &on)]).unwrap().unwrap().remove(0);
    assert!(second.text.starts_with(&first.text));
    let all = parsed(&second.text);
    assert_eq!(all.len(), 5);
    assert_eq!(all[4]["turn"], 4);
    assert_eq!(all[4]["acts"][0]["entries"], json!(["D-2"]));
    // It knew its own lines, and not the one of the other machine.
    assert_eq!(all[4]["put_before"], json!([{"from": 2, "to": 2}]));
    // Joined once more behind other lines, each keeps its first seal and what it did not know.
    let far = log(INTENT, &base, &[decision("x", "D-1"), decision("y", "D-2")]);
    let third = join(KEY, &[pair(INTENT, &far, &second.text)]).unwrap().unwrap().remove(0);
    let last = parsed(&third.text);
    assert_eq!(last[6]["put_before"], json!([{"from": 2, "to": 4}]));
    assert_eq!(last[6]["first_h"], all[4]["first_h"]);
    assert_eq!(last[6]["acts"][0]["entries"], json!(["D-4"]));
}

#[test]
fn a_kind_without_a_row_and_a_bad_seal_here_stop_the_join() {
    let base = log(INTENT, "", &[line("intent.begun", json!({}))]);
    let there = log(INTENT, &base, &[line("list.shown", json!({}))]);
    let odd = log(INTENT, &base, &[line("some.new.kind", json!({}))]);
    let stop = join(KEY, &[pair(INTENT, &there, &odd)]).unwrap().unwrap_err();
    assert_eq!(stop, Stop::Kind { log: INTENT.into(), seq: 2, kind: "some.new.kind".into() });
    let good = log(INTENT, &base, &[line("human.turn", json!({"text": "no"}))]);
    let stop = join(KEY, &[pair(INTENT, &there, &good.replace("\"no\"", "\"yes\""))]).unwrap().unwrap_err();
    assert_eq!(stop, Stop::Seal { log: INTENT.into(), seq: 2 });
}

/// Every kind of line that the engine's source names as one it appends has its row.
#[test]
fn every_kind_that_the_source_appends_is_in_the_table() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("events.rs"), src.join("state/flow.rs")];
    files.extend(std::fs::read_dir(src.join("log/kinds")).unwrap().map(|f| f.unwrap().path()));
    let named = kinds_named(&files.iter().map(|f| std::fs::read_to_string(f).unwrap()).collect::<String>());
    assert!(named.len() > 30, "{named:?}");
    let mut dirs = vec![src];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                files.push(p);
            }
        }
    }
    let mut kinds = named;
    for f in files {
        let text = std::fs::read_to_string(f).unwrap();
        // What follows an append or a new event up to the first text in quotes.
        for start in ["record::append(", "events::append(", "Event::new(", " append("] {
            for (at, _) in text.match_indices(start) {
                let rest = &text[at + start.len()..];
                let head: String = rest.chars().take(60).collect();
                if let Some(kind) = head.split('"').nth(1).filter(|k| is_kind(k)) {
                    kinds.insert(kind.to_string());
                }
            }
        }
    }
    let missing: Vec<&String> = kinds.iter().filter(|k| numbers::row_of(k).is_none()).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

fn is_kind(s: &str) -> bool {
    s.contains('.') && s.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_')
}

/// The values of the constants that name a kind.
fn kinds_named(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|l| l.starts_with("pub const ") && l.contains(": &str = \""))
        .filter_map(|l| l.split('"').nth(1))
        .filter(|k| is_kind(k))
        .map(str::to_string)
        .collect()
}

/// The fields of real lines that hold a whole number or a text like `D-1` and name no line and no counted id.
const NO_LINE: &[(&str, &str)] = &[
    // The moment at which the prompt hook began.
    ("human.turn", "told_at_ms"),
    // The seconds at which a comment on a page was written and sent.
    ("human.turn", "from_page_thread.at"),
    ("human.turn", "from_page_thread.sent_at"),
    // The highest numbers of an old run that moved here.
    ("numbers.start", "above.*"),
    // How many items there were to read.
    ("oldrun.reading.asked", "items"),
    ("*", "seq"),
    ("*", "put_before[].from"),
    ("*", "put_before[].to"),
    // The ids the line had before a sync gave it another one: they stay what they were.
    ("*", "ids_before[]"),
    // How many lines a log had, a size, a format, a time, an exit code.
    ("intent.begun", "format"),
    ("head.accept", "events"),
    ("head.accept", "head_was"),
    ("head.accept", "workspace_events"),
    ("state.carried", "hooks"),
    ("scan.run", "exit"),
    ("verify.recorded", "first_seen"),
    ("space.created", "sizes.*"),
    ("space.edit.accepted", "sizes.*"),
    ("rulefile.accepted", "message_at"),
    ("rulefile.closed", "message_at"),
    // An id of the run of an earlier engine, which no log here counts.
    ("rulefile.proposed", "carried.rule"),
];

/// Promises have ids that the records give: such a text names no counted entry here.
const OF_A_PROMISE: &[(&str, &str)] = &[
    ("gate.opened", "snapshot[].id"),
    ("gate.opened", "changes[].id"),
    ("list.shown", "changes[].id"),
    ("verify.recorded", "items[].id"),
    ("oldrun.reading.recorded", "items[].id"),
    ("decision.added", "reading_cleared.id"),
    ("verdict.asked", "items[].id"),
    ("verdict.given", "id"),
    ("verdict.refused", "ids[]"),
    ("change.filed", "id"),
    ("word.recorded", "acts[].items[].id"),
    ("word.recorded", "acts[].except[]"),
];

/// Fails when a line that a command wrote holds a number or a counted id at a place that the table does not know.
pub fn known_to_the_table(lines: &[Value]) {
    fn walk(v: &Value, at: &str, out: &mut Vec<(String, Value)>) {
        let below = |k: &str| if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
        match v {
            Value::Object(m) => m.iter().for_each(|(k, x)| walk(x, &below(k), out)),
            Value::Array(a) => a.iter().for_each(|x| walk(x, &format!("{at}[]"), out)),
            Value::Number(_) | Value::String(_) => out.push((at.to_string(), v.clone())),
            _ => {}
        }
    }
    let letters: BTreeSet<&str> = TABLE.iter().filter_map(|r| r.counted.map(|c| c.0)).collect();
    let is_id = |v: &Value| {
        let split = v.as_str().and_then(numbers::split);
        split.is_some_and(|(letter, _)| letters.contains(letter))
    };
    for line in lines {
        let kind = line["kind"].as_str().unwrap();
        let row = numbers::row_of(kind).unwrap_or_else(|| panic!("{kind} has no row"));
        let mut known: Vec<&str> = row.lines.iter().map(|l| l.0).chain(row.names.iter().copied()).collect();
        known.extend(row.counted.map(|c| c.1));
        let free = |list: &[(&str, &str)], path: &str| {
            list.iter().any(|(k, p)| {
                let fits = p.strip_suffix('*').map_or(*p == path, |start| path.starts_with(start));
                (*k == "*" || *k == kind) && fits
            })
        };
        let mut leaves = Vec::new();
        walk(line, "", &mut leaves);
        for (path, v) in leaves {
            if !(v.is_u64() || is_id(&v)) || known.contains(&path.as_str()) {
                continue;
            }
            assert!(
                free(NO_LINE, &path) || (is_id(&v) && free(OF_A_PROMISE, &path)),
                "{kind} holds {v} in {path}, and the table of numbers does not know that field"
            );
        }
    }
}
