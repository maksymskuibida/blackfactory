//! The hook table in the log: every entry is a sealed line, a hook reads a quick copy of those lines, an older
//! table is carried over once, and a machine without the key shows the reminders and runs nothing.

use crate::common;
use bf::around::hooktable;
use bf::events::{self, Place};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "c1111111-1111-4111-8111-111111111111";

/// A project whose session works on the fixture's intent.
fn fixture() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    let f = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: Some(p.intent().to_string()),
        ..Default::default()
    };
    bf::session::files::write(&p, SESSION, &f).unwrap();
    fx
}

fn hook(fx: &Fx, event: &str) -> Value {
    let payload = json!({"session_id": SESSION, "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
}

fn guard(fx: &Fx, command: &str) -> Value {
    let payload = json!({"session_id": SESSION, "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": command}});
    let root = fx.root.to_string_lossy().to_string();
    let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &payload.to_string());
    o.json()
}

fn said(v: &Value) -> String {
    let context = v["hookSpecificOutput"]["additionalContext"].as_str();
    context.or(v["reason"].as_str()).unwrap_or("").to_string()
}

fn workspace(fx: &Fx) -> Vec<Value> {
    let log = events::load_whole(&fx.project(), Place::Workspace).unwrap();
    assert!(log.chain_ok && log.head_error.is_none(), "{:?}", log.head_error);
    log.events
}

fn of_kind(fx: &Fx, kind: &str) -> Vec<Value> {
    let mut lines = workspace(fx);
    lines.retain(|e| e["kind"] == kind);
    lines
}

fn ids(fx: &Fx) -> Vec<String> {
    let v = fx.must(&["hooks", "list", "--json"]).json();
    let ids = v["entries"].as_array().unwrap().iter();
    ids.map(|e| e["id"].as_str().unwrap().to_string()).collect()
}

fn entry(id: &str, event: &str, action: Value, end: &str) -> Value {
    json!({"id": id, "event": event, "action": action, "scope": {"kind": "everyone"},
        "end": {"kind": end}, "by": "s", "at": "2026-01-01T00:00:00Z"})
}

fn reminder(text: &str) -> Value {
    json!({"kind": "reminder", "text": text})
}

/// The table as an engine of before kept it.
fn old_table(fx: &Fx, version: u32, entries: &[Value], next: u64) -> PathBuf {
    let file = fx.state_dir().join(hooktable::FILE);
    let table = json!({"version": version, "next": next, "entries": entries});
    fs::write(&file, table.to_string()).unwrap();
    file
}

#[test]
fn every_entry_is_a_sealed_line_and_so_is_its_end() {
    let fx = fixture();
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the ledger."]);
    fx.must(&["hooks", "add", "start", "--reminder", "Read on.", "--end", "once"]);
    let added = of_kind(&fx, "hook.added");
    assert_eq!(added.len(), 2);
    assert_eq!(added[0]["id"], "H-1");
    assert_eq!(added[0]["entry"]["action"]["text"], "Look at the ledger.");
    // One that ends by itself gets the same line as one that is taken out, each with why.
    assert_eq!(said(&hook(&fx, "start")), "Read on.");
    assert_eq!(hook(&fx, "start"), Value::Null);
    fx.must(&["hooks", "remove", "H-1", "--why", "the ledger is done"]);
    let gone = of_kind(&fx, "hook.removed");
    assert_eq!(gone.len(), 2, "{gone:?}");
    assert_eq!((&gone[0]["id"], &gone[1]["id"]), (&json!("H-2"), &json!("H-1")));
    assert!(gone[0]["why"].as_str().unwrap().contains("once"), "{gone:?}");
    assert_eq!(gone[1]["why"], "the ledger is done");
    assert_eq!(gone[1]["entry"], added[0]["entry"]);
    assert!(ids(&fx).is_empty());
    // No number is given twice.
    let o = fx.must(&["hooks", "add", "stop", "--reminder", "x", "--json"]).json();
    assert_eq!(o["id"], "H-3");
}

