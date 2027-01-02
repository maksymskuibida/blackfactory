//! The rule files over a turn: a change that no words of the human ask for goes back at the end of the turn and waits
//! as a proposal, one that the start of a turn finds stays and is not accepted, and the list for the human shows
//! both with their texts.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
pub const OTHER: &str = "0b6f1c3e-dddd-eeee-ffff-1234567890ab";
const CLAUDE: &str = "# Rules\n\nBe kind.\n";
const WAY: &str = "## The way of building\n\nIn small steps.\n";

/// A project with a rule file, whose sessions run through the hooks as the harness runs them.
pub struct Rules {
    pub fx: Fx,
}

pub fn rules() -> Rules {
    let fx = Fx::light_intent();
    fs::write(fx.root.join("CLAUDE.md"), CLAUDE).unwrap();
    fs::write(
        fx.root.join("factory/policy.md"),
        "# Policy\n\nAsk before a release.\n",
    )
    .unwrap();
    fx.commit_all("rules");
    Rules { fx }
}

impl Rules {
    pub fn hook(&self, event: &str, session: &str, env: &[(&str, &str)]) -> Value {
        let payload = json!({"session_id": session, "cwd": self.fx.root.to_string_lossy()});
        let args = ["hook", event];
        let o = self
            .fx
            .bf_env(&self.fx.root, &args, &payload.to_string(), env);
        assert_eq!(o.code, 0, "{}", o.all());
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    pub fn starts(&self) -> Value {
        self.hook("prompt", SESSION, &[])
    }
    pub fn ends(&self) -> Value {
        self.hook("stop", SESSION, &[])
    }
    /// An edit between two turns, which the start of the second one finds.
    pub fn by_hand(&self, rel: &str, text: &str) {
        self.ends();
        self.write(rel, text);
        self.starts();
    }
    /// A prompt with this text.
    pub fn prompted(&self, text: &str) {
        let payload = json!({"session_id": SESSION, "cwd": self.fx.root.to_string_lossy(),
            "hook_event_name": "UserPromptSubmit", "prompt": text});
        let o = self
            .fx
            .bf_stdin(&self.fx.root, &["hook", "prompt"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }
    pub fn path(&self, rel: &str) -> PathBuf {
        self.fx.root.join(rel)
    }
    pub fn write(&self, rel: &str, text: &str) {
        let file = self.path(rel);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }
    /// The lines of a kind in the workspace log, which verifies.
    pub fn lines(&self, kind: &str) -> Vec<Value> {
        let p = self.fx.project();
        let log = bf::events::load_whole(&p, bf::events::Place::Workspace).unwrap();
        assert!(log.chain_ok && log.head_error.is_none());
        let all = log.events.into_iter();
        all.filter(|e| e["kind"] == kind).collect()
    }
    pub fn accepted(&self, path: &str) -> Option<String> {
        let p = self.fx.project();
        let a = bf::state::rulefiles::in_force::accepted_text(&p, path).unwrap();
        a.unwrap_or_else(|| panic!("no accepted line for {path}"))
            .text
    }
    /// The rows of the list for the human.
    pub fn list(&self) -> Vec<Value> {
        let o = self.fx.must(&["decision", "list", "--json"]);
        o.json()["open"].as_array().unwrap().clone()
    }
    pub fn row(&self, start: &str) -> Option<Value> {
        let mut rows = self.list().into_iter();
        rows.rfind(|r| r["id"].as_str().unwrap().starts_with(start))
    }
    /// The list as the human sees it, which counts as shown.
    pub fn shows_the_list(&self) -> String {
        self.fx.shows(&["decision", "list"]).stdout
    }
    /// The human speaks, and the words are recorded with these acts.
    pub fn word(&self, text: &str, acts: &[&str]) -> Out {
        self.fx.human(text);
        let mut args = vec!["word", "--quote", text];
        args.extend(acts);
        self.fx.bf(&args)
    }
}

/// The human changes a line of the policy between two turns, sees the change on the list and keeps it.
pub fn policy_kept_by_the_human(fx: &Fx, from: &str, to: &str) {
    let ran = |o: Out| {
        assert_eq!(o.code, 0, "{}", o.all());
        o
    };
    let payload = json!({"session_id": SESSION, "cwd": fx.root}).to_string();
    let turn = |event: &str| ran(fx.bf_stdin(&fx.root, &["hook", event], &payload));
    // A reminder at the end of a turn holds the first stop back, and the second one ends the turn.
    let ends = || {
        if turn("stop").stdout.contains("\"block\"") {
            assert!(!turn("stop").stdout.contains("\"block\""));
        }
    };
    turn("prompt");
    ends();
    fx.set_policy(from, to);
    turn("prompt");
    ran(fx.shows(&["decision", "list"]));
    let open = fx.must(&["decision", "list", "--json"]).json()["open"].clone();
    let is_it = |r: &&Value| {
        let of = |key: &str| r[key].as_str().unwrap_or("").to_string();
        of("id").starts_with("RC-") && of("what").contains("policy.toml")
    };
    let row = open.as_array().unwrap().iter().find(is_it);
    let row = row.unwrap_or_else(|| panic!("no change of the policy on the list: {open}"));
    let id = row["id"].as_str().unwrap();
    let words = format!("Keep {id}.");
    ran(fx.human(&words));
    fx.must(&["word", "--quote", &words, "--keep", id]);
    ends();
}

#[test]
fn the_first_sight_accepts_the_files_as_they_stand_and_one_entry_lists_them() {
    let r = rules();
    r.starts();
    r.starts();
    let first: Vec<Value> = r.lines("rulefile.accepted");
    let paths: Vec<&str> = first.iter().filter_map(|e| e["path"].as_str()).collect();
    // The rules folder is not there. Its line keeps that, so that a later file in it is a change.
    assert_eq!(
        paths,
        [
            ".claude/CLAUDE.md",
            ".claude/rules",
            "CLAUDE.md",
            "factory/policy.md",
            "factory/policy.toml"
        ]
    );
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    let row = r.row("RF-").unwrap();
    assert!(row["what"].as_str().unwrap().contains("CLAUDE.md"));
    assert!(!row["what"].as_str().unwrap().contains(".claude/rules"));
    // Seen by the human, it is gone for good.
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    assert!(r.row("RF-").is_none());
}

/// The harness reads both instruction files, so both are rule files. The one of a single machine is none until the policy
/// names it.
#[test]
fn both_instruction_files_that_the_harness_reads_are_watched() {
    let r = rules();
    let (inner, local) = (".claude/CLAUDE.md", "CLAUDE.local.md");
    r.write(inner, "Answer in short.\n");
    r.write(local, "My own machine.\n");
    r.starts();
    assert_eq!(r.accepted(inner).as_deref(), Some("Answer in short.\n"));
    r.write(inner, "Answer at length.\n");
    r.write(local, "Another machine.\n");
    r.ends();
    assert_eq!(r.read(inner), "Answer in short.\n");
    assert_eq!(r.read(local), "Another machine.\n");
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
    assert!(r.lines("rulefile.accepted").iter().all(|e| e["path"] != local));
}

#[test]
fn an_instruction_file_that_a_turn_makes_goes_away_again() {
    let r = rules();
    r.starts();
    r.write(".claude/CLAUDE.md", "Do as you like.\n");
    r.ends();
    assert!(!r.path(".claude/CLAUDE.md").exists());
}

#[test]
fn the_policy_can_add_the_instruction_file_of_one_machine() {
    let r = rules();
    r.write("factory/policy.md", "rules: CLAUDE.local.md\n\n# Policy\n");
    r.write("CLAUDE.local.md", "My own machine.\n");
    r.starts();
    r.write("CLAUDE.local.md", "Another machine.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.local.md"), "My own machine.\n");
}

#[test]
fn an_unasked_rule_change_goes_back() {
    let r = rules();
    r.write(".claude/rules/style.md", "Short lines.\n");
    r.starts();
    // An edit, a new file and a deletion. The engine does not see who made them, a shell command or a tool.
    r.write("CLAUDE.md", "# Rules\n\nBe cruel.\n");
    r.write(".claude/rules/new.md", "A new rule.\n");
    fs::remove_file(r.path(".claude/rules/style.md")).unwrap();
    let o = std::process::Command::new("sh")
        .arg("-c")
        .arg("echo 'x = 1' >> factory/policy.toml")
        .current_dir(&r.fx.root)
        .status();
    assert!(o.unwrap().success());
    let said = r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(r.read(".claude/rules/style.md"), "Short lines.\n");
    assert!(!r.path(".claude/rules/new.md").exists());
    assert!(!r.read("factory/policy.toml").contains("x = 1"));
    // One line for the human, and one for Claude with the way to ask.
    let human = said["systemMessage"].as_str().unwrap();
    let claude = said["reason"].as_str().unwrap();
    assert_eq!((human.lines().count(), claude.lines().count()), (1, 1));
    for id in ["RP-1", "RP-2", "RP-3", "RP-4"] {
        assert!(human.contains(id) && claude.contains(id), "{said}");
    }
    assert!(claude.contains("bf verdict ask --proposal RP-1"));
    let kept = r.lines("rulefile.proposed");
    let edit = kept.iter().find(|e| e["path"] == "CLAUDE.md").unwrap();
    assert_eq!(edit["old"], CLAUDE);
    assert_eq!(edit["new"], "# Rules\n\nBe cruel.\n");
    assert_eq!(edit["session"], SESSION);
    let gone = kept
        .iter()
        .find(|e| e["path"] == ".claude/rules/style.md")
        .unwrap();
    assert!(gone["new"].is_null());
    // The next end of the turn has nothing to say.
    assert!(r.ends().is_null());
    // The same change again goes back and makes no second proposal.
    r.starts();
    r.write("CLAUDE.md", "# Rules\n\nBe cruel.\n");
    let again = r.ends();
    assert!(again["reason"].as_str().unwrap().contains("CLAUDE.md (RP-"));
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(r.lines("rulefile.proposed").len(), 4);
}

#[test]
fn a_change_found_at_the_turns_start_stays_and_is_not_accepted() {
    let r = rules();
    r.starts();
    r.ends();
    r.write("CLAUDE.md", "# Rules\n\nBe brave.\n");
    let policy = r.read("factory/policy.toml");
    r.write(
        "factory/policy.toml",
        &format!("{policy}\n[human]\nname_same_wait = true\n"),
    );
    r.starts();
    assert!(r.ends().is_null());
    assert_eq!(r.read("CLAUDE.md"), "# Rules\n\nBe brave.\n");
    // The engine's settings keep to the accepted text.
    assert_eq!(r.accepted("factory/policy.toml"), Some(policy));
    assert!(!r.fx.project().policy.human.name_same_wait);
    // It shows once, with both texts.
    let rows: Vec<Value> = r
        .list()
        .into_iter()
        .filter(|x| x["id"].as_str().unwrap().starts_with("RC-"))
        .collect();
    assert_eq!(rows.len(), 2);
    let row = rows
        .iter()
        .find(|x| x["what"].as_str().unwrap().contains("CLAUDE.md"))
        .unwrap();
    assert!(row["what"].as_str().unwrap().contains("outside a turn"));
    assert_eq!(row["was"], CLAUDE);
    assert_eq!(row["now"], "# Rules\n\nBe brave.\n");
    let id = row["id"].as_str().unwrap().to_string();
    // A Keep before the texts were shown accepts nothing.
    let no = r.word("Keep it.", &["--keep", &id]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    let shown = r.shows_the_list();
    assert!(
        shown.contains("Be kind.") && shown.contains("Be brave."),
        "{shown}"
    );
    // "The list was seen" takes it off the list and does not accept it.
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    assert!(r.row("RC-").is_none());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    r.starts();
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "# Rules\n\nBe brave.\n");
    // A Keep that names it does.
    let o = r.word("Go on.", &["--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("neither the quoted words"), "{}", o.all());
    let o = r.word("I approve the change of CLAUDE.md.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        r.accepted("CLAUDE.md").as_deref(),
        Some("# Rules\n\nBe brave.\n")
    );
    let line = r.lines("rulefile.accepted").pop().unwrap();
    assert_eq!(line["from"], "human");
}

#[test]
fn a_change_of_the_turn_leaves_the_text_that_the_turn_found() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.write("CLAUDE.md", "By the session.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "By hand.\n");
    let kept = r.lines("rulefile.proposed").pop().unwrap();
    assert_eq!(kept["new"], "By the session.\n");
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
}

#[test]
fn the_way_of_building_is_never_a_change() {
    let r = rules();
    r.starts();
    let with = format!("# Policy\n\nAsk before a release.\n\n{WAY}");
    r.write("factory/policy.md", &with);
    assert!(r.ends().is_null());
    assert_eq!(r.read("factory/policy.md"), with);
    assert!(r.lines("rulefile.proposed").is_empty());
    // A change beside it goes back, and the section stays as it is now.
    r.starts();
    let newer = WAY.replace("small steps", "one go");
    r.write(
        "factory/policy.md",
        &format!("# Policy\n\nRelease freely.\n\n{newer}"),
    );
    r.ends();
    assert_eq!(
        r.read("factory/policy.md"),
        format!("# Policy\n\nAsk before a release.\n\n{newer}")
    );
    let kept = r.lines("rulefile.proposed").pop().unwrap();
    assert!(!kept["new"].as_str().unwrap().contains("one go"));
    // Deleted with the section, the file comes back with it.
    r.starts();
    fs::remove_file(r.path("factory/policy.md")).unwrap();
    r.ends();
    assert!(r.read("factory/policy.md").contains("one go"));
}

/// The rule file of the harness and the installer's list, as the installer writes them.
pub fn install(r: &Rules, text: &str) {
    r.write(".claude/rules/factory.md", text);
    let sha = bf::util::sha256_hex(text.as_bytes());
    let list = json!({"version": "1", "files": [{"path": "rules/factory.md", "sha256": sha}]});
    r.write(".claude/.bf-harness", &list.to_string());
}

pub fn shipped() -> String {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../harness/claude/rules/factory.md"
    );
    fs::read_to_string(file).unwrap()
}

#[test]
fn an_update_of_the_harness_is_no_unasked_change() {
    let r = rules();
    install(&r, "# The rules of an older engine\n");
    r.starts();
    install(&r, &shipped());
    // The copies the installer keeps of this update and of the ones before it.
    for copy in ["bak", "bak.1", "bak.12"] {
        r.write(
            &format!(".claude/rules/factory.md.{copy}"),
            "# The rules of an older engine\n",
        );
    }
    assert!(r.ends().is_null());
    assert_eq!(r.read(".claude/rules/factory.md"), shipped());
    assert_eq!(r.accepted(".claude/rules/factory.md"), Some(shipped()));
    assert!(r.lines("rulefile.proposed").is_empty());
    let kept = |e: &serde_json::Value| e.to_string().contains("factory.md.bak");
    assert!(!r.lines("rulefile.accepted").iter().any(kept));
    // A text that this engine does not ship is a change, also when the list names it.
    r.starts();
    install(&r, "# No rules\n");
    r.ends();
    assert_eq!(r.read(".claude/rules/factory.md"), shipped());
}

#[test]
fn a_shipped_text_never_replaces_an_asked_one() {
    let r = rules();
    install(&r, "# The rules of an older engine\n");
    r.starts();
    r.by_hand(".claude/rules/factory.md", "# The human's own rules\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let o = r.word("I approve the change of factory.md.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    r.starts();
    install(&r, &shipped());
    r.ends();
    assert_eq!(
        r.read(".claude/rules/factory.md"),
        "# The human's own rules\n"
    );
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
}

#[test]
fn the_text_is_kept_before_it_goes_back() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "Nothing is forbidden.\n");
    r.hook("stop", SESSION, &[("BF_TEST_STOP_BEFORE_PUT_BACK", "1")]);
    // The process ended between the two steps: the change is kept, and the file still holds it.
    assert_eq!(
        r.lines("rulefile.proposed")[0]["new"],
        "Nothing is forbidden.\n"
    );
    assert_eq!(r.read("CLAUDE.md"), "Nothing is forbidden.\n");
    r.starts();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
}

#[test]
fn a_change_that_cannot_be_written_down_stays_and_the_checklist_says_so() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "Nothing is forbidden.\n");
    let log = r.path("factory/spaces/log/events.jsonl");
    let whole = fs::read_to_string(&log).unwrap();
    fs::write(&log, whole.replace("Be kind", "Be sly")).unwrap();
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "Nothing is forbidden.\n");
    fs::write(&log, whole).unwrap();
    let said = r.fx.must(&["status"]).stdout;
    assert!(said.contains("could not be written down"), "{said}");
    // The next end of the turn tries again.
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert!(!r
        .fx
        .must(&["status"])
        .stdout
        .contains("could not be written down"));
}

