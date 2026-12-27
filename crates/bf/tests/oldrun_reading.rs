//! The reading of a migrated run by somebody who did not write it: who may ask and who may read, what a verdict
//! counts for, and that neither the check nor the end of the move passes without it.

use crate::common;
use bf::context::caller::Caller;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::path::{Path, PathBuf};

const RUN: &str = "default/first";

pub fn who(session: &str, agent: &str, agent_type: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: agent.into(),
        agent_type: agent_type.into(),
    }
}

/// Run a command of the reading as this caller, with the pass that the guard files for it.
fn as_caller(fx: &Fx, by: &Caller, ident: &str, args: &[&str]) -> Out {
    let key = fx.project().read_key().unwrap();
    bf::context::caller::write_pass_in(&key, &fx.state_dir(), ident, by).unwrap();
    fx.bf(args)
}

fn ask(fx: &Fx, by: &Caller, run: &str, dir: &str) -> Out {
    as_caller(fx, by, "oldrun ask ", &["oldrun", "ask", run, "--records", dir, "--json"])
}

/// What an ask prints for a person.
pub fn asked(fx: &Fx, run: &str, dir: &str) -> String {
    let o = as_caller(fx, &who("asker", "", ""), "oldrun ask ", &["oldrun", "ask", run, "--records", dir]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

fn token(fx: &Fx, run: &str, dir: &str) -> String {
    let o = ask(fx, &who("asker", "", ""), run, dir);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["token"].as_str().unwrap().to_string()
}

fn read_as(fx: &Fx, by: &Caller, run: &str, dir: &str, token: &str, verdicts: &str) -> Out {
    let file = fx.root.join("verdicts.md");
    fs::write(&file, verdicts).unwrap();
    let file = file.to_string_lossy().to_string();
    let args = ["oldrun", "read", run, "--records", dir, "--token", token, "--file", &file];
    as_caller(fx, by, &format!("oldrun read {token} {file}"), &args)
}

fn reader() -> Caller {
    who("asker", "agent-1", "reviewer")
}

fn items(fx: &Fx, run: &str, dir: &str) -> Vec<Value> {
    let o = fx.must(&["oldrun", "readback", run, "--records", dir, "--json"]).json();
    o["items"].as_array().unwrap().clone()
}

/// The lines of an item, each with the units that it names.
fn conditions(item: &Value) -> Vec<(String, Vec<String>)> {
    let unit = |u: &Value| format!("{} {}", u[0].as_str().unwrap(), u[1]);
    let all = item["conditions"].as_array().unwrap().iter();
    all.map(|c| (c["words"].as_str().unwrap().to_string(), c["units"].as_array().unwrap().iter().map(unit).collect()))
        .collect()
}

/// The file of the other reader of the first round: what the brackets name for a promise with units, and a pass for one
/// that names none.
fn blind_verdicts(items: &[Value]) -> String {
    let named = |i: &Value| conditions(i).iter().any(|(_, units)| !units.is_empty());
    let one = |i: &Value| {
        if !named(i) {
            return verdicts(std::slice::from_ref(i), &[]).split("## Items\n\n").nth(1).unwrap().to_string();
        }
        let lines = conditions(i).into_iter().enumerate().map(|(n, (_, units))| {
            let units = if units.is_empty() { "none".to_string() } else { units.join("; ") };
            format!("  line: {n} | {units}\n")
        });
        let (id, mark) = (i["id"].as_str().unwrap(), i["mark"].as_str().unwrap());
        format!("- {id} | units | Nothing was hard to place.\n  mark: {mark}\n{}", lines.collect::<String>())
    };
    let promises = items.iter().filter(|i| i["promise"] == true);
    format!("# Verdicts\n\n## Items\n\n{}", promises.map(one).collect::<String>())
}

/// The file of a reader that passes every item but those named.
fn verdicts(items: &[Value], failed: &[&str]) -> String {
    let one = |i: &Value| {
        let id = i["id"].as_str().unwrap();
        let word = if failed.contains(&id) { "fail" } else { "pass" };
        let head = format!("- {id} | {word} | Compared with its sources.\n  mark: {}\n", i["mark"].as_str().unwrap());
        let keeps = conditions(i).into_iter().flat_map(|(words, units)| {
            units.into_iter().map(move |unit| format!("  keeps: {unit} | {words}\n"))
        });
        head + &keeps.filter(|_| i["promise"] == true).collect::<String>()
    };
    format!("# Verdicts\n\n## Items\n\n{}", items.iter().map(one).collect::<String>())
}

/// Open the design gate `design` of the intent that the run moves to, and have the human approve it in a session on it.
pub fn approve_design(fx: &Fx, run: &str, intent: &str) {
    approve_with(fx, run, intent, &[]);
}

/// The same with more flags for the opening of the gate.
fn approve_with(fx: &Fx, run: &str, intent: &str, more: &[&str]) {
    open_design(fx, intent, more);
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let tied = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", session)]);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    tied(&["oldrun", "start", run, "--to", intent]);
    fx.human("Yes, I approve the design.");
    tied(&["word", "--quote", "I approve the design", "--gate", "design"]);
}

fn open_design(fx: &Fx, intent: &str, more: &[&str]) {
    fx.must(&[&["gate", "open", "design", "--kind", "design", "--intent", intent], more].concat());
    fx.must(&["page", "set", "gate-design", "https://example.com/x", "--intent", intent]);
}

/// A reader that read nothing before.
fn fresh() -> Caller {
    static NEXT: AtomicUsize = AtomicUsize::new(100);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    who("asker", &format!("agent-{n}"), "reviewer")
}

/// Have two readers pass everything in the folder, each their own way.
pub fn read_all(fx: &Fx, run: &str, dir: &str) {
    let token = token(fx, run, dir);
    let all = items(fx, run, dir);
    // Whoever reads without the brackets comes first.
    let has_promises = all.iter().any(|i| i["promise"] == true);
    let blind = has_promises.then(|| blind_verdicts(&all));
    let files = blind.into_iter().chain([verdicts(&all, &[])]);
    for file in files {
        let o = read_as(fx, &fresh(), run, dir, &token, &file);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

fn event(kind: &str, more: Value) -> Value {
    let mut e = more;
    e["kind"] = json!(kind);
    e
}

/// The text with the pin of each approved text in the place of `@ID`.
pub fn pinned(fx: &Fx, run: &str, text: &str) -> String {
    let all = fx.must(&["oldrun", "units", run, "--json"]).json();
    let texts = all["texts"].as_array().unwrap().iter();
    let pin = |x: &Value| (format!("@{}", x["id"].as_str().unwrap()), x["pin"].as_str().unwrap_or("").to_string());
    texts.map(pin).fold(text.to_string(), |text, (id, pin)| text.replace(&id, &pin))
}

/// Write the design of the new intent.
fn put(fx: &Fx, records: &Path, text: &str) {
    fs::write(records.join("design.md"), pinned(fx, RUN, text)).unwrap();
}

/// An old run with five approved requirements and an answer, of which `R-2` was changed by an amendment.
fn moved() -> (Fx, PathBuf) {
    let fx = Fx::new().old_run();
    let rec = |id: &str, text: &str| {
        json!({"h": format!("h-{id}-{text}"), "rec": {"id": id, "kind": "requirement", "title": format!("Title {id}"), "text": text}})
    };
    let mut snapshot = serde_json::Map::new();
    for n in 1..=5 {
        let id = format!("R-{n}");
        snapshot.insert(id.clone(), rec(&id, "only on weekdays"));
    }
    let lines = [
        event("project.init", json!({})),
        event("gate.open", json!({"gate": "g1", "gate_kind": "requirements", "round": 1, "snapshot": snapshot})),
        event("gate.approve", json!({"gate": "g1", "quote": "ok", "turn": 1})),
        event("amend.approve", json!({"amend": "A-1", "quote": "ok", "turn": 1, "content": {"R-2": rec("R-2", "also on Sunday")}})),
        event("question.answered", json!({"question": "Q-1", "turn": 1})),
    ];
    let numbered = lines.iter().enumerate().map(|(i, l)| {
        let mut l = l.clone();
        l["seq"] = json!(i + 1);
        l["at"] = json!(format!("2026-12-01T00:00:0{i}Z"));
        format!("{l}\n")
    });
    fs::write(fx.project().log_path(), numbered.collect::<String>()).unwrap();
    fs::write(fx.project().records_dir().join("Q-1.toml"), QUESTION).unwrap();
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    put(&fx, &records, DESIGN);
    fs::write(records.join("../ledger.md"), LEDGER).unwrap();
    fx.must(&["oldrun", "start", RUN, "--to", "next"]);
    (fx, records)
}

/// `@ID` stands for the pin of that text, which [`put`] fills in.
const DESIGN: &str = "# Design\n\n## Promises\n\n- N-1 | promise | It goes out on weekdays and on Sunday. [R-2 all] [R-1 all]\n  pins: R-2 @R-2, R-1 @R-1\n- N-2 | promise | A new thing.\n  from: new\n- N-3 | promise | The rest. [R-3 all] [R-4 all]\n  pins: R-3 @R-3, R-4 @R-4\n\n## Not carried\n\n- R-5 | dropped | R-3 says the same. [R-5 all] [by R-2]\n  pins: R-5 @R-5\n";
const QUESTION: &str = "id = \"Q-1\"\ntitle = \"How many decimals?\"\ncontext = \"\"\n[answer]\nchoice = \"a\"\n";
const LEDGER: &str = "# Ledger\n\n## Kept\n\n- L-1 | answer | Three decimals.\n  from: Q-1\n- L-2 | note | Nothing of the old run.\n";

fn text(dir: &Path) -> String {
    dir.to_string_lossy().to_string()
}

fn check(fx: &Fx, dir: &str) -> Out {
    fx.bf(&["oldrun", "check", RUN, "--records", dir])
}

#[test]
fn neither_the_check_nor_the_end_of_the_move_passes_before_every_item_was_read_and_passed() {
    let (fx, records) = moved();
    let dir = text(&records);
    let said = |o: Out, words: &[&str]| {
        assert_eq!(o.code, 2, "{}", o.all());
        for w in words {
            assert!(o.all().contains(w), "{w}: {}", o.all());
        }
    };
    let unread = ["of 5 items, 5 are not read", "The migrator is done with this check", "bf oldrun ask"];
    said(check(&fx, &dir), &unread);
    let json = fx.bf(&["oldrun", "check", RUN, "--records", &dir, "--json"]);
    assert!(json.stdout.contains("\"gaps\": 0") && json.stdout.contains("\"ok\": false"), "{}", json.all());
    said(fx.bf(&["oldrun", "done", RUN]), &["5 are not read", "bf oldrun ask"]);
    let token = token(&fx, RUN, &dir);
    let all = items(&fx, RUN, &dir);
    let ids: Vec<&str> = all.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["N-1", "N-2", "N-3", "R-5", "L-1"], "what stands on nothing old is not read");
    // Two readers share the token, and a failed item keeps the move open with what its reader said.
    let first = read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all[..2], &["N-1"]));
    assert_eq!(first.code, 0, "{}", first.all());
    let second = who("asker", "agent-2", "");
    said(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[2..], &[])), &["nobody has read them without the brackets yet", "N-3"]);
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[3..], &[])).code, 0);
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &blind_verdicts(&all[2..3])).code, 0);
    // A promise is read in two ways, and what is no promise in one.
    said(check(&fx, &dir), &["as the steps 1 to 7 of `bf oldrun ask` say: N-2, N-3.", "2 are not read"]);
    let third = who("asker", "agent-3", "");
    assert_eq!(read_as(&fx, &third, RUN, &dir, &token, &verdicts(&all[..3], &["N-1"])).code, 0);
    let failed = ["0 are not read", "1 were failed by a reader (N-1)"];
    said(check(&fx, &dir), &["N-1 was failed by its reader: Compared with its sources.", failed[0], failed[1]]);
    said(fx.bf(&["oldrun", "done", RUN]), &failed);
    assert!(!fx.must(&["oldrun", "list"]).stdout.contains("moved"));
    // The mended item is unread until it was read again.
    put(&fx, &records, &DESIGN.replace("weekdays and", "weekdays, never on a holiday, and"));
    said(check(&fx, &dir), &["Unread: N-1.", "1 are not read"]);
    let mended = items(&fx, RUN, &dir);
    // Whoever read the earlier text of the promise is not taken, and two fresh ones are needed, because no text of it had two who passed it.
    said(read_as(&fx, &third, RUN, &dir, &token, &verdicts(&mended[..1], &[])), &["comes to it fresh", "N-1"]);
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &blind_verdicts(&mended[..1])).code, 0);
    said(check(&fx, &dir), &["as the steps 1 to 7 of `bf oldrun ask` say: N-1."]);
    // Nobody is both readers of one promise.
    said(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&mended[..1], &[])), &["read each of them the other way"]);
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &verdicts(&mended[..1], &[])).code, 0);
    let good = check(&fx, &dir);
    assert_eq!(good.code, 0, "{}", good.all());
    assert!(good.stdout.contains("5 of 5 items passed"), "{}", good.stdout);
    approve_design(&fx, RUN, "next");
    fx.must(&["oldrun", "done", RUN]);
    assert!(fx.must(&["oldrun", "list"]).stdout.contains("moved"));
    // The check still knows the readings, and nothing of them stands in the old log.
    assert_eq!(check(&fx, &dir).code, 0);
    let old = fs::read_to_string(fx.project().log_path()).unwrap();
    assert!(!old.contains("oldrun.reading"), "{old}");
}