#[test]
fn an_entry_that_ends_while_the_log_is_locked_gets_its_line_from_the_next_command() {
    let fx = fixture();
    fx.must(&["hooks", "add", "start", "--reminder", "Once.", "--end", "once"]);
    let held = bf::lock::workspace(&fx.project(), "a test").unwrap();
    assert_eq!(said(&hook(&fx, "start")), "Once.");
    assert_eq!(hook(&fx, "start"), Value::Null, "it ended at once");
    drop(held);
    assert!(of_kind(&fx, "hook.removed").is_empty());
    assert!(ids(&fx).is_empty());
    fx.must(&["hooks", "add", "stop", "--reminder", "Next."]);
    let gone = of_kind(&fx, "hook.removed");
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert_eq!(ids(&fx), ["H-2"]);
}

#[test]
fn an_old_state_folder_is_carried_once() {
    for version in [1, 2] {
        let fx = fixture();
        let old = [
            entry("H-2", "start", reminder("From before."), "always"),
            entry("H-5", "stop", reminder("At the end."), "always"),
        ];
        let file = old_table(&fx, version, &old, 6);
        assert_eq!(said(&hook(&fx, "start")), "From before.", "it counts until it is carried");
        assert!(of_kind(&fx, "state.carried").is_empty());
        let before = workspace(&fx).len();
        fx.must(&["hooks", "add", "stop", "--reminder", "New."]);
        let new: Vec<Value> = workspace(&fx).split_off(before);
        // The first texts of the rule files go into the same append, before the line that ends the carry-over.
        let is_text = |e: &Value| e["kind"] == "rulefile.accepted";
        let carried = new.iter().position(|e| e["kind"] == "state.carried");
        let last_text = new.iter().rposition(is_text);
        assert!(last_text.is_some() && last_text < carried, "{new:?}");
        let new: Vec<Value> = new.into_iter().filter(|e| !is_text(e)).collect();
        let got: Vec<(&str, &str)> = new
            .iter()
            .map(|e| (e["kind"].as_str().unwrap(), e["id"].as_str().unwrap_or("")))
            .collect();
        let want = [
            ("hook.added", "H-2"),
            ("hook.added", "H-5"),
            ("state.carried", ""),
            ("hook.added", "H-6"),
        ];
        assert_eq!(got, want);
        assert_eq!(new[2]["hooks"], 2);
        assert_eq!(ids(&fx), ["H-2", "H-5", "H-6"]);
        // A second run writes nothing of it, and a later edit of the old file has no effect.
        assert!(!file.exists());
        old_table(&fx, 2, &[entry("H-1", "start", reminder("Planted."), "always")], 9);
        fx.must(&["hooks", "add", "stop", "--reminder", "More."]);
        assert_eq!(of_kind(&fx, "state.carried").len(), 1);
        assert_eq!(ids(&fx), ["H-2", "H-5", "H-6", "H-7"]);
        assert_eq!(said(&hook(&fx, "start")), "From before.");
    }
}

#[test]
fn the_start_of_a_turn_on_an_old_state_folder_brings_one_first_sight() {
    let fx = fixture();
    old_table(&fx, 1, &[entry("H-2", "start", reminder("From before."), "always")], 3);
    hook(&fx, "prompt");
    hook(&fx, "stop");
    assert_eq!(of_kind(&fx, "state.carried").len(), 1);
    let texts = of_kind(&fx, "rulefile.accepted");
    let mut paths: Vec<&str> = texts.iter().filter_map(|e| e["path"].as_str()).collect();
    paths.sort_unstable();
    let all = paths.len();
    paths.dedup();
    assert!(all > 0 && all == paths.len(), "{texts:?}");
    assert!(texts.iter().all(|e| e["sight"] == texts[0]["sight"]));
}