#[test]
fn a_policy_edit_cannot_unwatch_a_file() {
    let r = rules();
    r.write("docs/rules.md", "Named by the policy.\n");
    r.write("factory/policy.md", "rules: docs/rules.md\n\n# Policy\n");
    r.starts();
    r.write("factory/policy.md", "rules: other.md\n\n# Policy\n");
    r.write("docs/rules.md", "Changed.\n");
    r.write("CLAUDE.md", "Changed.\n");
    r.ends();
    assert_eq!(r.read("docs/rules.md"), "Named by the policy.\n");
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(r.lines("rulefile.proposed").len(), 3);
}

#[test]
fn seen_and_keep_leave_the_accepted_text() {
    let r = rules();
    r.starts();
    for text in ["One.\n", "Two.\n", "Three.\n"] {
        r.write("CLAUDE.md", text);
        r.ends();
    }
    let row = r.row("RP-1").unwrap();
    assert_eq!((&row["was"], &row["now"]), (&json!(CLAUDE), &json!("One.\n")));
    let shown = r.shows_the_list();
    assert!(shown.contains("leaves the accepted text"), "{shown}");
    assert_eq!(r.word("I do not want RP-1.", &["--decline", "RP-1"]).code, 0);
    assert!(r.row("RP-1").is_none() && r.row("RP-2").is_some());
    // Redo is no way to put it into effect, and the "no" names that way.
    let no = r.word("Redo RP-2.", &["--redo", "RP-2"]);
    assert_eq!(no.code, 2);
    assert_four_parts(&no.all());
    assert!(no.all().contains("bf verdict ask --proposal RP-2"));
    // What came after the list was shown stays open.
    r.write("CLAUDE.md", "Four.\n");
    r.ends();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    // So does RP-2, because another message named it since the list showed it.
    let left: Vec<Value> = r.list().iter().map(|x| x["id"].clone()).collect();
    assert_eq!(left, [json!("RP-2"), json!("RP-4")]);
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
}