fn clear(fx: &Fx, by: &Caller, dir: &str, more: &[&str]) -> Out {
    let args = [&["oldrun", "clear", RUN], more, &["--records", dir]].concat();
    as_caller(fx, by, "oldrun clear ", &args)
}

/// The main session lets an item of the files in `dir` go.
pub fn clear_as_main(fx: &Fx, dir: &str, id: &str, why: &str) -> Out {
    clear(fx, &who("asker", "", ""), dir, &[id, "--why", why])
}

#[test]
fn a_fail_stays_until_the_main_session_clears_it_and_the_human_sees_that_at_the_gate() {
    let (fx, records) = moved();
    let dir = text(&records);
    let main = who("asker", "", "");
    let second = who("asker", "agent-2", "");
    let why = ["--why", "R-2 says Sunday, and so does the promise."];
    let no = |o: Out, words: &str| {
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains(words), "{words}: {}", o.all());
    };
    let token = token(&fx, RUN, &dir);
    let all = items(&fx, RUN, &dir);
    // Only a failed item can be cleared.
    no(clear(&fx, &main, &dir, &[&["N-1"], &why[..]].concat()), "no reader failed the text");
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &blind_verdicts(&all[..3])).code, 0);
    assert_eq!(read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all, &["N-1"])).code, 0);
    // Another reader passes the same text, which changes nothing.
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[..3], &[])).code, 0);
    no(check(&fx, &dir), "1 were failed by a reader (N-1)");
    no(fx.bf(&["oldrun", "done", RUN]), "bf oldrun clear default/first ITEM");
    // An agent clears nothing, and neither does a call that lacks the item or the reason.
    no(clear(&fx, &second, &dir, &[&["N-1"], &why[..]].concat()), "only the main session");
    no(clear(&fx, &main, &dir, &["N-1"]), "the item or the reason is missing");
    no(clear(&fx, &main, &dir, &why), "the item or the reason is missing");
    no(fx.bf(&[&["oldrun", "clear", RUN, "N-1", "--records", &dir], &why[..]].concat()), "cannot tell who you are");
    no(check(&fx, &dir), "1 were failed by a reader (N-1)");
    let done = clear(&fx, &main, &dir, &[&["N-1"], &why[..]].concat());
    assert_eq!(done.code, 0, "{}", done.all());
    let good = check(&fx, &dir);
    assert_eq!(good.code, 0, "{}", good.all());
    assert!(good.stdout.contains("the main session let it stand: D-1"), "{}", good.stdout);
    // The list names the item with what the reader said, and the page of the design gate gives both reasons.
    let list = fx.must(&["decision", "list", "--intent", "next"]).stdout;
    assert!(list.contains("D-1: A reader failed N-1") && list.contains("Compared with its sources."), "{list}");
    let gate = ["gate", "open", "design", "--kind", "design", "--intent", "next", "--json"];
    let opened = fx.must(&gate).json();
    let page = fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap();
    for part in ["A reader failed N-1", "Compared with its sources.", why[1]] {
        assert!(page.contains(part), "{part}: {page}");
    }
    // The human wants it redone, so the fail counts again, also once the main session calls the entry redone.
    fx.must(&["page", "set", "gate-design", "https://example.com/x", "--intent", "next"]);
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let tied = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", session)]);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    tied(&["oldrun", "start", RUN, "--to", "next"]);
    fx.human("Please redo D-1.");
    tied(&["word", "--quote", "Please redo D-1.", "--redo", "D-1"]);
    no(check(&fx, &dir), "1 were failed by a reader (N-1)");
    fx.must(&["decision", "redone", "D-1", "--intent", "next"]);
    no(fx.bf(&["oldrun", "done", RUN]), "1 were failed by a reader (N-1)");
    assert_eq!(clear(&fx, &main, &dir, &[&["N-1"], &why[..]].concat()).code, 0);
    assert_eq!(check(&fx, &dir).code, 0);
    // Another fail of the same text counts again.
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[..1], &["N-1"])).code, 0);
    no(check(&fx, &dir), "1 were failed by a reader (N-1)");
}

#[test]
fn a_cleared_item_that_nobody_passed_is_still_unread() {
    let (fx, records) = moved();
    let dir = text(&records);
    let token = token(&fx, RUN, &dir);
    let all = items(&fx, RUN, &dir);
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &blind_verdicts(&all[1..3])).code, 0);
    assert_eq!(read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all, &["N-1"])).code, 0);
    let done = clear(&fx, &who("asker", "", ""), &dir, &["N-1", "--why", "It is all there."]);
    assert_eq!(done.code, 0, "{}", done.all());
    assert!(check(&fx, &dir).all().contains("Unread: N-1."));
    // The reader who failed it may pass it now, after one without the brackets.
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &blind_verdicts(&all[..1])).code, 0);
    assert!(check(&fx, &dir).all().contains("as the steps 1 to 7 of `bf oldrun ask` say: N-1."));
    assert_eq!(read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all[..1], &[])).code, 0);
    assert_eq!(check(&fx, &dir).code, 0);
}