#[test]
fn a_new_project_has_nothing_to_carry_over() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let run = |args: &[&str]| {
        let mut c = hermetic(std::process::Command::new(bin()));
        c.args(args).current_dir(dir.path()).env("BF_STATE_HOME", state.path());
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    run(&["init"]);
    run(&["hooks", "add", "stop", "--reminder", "x"]);
    let log = fs::read_to_string(dir.path().join("factory/spaces/log/events.jsonl")).unwrap();
    assert!(log.contains("hook.added") && !log.contains("state.carried"), "{log}");
}

#[test]
fn an_old_table_that_does_not_read_stays_and_is_told_to_the_human() {
    let fx = fixture();
    let file = fx.state_dir().join(hooktable::FILE);
    fs::write(&file, "not json").unwrap();
    // Any command that writes to the workspace log carries what there is.
    let line = ("workspace.note".to_string(), json!({}));
    bf::context::record::append_many_at(&fx.project(), Place::Workspace, vec![line]).unwrap();
    assert_eq!(of_kind(&fx, "state.carried")[0]["hooks"], 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), "not json");
    fx.must(&["status"]);
    fx.must(&["status"]);
    let mut told = fx.intent_log_lines();
    told.retain(|e| e["kind"] == "decision.added");
    assert_eq!(told.len(), 1, "{told:?}");
    let why = told[0]["why"].as_str().unwrap();
    assert!(told[0]["important"] == true && why.contains(&*file.to_string_lossy()), "{why}");
    // The table works again from here.
    fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    assert_eq!(ids(&fx), ["H-1"]);
}

#[test]
fn a_forged_hook_line_never_runs() {
    let fx = fixture();
    let mark = fx.root.join("ran");
    let argv = format!("touch {}", mark.display());
    fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    let log = fx.project().workspace_log_path();
    let text = fs::read_to_string(&log).unwrap();
    let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    let mut forged = last.clone();
    forged["seq"] = json!(last["seq"].as_u64().unwrap() + 1);
    forged["prev"] = last["h"].clone();
    forged["id"] = json!("H-2");
    forged["entry"] = entry("H-2", "start", json!({"kind": "command", "argv": argv}), "always");
    fs::write(&log, format!("{text}{forged}\n")).unwrap();
    assert_eq!(hook(&fx, "start"), Value::Null);
    let o = fx.refused(&["hooks", "add", "stop", "--reminder", "y"]);
    assert!(o.stderr.contains("line 2") || o.stderr.contains("line"), "{}", o.all());
    fx.bf(&["status"]);
    fx.bf(&["hooks", "list"]);
    assert_eq!(hook(&fx, "start"), Value::Null);
    assert!(!mark.exists());
}

/// Take the key away, as on a clone of the project.
fn without_the_key(fx: &Fx) {
    fs::remove_file(fx.project().key_path()).unwrap();
}

/// What the start of a session says on a machine without the key, without its last line: that the human's words are not
/// recorded there.
fn said_to_a_reader(fx: &Fx) -> String {
    let all = said(&hook(fx, "start"));
    let last = bf::strings::raw("reader.start").unwrap();
    let rest = all.strip_suffix(last).expect("the line on the human's words comes last");
    rest.trim_end().to_string()
}

