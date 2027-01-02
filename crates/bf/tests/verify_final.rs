//! The page of the final gate: every row has an id of its own, so that the page builds, and each section says
//! what the log, the ledger and the cleanup list say.

use crate::common;
use bf::flowcmd::gate;
use bf::flowcmd::word::{self, WordIn};
use bf::context::caller::Caller;
use bf::statecache::Cx;
use bf::store::Project;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use common::*;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// D-1 is also the id of the first decision that Claude adds.
const DESIGN: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n- D-1 | decision | One table holds it all.\n";
const LATER: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in two seconds.\n- N-2 | promise | Nothing is shown in English.\n- D-1 | decision | One table holds it all.\n";
const LEDGER: &str = "# Ledger\n\n## Done\n\n- L-1 | task | The login screen is built.\n  where: on the branch\n  picture: shot.png | The screen\n- N-1 | task | The page is fast.\n";

pub fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

fn say(fx: &Fx, p: &Project, quote: &str, w: WordIn) {
    assert_eq!(fx.human(quote).code, 0);
    let w = WordIn {
        quote: quote.into(),
        ..w
    };
    word::record(&mut Cx::new(p), &w).unwrap();
}

/// Open a gate, link its page and let the human approve it.
pub fn approve(fx: &Fx, p: &Project, name: &str, kind: &str) {
    gate::open(&mut Cx::new(p), name, kind, None).unwrap();
    let page = format!("gate-{name}");
    bf::run::page_set(p, &page, &format!("https://example.com/pages/{name}")).unwrap();
    let quote = format!("Yes, I approve the gate {name} as it stands.");
    say(
        fx,
        p,
        &quote,
        WordIn {
            gate: Some((name.into(), vec![])),
            ..Default::default()
        },
    );
}

pub fn records(p: &Project, text: &str) {
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), text).unwrap();
}

pub fn verified(fx: &Fx, p: &Project, results: &str) {
    let s = start(&mut Cx::new(p), &who("asker"), &[]).unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, results).unwrap();
    let done = record(
        &mut Cx::new(p),
        &who("verifier"),
        &Handed {
            token: &s.token,
            file: &file,
            dirs: &[fx.root.display().to_string()],
        },
    )
    .unwrap();
    assert!(done.passing, "{done:?}");
}

/// The items of the section `name` of the page data.
pub fn items<'a>(data: &'a Value, name: &str) -> Vec<&'a Value> {
    data["sections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == name)
        .flat_map(|s| s["groups"].as_array().unwrap())
        .flat_map(|g| g["items"].as_array().unwrap())
        .collect()
}

fn fact<'a>(item: &'a Value, name: &str) -> &'a str {
    item["facts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["k"] == name)
        .and_then(|f| f["value"].as_str())
        .unwrap_or("")
}

/// Build the page with the script that ships beside the main-session skill.
pub fn build_page(data: &Path) -> Result<(), String> {
    built_html(data).map(drop)
}

fn built_html(data: &Path) -> Result<String, String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let out = tempfile::tempdir().unwrap();
    let o = Command::new("python3")
        .arg("-B")
        .arg(script)
        .arg(data)
        .arg("--out")
        .arg(out.path())
        .output()
        .unwrap();
    match o.status.success() {
        true => {
            let page = fs::read_dir(out.path()).unwrap().next().unwrap().unwrap().path();
            Ok(fs::read_to_string(page.join("index.html")).unwrap())
        }
        false => Err(String::from_utf8_lossy(&o.stderr).into_owned()),
    }
}