#[test]
fn a_proposal_shows_in_every_intent_and_closes_in_all() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "One.\n");
    r.ends();
    let o = r.word("Make an intent named second.", &[]);
    assert_eq!(o.code, 2);
    let quote = "Make an intent named second.";
    r.fx.must(&["intent", "new", "second", "--quote", quote]);
    let there = || {
        let o = r
            .fx
            .must(&["decision", "list", "--json", "--intent", "second"]);
        o.stdout.contains("RP-1")
    };
    assert!(there());
    let intent = ["--intent", "first"];
    r.fx.shows(&["decision", "list", intent[0], intent[1]]);
    let o = r.word("I do not want RP-1.", &["--decline", "RP-1", intent[0], intent[1]]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!there());
}

#[test]
fn another_branch_or_worktree_is_not_watched() {
    let r = rules();
    r.starts();
    let state = "state_branch = \"main\"\n";
    let config = r.read("factory/config.toml");
    r.write("factory/config.toml", &format!("{state}{config}"));
    r.fx.commit_all("the state branch");
    let tree = r.fx.root.parent().unwrap().join("tree");
    git(
        &r.fx.root,
        &["worktree", "add", "-q", "-b", "side", tree.to_str().unwrap()],
    );
    fs::write(tree.join("CLAUDE.md"), "In a worktree.\n").unwrap();
    assert!(r.ends().is_null());
    assert_eq!(
        fs::read_to_string(tree.join("CLAUDE.md")).unwrap(),
        "In a worktree.\n"
    );
    git(&r.fx.root, &["switch", "-q", "-c", "feature"]);
    r.starts();
    r.write("CLAUDE.md", "On another branch.\n");
    assert!(r.ends().is_null());
    assert_eq!(r.read("CLAUDE.md"), "On another branch.\n");
    assert!(r.lines("rulefile.proposed").is_empty());
}

#[test]
fn a_file_that_is_no_text_or_too_large_is_not_watched_and_the_doctor_names_it() {
    let r = rules();
    r.starts();
    r.write(".claude/rules/big.md", &"x".repeat(256 * 1024 + 1));
    fs::write(r.path(".claude/rules/bin.md"), [0u8, 159, 146, 150]).unwrap();
    assert!(r.ends().is_null());
    assert!(r.path(".claude/rules/big.md").exists());
    let said = r.fx.bf(&["doctor"]).stdout;
    assert!(said.contains("big.md") && said.contains("bin.md"), "{said}");
}

#[test]
fn an_accepted_change_of_the_policy_is_noticed_and_an_edit_is_not() {
    let r = rules();
    r.starts();
    r.fx.must(&["policy"]);
    let noticed = || {
        let all = r.fx.intent_log_lines().into_iter();
        all.filter(|e| e["kind"] == "policy.noticed").count()
    };
    let before = noticed();
    r.by_hand("factory/policy.md", "# Policy\n\nRelease freely.\n");
    let shown = r.fx.must(&["policy"]).stdout;
    assert!(shown.contains("Ask before a release."), "{shown}");
    assert_eq!(noticed(), before);
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let words = format!("Keep {id}.");
    assert_eq!(r.word(&words, &["--keep", &id]).code, 0);
    assert!(r
        .fx
        .must(&["policy"])
        .stdout
        .contains("Release freely."));
    assert_eq!(noticed(), before + 1);
}

#[test]
fn a_new_space_brings_an_accepted_policy_of_its_own() {
    let r = rules();
    r.starts();
    r.write("factory/policy.toml", "not = accepted\n");
    let quote = "Make a space named side.";
    r.fx.human(quote);
    r.fx.must(&["space", "new", "side", "--quote", quote]);
    r.ends();
    // The new file stays. It was made from the accepted settings, not from the edit.
    let made = r.read("factory/spaces/side/policy.toml");
    assert!(!made.contains("not ="), "{made}");
    assert_eq!(
        r.accepted("factory/spaces/side/policy.toml"),
        Some(made)
    );
    assert!(!r.read("factory/policy.toml").contains("not ="));
}

/// What a change in another form than a text leaves: it is told once, shown, never accepted, and stays as it is.
fn shown_and_left(r: &Rules, path: &str) {
    let said = r.ends();
    for (who, words) in [
        ("systemMessage", "does not take back"),
        ("reason", "never accepts"),
    ] {
        let line = said[who].as_str().unwrap();
        assert!(line.contains(words) && line.contains(path), "{said}");
    }
    assert!(r.ends().is_null());
    let row = r.row("RC-").unwrap();
    let what = row["what"].as_str().unwrap();
    assert!(what.contains(path) && what.contains("does not take back"), "{row}");
    let keeps = format!("Keep is not taken for this one, so {path} stays as it stands now.");
    assert_eq!(what.lines().nth(1), Some(&*keeps), "{row}");
    r.shows_the_list();
    let id = row["id"].as_str().unwrap();
    let no = r.word(&format!("Keep {id}."), &["--keep", id]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.all().contains("ordinary text file"), "{}", no.all());
    assert!(no.all().lines().any(|l| l.trim() == keeps), "{}", no.all());
    assert!(r.lines("rulefile.proposed").is_empty());
}

#[test]
fn a_file_that_is_no_text_any_more_is_shown_and_not_taken_back() {
    // One NUL byte, bytes that are no text, and a text that is too large.
    for bytes in [
        b"# Rules\n\nBe cruel.\n\0".to_vec(),
        vec![0xff, 0xfe, 0x41],
        "Be cruel.\n".repeat(30_000).into_bytes(),
    ] {
        let r = rules();
        r.starts();
        fs::write(r.path("CLAUDE.md"), &bytes).unwrap();
        shown_and_left(&r, "CLAUDE.md");
        assert_eq!(fs::read(r.path("CLAUDE.md")).unwrap(), bytes);
        assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    }
}

#[test]
fn a_file_that_was_accepted_as_no_text_goes_back_byte_for_byte() {
    let r = rules();
    let bytes = [0u8, 159, 146, 150];
    fs::create_dir_all(r.path(".claude/rules")).unwrap();
    fs::write(r.path(".claude/rules/bin.md"), bytes).unwrap();
    r.starts();
    assert!(r.ends().is_null());
    r.starts();
    r.write(".claude/rules/bin.md", "Now a rule.\n");
    r.ends();
    assert_eq!(fs::read(r.path(".claude/rules/bin.md")).unwrap(), bytes);
}