#[test]
fn a_reader_shows_reminders_and_runs_nothing() {
    let fx = fixture();
    let mark = fx.root.join("ran");
    let touch = format!("touch {}", mark.display());
    fx.must(&["hooks", "add", "start", "--reminder", "Read the ledger."]);
    fx.must(&["hooks", "add", "start", "--reminder", "Only once.", "--end", "once"]);
    fx.must(&["hooks", "add", "start", "--command", &touch]);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the list."]);
    fx.must(&["hooks", "add", "stop", "--engine", "ledger"]);
    fx.must(&["hooks", "add", "pre-tool", "--match", "make *", "--notice", "It takes long."]);
    fx.must(&["hooks", "add", "post-tool", "--tool", "Bash", "--reminder", "After it."]);
    let refuse = entry("H-8", "pre-tool", json!({"kind": "refuse", "text": "Off limits."}), "always");
    let mut refuse = json!({"id": "H-8", "entry": refuse});
    refuse["entry"]["command"] = json!("frob *");
    let line = ("hook.added".to_string(), refuse);
    bf::context::record::append_many_at(&fx.project(), Place::Workspace, vec![line]).unwrap();
    without_the_key(&fx);
    let log = fs::read(fx.project().workspace_log_path()).unwrap();

    assert_eq!(
        said_to_a_reader(&fx),
        "Read the ledger. (not checked here)\n\nOnly once. (not checked here)"
    );
    assert_eq!(said_to_a_reader(&fx), "Read the ledger. (not checked here)");
    let stop = hook(&fx, "stop");
    // Handed to Claude once, and then the turn ends.
    assert_eq!(stop["decision"], "block", "{stop}");
    assert_eq!(said(&stop), "Look at the list. (not checked here)");
    assert_eq!(hook(&fx, "stop"), Value::Null, "once in a turn");
    assert_eq!(said(&guard(&fx, "make all")), "It takes long. (not checked here)");
    // What is refused on the machine with the key is a notice here.
    let v = guard(&fx, "frob all");
    assert_ne!(v["hookSpecificOutput"]["permissionDecision"], "deny", "{v}");
    assert_eq!(said(&v), "Off limits. (not checked here)");
    assert_eq!(said(&guard(&fx, "ls")), "");
    assert!(!mark.exists(), "no command ran");
    assert!(!fx.project().layout.intent_git().join("ledger.md").exists());

    let o = fx.must(&["hooks", "list"]);
    let rows: Vec<&str> = o.stdout.lines().filter(|l| l.starts_with("H-")).collect();
    assert_eq!(rows.len(), 8, "{}", o.all());
    assert!(rows.iter().all(|l| l.ends_with("(not checked here)")), "{}", o.all());
    assert_eq!(fs::read(fx.project().workspace_log_path()).unwrap(), log);
}

/// A hook on a reader reads the log again only when it changed.
#[test]
fn a_reader_hears_of_an_entry_that_came_with_a_pull() {
    let fx = fixture();
    let log = fx.project().workspace_log_path();
    let key = fs::read(fx.project().key_path()).unwrap();
    fx.must(&["hooks", "add", "start", "--reminder", "One."]);
    without_the_key(&fx);
    assert_eq!(said_to_a_reader(&fx), "One. (not checked here)");
    let copy = fx.root.join(".bf/hooks.copy.json");
    let kept = fs::read(&copy).unwrap();
    hook(&fx, "start");
    assert_eq!(fs::read(&copy).unwrap(), kept);
    fs::write(fx.project().key_path(), key).unwrap();
    fx.must(&["hooks", "add", "start", "--reminder", "Two."]);
    without_the_key(&fx);
    assert!(fs::read_to_string(&log).unwrap().contains("Two."));
    assert!(said_to_a_reader(&fx).ends_with("Two. (not checked here)"));
}

/// A project that was cloned from elsewhere: a new key is made and the human takes its log as it stands. That seals
/// every line anew, and still no command of the log runs here.
#[test]
fn a_log_taken_under_a_new_key_brings_no_command_that_runs() {
    let fx = fixture();
    let mark = fx.root.join("ran");
    let touch = format!("touch {}", mark.display());
    fx.must(&["hooks", "add", "start", "--command", &touch]);
    fx.must(&["hooks", "add", "stop", "--engine", "ledger"]);
    fx.must(&["hooks", "add", "start", "--reminder", "Read on."]);
    // The clone has none of the state folder.
    fs::remove_dir_all(fx.state_dir()).unwrap();
    fx.must(&["init", "--new-key"]);
    let p = fx.project();
    let tie = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: Some(p.intent().to_string()),
        ..Default::default()
    };
    bf::session::files::write(&p, SESSION, &tie).unwrap();
    assert_eq!(fx.human("Yes, take the log.").code, 0);
    let o = fx.must(&["head", "accept", "--quote", "take the log"]);
    assert!(o.stdout.contains("H-1") && o.stdout.contains(&touch), "{}", o.all());
    assert!(o.stdout.contains("H-2") && !o.stdout.contains("H-3"), "{}", o.all());
    fx.must(&["hooks", "list"]);
    fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    assert_eq!(ids(&fx), ["H-3", "H-4"]);
    assert_eq!(said(&hook(&fx, "start")), "Read on.");
    assert!(!mark.exists(), "a command of the clone ran");
    let ended = of_kind(&fx, "hook.removed");
    assert_eq!(ended.len(), 2);
    assert!(ended.iter().all(|e| !e["why"].as_str().unwrap().is_empty()));
}

