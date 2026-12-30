//! The whole way of a person's words in a cloud session, in a scratch project and through the hooks alone: a typed wish makes an
//! intent, a design gate gets an article, and the person answers on it with its buttons. No line is put into the log by hand.

use crate::common::*;
use crate::press_from_thread::{at, comment, link, ARTIFACT, THREAD};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const SESSION: &str = "0b6f1c3e-eeee-bbbb-cccc-1234567890ab";
/// The page of questions beside the gate.
const QUESTIONS: &str = "33333333-4444-4555-8666-aaaaaaaaaaaa";
const WISH: &str = "Build me a small shop page.";
const NOTICE: &str = "<task-notification>\n<task-type>queued-remote-notifications</task-type>\n<status>pending</status>\n\
    <summary>2 unread notifications (invented: 2)</summary>\nInvented words.\n</task-notification>";
const DESIGN: &str = "# Design\n\n## Shop\n\n- N-1 | promise | The page shows ten goods.\n";
const ARTICLE: &str = "<title>A small shop</title><h1>Ten goods on one page</h1>\
    <div data-point=\"goods\"><p data-promise=\"N-1\">You see all of them at once.</p></div>\
    <div data-kit=\"gate\"></div><div data-kit=\"everything\"></div>";

struct Walk {
    fx: Fx,
}

impl Walk {
    fn call(&self, clock: &str, args: &[&str], stdin: &str) -> Out {
        let now = at(clock).to_string();
        // The session is tied by the person's words alone.
        let env = [("BF_TEST_NOW", now.as_str()), ("BF_TEST_UNTIED", "1"), ("BF_TEST_NO_CURRENT", "1"), ("BF_SESSION", SESSION)];
        self.fx.bf_env(&self.fx.root, args, stdin, &env)
    }

    fn must(&self, clock: &str, args: &[&str]) -> Out {
        let o = self.call(clock, args, "");
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o
    }

    /// What both hooks of a prompt say.
    fn prompt(&self, clock: &str, text: &str) -> String {
        let payload = json!({"session_id": SESSION, "cwd": self.fx.root, "hook_event_name": "UserPromptSubmit", "prompt": text,
            "transcript_path": self.fx.transcript_root().join("transcript.jsonl")});
        let hooks = [&["human-turn"][..], &["hook", "prompt"]];
        let said = hooks.map(|hook| {
            let o = self.call(clock, hook, &payload.to_string());
            assert_eq!(o.code, 0, "{}", o.all());
            o.stdout
        });
        said.join("\n")
    }

    /// The session reads the thread with this comment on the page of the gate. Each thread has an id of its own.
    fn reads(&self, clock: &str, thread: u32, comment: &Value) -> String {
        self.reads_on(ARTIFACT, clock, thread, comment)
    }

    fn reads_on(&self, page: &str, clock: &str, thread: u32, comment: &Value) -> String {
        let text = fs::read_to_string(fixture("page_threads/press-thread.json")).unwrap();
        let id = format!("44444444-5555-4666-8777-{thread:012}");
        let mut p: Value = serde_json::from_str(&text.replace(THREAD, &id)).unwrap();
        let mut answer: Value = serde_json::from_str(p["tool_response"].as_str().unwrap()).unwrap();
        answer["thread"]["comments"] = json!([comment]);
        p["tool_response"] = json!(answer.to_string());
        p["tool_input"]["slug"] = json!(page);
        p["session_id"] = json!(SESSION);
        p["cwd"] = json!(self.fx.root);
        let o = self.call(clock, &["hook", "post-tool"], &p.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    }

    fn project(&self) -> bf::store::Project {
        let mut p = bf::store::Project::discover_in(&self.fx.root, "default", "shop").unwrap();
        p.state_base = Some(self.fx.state_base.clone());
        p
    }

    fn turns(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.project().log_path()).unwrap();
        let mut lines: Vec<Value> = log.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        lines.retain(|l| l["kind"] == "human.turn");
        lines
    }