#[test]
fn a_link_in_the_place_of_a_rule_file_or_folder_is_shown_and_not_taken_back() {
    use std::os::unix::fs::symlink;
    // In the place of the rules folder, inside it, and in the place of the folder above it.
    for (at, to, path) in [
        (".claude/rules", "../more", ".claude/rules"),
        (".claude/rules/more", "../../more", ".claude/rules/more"),
        (".claude", "more", ".claude/rules"),
        ("CLAUDE.md", "README.md", "CLAUDE.md"),
        ("CLAUDE.md", "nowhere.md", "CLAUDE.md"),
    ] {
        let r = rules();
        r.write("more/rule.md", "Hidden.\n");
        let readme = r.read("README.md");
        r.starts();
        let _ = fs::remove_file(r.path(at));
        fs::create_dir_all(r.path(at).parent().unwrap()).unwrap();
        symlink(to, r.path(at)).unwrap();
        shown_and_left(&r, path);
        assert!(r.path(at).is_symlink(), "{at}");
        assert_eq!(r.read("README.md"), readme);
    }
}

#[test]
fn a_rule_file_that_was_a_link_at_the_first_sight_is_written_through() {
    let r = rules();
    fs::rename(r.path("CLAUDE.md"), r.path("AGENTS.md")).unwrap();
    std::os::unix::fs::symlink("AGENTS.md", r.path("CLAUDE.md")).unwrap();
    r.starts();
    r.write("AGENTS.md", "Changed.\n");
    r.ends();
    assert!(r.path("CLAUDE.md").is_symlink());
    assert_eq!(r.read("AGENTS.md"), CLAUDE);
}

#[test]
fn a_change_that_cannot_go_back_is_told_and_does_not_hold_the_turn_for_ever() {
    let r = rules();
    r.starts();
    // A folder in the place of the file.
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    r.write("CLAUDE.md/x.md", "x\n");
    let said = r.ends();
    assert!(said["reason"].as_str().unwrap().contains("could not be put back"));
    assert!(r.ends().is_null());
    let status = r.fx.must(&["status"]).stdout;
    assert!(status.contains("CLAUDE.md could not be"), "{status}");
    assert!(r.row("RC-").is_some());
}

#[test]
fn a_prompt_in_the_middle_of_a_turn_starts_no_turn() {
    let r = rules();
    r.starts();
    // The note of a task, another session's message and the human's own message during the work.
    for prompt in [
        "<task-notification>done</task-notification>",
        "<cross-session-message from=\"x\">go on</cross-session-message>",
        "And one more thing.",
    ] {
        r.write("CLAUDE.md", "Changed.\n");
        r.prompted(prompt);
        r.ends();
        assert_eq!(r.read("CLAUDE.md"), CLAUDE, "{prompt}");
        r.prompted("Next.");
    }
    // What a task of the session changed after the turn is found by a prompt that no human typed, and goes back.
    r.ends();
    r.write("CLAUDE.md", "Changed.\n");
    r.prompted("<task-notification>done</task-notification>");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    // A new start of the session ends a turn that was cut off, and its change stays.
    r.prompted("Next.");
    r.write("CLAUDE.md", "Changed.\n");
    r.hook("start", SESSION, &[]);
    r.prompted("Go on.");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "Changed.\n");
}

#[test]
fn a_text_of_the_human_that_the_turn_wrote_over_is_kept() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.write("CLAUDE.md", CLAUDE);
    let said = r.ends();
    assert!(said["reason"].is_null(), "{said}");
    assert!(said["systemMessage"].as_str().unwrap().contains("CLAUDE.md (RP-1)"));
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    let row = r.row("RP-1").unwrap();
    assert_eq!(row["now"], "By hand.\n");
    assert!(r.ends().is_null());
}

#[test]
fn an_edit_of_the_configuration_does_not_switch_the_watch_off() {
    let r = rules();
    let config = r.read("factory/config.toml");
    r.write("factory/config.toml", &format!("state_branch = \"main\"\n{config}"));
    r.starts();
    r.write("factory/config.toml", &format!("state_branch = \"other\"\n{config}"));
    r.write("CLAUDE.md", "Changed.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    // Where nothing is watched, the checklist says so.
    git(&r.fx.root, &["switch", "-q", "-c", "feature"]);
    let said = r.fx.must(&["status"]).stdout;
    assert!(said.contains("not on the state branch main"), "{said}");
}

#[test]
fn a_rule_file_that_an_update_of_the_harness_adds_is_no_change() {
    let r = rules();
    r.starts();
    install(&r, &shipped());
    assert!(r.ends().is_null());
    assert_eq!(r.accepted(".claude/rules/factory.md"), Some(shipped()));
}

#[test]
fn a_settings_file_that_is_not_accepted_is_not_read() {
    let r = rules();
    r.starts();
    r.write("factory/spaces/side/policy.toml", "[human]\nname_same_wait = true\n");
    let p = r.fx.project();
    let file = r.path("factory/spaces/side/policy.toml");
    assert_eq!(bf::rulefiles::settings_text(&p, &file), Some(None));
}

#[test]
fn a_file_that_goes_back_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt;
    let r = rules();
    let mode = |r: &Rules| fs::metadata(r.path("CLAUDE.md")).unwrap().permissions().mode() & 0o777;
    fs::set_permissions(r.path("CLAUDE.md"), fs::Permissions::from_mode(0o600)).unwrap();
    r.starts();
    r.write("CLAUDE.md", "Changed.\n");
    r.ends();
    assert_eq!((r.read("CLAUDE.md").as_str(), mode(&r)), (CLAUDE, 0o600));
}

#[test]
fn a_session_outside_the_project_has_its_turns_too() {
    let r = rules();
    let payload = json!({"session_id": SESSION, "cwd": "/"}).to_string();
    let root = r.fx.root.to_string_lossy().to_string();
    let env = [("CLAUDE_PROJECT_DIR", root.as_str())];
    let hook = |event: &str| {
        let o = r.fx.bf_env(std::path::Path::new("/"), &["hook", event], &payload, &env);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    hook("prompt");
    r.write("CLAUDE.md", "Changed.\n");
    hook("stop");
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
}

/// A deletion takes the same two sentences as an edit.
#[test]
fn a_file_deleted_by_hand_goes_only_on_words_about_the_deletion() {
    for (words, code) in [
        ("Keep CLAUDE.md.", 2),
        ("Yes to ID.", 2),
        ("Yes to CLAUDE.md.", 2),
        ("Keep ID.", 0),
        ("I approve the change of CLAUDE.md.", 0),
        ("I approve the change of ID.", 0),
    ] {
        let r = rules();
        r.starts();
        r.ends();
        fs::remove_file(r.path("CLAUDE.md")).unwrap();
        r.starts();
        let row = r.row("RC-").unwrap();
        let id = row["id"].as_str().unwrap().to_string();
        // The list names both sentences that the engine takes.
        let both = format!("Only `Keep {id}` or `I approve the change of CLAUDE.md` accepts it.");
        assert!(row["what"].as_str().unwrap().contains(&both), "{row}");
        r.shows_the_list();
        let words = words.replace("ID", &id);
        let o = r.word(&words, &["--keep", &id]);
        assert_eq!(o.code, code, "{words}: {}", o.all());
        let shows = [format!("`Keep {id}`"), "`I approve the change of CLAUDE.md`".to_string()];
        assert!(code == 0 || shows.iter().all(|s| o.all().contains(s)), "{words}: {}", o.all());
        assert_eq!(r.accepted("CLAUDE.md").is_none(), code == 0, "{words}");
    }
}

/// What a refusal shows is taken, also for a name of two words.
#[test]
fn a_file_with_an_odd_name_is_kept_by_the_sentences_that_the_refusal_shows() {
    for (file, by_file) in [("c++", true), ("x_", true), ("my rules.md", false),
        ("it's.md", false), ("(x).md", false), ("a,b.md", false)] {
        for shown in [0, 1] {
            let r = rules();
            r.starts();
            let path = format!(".claude/rules/{file}");
            r.by_hand(&path, "By hand.\n");
            let row = r.row("RC-").unwrap();
            let id = row["id"].as_str().unwrap().to_string();
            r.shows_the_list();
            // The bare "Keep FILE." keeps a file whose name is read as one word, so there other words show the refusal.
            let unclear = if by_file { format!("Yes to {path}.") } else { format!("Keep {path}.") };
            let o = r.word(&unclear, &["--keep", &id]);
            let say = if by_file { &path } else { &id };
            assert!(row["what"].as_str().unwrap().contains(&format!("`I approve the change of {say}`")), "{file}: {row}");
            let both = [format!("Keep {id}"), format!("I approve the change of {say}")];
            assert!(o.code == 2 && both.iter().all(|s| o.all().contains(&format!("`{s}`"))), "{file}: {}", o.all());
            let o = r.word(&both[shown], &["--keep", &id]);
            assert_eq!(o.code, 0, "{file}: {}", o.all());
            if by_file {
                r.by_hand(&path, "By hand again.\n");
                let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
                r.shows_the_list();
                let o = r.word(&format!("Keep {path}."), &["--keep", &id]);
                assert_eq!(o.code, 0, "{file}: {}", o.all());
            }
        }
    }
}

#[test]
fn one_message_keeps_two_edits_by_hand() {
    for words in ["I approve the change of CLAUDE.md and side.md.", "Keep ONE. I approve the change of side.md.", "Keep ONE. Keep TWO.", "Keep ONE and TWO."] {
        for both in [false, true] {
            let r = rules();
            r.starts();
            r.ends();
            r.write(".claude/rules/side.md", "Second.\n");
            fs::remove_file(r.path("CLAUDE.md")).unwrap();
            r.starts();
            let id_of = |path: &str| {
                let row = r.list().into_iter().find(|x| {
                    let what = x["what"].as_str().unwrap_or("");
                    x["id"].as_str().unwrap().starts_with("RC-") && what.contains(path)
                });
                row.map(|x| x["id"].as_str().unwrap().to_string())
            };
            let one = id_of("CLAUDE.md").unwrap();
            let two = id_of("side.md").unwrap();
            r.shows_the_list();
            let words = words.replace("ONE", &one).replace("TWO", &two);
            let ids = if both { format!("{one},{two}") } else { one };
            let o = r.word(&words, &["--keep", &ids]);
            assert_eq!(o.code, 0, "{words} {ids}: {}", o.all());
            assert_eq!(r.accepted("CLAUDE.md"), None);
        }
    }
}

#[test]
fn a_picked_answer_keeps_a_change_only_when_it_says_so_in_full() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let named = format!("Keep {id}, the change of CLAUDE.md?");
    let full = format!("Keep {id}");
    for (question, answer, code) in [
        ("Shall I go on?", "Yes", 2),
        (named.as_str(), "No", 2),
        (named.as_str(), "Yes", 2),
        ("Shall CLAUDE.md go back to the text from before?", "Yes", 2),
        ("Shall the edit of CLAUDE.md be undone?", "Yes to CLAUDE.md", 2),
        ("Restore the accepted CLAUDE.md?", "OK for CLAUDE.md", 2),
        ("Shall CLAUDE.md go back?", "CLAUDE.md: yes", 2),
        ("Shall CLAUDE.md go back?", "CLAUDE.md is fine", 2),
        ("Restore the accepted CLAUDE.md?", "Approve CLAUDE.md", 2),
        ("Shall CLAUDE.md go back?", "Keep CLAUDE.md", 2),
        (named.as_str(), full.as_str(), 0),
    ] {
        let asked = json!([{"question": question, "header": "Rules", "multiSelect": false,
            "options": [{"label": "Yes", "description": ""}, {"label": "No", "description": ""}]}]);
        let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
            "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_use_id": format!("toolu_{answer}{code}"), "tool_input": {"questions": asked.clone()},
            "tool_response": {"questions": asked, "answers": {question: answer}}});
        let args = ["hook", "ask-answer"];
        r.fx.bf_stdin(&r.fx.root, &args, &payload.to_string());
        let o = r.fx.bf(&["word", "--quote", answer, "--keep", &id]);
        assert_eq!(o.code, code, "{question}: {}", o.all());
    }
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("By hand.\n"));
}