#[test]
fn the_page_of_a_full_final_gate_builds_and_each_section_says_what_is_true() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    // A change of a promise and a new one, approved through a second gate and by id.
    records(&p, LATER);
    let st = {
        let g = bf::flowcmd::gather::gather(&mut Cx::new(&p), None, Default::default()).unwrap();
        bf::flow::decide::decide(&g.input())
    };
    assert_eq!(st.needs_verdict, ["N-1"], "the edit needs the judge");
    // The human takes the judge's place here by asking for the strict judge: each edit is a change.
    bf::flowcmd::mode::set(&mut Cx::new(&p), bf::flow::decide::JudgeMode::Strict).unwrap();
    fx.shows(&["next"]);
    say(
        &fx,
        &p,
        "I approve the change of N-1.",
        WordIn {
            changes: vec!["N-1".into()],
            ..Default::default()
        },
    );
    approve(&fx, &p, "again", "look");
    for (what, level) in [
        ("Kept the old colours.", "--important"),
        ("Sorted the list by name.", "--note"),
        ("Bought no licence.", "--important"),
    ] {
        fx.must(&[
            "decision", "add", level, "--what", what, "--why", "It is cheaper.", "--undo",
            "Change it back.", "--redo-cost", "An hour.",
        ]);
    }
    fx.shows(&["next"]);
    say(
        &fx,
        &p,
        "Keep the colours as they are.",
        WordIn {
            keep: vec!["D-1".into()],
            ..Default::default()
        },
    );
    fs::write(p.layout.intent_git().join("ledger.md"), LEDGER).unwrap();
    fs::write(p.layout.intent_git().join("shot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let left = fx.root.parent().unwrap().join("left-behind");
    fs::create_dir_all(&left).unwrap();
    fx.must(&["cleanup", "add", "copy", left.to_str().unwrap(), "--why", "a copy to compare with"]);
    verified(
        &fx,
        &p,
        "- N-1 | pass | It loads.\n  steps: Opened it.\n- N-2 | pass | No English.\n  steps: Read it.\n",
    );
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();

    build_page(&o.data_json).unwrap();
    build_page(&o.data_md).unwrap();
    let mut ids = BTreeSet::new();
    for s in data["sections"].as_array().unwrap() {
        for i in items(&data, s["name"].as_str().unwrap()) {
            assert!(ids.insert(i["id"].as_str().unwrap()), "{} is used twice", i["id"]);
        }
    }

    // What waits stands on the open list and nowhere else.
    let open = items(&data, "Open list");
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0]["text"], "Bought no licence.");
    let answers = items(&data, "Your list, with your answers");
    let texts: Vec<&str> = answers.iter().filter_map(|a| a["text"].as_str()).collect();
    assert_eq!(texts, ["Kept the old colours.", "N-1 was edited.", "N-2 was added."]);
    assert_eq!(answers[0]["state"], "kept");
    assert!(fact(answers[1], "was").contains("in a second"), "{}", answers[1]);
    assert!(fact(answers[1], "now").contains("in two seconds"), "{}", answers[1]);
    assert_eq!(answers[1]["state"], "approved by you");
    assert!(fact(answers[2], "now").contains("in English"), "{}", answers[2]);

    let checked = items(&data, "Verification");
    let rows: Vec<&str> = checked.iter().filter_map(|a| a["id"].as_str()).collect();
    assert_eq!(rows, ["V-1", "V-1.N-1", "V-1.N-2"]);
    assert_eq!(checked[1]["kind"], "pass");
    assert_eq!(checked[1]["text"], "N-1: It loads.");
    let built = items(&data, "What was built");
    assert_eq!(built.len(), 2, "{built:?}");
    assert_eq!(built[0]["text"], "The login screen is built.");
    assert_eq!(fact(built[0], "where"), "on the branch");
    assert_eq!(built[0]["picture"][0], "../shot.png | The screen");
    // The gate keeps the content it was opened on.
    let opened = fx.intent_log_lines().into_iter().rfind(|e| e["kind"] == "gate.opened").unwrap();
    let content = opened["content"].to_string();
    let head = git(&fx.root, &["rev-parse", "HEAD"]);
    assert!(content.contains(head.trim()), "{content}");
    assert_eq!(items(&data, "Cleanup list").len(), 1);
}