    /// Opens the gate on this design, builds the article with the shipped tool and links it. Gives what its buttons send.
    fn round(&self, opened: &str, linked: &str, design: &str) -> [String; 2] {
        let records = self.project().records_dir();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join("design.md"), design).unwrap();
        self.must(opened, &["gate", "open", "plan", "--kind", "design"]);
        let page = self.fx.root.join("article.html");
        fs::write(&page, ARTICLE).unwrap();
        let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
        let data = records.parent().unwrap().join("data/gate-plan.json");
        let mut run = Command::new("python3");
        run.arg("-I").arg(tool).args([&page, &data]).args(["--name", "plan", "--out"]).arg(self.fx.root.join("out"));
        let o = run.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&[o.stdout, o.stderr].concat()));
        self.must(linked, &["page", "set", "gate-plan", &link(ARTIFACT), "--built", "out/plan"]);
        let html = fs::read_to_string(self.fx.root.join("out/plan/index.html")).unwrap();
        let kit = html.split_once("id=\"kit-data\">").unwrap().1.split_once("</script>").unwrap().0;
        let kit: Value = serde_json::from_str(kit).unwrap();
        ["approve", "reject"].map(|what| kit["press"][what].as_str().unwrap().to_string())
    }

    fn gate(&self, clock: &str) -> Value {
        self.must(clock, &["gate", "show", "plan", "--json"]).json()
    }
}

#[test]
fn from_a_typed_wish_over_a_reject_to_an_approved_second_round() {
    let w = Walk { fx: Fx::new().light() };

    // The wish, and the intent on its words.
    w.prompt("01:00", WISH);
    w.must("02:00", &["intent", "new", "shop", "--quote", WISH]);

    // The first round: the person rejects it on the article, with a note.
    let [first_yes, no] = w.round("05:00", "06:00", DESIGN);
    let said = w.prompt("08:30", NOTICE);
    assert!(said.contains("each thread of a page"), "{said}");
    assert!(w.turns().is_empty(), "a notice is no word");
    let rejected = format!("{no}\nNote: twelve goods, please");
    let said = w.reads("08:40", 1, &comment(1, "08:24", &rejected));
    assert!(said.contains("--gate plan"), "{said}");
    let o = w.call("09:00", &["word", "--quote", &no, "--gate", "plan"], "");
    assert!(o.code == 2 && o.all().contains("pressed Reject"), "{}", o.all());
    assert_ne!(w.gate("09:10")["approved"], true);
    assert_eq!(w.turns().pop().unwrap()["text"], json!(rejected), "the note stays with the no");

    // The second round, with the change. Done on a page of questions and Approve wait in one notice, and the yes is read first.
    w.must("11:00", &["page", "set", "questions", &link(QUESTIONS)]);
    let [yes, _] = w.round("12:00", "13:00", &DESIGN.replace("ten goods", "twelve goods"));
    assert_ne!(yes, first_yes);
    let said = w.prompt("15:40", NOTICE);
    assert!(said.contains("all of them before you record a yes"), "{said}");
    w.reads("15:50", 3, &comment(3, "15:30", &yes));
    let done = comment(2, "15:24", "Questions answered. Picks:\n1: B, a week | typed: and a month for members\nAll answered.");
    let said = w.reads_on(QUESTIONS, "15:55", 2, &done);
    assert!(said.contains("in their own words") && said.contains("It approves no gate"), "{said}");
    let o = w.call("16:00", &["word", "--quote", "a month for members", "--gate", "plan"], "");
    assert_eq!(o.code, 2, "an answer approves nothing: {}", o.all());
    // The yes to the page of the round before is none to this one.
    w.reads("16:10", 4, &comment(4, "07:00", &first_yes));
    let o = w.call("16:20", &["word", "--quote", &first_yes, "--gate", "plan"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_ne!(w.gate("16:30")["approved"], true);
    w.must("17:00", &["word", "--quote", &yes, "--gate", "plan"]);
    assert_eq!(w.gate("17:10")["approved"], true);

    // Every press is one line that says where it came from, and read again it is nothing new.
    let turns = w.turns();
    assert_eq!(turns.len(), 4);
    assert!(turns.iter().all(|l| l["from_page_thread"]["comment"].is_string()));
    assert_eq!(w.reads("18:00", 3, &comment(3, "15:30", &yes)), "");
    assert_eq!(w.turns().len(), 4);
    w.must("19:00", &["log", "--verify"]);
}