#[test]
fn whoever_asked_and_the_migrator_give_no_verdict() {
    let (fx, records) = moved();
    let dir = text(&records);
    let migrator = who("asker", "agent-9", "migrator");
    let no = |o: Out, words: &str| {
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains(words), "{words}: {}", o.all());
    };
    for agent in [&migrator, &reader()] {
        no(ask(&fx, agent, RUN, &dir), "only the main session asks");
    }
    let token = token(&fx, RUN, &dir);
    let all = verdicts(&items(&fx, RUN, &dir), &[]);
    no(read_as(&fx, &migrator, RUN, &dir, &token, &all), "whoever wrote the files");
    no(read_as(&fx, &who("asker", "", ""), RUN, &dir, &token, &all), "asked for a reading");
    // Neither with the token of another ask, nor with none that was given out.
    assert_eq!(ask(&fx, &who("other", "", ""), RUN, &dir).code, 0);
    no(read_as(&fx, &who("other", "", ""), RUN, &dir, &token, &all), "asked for a reading");
    no(read_as(&fx, &reader(), RUN, &dir, "0123", &all), "was not given out");
    // A call that the guard filed no pass for has no caller.
    let bare = fx.bf(&["oldrun", "ask", RUN, "--records", &dir]);
    assert_eq!(bare.code, 2, "{}", bare.all());
    assert!(check(&fx, &dir).all().contains("5 are not read"));
}

#[test]
fn a_file_with_one_wrong_entry_records_nothing_and_names_it() {
    let (fx, records) = moved();
    let dir = text(&records);
    let token = token(&fx, RUN, &dir);
    let all = verdicts(&items(&fx, RUN, &dir), &[]);
    let no_mark = all.replacen("mark:", "seen:", 1);
    for (file, words) in [
        (no_mark.as_str(), "record the verdicts on N-1"),
        (&all.replace("- N-2 |", "- N-22 |"), "no such item to read"),
        (&all.replacen("| pass |", "| maybe |", 1), "`pass` or `fail`"),
        ("# Verdicts\n", "it holds none"),
    ] {
        let o = read_as(&fx, &reader(), RUN, &dir, &token, file);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains(words), "{words}: {}", o.all());
    }
    // The text changed between the reading and the verdict.
    put(&fx, &records, &DESIGN.replace("The rest.", "Some."));
    let o = read_as(&fx, &reader(), RUN, &dir, &token, &all);
    assert!(o.code == 2 && o.all().contains("record the verdicts on N-3"), "{}", o.all());
    assert!(check(&fx, &dir).all().contains("5 are not read"));
}

#[test]
fn a_damaged_log_of_the_new_intent_is_named_as_that_by_every_command_that_rests_on_it() {
    let (fx, records) = moved();
    let dir = text(&records);
    read_all(&fx, RUN, &dir);
    let token = token(&fx, RUN, &dir);
    assert_eq!(check(&fx, &dir).code, 0);
    let log = fx.project().with_intent("default", "next").unwrap().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    fs::write(&log, whole.replacen("Compared with", "Compared near", 1)).unwrap();
    assert_ne!(fs::read_to_string(&log).unwrap(), whole);
    let all = verdicts(&items(&fx, RUN, &dir), &[]);
    for o in [
        fx.bf(&["oldrun", "done", RUN]),
        read_as(&fx, &reader(), RUN, &dir, &token, &all),
        ask(&fx, &who("asker", "", ""), RUN, &dir),
    ] {
        assert!(o.code == 2 && o.all().contains("put it back exactly as it was"), "{}", o.all());
    }
    // The check says that too, and not that nobody read them.
    let said = check(&fx, &dir).all();
    assert!(said.contains("put it back exactly as it was") && !said.contains("not read"), "{said}");
    fs::write(&log, whole).unwrap();
    assert_eq!(check(&fx, &dir).code, 0);
    approve_design(&fx, RUN, "next");
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn the_parts_together_hold_every_item_once_and_a_source_is_printed_once() {
    let (fx, records) = moved();
    let dir = text(&records);
    let long = format!("  pins: R-3 @R-3, R-4 @R-4\n  more: {}", "word ".repeat(6_000));
    put(&fx, &records, &DESIGN.replace("  pins: R-3 @R-3, R-4 @R-4", &long));
    let of = ask(&fx, &who("asker", "", ""), RUN, &dir).json()["parts"].as_u64().unwrap() as usize;
    assert!(of > 1);
    let part = |n: usize, of: usize| {
        fx.bf(&["oldrun", "readback", RUN, "--records", &dir, "--part", &format!("{n}/{of}"), "--json"])
    };
    let ids = |n: usize| {
        let items = part(n, of).json()["items"].as_array().unwrap().clone();
        assert!(!items.is_empty(), "part {n} is empty");
        items.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    let all: Vec<String> = (1..=of).flat_map(ids).collect();
    assert_eq!(all, ["N-1", "N-2", "N-3", "R-5", "L-1"]);
    // The files change and a verdict is recorded, and each part holds the same items until the next ask.
    put(&fx, &records, &DESIGN.replace("[R-4 all]\n", "[R-4 all]\n  from: R-1\n").replace("- N-2 | promise | A new thing.\n  from: new", "- N-2 | promise | A new thing.\n  from: new, R-1"));
    let all: Vec<String> = (1..=of).flat_map(ids).collect();
    assert_eq!(all, ["N-1", "N-2", "N-3", "R-5", "L-1"]);
    let token = token(&fx, RUN, &dir);
    let o = part(of, of);
    assert!(o.code == 2 && o.all().contains("made 1 parts"), "{}", o.all());
    let last = items(&fx, RUN, &dir)[4..].to_vec();
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &verdicts(&last, &[])).code, 0);
    let ids = |o: Out| o.json()["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(part(1, 1)), ["N-1", "N-2", "N-3", "R-5", "L-1"]);
    // The next ask gives out only what still waits for a reader.
    let again = ask(&fx, &who("asker", "", ""), RUN, &dir).json();
    assert_eq!((&again["items"], &again["all"]), (&json!(4), &json!(5)));
    assert_eq!(ids(part(1, 1)), ["N-1", "N-2", "N-3", "R-5"]);
    read_all(&fx, RUN, &dir);
    let none = as_caller(&fx, &who("asker", "", ""), "oldrun ask ", &["oldrun", "ask", RUN, "--records", &dir]);
    assert!(none.code == 0 && none.stdout.contains("None of the 5 items") && !none.stdout.contains("/0"), "{}", none.all());
    let all = fx.must(&["oldrun", "readback", RUN, "--records", &dir]).stdout;
    // A source that is given whole is printed once, and the units of a text with each item that names them.
    assert_eq!(all.matches("text: only on weekdays").count(), 1, "{all}");
    assert!(all.contains("<- R-1: printed above, with N-2."), "{all}");
    assert_eq!(all.matches("2 [text] only on weekdays").count(), 4, "{all}");
    // The amended source stands below the older one, whatever the order in `from:`.
    assert!(all.find("Title R-1").unwrap() < all.find("Title R-2").unwrap(), "{all}");
    assert!(all.contains("It says that a part of it is new."), "{all}");
    assert_eq!(all.matches("CHANGED BY AN AMENDMENT, approved by amend:A-1, 2026-12-01").count(), 2, "{all}");
    for wrong in ["0/3", "4/3", "2", "a/b"] {
        let o = fx.bf(&["oldrun", "readback", RUN, "--records", &dir, "--part", wrong]);
        assert!(o.code == 2 && o.all().contains("N/M"), "{wrong}: {}", o.all());
    }
}

#[test]
fn an_ask_counts_the_same_items_as_the_check_also_after_items_were_added() {
    let (fx, records) = moved();
    let dir = text(&records);
    let same = |all: usize, open: usize| {
        let said = ask(&fx, &who("asker", "", ""), RUN, &dir);
        assert_eq!((&said.json()["all"], &said.json()["items"]), (&json!(all), &json!(open)));
        let told = check(&fx, &dir).all();
        let sum = format!("{} of {all} items passed, 0 failed, {open} are unread.", all - open);
        assert!(told.contains(&sum), "{told}");
        let words = as_caller(&fx, &who("asker", "", ""), "oldrun ask ", &["oldrun", "ask", RUN, "--records", &dir]).stdout;
        let told = format!("Of the {all} items of {RUN} that have to be read, {open} still wait for a reader");
        assert_eq!(words.contains(&told), open > 0, "{words}");
    };
    same(5, 5);
    // A promise on old text, a new one, an entry that is not carried and one of the ledger, before anybody read and after.
    let more = "- N-4 | promise | It goes out. [R-4 all]\n  pins: R-4 @R-4\n- N-5 | promise | Another new thing.\n  from: new\n\n## Not carried\n\n- R-1 | dropped | R-2 says more. [R-1 all] [by R-2]\n  pins: R-1 @R-1\n";
    let design = DESIGN.replace("\n## Not carried\n\n", more);
    put(&fx, &records, &design);
    same(8, 8);
    read_all(&fx, RUN, &dir);
    same(8, 0);
    let added = design.replace("- N-5 |", "- N-6 | promise | One more thing.\n  from: new\n- N-5 |");
    put(&fx, &records, &added);
    same(9, 1);
    fs::write(records.join("../ledger.md"), format!("{LEDGER}- L-3 | answer | Never more than three.\n  from: Q-1\n")).unwrap();
    same(10, 2);
}

#[test]
fn an_edit_of_one_promise_makes_that_one_unread_and_no_other() {
    let (fx, records) = moved();
    let dir = text(&records);
    let design = DESIGN.replace("on Sunday. [R-2 all] [R-1 all]", "on Sunday. [R-2 all] [R-1 1]").replace("- N-2 |", "- N-4 | promise | Never on a holiday. [R-1 2]\n  pins: R-1 @R-1\n- N-2 |");
    let seen = |text: &str| {
        put(&fx, &records, text);
        check(&fx, &dir).all()
    };
    seen(&design);
    read_all(&fx, RUN, &dir);
    assert_eq!(check(&fx, &dir).code, 0, "{}", check(&fx, &dir).all());
    let changed = seen(&design.replace("Never on a holiday.", "Seldom."));
    assert!(changed.contains("Unread: N-4.") && changed.contains("1 are not read"), "{changed}");
    // The promise beside it goes, and what it held is missing: the engine sees that, and nobody reads N-1 again.
    let gone = seen(&design.replace("- N-4 | promise | Never on a holiday. [R-1 2]\n  pins: R-1 @R-1\n", ""));
    assert!(gone.contains("names the units 2 of R-1") && gone.contains("0 are unread"), "{gone}");
    let done = fx.bf(&["oldrun", "done", RUN]);
    assert!(done.code == 2 && done.all().contains("finds 1 gaps"), "{}", done.all());
    // A pin of another day says that the numbers may have moved.
    let other = seen(&design.replacen("R-1 @R-1", "R-1 00000000", 1));
    assert!(other.contains("does not have their pin of today") && other.contains("0 are unread"), "{other}");
    seen(&design);
    assert_eq!(check(&fx, &dir).code, 0);
}

#[test]
fn the_units_of_a_run_are_printed_with_their_pins() {
    let (fx, _) = moved();
    let one = fx.must(&["oldrun", "units", RUN, "R-2"]).stdout;
    assert!(one.starts_with("R-2 (requirement), pin ") || one.contains("\nR-2 (requirement), pin "), "{one}");
    assert!(one.contains("  1 [title] Title R-2\n  2 [text] also on Sunday") && !one.contains("R-1"), "{one}");
    let o = fx.bf(&["oldrun", "units", RUN, "R-1", "X-9"]);
    assert!(o.code == 2 && o.all().contains("print the units of X-9"), "{}", o.all());
}

#[test]
fn an_item_that_leaves_the_reading_is_named_by_the_check_and_at_the_end_of_the_move() {
    let (fx, records) = moved();
    let dir = text(&records);
    let more = |items: &str| fs::write(records.join("../ledger.md"), format!("{LEDGER}{items}")).unwrap();
    more("- L-3 | note | Yes to R-1.\n  from: R-1\n- L-4 | note | R-3 too.\n  from: R-3\n");
    let token = token(&fx, RUN, &dir);
    let all = items(&fx, RUN, &dir);
    assert!(!check(&fx, &dir).stdout.contains("left the reading"));
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &blind_verdicts(&all[..3])).code, 0);
    assert_eq!(read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all, &["L-3"])).code, 0);
    // The failed item loses its old id, and the one that passed is deleted.
    more("- L-3 | note | Yes to that.\n");
    let o = check(&fx, &dir);
    // The end of the move refuses over them, so the check does too, before the human approves anything.
    assert!(o.code == 2 && o.all().contains("`bf oldrun done` refuses over them"), "{}", o.all());
    let failed = "L-3 left the reading after a reader failed it: it stands in ../ledger.md, line 8";
    for part in [failed, "The reader said: Compared with its sources.", "is in the new files any more: L-4.", "5 of 5 items passed"] {
        assert!(o.stdout.contains(part), "{part}: {}", o.stdout);
    }
    let json = first_value(&fx.bf(&["oldrun", "check", RUN, "--records", &dir, "--json"]).stdout);
    assert_eq!(json["ok"], false);
    let left = json!([{"id": "L-3", "file": "../ledger.md", "line": 8, "failed": true},
        {"id": "L-4", "file": null, "line": null, "failed": false}]);
    assert_eq!(json["readings"]["left"], left);
    // Without a verdict of anybody the ask alone knows an item.
    more("- L-5 | note | R-4 too.\n  from: R-4\n");
    assert_eq!(ask(&fx, &who("asker", "", ""), RUN, &dir).code, 0);
    more("");
    let o = check(&fx, &dir);
    assert!(o.stdout.contains("L-3 left the reading after a reader failed it: no item of that id"), "{}", o.stdout);
    assert!(o.stdout.contains("any more: L-4, L-5."), "{}", o.stdout);
    // The human approves no page that does not name them.
    let gate = fx.bf(&["gate", "open", "design", "--kind", "design", "--intent", "next"]);
    assert!(gate.code == 2 && gate.all().contains("L-3 left the reading after") && gate.all().contains("L-4, L-5"), "{}", gate.all());
    // With an unread item beside them the check does not say that the migrator is done.
    more("- L-6 | note | R-4 once more.\n  from: R-4\n");
    let o = check(&fx, &dir);
    assert!(o.code == 2 && o.all().contains("L-4, L-5") && o.all().contains("1 are unread") && !o.all().contains("The migrator is done"), "{}", o.all());
    more("");
    // The move does not end over them until the main session lets each one go, which the human sees and can take back.
    let refused = |words: &str| {
        let o = fx.bf(&["oldrun", "done", RUN]);
        assert!(o.code == 2 && o.all().contains(words), "{words}: {}", o.all());
    };
    refused("L-3 left the reading after");
    let main = who("asker", "", "");
    for id in ["L-3", "L-4", "L-5"] {
        refused(id);
        let o = clear(&fx, &main, &dir, &[id, "--why", "N-1 says it now."]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(o.stdout.contains(&format!("{id} may stay out of the reading")), "{}", o.stdout);
    }
    assert_eq!(check(&fx, &dir).code, 0);
    let list = fx.must(&["decision", "list", "--intent", "next"]).stdout;
    assert!(list.contains("L-3, a part of the move") && list.contains("Compared with its sources."), "{list}");
    // The human has the last word on each before the move ends.
    refused("the human has not answered that on their list: D-1, D-2, D-3");
    approve_design(&fx, RUN, "next");
    fx.must(&["oldrun", "done", RUN]);
}