#[test]
fn a_first_approval_changes_nothing_and_a_promise_left_out_of_it_is_added_later() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, LATER);
    approve(&fx, &p, "plan", "design");
    let kept = |p: &Project| {
        let g = bf::flowcmd::gather::gather(&mut Cx::new(p), None, Default::default()).unwrap();
        bf::flow::decide::decide(&g.input()).kept_changes
    };
    assert!(kept(&p).is_empty(), "{:?}", kept(&p));
    records(&p, DESIGN);
    fx.shows(&["next"]);
    say(
        &fx,
        &p,
        "I approve that N-2 goes.",
        WordIn {
            changes: vec!["N-2".into()],
            ..Default::default()
        },
    );
    let got = kept(&p);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].id == "N-2" && got[0].from.is_some() && got[0].to.is_none());
}

#[test]
fn a_broken_line_of_the_ledger_is_on_the_page_and_a_ledger_that_is_no_text_stops_nothing() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let ledger = p.layout.intent_git().join("ledger.md");
    let built = |name: &str| {
        let o = gate::open(&mut Cx::new(&p), name, "final", None).unwrap();
        build_page(&o.data_json).unwrap();
        build_page(&o.data_md).unwrap();
        let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
        let note = data["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "What was built")
            .map(|s| s["note"].as_str().unwrap().to_string())
            .unwrap();
        (items(&data, "What was built").len(), note)
    };
    // It never read: that is said, and nothing else is there to show.
    fs::write(&ledger, [0xff, 0xfe, 0x00]).unwrap();
    let (n, note) = built("no-text");
    assert!(n == 0 && note.contains("cannot be read as text"), "{n} {note}");
    assert!(note.contains("nothing of it is shown"), "{note}");
    // A line with no known form, a plain sentence and a loose line are rows of the page.
    fs::write(&ledger, "# Ledger\n\nAll of it works.\n\n## Done\n- L-1 | task |\n- The list.\n").unwrap();
    assert_eq!(built("one"), (3, String::new()));
    // It read once: the last good version stays in use.
    fs::write(ledger.with_file_name("shot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    fs::write(&ledger, LEDGER).unwrap();
    assert_eq!(built("two"), (2, String::new()));
    fs::write(&ledger, [0xff, 0xfe, 0x00]).unwrap();
    let (n, note) = built("three");
    assert!(n == 2 && note.contains("the last version"), "{n} {note}");
}

/// What a session wrote into the ledger in any shape is on the page, and the same lines in a record are refused.
#[test]
fn a_ledger_line_that_the_page_cannot_show_as_a_link_or_a_picture_stands_there_as_text() {
    const ODD: &str = "# Ledger\n\n## Done\n- The list.\n  link: the change\n  link: https://example.com/a | The good one\n  picture: no.png | Not there\n  picture: shot.png | The screen\n  \
        picture: notes.txt\n  picture:\n  options: a) one | a) two\n  a loose line\n  more: One.\n  more: Two.\n  state: late\n  state: done\n  old: a\n  id: b\n  where: here\n  where: there\n- L-1 | change | It went.\n  was: one\n  \
        now: two\n  link: http://example.com/b\n- L-1 | task | Again.\n  id: c\n  options: a) one | b) two\n";
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let ledger = p.layout.intent_git().join("ledger.md");
    let shot = ledger.with_file_name("shot.png");
    fs::write(&shot, b"\x89PNG\r\n\x1a\n").unwrap();
    fs::write(ledger.with_file_name("notes.txt"), "x").unwrap();
    fs::write(&ledger, ODD).unwrap();
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    for file in [&o.data_json, &o.data_md] {
        let page = built_html(file).unwrap();
        for said in [
            "link: the change", "picture: no.png | Not there", "options: a) one | a) two", "a loose line", "old: a", "id: b",
            "link: http://example.com/b",
        ] {
            assert!(page.contains(said), "{said} of {}", file.display());
        }
        assert!(page.contains(r#""href":"https://example.com/a""#) || page.contains(r#""href": "https://example.com/a""#));
        assert_eq!(page.matches("data:image/png;base64,").count(), 1);
    }
    // A picture that went after the gate was opened stops nothing either.
    fs::remove_file(&shot).unwrap();
    for file in [&o.data_json, &o.data_md] {
        assert!(built_html(file).unwrap().contains("shot.png | The screen"));
    }
    // One that stands in the line itself and that no page shows is text too, with its caption.
    let drawn = ["data:image/bogus | One", "data:image/svg+xml,<svg/> | Two", "data:image/png;base64,AAAA | Three", "data:image/png;base64,iVBORw0KGgo= | Four", "fake.png | Five"];
    fs::write(ledger.with_file_name("fake.png"), "no picture").unwrap();
    let lines: String = drawn.iter().map(|d| format!("  picture: {d}\n")).collect();
    fs::write(&ledger, format!("# Ledger\n## Done\n- It.\n{lines}")).unwrap();
    let o = gate::open(&mut Cx::new(&p), "drawn", "final", None).unwrap();
    for file in [&o.data_json, &o.data_md] {
        let page = built_html(file).unwrap();
        for said in ["picture: data:image/bogus | One", "| Two", "picture: data:image/png;base64,AAAA | Three", "fake.png | Five"] {
            assert!(page.contains(said), "{said}");
        }
        assert!(!page.contains("| Four") && page.matches("data:image/png;base64,iVBORw0KGgo=").count() == 1, "the good one is a picture");
    }
    // Every part with every value, twice under each kind.
    let names = "quote more problem options undo state code picture link fold old id was now why who waits note before after table".split(' ');
    let values = ["", "\n    deeper", "x", "a|b", "a) one | a) two", "| x", "data:text/plain,x", "http://", "one\rtwo", "\u{1c}", "\u{1f}\n    \u{1d}x", "data:image/bogus", "two\n    - B-1 | t | lines\n\n    of it"];
    let parts: String = names.flat_map(|n| values.map(|v| format!("  {n}: {v}\n"))).collect();
    let kinds = ["ta\rsk", "\u{1c}", "task", "change", "fix", "question", "gate", "contradiction", "promise", "decision"];
    let rows: String = kinds.iter().map(|k| format!("- N-1 | {k} | A `row\rof it.\n{parts}{parts}")).collect();
    fs::write(&ledger, format!("# Ledger\n## Done\n- \u{1c}\n- \u{1f}\n- L-9 | task | \u{1c}\n\u{1e}\n{rows}")).unwrap();
    let o = gate::open(&mut Cx::new(&p), "every", "final", None).unwrap();
    for file in [&o.data_json, &o.data_md] {
        built_html(file).unwrap();
    }
    // The same in a record is refused.
    for (part, why) in [("link: the change", "does not start with https://"), ("picture: no.png", "is not there")] {
        records(&p, &format!("{DESIGN}  {part}\n"));
        let o = gate::open(&mut Cx::new(&p), "strict", "look", None).unwrap();
        for file in [&o.data_json, &o.data_md] {
            let said = build_page(file).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
    }
}

#[test]
fn the_human_answers_an_entry_by_the_id_the_page_shows() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    fx.must(&[
        "decision", "add", "--important", "--what", "Kept the old colours.", "--why", "Cheaper.",
        "--undo", "Change it back.", "--redo-cost", "An hour.",
    ]);
    let o = gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
    let shown = items(&data, "Open list")[0]["id"].as_str().unwrap().to_string();
    assert_eq!(shown, "list.D-1", "a record holds an item D-1");
    bf::run::page_set(&p, "gate-plan", "https://example.com/pages/plan").unwrap();
    say(
        &fx,
        &p,
        "Keep the colours.",
        WordIn {
            keep: vec![shown],
            ..Default::default()
        },
    );
    let g = bf::flowcmd::gather::gather(&mut Cx::new(&p), None, Default::default()).unwrap();
    assert!(bf::flow::decide::decide(&g.input()).open_list.is_empty());
}

#[test]
fn a_cleanup_key_that_no_page_can_show_is_refused() {
    let fx = Fx::light_intent();
    let add = |key: &str| {
        ["cleanup", "add", "other", "a thing", "--why", "to look", "--key", key].map(String::from)
    };
    let bad = add("old copy");
    let o = fx.refused(&bad.each_ref().map(|s| s.as_str()));
    assert!(o.stderr.contains("old copy"), "{}", o.stderr);
    let good = add("old-copy");
    fx.must(&good.each_ref().map(|s| s.as_str()));
}

#[test]
fn a_line_without_a_seal_says_on_the_page_who_said_it_and_where_the_thing_is() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    let from = p.layout.intent_git().join("from");
    fs::create_dir_all(&from).unwrap();
    fs::write(
        from.join("helper.m2.jsonl"),
        concat!(
            r#"{"v":1,"act":"cleanup.added","at":"x","who":"helper","machine":"m2","data":{"thing":"copy","target":"/far/away","why":"to look","place":"machine"}}"#,
            "\n",
            r#"{"v":1,"act":"decision.added","at":"x","who":"helper","machine":"m2","data":{"what":"Chose blue.","why":"It fits.","important":true}}"#,
            "\n"
        ),
    )
    .unwrap();
    fx.shows(&["next"]);
    say(
        &fx,
        &p,
        "I have seen the list.",
        WordIn {
            seen: true,
            ..Default::default()
        },
    );
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
    let cleanup = items(&data, "Cleanup list");
    let line = cleanup[0]["text"].as_str().unwrap();
    for word in ["/far/away", "helper", "not sealed", "m2"] {
        assert!(line.contains(word), "{word}: {line}");
    }
    let answers = items(&data, "Your list, with your answers");
    let line = answers[0]["text"].as_str().unwrap();
    assert!(line.contains("Chose blue.") && line.contains("not sealed"), "{line}");
    build_page(&o.data_json).unwrap();
}

#[test]
fn a_verification_under_way_keeps_the_final_gate_shut_until_it_is_recorded_or_given_up() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let second = start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    assert_eq!(second.n, 2);
    let shut = fx.refused(&["gate", "open", "done", "--kind", "final"]);
    assert!(
        shut.stderr.contains("V-2 is under way") && shut.stderr.contains("bf verify abandon V-2"),
        "{}",
        shut.stderr
    );
    let next = fx.shows(&["next"]);
    assert!(next.stdout.contains("V-2 is under way"), "{}", next.stdout);

    // It takes a reason and the number of one that is open.
    fx.refused(&["verify", "abandon", "V-2"]);
    fx.refused(&["verify", "abandon", "V-1", "--why", "Too late."]);
    fx.refused(&["verify", "abandon", "V-7", "--why", "Not there."]);
    fx.refused(&["verify", "abandon", "--why", "No number."]);
    fx.must(&["verify", "abandon", "V-2", "--why", "The machine of the verifier is gone."]);
    fx.refused(&["verify", "abandon", "V-2", "--why", "Again."]);
    assert_eq!(bf::verify::tokens::n_of(&p, &second.token), None);
    fx.refused(&["verify", "run", "--token", &second.token, "x"]);

    // The one before it is the newest again, and the human sees what was given up.
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    build_page(&o.data_json).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
    let open = items(&data, "Open list");
    assert_eq!(open.len(), 1, "{open:?}");
    assert!(open[0]["text"].as_str().unwrap().contains("V-2 was given up"), "{}", open[0]);
    assert!(fact(open[0], "why").contains("machine of the verifier"), "{}", open[0]);
    assert_eq!(items(&data, "Verification")[0]["id"], "V-1");
    fx.shows(&["next"]);
    say(
        &fx,
        &p,
        "I have seen the list.",
        WordIn {
            seen: true,
            ..Default::default()
        },
    );
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
    let open = items(&data, "Open list");
    assert!(open.is_empty(), "{open:?}");
    let answers = items(&data, "Your list, with your answers");
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["state"], "kept");
}

#[test]
fn a_worktree_that_no_entry_names_stands_on_the_final_page() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let rows = || {
        let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
        build_page(&o.data_json).unwrap();
        let data: Value = serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
        let list = items(&data, "Cleanup list");
        list.iter().map(|i| i["text"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert!(rows().is_empty());
    let tree = fx.root.parent().unwrap().join("forgotten");
    let path = tree.to_str().unwrap();
    git(&fx.root, &["worktree", "add", "-q", "--detach", path]);
    let nobodys = rows();
    assert_eq!(nobodys.len(), 1, "{nobodys:?}");
    assert!(nobodys[0].contains("forgotten") && nobodys[0].contains("no entry names"), "{nobodys:?}");
    // Once an entry names it, only the entry stands there.
    fx.must(&["cleanup", "add", "worktree", path, "--why", "a copy to compare with"]);
    let named = rows();
    assert_eq!(named.len(), 1, "{named:?}");
    assert!(!named[0].contains("no entry names"), "{named:?}");
}

#[test]
fn the_no_for_a_folder_that_is_not_clean_leads_to_a_clean_checkout() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    fs::write(fx.root.join("stray.txt"), "not committed\n").unwrap();
    let shut = fx.refused(&["gate", "open", "done", "--kind", "final"]);
    // The steps work as they are written.
    let printed: Vec<&str> = shut.stderr.split('`').skip(1).step_by(2).collect();
    let step = |begins: &str| {
        let found = printed.iter().find(|c| c.starts_with(begins));
        *found.unwrap_or_else(|| panic!("{begins}: {}", shut.stderr))
    };
    let made = std::process::Command::new("sh").args(["-c", step("git -C ")]).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let open: Vec<&str> = step("bf gate open done --kind final --dir ").split(' ').skip(1).collect();
    fx.must(&open);
}

const NO_PROMISE: &str = "# Design\n\n## Notes\n\n- A-1 | note | The product as it is.\n";

/// The words of `bf status` and its data form.
fn status(fx: &Fx) -> (String, Value) {
    let data = fx.must(&["status", "--json"]).stdout;
    (fx.must(&["status"]).stdout, serde_json::from_str(&data).unwrap())
}

#[test]
fn over_no_promise_the_engine_says_that_nothing_was_verified_and_the_yes_ends_the_intent() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, NO_PROMISE);
    approve(&fx, &p, "plan", "design");
    let s = start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    assert!(s.brief.contains("There is no promise in the records"), "{}", s.brief);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, "").unwrap();
    let dirs = [fx.root.display().to_string()];
    let handed = Handed {
        token: &s.token,
        file: &file,
        dirs: &dirs,
    };
    let done = record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
    assert!(done.passing && done.of_nothing, "{done:?}");
    let shown = fx.must(&["verify", "show"]).stdout;
    assert!(shown.contains("there was no promise, so nothing was verified"), "{shown}");
    assert!(!shown.contains("every promise passed"), "{shown}");
    let (said, _) = status(&fx);
    assert!(said.contains("no promise, nothing verified"), "{said}");
    assert!(said.contains("The last verification was over no promise"), "{said}");

    // Nothing is refused, and the page says it at its top and in the section on the verification.
    let o = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    build_page(&o.data_json).unwrap();
    let text = fs::read_to_string(&o.data_json).unwrap();
    assert!(text.contains("Nothing was checked, because this work holds no promise."), "{text}");
    let data: Value = serde_json::from_str(&text).unwrap();
    let row = items(&data, "Verification")[0]["text"].as_str().unwrap().to_string();
    assert!(row.starts_with("There was no promise, so nothing was verified."), "{row}");

    // The yes ends the intent, and the state says beside it that nothing was checked.
    approve(&fx, &p, "done", "final");
    let (said, data) = status(&fx);
    assert_eq!(data["finished"], true, "{data}");
    assert_eq!(data["nothing_checked"], true, "{data}");
    let line = "finished on your yes; it had no promises, so nothing was checked";
    assert!(said.contains(line), "{said}");
    assert_eq!(fx.must(&["progress"]).stdout.trim(), line);
    let list = fx.must(&["intent", "list"]).stdout;
    assert!(list.contains("complete, had no promises, nothing checked"), "{list}");
    let list = fx.must(&["intent", "list", "--json"]).json();
    assert_eq!(list["intents"][0]["nothing_checked"], true, "{list}");

    // With a promise that is approved, verified and on the page of a final gate, it is finished.
    records(&p, DESIGN);
    approve(&fx, &p, "more", "look");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    approve(&fx, &p, "done", "final");
    let (said, data) = status(&fx);
    assert_eq!(data["finished"], true, "{said}");
    assert_eq!(data["nothing_checked"], false, "{said}");
    assert!(!said.contains("no promise"), "{said}");
}