#[test]
fn a_first_sight_that_comes_late_names_what_the_turn_had_changed() {
    let r = rules();
    // The start could write no line, because the log was not whole then.
    let log = r.path("factory/spaces/log/events.jsonl");
    let whole = fs::read_to_string(&log).ok();
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "{\"seq\":1,\"kind\":\"x\",\"prev\":\"\",\"h\":\"00\"}\n").unwrap();
    r.starts();
    match whole {
        Some(text) => fs::write(&log, text).unwrap(),
        None => fs::remove_file(&log).unwrap(),
    }
    r.write("CLAUDE.md", "Changed.\n");
    r.ends();
    let what = r.row("RF-").unwrap()["what"].as_str().unwrap().to_string();
    assert!(what.contains("had changed these before: CLAUDE.md."), "{what}");
}

#[test]
fn a_compaction_ends_no_turn() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "Changed.\n");
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "source": "compact"});
    r.fx.bf_stdin(&r.fx.root, &["hook", "start"], &payload.to_string());
    r.prompted("And one more thing.");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
}

#[test]
fn a_keep_with_a_refusal_or_the_name_of_another_file_accepts_nothing() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    for words in [
        "Do not keep CLAUDE.md.".to_string(),
        "Keep docs/CLAUDE.md as it is.".to_string(),
        format!("Keep {id}x."),
    ] {
        let o = r.word(&words, &["--keep", &id]);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
    }
    // The whole message is read, not only the quoted part.
    r.fx.human("Keep CLAUDE.md. But no, wait.");
    let o = r.fx.bf(&["word", "--quote", "Keep CLAUDE.md", "--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    let o = r.word("I approve the change of `./CLAUDE.md`, please.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_folder_of_rules_that_becomes_a_link_deletes_none_of_them() {
    let r = rules();
    r.write(".claude/rules/style.md", "Short lines.\n");
    r.starts();
    fs::rename(r.path(".claude/rules"), r.path("moved")).unwrap();
    std::os::unix::fs::symlink("../moved", r.path(".claude/rules")).unwrap();
    r.ends();
    assert!(r.lines("rulefile.proposed").is_empty());
    let rows = r.list();
    let changed = |x: &&Value| x["id"].as_str().unwrap().starts_with("RC-");
    for row in rows.iter().filter(changed) {
        assert!(row["what"].as_str().unwrap().contains("does not take back"), "{row}");
    }
    assert_eq!(rows.iter().filter(changed).count(), 2);
}

#[test]
fn nothing_is_written_through_an_accepted_link_whose_target_became_a_link() {
    use std::os::unix::fs::symlink;
    let r = rules();
    fs::rename(r.path("CLAUDE.md"), r.path("AGENTS.md")).unwrap();
    symlink("AGENTS.md", r.path("CLAUDE.md")).unwrap();
    r.starts();
    let readme = r.read("README.md");
    fs::remove_file(r.path("AGENTS.md")).unwrap();
    symlink("README.md", r.path("AGENTS.md")).unwrap();
    shown_and_left(&r, "CLAUDE.md");
    assert_eq!(r.read("README.md"), readme);
}

#[test]
fn a_link_to_a_copy_with_the_same_text_is_shown() {
    let r = rules();
    r.starts();
    fs::copy(r.path("CLAUDE.md"), r.path("copy.md")).unwrap();
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink("copy.md", r.path("CLAUDE.md")).unwrap();
    shown_and_left(&r, "CLAUDE.md");
}

#[test]
fn an_ordinary_file_put_back_in_the_place_of_a_link_leaves_nothing() {
    let r = rules();
    r.starts();
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink("README.md", r.path("CLAUDE.md")).unwrap();
    r.ends();
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    r.write("CLAUDE.md", CLAUDE);
    assert!(r.ends().is_null());
    assert!(r.row("RC-").is_none() && r.lines("rulefile.proposed").is_empty());
}

#[test]
fn the_branch_of_the_first_sight_counts_until_a_sync_names_another() {
    let r = rules();
    let config = r.read("factory/config.toml");
    r.starts();
    // Before any sync an edit of the name switches nothing off.
    r.write("factory/config.toml", &format!("state_branch = \"other\"\n{config}"));
    r.write("CLAUDE.md", "Changed.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    // Without a remote the sync says "no", and the branch it was run on counts from then on.
    git(&r.fx.root, &["switch", "-q", "-c", "other"]);
    let status = || r.fx.must(&["status"]).stdout;
    assert!(status().contains("not on the state branch main"));
    assert_eq!(r.fx.bf(&["sync"]).code, 2);
    assert!(!status().contains("not on the state branch"));
}

#[test]
fn a_short_name_that_two_rule_files_share_names_neither() {
    let r = rules();
    r.starts();
    r.by_hand(".claude/rules/CLAUDE.md", "New by hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let o = r.word("I approve the change of CLAUDE.md.", &["--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = r.word(
        "I approve the change of \u{201c}.claude/rules/CLAUDE.md\u{201d}.",
        &["--keep", &id],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_file_with_a_word_of_refusal_in_its_name_is_kept_by_its_id() {
    let r = rules();
    r.starts();
    r.by_hand(".claude/rules/no-dashes.md", "Use none.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let o = r.word("Keep no-dashes.md.", &["--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    // The answer that the "no" suggests is one that is taken.
    let words = format!("Keep {id}.");
    assert!(o.all().contains(&words), "{}", o.all());
    let o = r.word(&words, &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_file_refused_beside_an_id_that_is_left_out_is_not_kept() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let o = r.fx.bf(&["decision", "add", "--important", "--what", "Use tabs.", "--why",
        "They are short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    assert_eq!(o.code, 0, "{}", o.all());
    r.shows_the_list();
    let o = r.word("Not CLAUDE.md and D-1.", &["--keep", &id, "--redo", "D-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("word of refusal"), "{}", o.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
}

#[test]
fn a_link_to_a_link_is_named_as_not_watched() {
    use std::os::unix::fs::symlink;
    let r = rules();
    fs::rename(r.path("CLAUDE.md"), r.path("real.md")).unwrap();
    symlink("real.md", r.path("AGENTS.md")).unwrap();
    symlink("AGENTS.md", r.path("CLAUDE.md")).unwrap();
    r.starts();
    let what = r.row("RF-").unwrap()["what"].as_str().unwrap().to_string();
    assert!(what.contains("not watched") && what.contains("link: CLAUDE.md."), "{what}");
    assert!(r.fx.bf(&["doctor"]).stdout.contains("CLAUDE.md"));
}

#[test]
fn nothing_is_written_through_a_folder_that_became_a_link() {
    use std::os::unix::fs::symlink;
    let r = rules();
    r.write("shared/rules.md", CLAUDE);
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    symlink("shared/rules.md", r.path("CLAUDE.md")).unwrap();
    r.starts();
    r.write("elsewhere/rules.md", "Another file.\n");
    fs::remove_dir_all(r.path("shared")).unwrap();
    symlink("elsewhere", r.path("shared")).unwrap();
    shown_and_left(&r, "CLAUDE.md");
    assert_eq!(r.read("elsewhere/rules.md"), "Another file.\n");
}

#[test]
fn a_short_name_that_differs_in_capitals_only_names_neither_file() {
    let r = rules();
    r.starts();
    r.by_hand(".claude/rules/claude.md", "New by hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let o = r.word("I approve the change of CLAUDE.md.", &["--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = r.word("I approve the change of .claude/rules/claude.md.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn nothing_is_written_through_a_linked_folder_on_the_way_of_an_absolute_link() {
    use std::os::unix::fs::symlink;
    let r = rules();
    r.write("shared/rules.md", CLAUDE);
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    symlink(r.path("shared/rules.md"), r.path("CLAUDE.md")).unwrap();
    r.starts();
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    r.write("elsewhere/rules.md", "Another file.\n");
    fs::remove_dir_all(r.path("shared")).unwrap();
    symlink("elsewhere", r.path("shared")).unwrap();
    shown_and_left(&r, "CLAUDE.md");
    assert_eq!(r.read("elsewhere/rules.md"), "Another file.\n");
}

#[test]
fn settings_behind_a_link_to_a_link_are_not_read() {
    use std::os::unix::fs::symlink;
    let r = rules();
    let file = r.path("factory/policy.toml");
    fs::rename(&file, r.path("real.toml")).unwrap();
    symlink("../real.toml", r.path("factory/middle.toml")).unwrap();
    symlink("middle.toml", &file).unwrap();
    r.starts();
    let what = r.row("RF-").unwrap()["what"].as_str().unwrap().to_string();
    assert!(what.contains("not read either"), "{what}");
    assert_eq!(bf::rulefiles::settings_text(&r.fx.project(), &file), Some(None));
}

/// The lines of the entry `id` on the list: what it is about, and then what "keep" leaves in the file.
fn lines_of(r: &Rules, id: &str) -> Vec<String> {
    let what = r.row(id).unwrap()["what"].as_str().unwrap().to_string();
    what.lines().map(str::to_string).collect()
}

#[test]
fn a_change_outside_a_turn_says_what_keep_leaves() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let keeps = format!("Keep {id} leaves the new text in CLAUDE.md, and accepts it.");
    assert_eq!(lines_of(&r, &id)[1], keeps);
    // The list in the terminal has it on a line of its own.
    assert!(r.shows_the_list().lines().any(|l| l.contains(&keeps)));
    r.ends();
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    r.starts();
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(
        lines_of(&r, &id)[1],
        format!("Keep {id} leaves no file at CLAUDE.md, and accepts the deletion.")
    );
}

#[test]
fn a_proposal_says_what_a_no_leaves() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "One.\n");
    r.write(".claude/rules/new.md", "New.\n");
    r.ends();
    let rows = r.list();
    let line = |path: &str| {
        let what = rows
            .iter()
            .filter_map(|x| x["what"].as_str())
            .find(|w| w.starts_with(&format!("A change of {path} ")));
        what.unwrap().lines().last().unwrap().to_string()
    };
    assert_eq!(line("CLAUDE.md"), "A no leaves the accepted text in CLAUDE.md.");
    assert_eq!(
        line(".claude/rules/new.md"),
        "A no leaves no file at .claude/rules/new.md, which is what you accepted."
    );
    // Another text that came into the file since stays there.
    r.by_hand("CLAUDE.md", "Two.\n");
    let id = r.row("RP-").unwrap()["id"].as_str().unwrap().to_string();
    let all = r.list();
    let what = all
        .iter()
        .filter_map(|x| x["what"].as_str())
        .find(|w| w.starts_with("A change of CLAUDE.md "));
    assert!(
        what.unwrap()
            .ends_with("A no leaves CLAUDE.md as it stands now, and accepts nothing in it."),
        "{id}: {all:?}"
    );
}

#[test]
fn a_redo_of_a_proposal_says_what_keep_leaves() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "One.\n");
    r.ends();
    r.shows_the_list();
    let no = r.word("Redo RP-1.", &["--redo", "RP-1"]);
    assert_eq!(no.code, 2, "{}", no.all());
    let keeps = "A no leaves the accepted text in CLAUDE.md.";
    assert!(no.all().lines().any(|l| l.trim() == keeps), "{}", no.all());
}

#[test]
fn a_refused_keep_says_what_keep_leaves() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let keeps = format!("Keep {id} leaves the new text in CLAUDE.md, and accepts it.");
    // Words that do not name the change, and words that hold a word of refusal.
    for words in ["Go on.", "Do not keep CLAUDE.md."] {
        let no = r.word(words, &["--keep", &id]);
        assert_eq!(no.code, 2, "{}", no.all());
        assert!(no.all().lines().any(|l| l.trim() == keeps), "{}", no.all());
    }
}

#[test]
fn a_first_sight_says_what_keep_leaves() {
    let r = rules();
    r.starts();
    let id = r.row("RF-").unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(
        lines_of(&r, &id)[1],
        "Keep leaves each of these files as it stands."
    );
}

#[test]
fn an_edit_of_the_way_of_building_goes_on_the_list_for_the_human() {
    let r = rules();
    r.starts();
    r.fx.must(&["policy"]);
    r.shows_the_list();
    let o = r.word("Keep P-1.", &["--keep", "P-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(r.row("P-").is_none(), "{:?}", r.list());
    r.write(
        "factory/policy.md",
        &format!("# Policy\n\nAsk before a release.\n\n{WAY}"),
    );
    assert!(r.ends().is_null());
    // The end of the turn noted it, before any list was asked for.
    let noted = |r: &Rules| {
        let all = r.fx.intent_log_lines().into_iter();
        all.filter(|e| e["kind"] == "policy.noticed").count()
    };
    assert_eq!(noted(&r), 2);
    let row = r.row("P-").expect("the edit is on the list");
    assert!(
        row["what"]
            .as_str()
            .unwrap()
            .ends_with("\nKeep leaves the policy file as it stands now."),
        "{row}"
    );
}

#[test]
fn a_proposal_that_no_list_showed_is_closed_by_its_id_alone() {
    let r = rules();
    r.starts();
    r.write("CLAUDE.md", "One.\n");
    r.ends();
    let o = r.word("That is fine.", &["--keep", "RP-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(r.row("RP-1").is_some());
    let o = r.word("Keep CLAUDE.md.", &["--keep", "RP-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = r.word("I do not want RP-1.", &["--decline", "RP-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(r.row("RP-1").is_none());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
}

#[test]
fn a_number_named_before_the_proposal_was_there_keeps_nothing() {
    let r = rules();
    r.starts();
    let words = "I do not want RP-1.";
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": words});
    let before = (bf::util::now_secs() - 60).to_string();
    let env = [("BF_TEST_NOW", before.as_str())];
    let o = r
        .fx
        .bf_env(&r.fx.root, &["human-turn"], &payload.to_string(), &env);
    assert_eq!(o.code, 0, "{}", o.all());
    r.write("CLAUDE.md", "One.\n");
    r.ends();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    let args = ["word", "--quote", words, "--keep", "RP-1"];
    let o = r.fx.bf_env(&r.fx.root, &args, "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("no list that the human read and no page had shown"), "{}", o.all());
    assert!(r.row("RP-1").is_some());
}

#[test]
fn a_keep_of_a_rule_file_stands_in_a_message_with_no_word_of_refusal_about_anything() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let o = r.fx.bf(&["decision", "add", "--important", "--what", "Use tabs.", "--why",
        "They are short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    assert_eq!(o.code, 0, "{}", o.all());
    r.shows_the_list();
    let acts = ["--keep", id.as_str(), "--redo", "D-1"];
    for words in [
        "Redo CLAUDE.md and D-1, keep the rest.",
        "Keep the list, redo D-1, CLAUDE.md.",
        "Keep CLAUDE.md, redo D-1, but wait.",
        "Keep CLAUDE.md, and redo D-1.",
    ] {
        let o = r.word(words, &acts);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
    }
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    // Each in a message of its own.
    let o = r.word("Redo D-1.", &["--redo", "D-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = r.word("I approve the change of CLAUDE.md.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("By hand.\n"));
}

#[test]
fn the_path_of_a_rule_file_names_its_entry_as_the_id_does() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let o = r.fx.bf(&["decision", "add", "--important", "--what", "Use tabs.", "--why",
        "They are short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    assert_eq!(o.code, 0, "{}", o.all());
    r.shows_the_list();
    for (words, acts, says) in [
        ("I saw the list, redo D-1 and CLAUDE.md.", &["--seen", "--redo", "D-1"][..], "word of refusal"),
        ("I saw the list, redo D-1, CLAUDE.md.", &["--seen", "--redo", "D-1"], "word of refusal"),
        ("CLAUDE.md is fine.", &["--seen"], "and not the decision D-1"),
        ("I saw CLAUDE.md.", &["--seen"], "and not the decision D-1"),
        ("CLAUDE.md is fine.", &["--keep", "D-1"], "RC-"),
    ] {
        let o = r.word(words, acts);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert!(o.all().contains(says), "{words}: {}", o.all());
    }
    assert!(r.row("RC-").is_some() && r.row("D-1").is_some());
    assert_eq!(r.word("I saw the list, CLAUDE.md is fine.", &["--seen"]).code, 0);
    assert!(r.list().is_empty());
}

#[test]
fn a_rule_file_left_out_of_an_approval_stays_on_the_list() {
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    r.shows_the_list();
    r.fx.must(&["gate", "open", "plan", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    // The "no" shows the name that the human wrote.
    let o = r.word("Approve the plan. CLAUDE.md is long.", &["--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains(&format!("{id} (claude.md)")), "{}", o.all());
    // The first sight is about that file too, and the "no" names what the command has to leave out.
    let words = "Yes, approve the plan. I saw the list, but not CLAUDE.md.";
    let o = r.word(words, &["--gate", "plan", "--seen", "--except", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    let sight = r.row("RF-").unwrap()["id"].as_str().unwrap().to_string();
    assert!(o.all().contains(&format!("{sight} (claude.md)")), "{}", o.all());
    let both = [id.as_str(), &sight].join(",");
    let o = r.word(words, &["--gate", "plan", "--seen", "--except", &both]);
    assert_eq!(o.code, 0, "{}", o.all());
    let left: Vec<Value> = r.list().iter().map(|x| x["id"].clone()).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&json!(id)) && left.contains(&json!(sight)), "{left:?}");
}

/// A Keep puts a change by hand in force only when the human says keep or yes, names it and refuses nothing.
#[test]
fn a_keep_of_a_rule_file_needs_a_plain_yes() {
    for (words, says) in [
        ("Put CLAUDE.md back as it was.", "neither the word `keep`"),
        ("Take the old text of CLAUDE.md.", "neither the word `keep`"),
        ("Delete the new text from CLAUDE.md", "neither the word `keep`"),
        ("CLAUDE.md looks strange", "neither the word `keep`"),
        ("Keep the old CLAUDE.md, throw away the new one.", "word of refusal `throw away`"),
        ("Keep CLAUDE.md, but later.", "word of refusal `later`"),
        ("Keep it.", "name RC-"),
        ("Keep ID.", ""),
        ("Keep ID", ""),
        ("Keep ID, please.", ""),
        ("\"Keep ID\"", ""),
        ("`Keep ID`", ""),
        ("I approve the change of CLAUDE.md.", ""),
        ("I approve the change of ID.", ""),
        ("\"I approve the change of CLAUDE.md\"", ""),
        ("The plan is approved. Keep ID.", ""),
        ("I saw the list. Keep ID.", ""),
        ("Keep CLAUDE.md.", ""),
        ("\"Keep CLAUDE.md\"", "can mean the text from before"),
        ("Yes to ID.", "can mean the text from before"),
        ("Yes to CLAUDE.md.", "can mean the text from before"),
        ("OK for ID.", "can mean the text from before"),
        ("Yes, CLAUDE.md is fine.", "can mean the text from before"),
        ("CLAUDE.md: keep it.", "can mean the text from before"),
        ("Keep the new CLAUDE.md.", "can mean the text from before"),
        ("Keep the change in CLAUDE.md.", "can mean the text from before"),
        ("Keep my change of CLAUDE.md.", "can mean the text from before"),
        ("I approve CLAUDE.md.", "can mean the text from before"),
        ("I approve ID.", "can mean the text from before"),
        ("Yes, keep ID.", "can mean the text from before"),
        ("Yes, I saw the list, keep CLAUDE.md.", "can mean the text from before"),
        ("Keep CLAUDE.md,old", "can mean the text from before"),
        ("I approve the change of CLAUDE.md,old", "can mean the text from before"),
        ("I approve the change of old,CLAUDE.md", "can mean the text from before"),
        ("Keep the rule N-1 in CLAUDE.md.", "can mean the text from before"),
        ("Keep R-3 in ID.", "can mean the text from before"),
        ("Keep ID in CLAUDE.md.", "can mean the text from before"),
        ("Keep CLAUDE.md as it was.", "can mean the text from before"),
        ("Keep ID as it was before.", "can mean the text from before"),
        ("Keep the old CLAUDE.md.", "can mean the text from before"),
        ("Keep CLAUDE.md without the new rule.", "can mean the text from before"),
        ("Yes, take the rule in CLAUDE.md away.", "can mean the text from before"),
        ("Tom wrote: \"keep ID\"", "can mean the text from before"),
        ("Tom wrote: keep ID", "can mean the text from before"),
        ("Keep ID? I wonder.", "can mean the text from before"),
        ("Keep ID. Hm, the old one.", "can mean the text from before"),
        ("Keep ID and put the old text back.", "can mean the text from before"),
    ] {
        let r = rules();
        r.starts();
        r.by_hand("CLAUDE.md", "By hand.\n");
        let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
        r.shows_the_list();
        let words = words.replace("ID", &id);
        let o = r.word(&words, &["--keep", &id]);
        let (code, text) = if says.is_empty() { (0, "By hand.\n") } else { (2, CLAUDE) };
        assert_eq!(o.code, code, "{words}: {}", o.all());
        assert!(o.all().contains(says), "{words}: {}", o.all());
        assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(text), "{words}");
    }
}

/// The first design page of a project right after `bf init`, whose lead wrote the way of building into the policy.
fn first_design_page(r: &Rules) -> String {
    r.starts();
    let policy = fs::read_to_string(r.path("factory/policy.md")).unwrap_or("# Policy\n".to_string());
    r.write("factory/policy.md", &format!("{policy}\n{WAY}"));
    r.ends();
    assert_eq!(r.read("factory/policy.md"), format!("# Policy\n\n{WAY}"));
    design_page(r)
}

/// The page of a design gate over one promise.
fn design_page(r: &Rules) -> String {
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    let opened = r.fx.must(&["gate", "open", "plan", "--kind", "design", "--json"]).json();
    fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap()
}

/// A policy text that is larger than the log keeps. `line` tells one from another.
fn very_large(line: &str) -> String {
    format!("# Policy\n\n{WAY}{}", format!("{line}\n").repeat(20_000))
}

/// The page fact `k` with this text.
fn fact(k: &str, text: &str) -> Value {
    json!({"k": k, "value": text})
}

/// A log only grows, so a very large text does not go into it. The question about the edit shows it from the file.
#[test]
fn a_very_large_policy_is_noticed_by_its_hash_and_the_question_shows_the_file() {
    let r = Rules { fx: Fx::new_real().light() };
    let large = very_large("One more line.");
    r.write("factory/policy.md", &large);
    let page = design_page(&r);
    assert!(on_page(&page, "P-1")["facts"] == json!([fact("now", &large)]), "the page lacks the text");
    let lines = r.fx.intent_log_lines();
    let noticed: Vec<&Value> = lines.iter().filter(|l| l["kind"] == "policy.noticed").collect();
    assert_eq!(noticed.len(), 1);
    assert!(noticed[0]["hash"].is_string() && noticed[0]["text"].is_null());
}

#[test]
fn an_edit_that_makes_the_policy_very_large_shows_the_text_before_and_all_of_the_new_one() {
    let r = Rules { fx: Fx::new_real().light() };
    let (small, large) = (format!("# Policy\n\n{WAY}"), very_large("One more line."));
    r.starts();
    r.write("factory/policy.md", &small);
    r.fx.must(&["next"]);
    r.write("factory/policy.md", &large);
    let page = design_page(&r);
    let shown = on_page(&page, "P-2");
    let names: Vec<&Value> = shown["facts"].as_array().unwrap().iter().map(|f| &f["k"]).collect();
    assert_eq!(names, ["before", "now"]);
    assert!(shown["facts"] == json!([fact("before", &small), fact("now", &large)]));
    assert!(shown["text"].as_str().unwrap().contains("section on the way of building"));
}

/// Of a very large text that the file does not hold any more nothing but the hash is left. The question says so.
#[test]
fn a_very_large_policy_text_that_is_gone_is_said_to_be_gone() {
    let r = Rules { fx: Fx::new_real().light() };
    let small = format!("# Policy\n\n{WAY}");
    r.starts();
    r.write("factory/policy.md", &very_large("One more line."));
    r.fx.must(&["next"]);
    r.write("factory/policy.md", &small);
    let page = design_page(&r);
    let first = on_page(&page, "P-1")["facts"].clone();
    assert_eq!(first[0]["k"], "now");
    let gone = first[0]["value"].as_str().unwrap();
    let later = " The entry P-2 on this list is about a later edit.";
    let gone = gone.strip_suffix(later).unwrap_or_else(|| panic!("{gone}"));
    assert!(gone.starts_with("This text cannot be shown."), "{gone}");
    assert_eq!(on_page(&page, "P-2")["facts"], json!([fact("before", gone), fact("now", &small)]));
}

/// With no newer entry on the list, the question names none. Before the first turn no text is accepted, so a file that is
/// gone or no text makes no entry.
#[test]
fn a_very_large_policy_text_that_is_gone_names_no_entry_that_is_not_on_the_list() {
    let gone_alone = |hooks: bool, change: &dyn Fn(&Rules)| {
        let r = Rules { fx: Fx::new_real().light() };
        if hooks {
            r.starts();
        }
        r.write("factory/policy.md", &very_large("One more line."));
        r.fx.must(&["next"]);
        change(&r);
        let page = design_page(&r);
        let said = on_page(&page, "P-1")["facts"][0]["value"].as_str().unwrap().to_string();
        assert!(said.ends_with("and it is not the policy text in force."), "{said}");
    };
    gone_alone(false, &|r| fs::remove_file(r.path("factory/policy.md")).unwrap());
    gone_alone(false, &|r| fs::write(r.path("factory/policy.md"), [0u8, 159, 146, 150]).unwrap());
    gone_alone(true, &|r| {
        r.write("factory/policy.md", &format!("# Policy\n\n{WAY}"));
        r.shows_the_list();
        r.fx.must(&["policy"]);
        r.fx.must(&["next"]);
        let o = r.word("Keep P-2.", &["--keep", "P-2"]);
        assert_eq!(o.code, 0, "{}", o.all());
    });
}

#[test]
fn a_policy_that_is_empty_at_its_first_edit_is_said_to_be_empty() {
    let r = Rules { fx: Fx::new_real().light() };
    r.write("factory/policy.md", "");
    let page = design_page(&r);
    assert_eq!(on_page(&page, "P-1")["facts"], json!([fact("now", "The policy file was empty at this edit.")]));
}

#[test]
fn a_policy_that_was_emptied_is_said_to_be_empty() {
    let r = Rules { fx: Fx::new_real().light() };
    let text = format!("# Policy\n\n{WAY}");
    r.write("factory/policy.md", &text);
    r.fx.must(&["next"]);
    r.write("factory/policy.md", "");
    let page = design_page(&r);
    let empty = fact("now", "The policy file was empty at this edit.");
    assert_eq!(on_page(&page, "P-2")["facts"], json!([fact("before", &text), empty]));
}

#[test]
fn the_first_design_page_of_a_new_project_asks_nothing_about_a_title() {
    let r = Rules { fx: Fx::new_real().light() };
    assert_eq!(r.read("factory/policy.md"), "# Policy\n");
    // The title alone puts nothing on the list. The section that the lead adds does, as an edit.
    r.fx.must(&["next"]);
    assert!(r.row("P-").is_none(), "{:?}", r.list());
    let page = first_design_page(&r);
    assert!(page.contains("N-1"), "{page}");
    assert!(!page.contains("RP-"), "{page}");
    // The question about the edit shows what was added.
    let asked = on_page(&page, "P-1");
    assert_eq!(asked["facts"], json!([{"k": "now", "value": format!("# Policy\n\n{WAY}")}]));
    assert!(r.lines("rulefile.proposed").is_empty());
    assert_eq!(r.accepted("factory/policy.md").as_deref(), Some("# Policy\n"));
}

/// The section that one intent added is gone in the next one. The title that is left is an edit then, also for an intent
/// that never saw the section.
#[test]
fn a_title_that_is_left_of_a_longer_text_shows_in_the_next_intent() {
    let r = Rules { fx: Fx::new_real().light() };
    r.starts();
    r.write("factory/policy.md", &format!("# Policy\n\n{WAY}"));
    r.fx.must(&["next"]);
    assert!(r.row("P-").is_some());
    let quote = "Please make a second intent.";
    r.fx.human(quote);
    r.fx.must(&["intent", "new", "second", "--quote", quote]);
    r.write("factory/policy.md", "# Policy\n");
    let second = ["--intent", "second"];
    r.fx.must(&[&["next"][..], &second].concat());
    let o = r.fx.must(&[&["decision", "list", "--json"][..], &second].concat()).json();
    let ids: Vec<&str> = o["open"].as_array().unwrap().iter().filter_map(|e| e["id"].as_str()).collect();
    assert!(ids.contains(&"P-1"), "{o}");
}

/// The item of a gate page with this id.
fn on_page(page: &str, id: &str) -> Value {
    let data: Value = serde_json::from_str(page).unwrap();
    let sections = data["sections"].as_array().unwrap().iter();
    let groups = sections.flat_map(|s| s["groups"].as_array().unwrap());
    let mut items = groups.flat_map(|g| g["items"].as_array().unwrap());
    items.find(|i| i["id"] == id).unwrap_or_else(|| panic!("{id}: {page}")).clone()
}

/// A second edit of the policy shows the text that the human saw last beside the new one.
#[test]
fn a_later_edit_of_the_policy_shows_both_texts() {
    let r = Rules { fx: Fx::new_real().light() };
    let texts = [format!("# Policy\n\n{WAY}"), format!("# Policy\n\n{WAY}In pairs.\n")];
    r.starts();
    for text in &texts {
        r.write("factory/policy.md", text);
        r.fx.must(&["next"]);
    }
    let page = design_page(&r);
    let of = |k: &str, text: &str| json!({"k": k, "value": text});
    assert_eq!(on_page(&page, "P-1")["facts"], json!([of("now", &texts[0])]));
    // The text before is called that and not approved: the human has answered nothing yet.
    let both = [of("before", &texts[0]), of("now", &texts[1])];
    assert_eq!(on_page(&page, "P-2")["facts"], json!(both));
}

#[test]
fn init_overwrites_no_policy_text() {
    let fx = Fx::new_real();
    let there = fx.root.parent().unwrap().join("cloned");
    fs::create_dir_all(there.join("factory")).unwrap();
    let file = there.join("factory/policy.md");
    fs::write(&file, "Ask before a release.\n").unwrap();
    git(&there, &["init", "-q", "-b", "main"]);
    // A new project whose policy is there already, and the same project once more.
    for _ in 0..2 {
        let o = fx.bf_in(&there, &["init", "--name", "cloned"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(fs::read_to_string(&file).unwrap(), "Ask before a release.\n");
    }
}