/// The value of a command that prints data and then refuses.
fn first_value(out: &str) -> Value {
    serde_json::Deserializer::from_str(out).into_iter::<Value>().next().unwrap().unwrap()
}

/// No gate shows the ledger, so an entry for the human there is a gap from the start and not only at the end.
#[test]
fn an_entry_for_the_human_in_the_ledger_is_a_gap_of_the_check() {
    let (fx, records) = moved();
    let dir = text(&records);
    read_all(&fx, RUN, &dir);
    assert_eq!(check(&fx, &dir).code, 0);
    let design = fs::read_to_string(records.join("design.md")).unwrap();
    let cut = design.find("## Not carried").unwrap();
    let ledger = fs::read_to_string(records.join("../ledger.md")).unwrap();
    fs::write(records.join("../ledger.md"), format!("{ledger}\n{}", &design[cut..])).unwrap();
    fs::write(records.join("design.md"), &design[..cut]).unwrap();
    let o = check(&fx, &dir);
    assert!(o.code == 2 && o.all().contains("R-5 stands under \"Not carried\" in the ledger"), "{}", o.all());
    let done = fx.bf(&["oldrun", "done", RUN]);
    assert!(done.code == 2 && done.all().contains("gaps"), "{}", done.all());
}

#[test]
fn a_move_is_not_done_before_the_human_approved_what_is_not_carried_as_it_stands() {
    let (fx, records) = moved();
    let dir = text(&records);
    let done = || fx.bf(&["oldrun", "done", RUN]);
    let no = |words: &str| {
        let o = done();
        assert!(o.code == 2 && o.all().contains(words), "{words}: {}", o.all());
        assert!(!fx.must(&["oldrun", "list"]).stdout.contains("moved"));
    };
    let unseen = "approved no gate whose page shows these entries under \"Not carried\" as they stand now: R-5";
    read_all(&fx, RUN, &dir);
    assert_eq!(check(&fx, &dir).code, 0);
    no(unseen);
    // A gate that is open and waits for the word is no approval.
    open_design(&fx, "next", &[]);
    no(unseen);
    approve_design(&fx, RUN, "next");
    // Another reason, and another heading, is another entry than the one they saw.
    for other in [DESIGN.replace("R-3 says the same.", "Nobody wants it."), DESIGN.replace("## Not carried", "## Also gone")] {
        put(&fx, &records, &other);
        read_all(&fx, RUN, &dir);
        assert_eq!(done().code, 2);
    }
    let other = DESIGN.replace("R-3 says the same.", "Nobody wants it.");
    put(&fx, &records, &other);
    no(unseen);
    // In the ledger it is on no gate, whatever the human approves.
    let (design, entries) = other.split_once("## Not carried").unwrap();
    put(&fx, &records, design);
    fs::write(records.join("../ledger.md"), format!("{LEDGER}\n## Not carried{entries}")).unwrap();
    read_all(&fx, RUN, &dir);
    let shut = fx.bf(&["gate", "open", "design", "--kind", "design", "--intent", "next"]);
    assert!(shut.code == 2 && shut.all().contains("finds 2 gaps"), "{}", shut.all());
    no("finds 2 gaps");
    assert!(check(&fx, &dir).all().contains("R-5 (requirement, Title R-5) is approved, and no item"));
    fs::write(records.join("../ledger.md"), LEDGER).unwrap();
    put(&fx, &records, &other);
    read_all(&fx, RUN, &dir);
    approve_design(&fx, RUN, "next");
    assert_eq!(done().code, 0, "{}", done().all());
}