#[test]
fn a_finished_intent_shows_what_is_still_open_beside_it() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    approve(&fx, &p, "done", "final");
    assert_eq!(fx.must(&["progress"]).stdout.trim(), "finished");
    let more = DESIGN.replace("- D-1", "- N-2 | promise | It prints.\n- D-1");
    records(&p, &more);
    assert_eq!(fx.must(&["progress"]).stdout.trim(), "finished \u{b7} 1 open");
}

/// The answer of `bf verify record` over no promise, run as an agent runs it.
#[test]
fn the_answer_to_a_record_over_no_promise_claims_no_proof() {
    let fx = Fx::light_intent();
    records(&fx.project(), NO_PROMISE);
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "work"]);
    let session = "0b6f1c3e-1111-2222-3333-1234567890ab";
    let env = [("CLAUDE_CODE_SESSION_ID", session)];
    let run = |agent: bool, args: &[&str]| {
        let command = format!("bf {}", args.join(" "));
        let mut call = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": command},
            "session_id": session, "cwd": fx.root.to_string_lossy()});
        if agent {
            call["agent_id"] = "a-1".into();
            call["agent_type"] = "verifier".into();
        }
        fx.bf_stdin(&fx.root, &["guard"], &call.to_string());
        let o = fx.bf_env(&fx.root, args, "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        o
    };
    let started = run(false, &["verify", "start", "--json"]).json();
    let token = started["token"].as_str().unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, "").unwrap();
    let said = run(true, &["verify", "record", "--token", token, "--file", file.to_str().unwrap()]).stdout;
    assert!(said.contains("There was no promise, so nothing was verified. The record is current."), "{said}");
    assert!(!said.contains("Every promise passed"), "{said}");
}

#[test]
fn a_final_page_asks_for_the_finished_work_and_says_when_nobody_wrote_what_was_built() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    let question = |path: &std::path::Path| {
        let data: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        data["gate"].as_str().unwrap().to_string()
    };
    let plan = gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    assert_eq!(question(&plan.data_json), "Do you approve what this page lists as promises?");
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, "- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let empty = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    let asks = question(&empty.data_json);
    assert!(asks.starts_with("Do you accept the finished work? Your yes covers exactly the files"), "{asks}");
    let text = fs::read_to_string(&empty.data_md).unwrap();
    assert!(text.contains(&format!("gate-question: {asks}")), "{text}");
    assert!(text.contains("note: Nobody wrote down what was built"), "{text}");
    let warns = |o: &gate::OpenedGate| o.about.iter().any(|l| l.contains("ledger.md") && l.contains("what was built"));
    assert!(warns(&empty), "{:?}", empty.about);
    fs::write(p.layout.intent_git().join("ledger.md"), "# Ledger\n\n- The list is built.\n").unwrap();
    let full = gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    assert!(!warns(&full), "{:?}", full.about);
}