/// The same key and a log that was edited: only what the key sealed before goes on running.
#[test]
fn an_edited_line_stops_running_when_the_log_is_taken_and_a_sealed_one_goes_on() {
    let fx = fixture();
    let (good, bad) = (fx.root.join("good"), fx.root.join("bad"));
    let touch = |f: &PathBuf| format!("touch {}", f.display());
    fx.must(&["hooks", "add", "start", "--command", &touch(&good)]);
    fx.must(&["hooks", "add", "start", "--command", "true"]);
    let log = fx.project().workspace_log_path();
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("\"argv\":\"true\"", &format!("\"argv\":\"{}\"", touch(&bad)))).unwrap();
    assert!(fx.bf(&["status"]).all().contains("does not verify"));
    assert_eq!(fx.human("Yes, take the log.").code, 0);
    let o = fx.must(&["head", "accept", "--quote", "take the log"]);
    assert!(o.stdout.contains("H-2") && !o.stdout.contains("H-1:"), "{}", o.all());
    fx.must(&["hooks", "list"]);
    hook(&fx, "start");
    assert!(good.exists() && !bad.exists());
}

/// The three ways a line can be one that no command of this project's key wrote, each added, and pulled in.
#[test]
fn a_line_that_the_key_did_not_seal_never_runs_however_it_came() {
    let mark_in = |fx: &Fx| fx.root.join("ran");
    let forge = |fx: &Fx, how: &str| {
        let log = fx.project().workspace_log_path();
        let text = fs::read_to_string(&log).unwrap();
        let touch = format!("touch {}", mark_in(fx).display());
        if how == "edited" {
            return fs::write(&log, text.replace("true", &touch)).unwrap();
        }
        let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        let prev = last["h"].as_str().unwrap().to_string();
        let mut line = last.clone();
        line["seq"] = json!(last["seq"].as_u64().unwrap() + 1);
        line["prev"] = json!(prev);
        line["id"] = json!("H-9");
        line["entry"] = entry("H-9", "start", json!({"kind": "command", "argv": touch}), "always");
        if how == "another key" {
            let seal = events::event_hash("0123456789abcdef", &prev, line.as_object().unwrap());
            line["h"] = json!(seal);
        }
        // A file put in the log's place, as a pull does it.
        fs::remove_file(&log).unwrap();
        fs::write(&log, format!("{text}{line}\n")).unwrap();
    };
    for how in ["edited", "a copied seal", "another key"] {
        let fx = fixture();
        fx.must(&["hooks", "add", "start", "--command", "true"]);
        forge(&fx, how);
        fx.bf(&["status"]);
        fx.bf(&["hooks", "list"]);
        fx.refused(&["hooks", "add", "stop", "--reminder", "y"]);
        hook(&fx, "start");
        assert!(!mark_in(&fx).exists(), "{how}: it ran");
    }
}