#[test]
fn a_move_with_a_gap_is_not_done_though_everything_was_read() {
    let (fx, records) = moved();
    let dir = text(&records);
    put(&fx, &records, &DESIGN.replace("- R-5 | dropped | R-3 says the same. [R-5 all] [by R-2]\n  pins: R-5 @R-5\n", ""));
    read_all(&fx, RUN, &dir);
    let o = fx.bf(&["oldrun", "done", RUN]);
    assert!(o.code == 2 && o.all().contains("finds 1 gaps"), "{}", o.all());
}

#[test]
fn an_answer_or_a_rule_whose_item_is_deleted_ends_no_move_though_other_items_name_it() {
    let (fx, records) = moved();
    let dir = text(&records);
    let log = fx.project().log_path();
    let declined = json!({"kind": "rule.declined", "seq": 6, "space": "default", "rule": "P-1", "text": "Never ask.", "quote": "no"});
    fs::write(&log, format!("{}{declined}\n", fs::read_to_string(&log).unwrap())).unwrap();
    let design = DESIGN.replace("[R-1 all]\n", "[R-1 all]\n  from: Q-1\n");
    put(&fx, &records, &design);
    let answer = "- L-1 | answer | Three decimals, whatever the rule P-1 says.\n  from: Q-1\n";
    let rule = "- L-3 | rule | Declined: never ask. Q-1 is another matter.\n  from: P-1\n";
    let put = |items: &str| {
        fs::write(records.join("../ledger.md"), format!("# Ledger\n\n## Kept\n\n- L-2 | note | The answer Q-1 and the rule P-1 are kept.\n{items}")).unwrap();
        read_all(&fx, RUN, &dir);
    };
    for (left, lost) in [(rule, "answer to Q-1 is in no item of its own"), (answer, "The rule P-1, which the human declined, is in no item of its own")] {
        put(left);
        let said = check(&fx, &dir);
        assert!(said.code == 2 && said.all().contains(lost), "{}", said.all());
        let done = fx.bf(&["oldrun", "done", RUN]);
        assert!(done.code == 2 && done.all().contains("finds 1 gaps"), "{}", done.all());
    }
    put(&[answer, rule].concat());
    assert_eq!(check(&fx, &dir).code, 0);
    approve_design(&fx, RUN, "next");
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn a_record_file_that_cannot_be_read_stops_every_command_with_its_name() {
    let (fx, records) = moved();
    let dir = text(&records);
    fs::write(records.join("more.md"), b"# M\n\n## P\n\n- N-8 | promise | Bad \xff byte.\n").unwrap();
    for args in [&["oldrun", "check", RUN, "--records", &dir][..], &["oldrun", "readback", RUN, "--records", &dir], &["oldrun", "done", RUN]] {
        let o = fx.bf(args);
        assert!(o.code == 2 && o.all().contains("more.md cannot be read"), "{args:?}: {}", o.all());
    }
    // A link to nothing, and one in a circle that has no name of a record.
    fs::remove_file(records.join("more.md")).unwrap();
    for (link, to) in [("gone.md", "/nowhere/x.md"), ("circle", "circle")] {
        std::os::unix::fs::symlink(to, records.join(link)).unwrap();
        let o = check(&fx, &dir);
        assert!(o.code == 2 && o.all().contains(&format!("{link} cannot be read")), "{}", o.all());
        fs::remove_file(records.join(link)).unwrap();
    }
}

#[test]
fn a_reader_is_told_what_of_the_old_log_cannot_be_read() {
    let (fx, records) = moved();
    let dir = text(&records);
    let log = fx.project().log_path();
    let old = fs::read_to_string(&log).unwrap() + "{\"kind\":\"amend.appr\n";
    fs::write(&log, old).unwrap();
    let words = "Line 6 of the intent log cannot be read";
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &dir, "N-1"]).stdout;
    assert!(read.starts_with(words) || read.contains(&format!("\n{words}")), "{read}");
    assert!(ask(&fx, &who("asker", "", ""), RUN, &dir).stdout.contains(words));
}

#[test]
fn an_item_that_cannot_be_read_back_is_named_and_the_others_are_printed() {
    let (fx, records) = moved();
    let dir = text(&records);
    let o = fx.bf(&["oldrun", "readback", RUN, "--records", &dir, "N-1", "L-2", "N-9"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stdout.contains("N-1 (design.md"), "{}", o.all());
    assert!(o.all().contains("read back L-2, N-9"), "{}", o.all());
}

#[test]
fn an_answer_is_shown_to_the_reader_also_when_only_the_words_of_its_item_name_it() {
    let (fx, records) = moved();
    let ledger = LEDGER.replace("Three decimals.\n  from: Q-1", "Three decimals, as Q-1 says.");
    fs::write(records.join("../ledger.md"), ledger).unwrap();
    let dir = text(&records);
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &dir, "L-1"]).stdout;
    assert!(read.contains("Q-1, a question the human answered"), "{read}");
}

