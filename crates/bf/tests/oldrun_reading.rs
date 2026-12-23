//! The reading of a migrated run by somebody who did not write it: who may ask and who may read, what a verdict
//! counts for, and that neither the check nor the end of the move passes without it.

use crate::common;
use bf::guard::caller::Caller;
use common::*;
use serde_json::{json, Value};
use std::fs;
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
    bf::guard::caller::write_pass_in(&key, &fx.state_dir(), ident, by).unwrap();
    fx.bf(args)
}

fn ask(fx: &Fx, by: &Caller, run: &str, dir: &str) -> Out {
    as_caller(fx, by, "oldrun ask ", &["oldrun", "ask", run, "--records", dir, "--json"])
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

/// The file of a reader that passes every item but those named.
fn verdicts(items: &[Value], failed: &[&str]) -> String {
    let one = |i: &Value| {
        let id = i["id"].as_str().unwrap();
        let word = if failed.contains(&id) { "fail" } else { "pass" };
        format!("- {id} | {word} | Compared with its sources.\n  mark: {}\n", i["mark"].as_str().unwrap())
    };
    format!("# Verdicts\n\n## Items\n\n{}", items.iter().map(one).collect::<String>())
}

/// Have a reader pass everything in the folder.
pub fn read_all(fx: &Fx, run: &str, dir: &str) {
    let token = token(fx, run, dir);
    let o = read_as(fx, &reader(), run, dir, &token, &verdicts(&items(fx, run, dir), &[]));
    assert_eq!(o.code, 0, "{}", o.all());
}

fn event(kind: &str, more: Value) -> Value {
    let mut e = more;
    e["kind"] = json!(kind);
    e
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
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("design.md"), DESIGN).unwrap();
    fs::write(records.join("../ledger.md"), LEDGER).unwrap();
    fx.must(&["oldrun", "start", RUN, "--to", "next"]);
    (fx, records)
}

const DESIGN: &str = "# Design\n\n## Promises\n\n- N-1 | promise | It goes out on weekdays and on Sunday.\n  from: R-2, R-1\n- N-2 | promise | A new thing.\n  from: new\n- N-3 | promise | The rest.\n  from: R-3, R-4\n\n## Not carried\n\n- R-5 | dropped | R-3 says the same.\n";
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
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[2..], &[])).code, 0);
    let failed = ["0 are not read", "1 were failed by a reader (N-1)"];
    said(check(&fx, &dir), &["N-1 was failed by its reader: Compared with its sources.", failed[0], failed[1]]);
    said(fx.bf(&["oldrun", "done", RUN]), &failed);
    assert!(!fx.must(&["oldrun", "list"]).stdout.contains("moved"));
    // The mended item is unread until it was read again.
    fs::write(records.join("design.md"), DESIGN.replace("weekdays and", "weekdays, never on a holiday, and")).unwrap();
    said(check(&fx, &dir), &["Unread: N-1.", "1 are not read"]);
    let mended = items(&fx, RUN, &dir);
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&mended[..1], &[])).code, 0);
    let good = check(&fx, &dir);
    assert_eq!(good.code, 0, "{}", good.all());
    assert!(good.stdout.contains("5 of 5 items passed"), "{}", good.stdout);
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
    assert_eq!(read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all, &["N-1"])).code, 0);
    // Another reader passes the same text, which changes nothing.
    assert_eq!(read_as(&fx, &second, RUN, &dir, &token, &verdicts(&all[..1], &[])).code, 0);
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
    read_as(&fx, &reader(), RUN, &dir, &token, &verdicts(&all, &["N-1"]));
    let done = clear(&fx, &who("asker", "", ""), &dir, &["N-1", "--why", "It is all there."]);
    assert_eq!(done.code, 0, "{}", done.all());
    assert!(check(&fx, &dir).all().contains("Unread: N-1."));
    // The reader who failed it may pass it now.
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
    fs::write(records.join("design.md"), DESIGN.replace("The rest.", "Some.")).unwrap();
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
    fx.must(&["oldrun", "done", RUN]);
}

#[test]
fn the_parts_together_hold_every_item_once_and_a_source_is_printed_once() {
    let (fx, records) = moved();
    let dir = text(&records);
    let long = format!("  from: R-3, R-4\n  more: {}", "word ".repeat(17_900));
    fs::write(records.join("design.md"), DESIGN.replace("  from: R-3, R-4", &long)).unwrap();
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
    // The files change, and the number of parts that a reader was given says nothing any more.
    fs::write(records.join("design.md"), DESIGN.replace("R-3, R-4", "R-3, R-4, R-1")).unwrap();
    let o = part(of, of);
    assert!(o.code == 2 && o.all().contains("make 1 parts now"), "{}", o.all());
    let all = fx.must(&["oldrun", "readback", RUN, "--records", &dir]).stdout;
    assert_eq!(all.matches("Title R-1").count(), 1, "{all}");
    assert!(all.contains("<- R-1: printed above, with N-1."), "{all}");
    // The amended source stands below the older one, whatever the order in `from:`.
    assert!(all.find("Title R-1").unwrap() < all.find("Title R-2").unwrap(), "{all}");
    assert!(all.contains("It says that it is new."), "{all}");
    assert!(all.contains("also on R-1: N-3, printed in this part too."), "{all}");
    assert_eq!(all.matches("CHANGED BY AN AMENDMENT, approved by amend:A-1, 2026-12-01").count(), 1, "{all}");
    for wrong in ["0/3", "4/3", "2", "a/b"] {
        let o = fx.bf(&["oldrun", "readback", RUN, "--records", &dir, "--part", wrong]);
        assert!(o.code == 2 && o.all().contains("N/M"), "{wrong}: {}", o.all());
    }
}

#[test]
fn an_item_is_unread_again_when_another_one_on_its_source_changes_or_goes() {
    let (fx, records) = moved();
    let dir = text(&records);
    let design = DESIGN.replace("- N-2 |", "- N-4 | promise | Never on a holiday.\n  from: R-1\n- N-2 |");
    let design = &design;
    let unread = |text: &str| {
        fs::write(records.join("design.md"), text).unwrap();
        check(&fx, &dir).all()
    };
    unread(design);
    read_all(&fx, RUN, &dir);
    assert_eq!(check(&fx, &dir).code, 0);
    // N-1 was passed because N-4 holds what it leaves out.
    let gone = unread(&design.replace("- N-4 | promise | Never on a holiday.\n  from: R-1\n", ""));
    assert!(gone.contains("Unread: N-1."), "{gone}");
    let done = fx.bf(&["oldrun", "done", RUN]);
    assert!(done.code == 2 && done.all().contains("1 are not read"), "{}", done.all());
    let changed = unread(&design.replace("Never on a holiday.", "Seldom."));
    assert!(changed.contains("Unread: N-1, N-4."), "{changed}");
    unread(design);
    assert_eq!(check(&fx, &dir).code, 0);
}

#[test]
fn a_move_with_a_gap_is_not_done_though_everything_was_read() {
    let (fx, records) = moved();
    let dir = text(&records);
    fs::write(records.join("design.md"), DESIGN.replace("- R-5 | dropped | R-3 says the same.\n", "")).unwrap();
    read_all(&fx, RUN, &dir);
    let o = fx.bf(&["oldrun", "done", RUN]);
    assert!(o.code == 2 && o.all().contains("finds 1 gaps"), "{}", o.all());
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