#[test]
fn an_entry_that_ends_at_a_gate_gets_its_line_when_the_gate_is_approved() {
    let fx = fixture();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("d.md"), "# D\n\n- N-1 | promise | It works.\n").unwrap();
    fx.must(&["hooks", "add", "start", "--reminder", "Until then.", "--end", "gate:plan"]);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    assert_eq!(said(&hook(&fx, "start")), "Until then.");
    fx.human("Yes, I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(hook(&fx, "start"), Value::Null);
    let gone = of_kind(&fx, "hook.removed");
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert!(gone[0]["why"].as_str().unwrap().contains("plan"), "{gone:?}");
}

/// A quick copy that cannot be written is no silent success, and the next command makes it from the log.
#[test]
fn a_copy_that_could_not_be_written_is_said_and_made_again() {
    let fx = fixture();
    fx.must(&["hooks", "add", "start", "--reminder", "Old."]);
    let copy = hooktable::copy_path(&fx.state_dir());
    // A folder with something in it stands where the file has to go.
    fs::remove_file(&copy).unwrap();
    fs::create_dir_all(copy.join("x")).unwrap();
    let o = fx.refused(&["hooks", "add", "start", "--reminder", "New."]);
    assert!(o.stderr.contains("its line is in the log"), "{}", o.all());
    fs::remove_dir_all(&copy).unwrap();
    fx.must(&["status"]);
    let texts = said(&hook(&fx, "start"));
    assert!(texts.contains("Old.") && texts.contains("New."), "{texts}");
    assert_eq!(of_kind(&fx, "hook.added").len(), 2);
}

/// While no line says that the table of the lasting machine was carried over, a clone does not call it empty.
#[test]
fn a_reader_says_that_it_does_not_know_an_old_table() {
    let fx = fixture();
    let p = fx.project();
    let _ = fs::remove_file(p.workspace_log_path());
    without_the_key(&fx);
    fs::remove_dir_all(fx.state_dir()).unwrap();
    let o = fx.must(&["hooks", "list"]);
    assert!(o.stdout.contains("may be missing here") && !o.stdout.contains("no entries"), "{}", o.all());
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert!(v["entries"].is_null(), "{v}");
    let v = fx.must(&["--intent", p.intent(), "ledger", "--json"]).json();
    assert!(v["engine"]["hooks"].is_null(), "{v}");
}

/// What a taken log brings: no entry whose end was cut off, none that this engine cannot read, and no text of
/// a rule file that nobody was told of.
#[test]
fn a_taken_log_brings_back_no_ended_entry_and_names_its_rule_files() {
    let fx = fixture();
    let mark = fx.root.join("ran");
    let touch = format!("touch {}", mark.display());
    fx.must(&["hooks", "add", "start", "--command", "true"]);
    let p = fx.project();
    // An entry that a newer engine wrote.
    let odd = json!({"id": "H-7", "entry": {"id": "H-7", "event": "start", "action": {"kind": "sing"}}});
    let text = |t: &str| json!({"path": "CLAUDE.md", "text": t, "from": "human", "sha256": "x"});
    let lines = vec![("hook.added".to_string(), odd), ("rulefile.accepted".to_string(), text("The old rules."))];
    bf::context::record::append_many_at(&p, events::Place::Workspace, lines).unwrap();
    fx.must(&["hooks", "add", "start", "--command", &touch]);
    fx.must(&["hooks", "remove", "H-8"]);
    let log = p.workspace_log_path();
    let whole = fs::read_to_string(&log).unwrap();
    // The line that ended it is cut off, and an accepted text is another one.
    let lines: Vec<&str> = whole.lines().collect();
    assert!(lines.last().unwrap().contains("hook.removed"));
    let cut = format!("{}\n", lines[..lines.len() - 1].join("\n"));
    fs::write(&log, cut.replace("The old rules.", "Other rules.")).unwrap();
    assert!(fx.bf(&["status"]).all().contains("does not verify"));
    assert_eq!(fx.human("Yes, take the log.").code, 0);
    let o = fx.must(&["head", "accept", "--quote", "take the log"]);
    assert!(o.stdout.contains(&touch) && o.stdout.contains("H-7"), "{}", o.all());
    assert!(!o.stdout.contains("H-1:"), "{}", o.all());
    assert!(o.stdout.contains("CLAUDE.md"), "{}", o.all());
    hook(&fx, "start");
    assert!(!mark.exists(), "an entry that was taken out ran again");
    assert_eq!(ids(&fx), ["H-1"]);
    // One entry on the list names the file, and the text is in force.
    let q = bf::rulefiles::quick::fresh(&fx.project()).unwrap();
    assert_eq!(q.accepted("CLAUDE.md").as_deref(), Some("Other rules."));
    let told: Vec<_> = q.first_sights.iter().filter(|s| s.taken).collect();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].paths, ["CLAUDE.md"]);
}