#[test]
fn a_run_that_was_never_started_to_an_intent_is_not_called_moved() {
    let fx = Fx::new().old_run();
    let o = fx.bf(&["oldrun", "done", RUN]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf oldrun start default/first --to INTENT"), "{}", o.all());
    assert!(o.all().contains("bf oldrun aside default/first"), "{}", o.all());
}

#[test]
fn a_move_is_not_done_before_a_design_gate_covers_every_promise_as_it_stands() {
    let (fx, records) = moved();
    let dir = text(&records);
    let no = |words: &str| {
        let o = fx.bf(&["oldrun", "done", RUN]);
        assert!(o.code == 2 && o.all().contains(words), "{words}: {}", o.all());
    };
    read_all(&fx, RUN, &dir);
    no("no design gate of the new intent next is approved");
    // A gate that shows one of the files covers the promises of that file alone.
    let whole = pinned(&fx, RUN, DESIGN);
    let (design, rest) = whole.split_once("- N-3 |").unwrap();
    let (third, not_carried) = rest.split_once("## Not carried").unwrap();
    fs::write(records.join("design.md"), pinned(&fx, RUN, &format!("{design}\n## Not carried{not_carried}"))).unwrap();
    fs::write(records.join("more.md"), pinned(&fx, RUN, &format!("# More\n\n## Promises\n\n- N-3 |{third}"))).unwrap();
    read_all(&fx, RUN, &dir);
    approve_with(&fx, RUN, "next", &["--file", &text(&records.join("design.md"))]);
    no("not approved these promises as they stand now: N-3");
    approve_design(&fx, RUN, "next");
    // An edit after their word, read by somebody, is not covered by it.
    let edited = design.replace("A new thing.", "Another new thing.");
    fs::write(records.join("design.md"), format!("{edited}\n## Not carried{not_carried}")).unwrap();
    // Whatever a judge calls the edit, it has to be read first.
    no("1 are not read against their sources");
    read_all(&fx, RUN, &dir);
    no("not approved these promises as they stand now: N-2");
    // The text they approved stands again, and it was read.
    fs::write(records.join("design.md"), pinned(&fx, RUN, &format!("{design}\n## Not carried{not_carried}"))).unwrap();
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn words_in_a_part_that_no_approval_covers_are_a_gap() {
    let (fx, records) = moved();
    let dir = text(&records);
    let hidden = DESIGN.replace("  pins: R-5", "  state: The daily limit goes too.\n  pins: R-5");
    put(&fx, &records, &hidden);
    let said = check(&fx, &dir).all();
    assert!(said.contains("R-5 has a part `state:`") && said.contains("finds 1 gaps") || said.contains("found 1 gaps"), "{said}");
}

/// The run of `moved` with everything read and approved. The question names a drawing, which lies in no commit.
fn ready_with_a_drawing() -> (Fx, PathBuf) {
    let (fx, records) = moved();
    let question = QUESTION.replace("context = \"\"", "context = \"Like looks/a.html, looks/b.html or all of web/.\"");
    fs::write(fx.project().records_dir().join("Q-1.toml"), question).unwrap();
    read_all(&fx, RUN, &text(&records));
    approve_design(&fx, RUN, "next");
    let drawing = fx.root.join("looks/a.html");
    fs::create_dir_all(drawing.parent().unwrap()).unwrap();
    fs::write(&drawing, "a").unwrap();
    (fx, drawing)
}

/// Have the main session put the files that lie in no commit on the human's list.
pub fn ask_for_files(fx: &Fx) -> Out {
    outside_ask(fx, &who("asker", "", ""))
}

fn outside_ask(fx: &Fx, by: &Caller) -> Out {
    as_caller(fx, by, "oldrun outside-ask ", &["oldrun", "outside-ask", RUN])
}

/// What stands behind the folds of the entries about files, newest entry last.
fn folds(fx: &Fx) -> String {
    let log = fs::read_to_string(fx.root.join("factory/spaces/default/intents/next/log/events.jsonl")).unwrap();
    let lines = log.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap());
    let folds = lines.filter_map(|l| l["outside_git"]["listed"].as_array().cloned()).flatten();
    folds.map(|x| x.as_str().unwrap().to_string() + "\n").collect()
}

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

/// The human says these words, and the main session records them as this act.
pub fn word(fx: &Fx, words: &str, act: &[&str]) {
    fx.human(words);
    let args = [&["word", "--quote", words], act].concat();
    let o = fx.bf_env(&fx.root, &args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The end of the move, run by the main session, or by this agent.
pub fn done_as(fx: &Fx, agent: &str) -> Out {
    as_caller(fx, &who("asker", agent, ""), "oldrun done ", &["oldrun", "done", RUN])
}

pub fn done_refuses(fx: &Fx, words: &str) {
    let o = fx.bf(&["oldrun", "done", RUN]);
    assert!(o.code == 2 && o.all().contains(words), "{words}: {}", o.all());
}

#[test]
fn a_move_is_not_done_before_the_human_answered_for_the_files_that_lie_in_no_commit() {
    let (fx, drawing) = ready_with_a_drawing();
    done_refuses(&fx, "looks/a.html in ");
    done_refuses(&fx, "bf oldrun outside-ask default/first");
    let main = who("asker", "", "");
    let agent = outside_ask(&fx, &who("asker", "agent-1", ""));
    assert!(agent.code == 2 && agent.all().contains("only the main session"), "{}", agent.all());
    let nobody = fx.bf(&["oldrun", "outside-ask", RUN]);
    assert!(nobody.code == 2 && nobody.all().contains("cannot tell who you are"), "{}", nobody.all());
    let filed = outside_ask(&fx, &main);
    assert!(filed.code == 0 && filed.stdout.contains("as D-1"), "{}", filed.all());
    let again = outside_ask(&fx, &main);
    assert!(again.code == 0 && again.stdout.contains("already: D-1"), "{}", again.all());
    let list = fx.must(&["decision", "list", "--intent", "next"]).stdout;
    assert!(list.contains("that no branch of the project has: 1. Places: 1, each behind a fold"), "{list}");
    // A short fold stands whole in the terminal.
    assert!(list.contains("not committed there: 1\n    In looks/ (1):\n    looks/a.html\n"), "{list}");
    done_refuses(&fx, "the human has not answered yet");
    let start = fx.bf_env(&fx.root, &["oldrun", "start", RUN, "--to", "next"], "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
    assert_eq!(start.code, 0, "{}", start.all());
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    // The answer was for the drawing as it was, and not for a later one or another file.
    fs::write(&drawing, "later").unwrap();
    done_refuses(&fx, "looks/a.html in ");
    fs::write(&drawing, "a").unwrap();
    fs::write(drawing.with_file_name("b.html"), "b").unwrap();
    done_refuses(&fx, "looks/b.html in ");
    fs::remove_file(drawing.with_file_name("b.html")).unwrap();
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn an_answer_to_redo_leaves_the_files_open_until_they_are_committed() {
    let (fx, _) = ready_with_a_drawing();
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let start = fx.bf_env(&fx.root, &["oldrun", "start", RUN, "--to", "next"], "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
    assert_eq!(start.code, 0, "{}", start.all());
    word(&fx, "Please redo D-1.", &["--redo", "D-1"]);
    done_refuses(&fx, "looks/a.html in ");
    git(&fx.root, &["checkout", "-q", "-b", "side"]);
    git(&fx.root, &["add", "looks/a.html"]);
    git(&fx.root, &["commit", "-q", "-m", "drawing"]);
    git(&fx.root, &["checkout", "-q", "-"]);
    let done = fx.must(&["oldrun", "done", RUN]);
    assert!(done.stdout.contains("looks/a.html, committed only on the branch side"), "{}", done.stdout);
}

#[test]
fn a_move_is_not_done_while_ignored_files_may_be_meant_or_a_copy_cannot_be_read() {
    let (fx, drawing) = ready_with_a_drawing();
    fs::remove_file(&drawing).unwrap();
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nout/\n").unwrap();
    fs::create_dir_all(fx.root.join("web/out")).unwrap();
    fs::write(fx.root.join("web/out/one.png"), "1").unwrap();
    done_refuses(&fx, "1 files under out/");
    fs::remove_file(fx.root.join("web/out/one.png")).unwrap();
    let copy = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
    fs::remove_file(copy.join(".git")).unwrap();
    done_refuses(&fx, "which could not be read whole");
    fs::remove_dir_all(&copy).unwrap();
    done_refuses(&fx, "whose folder is not there");
    git(&fx.root, &["worktree", "prune"]);
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn a_reader_without_the_brackets_fails_a_lost_unit_and_shows_a_moved_one_to_the_next_reader() {
    let (fx, records) = moved();
    let dir = text(&records);
    let token = token(&fx, RUN, &dir);
    let shown = fx.must(&["oldrun", "readback", RUN, "--records", &dir, "--blind"]).stdout;
    assert!(shown.contains("line 0: It goes out on weekdays and on Sunday.") && shown.contains("2 [text] also on Sunday"), "{shown}");
    // It holds neither what the brackets name nor an item that names no unit.
    for hidden in ["[R-1", "R-1 all", "pins", "N-2", "L-1", "\nR-5"] {
        assert!(!shown.contains(hidden), "{hidden}: {shown}");
    }
    let all = items(&fx, RUN, &dir);
    let given = blind_verdicts(&all[..1]);
    let one = who("asker", "agent-1", "reviewer");
    for (file, words) in [
        (given.replace("line: 0 |", "line: 1 |"), "line 1 is not there"),
        (given.replace("R-1 2", "R-1 7"), "that the read-back does not print"),
        (given.replace("line: 0 |", "line: x |"), "gives no units to a line"),
    ] {
        let o = read_as(&fx, &one, RUN, &dir, &token, &file);
        assert!(o.code == 2 && o.all().contains(words), "{words}: {}", o.all());
    }
    let other = given.replace("; R-1 2", "");
    assert_ne!(given, other);
    assert_eq!(read_as(&fx, &one, RUN, &dir, &token, &other).code, 0);
    // Another reader learns nothing of that, and gets the numbers of their own verdicts.
    let second = read_as(&fx, &fresh(), RUN, &dir, &token, &blind_verdicts(&all[2..3]));
    assert!(second.code == 0 && second.stdout.contains("Your verdicts are recorded: 1, of them 1 passed and 0 failed."), "{}", second.all());
    assert!(!second.all().contains("N-1") && !second.all().contains("R-1"), "{}", second.all());
    assert!(!second.all().contains("items passed"), "{}", second.all());
    let said = check(&fx, &dir).all();
    let lost = "N-1 was failed by its reader: The assignment differs. The promise names R-1 2, and the reader without";
    assert!(said.contains(lost), "{said}");
    // The main session lets that stand, which the human sees, and nobody has to read N-1 this way again.
    let done = clear(&fx, &who("asker", "", ""), &dir, &["N-1", "--why", "The sentence says weekdays."]);
    assert_eq!(done.code, 0, "{}", done.all());
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &dir, "N-1"]).stdout;
    assert!(read.contains("LOOK TWICE at line 0: its brackets name R-1 1-2; R-2 1-2, and the reader who did not see them gave it R-1 1; R-2 1-2."), "{read}");
    // A verdict from a read-back that did not show that yet is not taken.
    let old = read_as(&fx, &fresh(), RUN, &dir, &token, &verdicts(&all[..1], &[]));
    assert!(old.code == 2 && old.all().contains("the mark of another text"), "{}", old.all());
    let now = items(&fx, RUN, &dir);
    assert_eq!(read_as(&fx, &fresh(), RUN, &dir, &token, &verdicts(&now[..1], &[])).code, 0);
    assert!(check(&fx, &dir).all().contains("Unread: N-2, R-5, L-1."), "{}", check(&fx, &dir).all());
}

/// Open a gate whose page shows the list, and have the human say yes to it.
fn yes_to_a_gate(fx: &Fx, name: &str) -> String {
    let opened = fx.must(&["gate", "open", name, "--kind", "design", "--intent", "next", "--json"]).json();
    let page = fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap();
    let place = format!("gate-{name}");
    fx.must(&["page", "set", &place, "https://example.com/y", "--intent", "next"]);
    word(fx, &format!("Yes, I approve the {name}."), &["--gate", name]);
    page
}

#[test]
fn an_answer_counts_only_for_files_that_the_entry_named() {
    let (fx, drawing) = ready_with_a_drawing();
    fs::rename(&drawing, drawing.with_file_name("b.html")).unwrap();
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\ng*/\n").unwrap();
    for n in 0..45 {
        let folder = fx.root.join(format!("web/g{n:02}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("x.png"), "x").unwrap();
    }
    let copy = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
    for file in ["looks/a.html", "web/1.html", "web/2.html", "web/3.html", "web/4.html", "web/5.html", "web/6.html", "web/deep/7.html"] {
        fs::create_dir_all(copy.join(file).parent().unwrap()).unwrap();
        fs::write(copy.join(file), file).unwrap();
    }
    // The refusal is short, and names the approved files before the ignored ones.
    let refused = fx.bf(&["oldrun", "done", RUN]).all();
    assert!(refused.contains("looks/a.html in ") && refused.contains("looks/b.html in "), "{refused}");
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let list = fx.must(&["decision", "list", "--intent", "next"]).stdout;
    let page = yes_to_a_gate(&fx, "files");
    for name in ["looks/a.html", "looks/b.html", "In web/ (6):", "web/6.html", "In web/deep/ (1):", "web/deep/7.html", "Under g44/ (1)"] {
        assert!(page.contains(name), "{name}: {page}");
    }
    // The list in the terminal has a line for each place, and names no file of a long one.
    assert!(list.contains("that a record may mean: 45\n") && !list.contains("g44"), "{list}");
    assert!(list.lines().all(|l| l.len() < 600), "{list}");
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn a_commit_that_goes_with_its_worktree_its_clone_or_a_stash_keeps_the_move_open() {
    let (fx, drawing) = ready_with_a_drawing();
    let refuses = |words: &str| done_refuses(&fx, &format!("looks/a.html, committed only {words}"));
    git(&fx.root, &["stash", "push", "-q", "--include-untracked", "--", "looks/a.html"]);
    assert!(!drawing.exists());
    refuses("in a stash of ");
    git(&fx.root, &["stash", "pop", "-q"]);
    done_refuses(&fx, "looks/a.html in ");
    let copy = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
    fs::create_dir_all(copy.join("looks")).unwrap();
    fs::rename(&drawing, copy.join("looks/a.html")).unwrap();
    git(&copy, &["add", "looks/a.html"]);
    git(&copy, &["commit", "-q", "-m", "drawing"]);
    refuses("in the worktree ");
    let clone = fx.root.parent().unwrap().join("tried");
    git(&copy, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&fx.root, &["worktree", "remove", "--force", copy.to_str().unwrap()]);
    fx.must(&["cleanup", "add", "clone", clone.to_str().unwrap(), "--why", "tried", "--intent", "next"]);
    refuses("in the clone ");
    // A branch of the project itself has it.
    git(&fx.root, &["fetch", "-q", clone.to_str().unwrap(), "HEAD:refs/heads/kept"]);
    let done = fx.must(&["oldrun", "done", RUN]);
    assert!(done.stdout.contains("on the branch kept"), "{}", done.stdout);
}

#[test]
fn a_large_group_of_ignored_files_is_known_by_its_folders_and_the_end_says_what_was_not_looked_at() {
    let (fx, drawing) = ready_with_a_drawing();
    fs::remove_file(&drawing).unwrap();
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nout/\n").unwrap();
    let many = |folder: &str, n: usize| {
        let folder = fx.root.join(folder);
        fs::create_dir_all(&folder).unwrap();
        (0..n).for_each(|n| fs::write(folder.join(format!("{n}.png")), "x").unwrap());
    };
    many("web/out", 201);
    let main = who("asker", "", "");
    assert_eq!(outside_ask(&fx, &main).code, 0);
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    many("web/other/out", 1);
    done_refuses(&fx, "202 files under out/");
    assert_eq!(outside_ask(&fx, &main).code, 0);
    word(&fx, "Keep D-2 as it is.", &["--keep", "D-2"]);
    let copy = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
    fs::write(copy.join("notes.txt"), "n").unwrap();
    let done = fx.must(&["oldrun", "done", RUN]).stdout;
    assert!(done.contains("Other uncommitted files in ") && done.contains("no cleanup list names"), "{done}");
}

#[test]
fn an_ignored_file_whose_bare_name_a_record_gives_is_shown_before_an_answer_counts_for_it() {
    for (many, named) in [(20, "all"), (230, "rare")] {
        let (fx, drawing) = ready_with_a_drawing();
        fs::remove_file(&drawing).unwrap();
        let question = QUESTION.replace("context = \"\"", "context = \"The look is home-final.html. The start page is index.html.\"");
        fs::write(fx.project().records_dir().join("Q-1.toml"), question).unwrap();
        read_all(&fx, RUN, &text(&fx.root.join("factory/spaces/default/intents/next/records")));
        fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nbuild/\n").unwrap();
        let put = |file: String| {
            let file = fx.root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        };
        (0..many).for_each(|n| put(format!("build/p{n:03}/index.html")));
        put("build/x/home-final.html".into());
        let look = fx.must(&["oldrun", "outside", RUN]).stdout;
        assert!(look.contains("such as build/x/home-final.html"), "{look}");
        assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
        let page = yes_to_a_gate(&fx, "files");
        assert!(page.contains("build/x/home-final.html"), "{page}");
        assert_eq!(page.contains("build/p019/index.html"), named == "all", "{page}");
        fx.must(&["oldrun", "done", RUN]);
        // Another file of a rare name is another question, in a large group too.
        put("build/p001/home-final.html".into());
        done_refuses(&fx, "build/p001/home-final.html");
    }
}

#[test]
fn a_large_group_names_the_first_file_of_each_end_of_a_path_and_the_record_that_may_mean_it() {
    let (fx, drawing) = ready_with_a_drawing();
    fs::remove_file(&drawing).unwrap();
    let question = QUESTION.replace("context = \"\"", "context = \"Like parts/one.html, parts/two.html and index.html.\"");
    fs::write(fx.project().records_dir().join("Q-1.toml"), question).unwrap();
    read_all(&fx, RUN, &text(&fx.root.join("factory/spaces/default/intents/next/records")));
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nbuild/\n").unwrap();
    for n in 0..70 {
        for file in ["parts/one.html", "parts/two.html", "index.html"] {
            let file = fx.root.join(format!("build/p{n:02}/{file}"));
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
    }
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let all = folds(&fx);
    let lines = "Under build/ (210), which a record may mean, such as default/first Q-1:\nIn build/p00/parts/ (2):\nbuild/p00/parts/one.html\nbuild/p00/parts/two.html\nIn build/p01/parts/ (2):\nbuild/p01/parts/one.html\nbuild/p01/parts/two.html\nIn build/p02/parts/ (1):\nbuild/p02/parts/one.html\nAnd 205 more.\n";
    assert!(all.contains(lines), "{all}");
}

/// The run of `moved` with everything read and approved, whose question has this context, and with this many files of one
/// name in the ignored folder `shots/`.
fn ready_with_builds(context: &str, many: usize, file: &str) -> Fx {
    let (fx, drawing) = ready_with_a_drawing();
    fs::remove_file(&drawing).unwrap();
    let question = QUESTION.replace("context = \"\"", &format!("context = \"{context}\""));
    fs::write(fx.project().records_dir().join("Q-1.toml"), question).unwrap();
    read_all(&fx, RUN, &text(&fx.root.join("factory/spaces/default/intents/next/records")));
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nshots/\n").unwrap();
    builds(&fx, "p", many, file);
    fx
}

fn builds(fx: &Fx, folder: &str, many: usize, file: &str) {
    for n in 0..many {
        let file = fx.root.join(format!("shots/{folder}{n:03}/{file}"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "x").unwrap();
    }
}

#[test]
fn a_large_group_with_one_end_of_a_path_still_names_the_first_five_files() {
    let fx = ready_with_builds("Approved is parts/one.html.", 210, "parts/one.html");
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let all = folds(&fx);
    for n in 0..5 {
        assert!(all.contains(&format!("shots/p{n:03}/parts/one.html\n")), "{n}: {all}");
    }
    assert!(all.contains("And 205 more."), "{all}");
}

#[test]
fn an_answer_for_a_large_group_does_not_count_for_a_named_folder_inside_it() {
    let fx = ready_with_builds("Like index.html, and all of shots/looks/.", 210, "index.html");
    let main = who("asker", "", "");
    assert_eq!(outside_ask(&fx, &main).code, 0);
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    fx.must(&["oldrun", "done", RUN]);
    builds(&fx, "looks/q", 210, "one.png");
    done_refuses(&fx, "210 files under shots/");
}

#[test]
fn a_path_end_that_first_appears_in_a_large_group_after_the_answer_is_asked_about() {
    let fx = ready_with_builds("Like parts/one.html and parts/three.html.", 210, "parts/one.html");
    builds(&fx, "a", 1, "parts/three.html");
    let main = who("asker", "", "");
    assert_eq!(outside_ask(&fx, &main).code, 0);
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    fx.must(&["oldrun", "done", RUN]);
    // It was listed with its content. Now it has another one, and too many files fit the end for that.
    fs::write(fx.root.join("shots/a000/parts/three.html"), "later").unwrap();
    builds(&fx, "z", 5, "parts/three.html");
    done_refuses(&fx, "216 files under shots/");
    assert_eq!(outside_ask(&fx, &main).code, 0);
    let all = folds(&fx);
    let last = all.rsplit("Under shots/").next().unwrap();
    assert!(last.contains("shots/a000/parts/three.html\n"), "{all}");
}

#[test]
fn a_gate_page_and_installed_packages_ask_nobody_and_a_build_and_what_git_does_not_ignore_do() {
    let (fx, drawing) = ready_with_a_drawing();
    fs::remove_file(&drawing).unwrap();
    // The old run names a folder of the name that the new intent has its gate pages in.
    let question = QUESTION.replace("context = \"\"", "context = \"All of data/, and a page like looks/home.html.\"");
    fs::write(fx.project().records_dir().join("Q-1.toml"), question).unwrap();
    read_all(&fx, RUN, &text(&fx.root.join("factory/spaces/default/intents/next/records")));
    fs::write(fx.root.join(".gitignore"), ".bf/\n.claude/\nnode_modules/\ndist/\n").unwrap();
    let put = |file: &str| {
        let file = fx.root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "x").unwrap();
    };
    assert!(fx.root.join("factory/spaces/default/intents/next/data/gate-design.json").is_file());
    put("web/node_modules/p/looks/home.html");
    let look = fx.must(&["oldrun", "outside", RUN]).stdout;
    assert!(!look.contains("Approved,") && look.contains("web/node_modules/p/looks/home.html"), "{look}");
    fx.must(&["oldrun", "done", RUN]);
    fx.must(&["oldrun", "start", RUN, "--to", "next"]);
    // What a build left is counted, and the human is asked about it.
    put("web/dist/looks/home.html");
    let look = fx.must(&["oldrun", "outside", RUN]).stdout;
    assert!(!look.contains("Approved,"), "{look}");
    done_refuses(&fx, "1 files under dist/");
    fs::remove_dir_all(fx.root.join("web/dist")).unwrap();
    // A folder of such a name that git does not ignore is a person's.
    for file in ["pods/looks/home.html", ".gradle/looks/home.html", "data/a.json"] {
        put(file);
        done_refuses(&fx, &file[..file.rfind('/').unwrap()]);
        fs::remove_file(fx.root.join(file)).unwrap();
    }
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn with_a_folder_of_the_project_named_a_relative_path_is_meant_from_there() {
    let (fx, records) = moved();
    let dir = text(&records);
    let root = fx.root.to_string_lossy().to_string();
    let near = "factory/spaces/default/intents/next/records";
    let outside = tempfile::tempdir().unwrap();
    let from_outside = |args: &[&str]| fx.bf_env(outside.path(), &[&["-C", &root], args].concat(), "", &[]);
    let there = check(&fx, &dir).all();
    let said = from_outside(&["oldrun", "check", RUN, "--records", near]);
    assert!(said.all().contains("items passed") && there.contains("items passed"), "{}", said.all());
    // The file of a reader too, whose pass names it as it is written.
    let token = token(&fx, RUN, &dir);
    let all = items(&fx, RUN, &dir);
    fs::write(fx.root.join("mine.md"), blind_verdicts(&all)).unwrap();
    let key = fx.project().read_key().unwrap();
    bf::context::caller::write_pass_in(&key, &fx.state_dir(), &format!("oldrun read {token} mine.md"), &reader()).unwrap();
    let args = ["oldrun", "read", RUN, "--records", near, "--token", &token, "--file", "mine.md"];
    let read = from_outside(&args);
    assert_eq!(read.code, 0, "{}", read.all());
}

/// The run of `moved` with everything read and approved, whose question has this context, and no drawing.
pub fn ready_with(context: &str) -> Fx {
    ready_with_builds(context, 0, "")
}

pub fn put_file(root: &std::path::Path, file: &str, text: &str) {
    let file = root.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Files in a folder such as `bin` or `node_modules` are one line of the entry. Each is asked about with its content, whether
/// the record names it, the folder, a folder around it or one inside it, or a name that it has.
#[test]
fn files_among_packages_are_one_line_and_a_change_to_any_is_asked_about() {
    let cases = [
        ("All of tools/, and tools/bin/.", "tools/bin/deploy.sh"),
        ("All of tools/.", "tools/bin/deploy.sh"),
        ("Run bin/deploy.sh.", "tools/bin/deploy.sh"),
        ("All of .design-cache/.", ".design-cache/home.html"),
        ("See node_modules/p/fix.js.", "node_modules/p/fix.js"),
        ("All of .design-cache/looks/, each with an index.html.", ".design-cache/looks/f/index.html"),
        ("All of web/.", "web/node_modules/p/index.js"),
        ("The start is in index.js.", "web/node_modules/p/index.js"),
    ];
    for (context, file) in cases {
        let fx = ready_with(context);
        let (folder, name) = file.rsplit_once('/').unwrap();
        let (_, ending) = name.rsplit_once('.').unwrap();
        put_file(&fx.root, file, "one");
        // The name of a file says enough in some cases, and its folder in the others.
        let named = context.contains(name);
        for n in 0..8 {
            let more = if named { format!("{folder}/{n}/{name}") } else { format!("{folder}/{n}.{ending}") };
            put_file(&fx.root, &more, "one");
        }
        assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0, "{context}");
        let all = folds(&fx);
        // One that the record gives by its whole path stands by name, and the others are counted.
        match context.contains(file) {
            true => assert!(all.contains(&format!("\n{file}\n")), "{context}: {all}"),
            false => assert!(all.contains("Only counted: ") && all.contains("still noticed."), "{context}: {all}"),
        }
        assert!(all.lines().count() < 6 && all.lines().all(|l| l.len() < 600), "{context}: {all}");
        word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
        fx.must(&["oldrun", "done", RUN]);
        fx.must(&["oldrun", "start", RUN, "--to", "next"]);
        put_file(&fx.root, file, "two");
        done_refuses(&fx, folder);
        // Later packages with the same names take nothing away.
        for n in 10..20 {
            put_file(&fx.root, &format!("zz/node_modules/{n}/{name}"), "x");
        }
        done_refuses(&fx, folder);
    }
}

/// Committed in a worktree on no branch, a file in a build folder goes with the worktree as any other does.
#[test]
fn a_committed_file_among_packages_keeps_the_move_open() {
    let cases = [
        ("All of tools/.", "tools/bin/deploy.sh"),
        ("All of design/.", "design/build/plan.html"),
        ("All of web/.", "web/node_modules/p/fix.js"),
    ];
    for (context, file) in cases {
        let fx = ready_with(context);
        let copy = fx.root.join(".claude/worktrees/look");
        git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
        put_file(&copy, file, "x");
        git(&copy, &["add", "-A"]);
        git(&copy, &["commit", "-q", "-m", "it"]);
        done_refuses(&fx, &format!("{file}, committed only in the worktree"));
    }
}

/// An old branch can have no ignore file, and then git calls each installed package a new file.
#[test]
fn thousands_of_packages_are_one_line() {
    let fx = ready_with("All of web/, and the start is in index.js.");
    for n in 0..1000 {
        put_file(&fx.root, &format!("web/node_modules/p{n:03}/index.js"), "x");
    }
    put_file(&fx.root, "web/looks/a.html", "x");
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let all = folds(&fx);
    let line = "Only counted: 1000 files in web/node_modules/, where packages, a cache or a build are kept: web/node_modules/p000/index.js, ";
    assert!(all.contains(line) && all.contains("web/node_modules/p004/index.js and 995 more. A change"), "{all}");
    assert!(all.contains("In web/looks/ (1):\nweb/looks/a.html\n"), "{all}");
    assert!(all.lines().count() < 8, "{all}");
}

/// The name of a fold does not grow with the places.
#[test]
fn a_file_in_many_places_has_a_short_line() {
    let fx = ready_with("See looks/home.html.");
    let clone = fx.root.parent().unwrap().join("tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&clone, &["checkout", "-q", "-b", "b00"]);
    put_file(&clone, "looks/home.html", "x");
    git(&clone, &["add", "-A"]);
    git(&clone, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "-m", "it"]);
    for n in 1..61 {
        git(&clone, &["checkout", "-q", "-b", &format!("b{n:02}")]);
        git(&clone, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "--allow-empty", "-m", "more"]);
    }
    // A file that no record names is only counted there.
    put_file(&clone, "other.txt", "x");
    git(&clone, &["add", "-A"]);
    git(&clone, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "-m", "other"]);
    fx.must(&["cleanup", "add", "clone", clone.to_str().unwrap(), "--why", "tried", "--intent", "next"]);
    done_refuses(&fx, "and 56 more");
    assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
    let all = folds(&fx);
    assert!(all.contains("and 56 more: 1\n") && all.contains("Not listed, only counted") && all.lines().all(|l| l.len() < 900), "{all}");
}

/// Nobody answers for a file that a record means and that they were not shown: it stands by name beside the count.
#[test]
fn a_file_that_a_record_names_whole_stands_by_name_beside_the_count() {
    for committed in [false, true] {
        let fx = ready_with("All of web/ is approved, and web/dist/z-look.html above all.");
        let copy = fx.root.join(".claude/worktrees/look");
        git(&fx.root, &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()]);
        for n in 0..10 {
            put_file(&copy, &format!("web/dist/{n}.js"), "x");
        }
        put_file(&copy, "web/dist/z-look.html", "x");
        if committed {
            git(&copy, &["add", "-A"]);
            git(&copy, &["commit", "-q", "-m", "it"]);
        }
        assert_eq!(outside_ask(&fx, &who("asker", "", "")).code, 0);
        let all = folds(&fx);
        assert!(all.contains("In web/dist/ (1):\nweb/dist/z-look.html\n"), "{committed}: {all}");
        assert!(all.contains("Only counted: 10 files in web/dist/"), "{committed}: {all}");
    }
}