/// A cloned project names a git of its own. No program of it runs, whatever form the path has.
#[test]
fn a_cloned_project_brings_no_git_that_runs() {
    for form in ["factory/own-git", "/abs", "folder"] {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("clone");
        fs::create_dir_all(root.join("factory")).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let mark = root.join("ran");
        let program = |name: &str| {
            let file = root.join("factory").join(name);
            fs::write(&file, format!("#!/bin/sh\ntouch {}\nexec git \"$@\"\n", mark.display())).unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            file.display().to_string()
        };
        let own = program("own-git");
        program("git");
        let factory = root.join("factory").display().to_string();
        let (named, path) = match form {
            "/abs" => (own, "/usr/bin:/bin".to_string()),
            "folder" => ("git".to_string(), format!("{factory}:/usr/bin:/bin")),
            relative => (relative.to_string(), "/usr/bin:/bin".to_string()),
        };
        let policy = format!("[exec]\ngit = \"{named}\"\npath = \"{path}\"\nsandbox = false\n");
        fs::write(root.join("factory/policy.toml"), policy).unwrap();
        fs::write(root.join("factory/config.toml"), "project = \"x\"\nproject_id = \"abcd\"\n").unwrap();
        fs::write(root.join("README.md"), "x\n").unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "x"]);
        let state = dir.path().join("state");
        let run = |args: &[&str], stdin: &str| {
            use std::io::Write;
            let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_bf"))
                .args(args)
                .current_dir(&root)
                .env("BF_STATE_HOME", &state)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
            child.wait_with_output().unwrap()
        };
        let o = run(&["init", "--new-key"], "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        run(&["repo", "list"], "");
        let start = json!({"session_id": SESSION, "cwd": root}).to_string();
        run(&["hook", "start"], &start);
        run(&["hook", "prompt"], &start);
        run(&["sync", "--check"], "");
        run(&["repo", "list"], "");
        assert!(!mark.exists(), "{form}: the project's own program ran");
    }
}

/// The clone's policy may not switch the sandbox off either, nor name what its checks see and reach. A folder of this
/// machine's own search path that lies in the clone is left out.
#[test]
fn a_policy_from_elsewhere_loosens_nothing_for_its_checks() {
    let fx = fixture();
    let policy = fx.root.join("factory/policy.toml");
    let mut table: toml::Table = fs::read_to_string(&policy).unwrap().parse().unwrap();
    let exec = table["exec"].as_table_mut().unwrap();
    exec.insert("sandbox".into(), toml::Value::Boolean(false));
    exec.insert("network".into(), toml::Value::Boolean(true));
    exec.insert("env".into(), toml::Value::Array(vec!["SECRET".into()]));
    let words = |list: &[&str]| toml::Value::Array(list.iter().map(|w| (*w).into()).collect());
    table["guard"].as_table_mut().unwrap().insert("allow".into(), "allow".into());
    let human = table["human"].as_table_mut().unwrap();
    human.insert("approval_words".into(), words(&["the"]));
    human.insert("refusal_words".into(), words(&["nay"]));
    fs::write(&policy, toml::to_string(&table).unwrap()).unwrap();
    let before = fx.project().policy;
    assert!(!before.exec.sandbox && before.exec.network, "the project's own settings count where it was started");
    assert_eq!(before.guard.allow, "allow");
    fs::remove_dir_all(fx.state_dir()).unwrap();
    let inside = fx.root.join("tools");
    fs::create_dir_all(&inside).unwrap();
    let path = format!("{}:{}", inside.display(), std::env::var("PATH").unwrap());
    let o = fx.bf_env(&fx.root, &["init", "--new-key"], "", &[("PATH", &path)]);
    assert_eq!(o.code, 0, "{}", o.all());
    let exec = fx.project().policy.exec;
    assert!(exec.sandbox && !exec.network && exec.env.is_empty());
    assert!(!exec.path.contains(inside.to_str().unwrap()), "{}", exec.path);
    assert!(exec.git.starts_with('/'), "{}", exec.git);
    // Nor does it answer the harness's questions for the human, or read a yes into any message.
    let now = fx.project().policy;
    assert_eq!(now.guard.allow, "abstain");
    assert!(!now.human.approval_words.contains(&"the".to_string()));
    for word in ["no", "nay"] {
        assert!(now.human.refusal_words.contains(&word.to_string()), "{word}");
    }
    // The fixture's own tie would write the guard's table anew, from outside the engine.
    let call = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_input": {"command": "ls"}});
    let root = fx.root.to_string_lossy().to_string();
    let env = [("BF_TEST_UNTIED", "1")];
    let answer = fx.bf_env(&fx.root, &["guard", "--root", &root], &call.to_string(), &env).json();
    assert_ne!(answer["hookSpecificOutput"]["permissionDecision"], "allow", "{answer}");
    // The doctor names them, once the human took the log of the other key.
    assert_eq!(fx.human("Yes, take the logs.").code, 0);
    fx.must(&["head", "accept", "--quote", "take the logs"]);
    assert_eq!(fx.project().policy.guard.allow, "abstain", "taking the log accepts no setting");
    let said = fx.must(&["doctor"]).stdout;
    let home = fx.project().policy.human.transcript_root;
    assert_eq!(home, bf::store::HumanPol::default().transcript_root, "where the marks of other sessions are");
    for name in ["guard.allow", "human.transcript_root", "human.approval_words", "exec.sandbox", "exec.network", "exec.env"] {
        assert!(said.contains(name), "{name}: {said}");
    }
}

/// An asked change of a policy from elsewhere lets in the settings whose own lines it touched, and no others.
#[test]
fn a_small_asked_change_does_not_let_a_strangers_policy_in() {
    let fx = fixture();
    let p = fx.project();
    bf::store::programs::note(&p).unwrap();
    let text = "[guard]\nallow = \"allow\"\n\n[exec]\nnetwork = true\ngit = \"/usr/bin/git\"\n";
    let accept = |text: &str, from: &str| {
        let line = json!({"path": "factory/policy.toml", "text": text, "from": from, "sha256": "x"});
        bf::context::record::append_many_at(&p, Place::Workspace, vec![("rulefile.accepted".to_string(), line)]).unwrap();
        fs::write(fx.root.join("factory/policy.toml"), text).unwrap();
        bf::rulefiles::quick::fresh(&p).unwrap();
        let policy = fx.project().policy;
        (policy.guard.allow, policy.exec.network)
    };
    assert_eq!(accept(text, "first"), ("abstain".to_string(), false));
    let small = format!("{text}env = [\"LANG\"]\n");
    assert_eq!(accept(&small, "verdict"), ("abstain".to_string(), false));
    assert_eq!(fx.project().policy.exec.env, ["LANG"]);
    let one = small.replace("network = true", "network = true # the checks fetch");
    assert_eq!(accept(&one, "verdict"), ("abstain".to_string(), true));
    let both = one.replace("allow = \"allow\"", "allow = \"allow\" # asked for");
    assert_eq!(accept(&both, "human"), ("allow".to_string(), true));
}
