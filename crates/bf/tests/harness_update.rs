//! Files that are word for word those of a release are the product's own: `install.sh --update` replaces them, no list
//! for the human names them, and an update of a rule file needs no verdict. What somebody changed by hand stays and
//! comes before the human.

use crate::common;
use crate::install_open_gate::{ready, release_like};
use crate::rule_files::{rules, Rules};
use bf::flowcmd::gate;
use bf::statecache::Cx;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const RULES: &str = ".claude/rules/factory.md";
pub const OLD_RULES: &str = include_str!("fixtures/rules_factory_0.1.3.md");
pub const OLD_ROLE: &str = include_str!("fixtures/agents_implementer_0.1.1.md");
/// The two files that only the move of old runs used, as 0.1.5 shipped them.
const OF_THE_MOVE: [(&str, &str); 2] = [
    (".claude/agents/migrator.md", include_str!("fixtures/agents_migrator_0.1.5.md")),
    (".claude/skills/factory/rewritten-lines.md", include_str!("fixtures/skills_rewritten_lines_0.1.5.md")),
];

/// Two files of the panel as releases before 0.1.9 copied them into a project.
const OLD_PANEL: [(&str, &str); 2] = [
    ("skills/factory-panel/.claude-plugin/plugin.json", include_str!("fixtures/panel_plugin_0.1.7.json")),
    ("skills/factory-panel/hooks/hooks.json", r#"{
  "modules": ["register.tsx"]
}
"#),
];

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

pub fn shipped(rel: &str) -> String {
    fs::read_to_string(repo("harness/claude").join(rel)).unwrap()
}

/// The installer of `harness` with these options, its exit code and both streams.
/// The installer as a session of Claude Code runs it.
pub fn installs(fx: &Fx, harness: &Path, options: &[&str]) -> (i32, String) {
    installs_for(fx, harness, options, true)
}

fn installs_for(fx: &Fx, harness: &Path, options: &[&str], is_session: bool) -> (i32, String) {
    let tools = tempfile::tempdir().unwrap();
    let o = hermetic(Command::new("bash"))
        .args(["-c", "exec bash \"$0\" \"$@\" 2>&1"])
        .arg(harness.join("install.sh"))
        .args(options)
        .arg("--engine")
        .arg(release_like(tools.path()))
        .arg(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("CLAUDECODE", if is_session { "1" } else { "" })
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stdout).to_string();
    (o.status.code().unwrap(), said)
}

pub fn update(fx: &Fx, options: &[&str]) -> String {
    let all = [&["--update"], options].concat();
    let (code, said) = installs(fx, &repo("harness/claude"), &all);
    assert_eq!(code, 0, "{said}");
    said
}

pub fn installed() -> Fx {
    let fx = Fx::light_intent();
    let (code, said) = installs(&fx, &repo("harness/claude"), &[]);
    assert_eq!(code, 0, "{said}");
    fx
}

fn check(fx: &Fx) -> Value {
    fx.must(&["harness", "check", "--json"]).json()
}

/// Every file below `.claude` with its text.
fn tree(fx: &Fx) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for e in fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            match e.is_dir() {
                true => walk(&e, out),
                false => out.push((e.clone(), fs::read(&e).unwrap())),
            }
        }
    }
    let mut out = Vec::new();
    walk(&fx.root.join(".claude"), &mut out);
    out.sort();
    out
}

#[test]
fn an_update_replaces_the_files_of_a_release_without_a_copy_and_keeps_the_humans_model() {
    let fx = installed();
    let role = fx.root.join(".claude/agents/implementer.md");
    fs::write(fx.root.join(RULES), OLD_RULES).unwrap();
    let of_human = |text: &str| {
        let lines = text.lines().map(|l| match l.starts_with("model:") {
            true => "model: haiku",
            false => l,
        });
        lines.collect::<Vec<_>>().join("\n") + "\n"
    };
    fs::write(&role, of_human(OLD_ROLE)).unwrap();
    let before = check(&fx);
    assert_eq!(before["differs"], json!(["agents/implementer.md", "rules/factory.md"]));
    assert_eq!(before["changed_by_hand"], json!([]), "{before}");
    let said = update(&fx, &[]);
    assert!(said.contains("Say so to the human in one line"), "{said}");
    assert!(!said.contains("by hand"), "{said}");
    assert_eq!(fs::read_to_string(fx.root.join(RULES)).unwrap(), shipped("rules/factory.md"));
    assert_eq!(fs::read_to_string(&role).unwrap(), of_human(&shipped("agents/implementer.md")));
    assert_eq!(check(&fx)["current"], true);
    let copies = tree(&fx).into_iter().filter(|(p, _)| p.to_string_lossy().contains(".bak"));
    assert_eq!(copies.count(), 0);
}

#[test]
fn a_file_changed_by_hand_stays_with_its_difference_until_the_human_answers() {
    let fx = installed();
    let file = fx.root.join(RULES);
    // One line more than a release had is no text of a release.
    let own = format!("{OLD_RULES}- A rule of the human.\n");
    fs::write(&file, &own).unwrap();
    assert_eq!(check(&fx)["changed_by_hand"], json!(["rules/factory.md"]));
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(text.contains("by hand, so an update leaves it"), "{text}");
    for options in [&["--update"][..], &[]] {
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        assert!(!fx.root.join(format!("{RULES}.bak")).exists());
        assert!(said.contains("-- A rule of the human."), "{said}");
        assert!(said.contains(&format!("changed them by hand: {RULES}.")), "{said}");
        assert_eq!(fs::read_to_string(&file).unwrap(), own);
    }
    // Kept, it is asked about no more, also at a later update.
    for options in [&["--keep", RULES][..], &[]] {
        let said = update(&fx, options);
        assert!(said.contains("the human keeps it"), "{said}");
        assert!(!said.contains("ask which text"), "{said}");
        let v = check(&fx);
        assert_eq!((&v["current"], &v["kept"]), (&json!(true), &json!(["rules/factory.md"])), "{v}");
    }
    // An install that no session runs by itself holds to it too, and so does one from before the answer.
    let (code, said) = installs(&fx, &repo("harness/claude"), &[]);
    assert!(code == 0 && said.contains("the human keeps it"), "{said}");
    // Another edit is another question.
    fs::write(&file, format!("{own}- One more.\n")).unwrap();
    assert_eq!(check(&fx)["changed_by_hand"], json!(["rules/factory.md"]));
    update(&fx, &["--replace", "rules/factory.md"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), shipped("rules/factory.md"));
    let copy = fs::read_to_string(fx.root.join(format!("{RULES}.bak"))).unwrap();
    assert!(copy.ends_with("- One more.\n"), "{copy}");
    assert_eq!(check(&fx)["current"], true);
}

#[test]
fn an_update_changes_nothing_with_another_harness_or_an_answer_that_fits_no_file() {
    let fx = installed();
    fs::write(fx.root.join(RULES), OLD_RULES).unwrap();
    let nothing = tree(&fx);
    let harness = repo("harness/claude");

    let other = tempfile::tempdir().unwrap();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(&harness)
        .arg(other.path())
        .status();
    assert!(copied.unwrap().success());
    let other = other.path().join("claude");
    fs::write(other.join("rules/factory.md"), "another version\n").unwrap();
    let (code, said) = installs(&fx, &other, &["--update"]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("not the one of the engine"), "{said}");
    assert!(tree(&fx) == nothing);

    fs::write(fx.root.join(".claude/rules/mine.md"), "- My own rule.\n").unwrap();
    let nothing = tree(&fx);
    let (code, said) = installs(&fx, &harness, &["--update", "--keep", "rules/mine.md"]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("is no file of the harness"), "{said}");
    assert!(tree(&fx) == nothing);
}

/// Rules of the project's own, and every other file that is no file of the harness, are never written, whatever the answer.
#[test]
fn no_other_file_of_the_project_is_touched_by_an_install_in_any_mode() {
    let fx = installed();
    let own = [
        (".claude/rules/mine.md", "- My own rule.\n"),
        (".claude/rules/deep/more.md", "- Another.\n"),
        (".claude/rules/factory-mine.md", "- Beside it.\n"),
        (".claude/CLAUDE.md", "- Mine.\n"),
        ("CLAUDE.md", "- Mine too.\n"),
        (".claude/agents/mine.md", "my agent\n"),
        (".claude/agents/designer.md", "my designer\n"),
        (".claude/skills/mine/SKILL.md", "my skill\n"),
    ];
    for (rel, text) in own {
        let file = fx.root.join(rel);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let policy = fs::read_to_string(fx.root.join("factory/policy.md")).unwrap();
    for options in [&[][..], &["--update"], &["--replace", "rules/factory.md"]] {
        fs::write(fx.root.join(RULES), OLD_RULES).unwrap();
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        for (rel, text) in own {
            assert_eq!(fs::read_to_string(fx.root.join(rel)).unwrap(), text, "{rel}");
            assert!(!fx.root.join(format!("{rel}.bak")).exists(), "{rel}");
        }
        assert_eq!(fs::read_to_string(fx.root.join("factory/policy.md")).unwrap(), policy);
        let rules = fs::read_dir(fx.root.join(".claude/rules")).unwrap().count();
        assert_eq!(rules, 4, "{said}");
    }
}

/// What somebody changed or took out of the factory's entries in the settings stays until the human says otherwise.
#[test]
fn settings_that_somebody_changed_stay_and_the_answer_is_asked_once() {
    let fx = installed();
    let file = fx.root.join(".claude/settings.json");
    let read = || -> Value { serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap() };
    let whole = read();
    let mut own = whole.clone();
    let allow = own["permissions"]["allow"].as_array_mut().unwrap();
    allow.retain(|r| r != "Bash(bf doctor *)");
    own["hooks"]["PreToolUse"][0]["matcher"] = json!("Bash");
    own["hooks"].as_object_mut().unwrap().remove("Elicitation");
    fs::write(&file, own.to_string()).unwrap();
    let said = update(&fx, &[]);
    for part in ["taken out  allow rule: Bash(bf doctor *)", "bf hook elicitation", "Bash, and this version ships *"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(said.contains("changed them by hand: .claude/settings.json."), "{said}");
    assert_eq!(read(), own);
    assert_eq!(check(&fx)["current"], false);
    for options in [&["--keep", "settings.json"][..], &[]] {
        let said = update(&fx, options);
        assert!(!said.contains("ask once"), "{said}");
        assert_eq!(read(), own);
        let v = check(&fx);
        assert_eq!((&v["current"], &v["kept"]), (&json!(true), &json!(["settings.json"])), "{v}");
    }
    // Only what was kept is settled. A later loss is another question.
    let mut less = own.clone();
    less["hooks"].as_object_mut().unwrap().remove("PreToolUse");
    less["permissions"]["deny"] = json!([]);
    fs::write(&file, less.to_string()).unwrap();
    let v = check(&fx);
    assert_eq!(v["current"], false, "{v}");
    assert_eq!(v["deny_missing"].as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v["hooks_missing"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["allow_missing"], json!([]), "{v}");
    let said = update(&fx, &[]);
    assert!(said.contains("ask once") && said.contains("taken out  PreToolUse"), "{said}");
    assert_eq!(read(), less);
    // What was kept before stays settled beside the open question.
    assert_eq!(check(&fx)["allow_missing"], json!([]));
    fs::write(&file, own.to_string()).unwrap();
    assert_eq!(check(&fx)["hooks_missing"].as_array().unwrap().len(), 1);
    update(&fx, &["--replace", "settings.json"]);
    let sorted = |v: &Value| {
        let mut all: Vec<String> = v["permissions"]["allow"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.to_string())
            .collect();
        all.sort();
        (all, v["hooks"].clone())
    };
    assert_eq!(sorted(&read()), sorted(&whole));
    assert_eq!(check(&fx)["current"], true);
}

#[test]
fn the_rule_file_says_first_whose_it_is() {
    let text = shipped("rules/factory.md");
    let first = text.lines().nth(2).unwrap();
    for part in ["belongs to Black Factory", "comes with each version", "`CLAUDE.md`, `factory/policy.md` or another file in `.claude/rules`"] {
        assert!(first.contains(part), "{part}: {first}");
    }
}

#[test]
fn an_update_stops_while_a_final_gate_is_open_until_the_human_says_yes() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    let (code, said) = installs(&fx, &repo("harness/claude"), &["--update"]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("the final gate done is open"), "{said}");
    assert!(!fx.root.join(".claude").exists());
    update(&fx, &["--while-open"]);
    assert_eq!(fs::read_to_string(fx.root.join(RULES)).unwrap(), shipped("rules/factory.md"));
}

#[test]
fn the_start_notice_the_check_and_the_instructions_say_the_same() {
    let fx = installed();
    fs::write(fx.root.join(RULES), OLD_RULES).unwrap();
    let payload = json!({"cwd": fx.root, "session_id": "sess-1"}).to_string();
    let start = fx.bf_env(&fx.root, &["hook", "start"], &payload, &[("BF_TEST_OLD_FLOW", "0")]);
    let texts = [
        start.stdout,
        fx.must(&["harness", "check"]).stdout,
        shipped("rules/factory.md"),
        shipped("skills/factory/SKILL.md"),
    ];
    for text in &texts {
        for part in [
            "the product's own and not the human's rules",
            "now or at the latest before the next gate",
            "install.sh --update",
            "in one line",
            "by hand, once, with the difference",
            "whether to move their lines into a file of their own",
            "a verification or a final gate is open",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}

/// The rule file of the harness and the installer's list, as the installer writes them.
fn put(r: &Rules, text: &str) {
    r.write(RULES, text);
    let sha = bf::util::sha256_hex(text.as_bytes());
    let list = json!({"version": "1", "files": [{"path": "rules/factory.md", "sha256": sha}]});
    r.write(".claude/.bf-harness", &list.to_string());
}

#[test]
fn a_release_text_that_was_accepted_at_first_sight_is_updated_without_a_question() {
    let r = rules();
    // With no list of the installer the first sight takes the file as the human's.
    r.write(RULES, OLD_RULES);
    r.starts();
    let what = r.row("RF-").unwrap()["what"].to_string();
    assert!(what.contains("CLAUDE.md") && !what.contains("factory.md"), "{what}");
    put(&r, &shipped("rules/factory.md"));
    assert!(r.ends().is_null());
    assert_eq!(r.accepted(RULES), Some(shipped("rules/factory.md")));
    assert!(r.lines("rulefile.proposed").is_empty());
}

#[test]
fn a_text_changed_by_hand_is_listed_at_first_sight_and_no_update_takes_its_place() {
    let r = rules();
    let own = format!("{OLD_RULES}- A rule of the human.\n");
    r.write(RULES, &own);
    r.starts();
    let what = r.row("RF-").unwrap()["what"].to_string();
    assert!(what.contains(RULES), "{what}");
    put(&r, &shipped("rules/factory.md"));
    r.ends();
    assert_eq!(r.read(RULES), own);
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
}

#[test]
fn a_policy_as_init_wrote_it_is_on_no_list_and_an_edit_of_it_is() {
    let fx = Fx::new();
    let listed = |name: &str, edit: &str| {
        let dir = fx.state_base.parent().unwrap().join(name);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        let o = fx.bf_env(&dir, &["init"], "", &[]);
        assert_eq!(o.code, 0, "{}", o.all());
        let file = dir.join("factory/policy.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text + edit).unwrap();
        let payload = json!({"session_id": "s-1", "cwd": dir}).to_string();
        fx.bf_env(&dir, &["hook", "prompt"], &payload, &[]);
        let log = fs::read_to_string(dir.join("factory/spaces/log/events.jsonl")).unwrap();
        assert!(log.contains("rulefile.accepted"), "{log}");
        let mut p = bf::store::Project::discover_workspace(&dir).unwrap();
        p.state_base = Some(fx.state_base.clone());
        let all = bf::rulefiles::list::entries(&p).into_iter();
        all.map(|(_, e)| e.what).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(listed("as-written", ""), "");
    let said = listed("edited", "\n");
    assert!(said.contains("as they stand: factory/policy.toml."), "{said}");
}

#[test]
fn every_release_before_this_version_is_on_the_list_of_what_was_shipped() {
    let list = shipped("released.txt");
    let known = list.lines().find_map(|l| l.strip_prefix("versions ")).unwrap();
    let known: Vec<&str> = known.split(' ').collect();
    let notes = fs::read_to_string(repo("RELEASE_NOTES.md")).unwrap();
    let released = notes.lines().filter_map(|l| l.strip_prefix("## "));
    let settings = shipped("released-settings.json");
    // The notes of the version to come are written before the version is raised, and nothing of it was shipped yet.
    let parts = |v: &str| -> Vec<u64> { v.split('.').map(|n| n.parse().unwrap()).collect() };
    let now = parts(env!("CARGO_PKG_VERSION"));
    let before: Vec<&str> = released.filter(|v| parts(v) < now).collect();
    assert!(!before.is_empty(), "the notes name no older version");
    for version in before {
        assert!(settings.contains(&format!("\"{version}\"")), "{version}");
        assert!(
            known.contains(&version),
            "released.txt has nothing of {version}: run harness/claude/released.py for it, as CLAUDE.md says"
        );
    }
}

/// The script that adds a release names the same files with the same hashes as the engine does for its own harness.
#[test]
fn the_script_lists_a_release_as_the_engine_lists_its_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(repo("harness/claude"))
        .arg(dir.path())
        .status();
    assert!(copied.unwrap().success());
    let copy = dir.path().join("claude");
    fs::write(copy.join("released.txt"), "# Head.\n").unwrap();
    let o = Command::new("python3")
        .arg("-B")
        .arg(copy.join("released.py"))
        .arg("9.9.9")
        .arg(&copy)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let list = fs::read_to_string(copy.join("released.txt")).unwrap();
    assert!(list.starts_with("# Head.\nversions 9.9.9\n"), "{list}");
    let fx = Fx::new();
    let own = fx.must(&["harness", "check", "--json", "--files"]).json();
    let own = own["files"].as_object().unwrap();
    let settings = fs::read_to_string(copy.join("released-settings.json")).unwrap();
    assert!(settings.contains("9.9.9"));
    assert_eq!(list.lines().count() - 2, own.len());
    for line in list.lines().skip(2) {
        let (path, hash) = line.split_once(' ').unwrap();
        // The human's lines are left out of an agent file, so its hash is another one.
        let same = own[path] == hash;
        assert_eq!(same, !path.starts_with("agents/"), "{path}");
    }
}

/// A copy of the harness folder that a test may change.
fn harness_copy() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(repo("harness/claude"))
        .arg(dir.path())
        .status();
    assert!(copied.unwrap().success());
    let copy = dir.path().join("claude");
    (dir, copy)
}

fn put_file(root: &Path, rel: &str, text: &str) {
    let file = root.join(rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// The source folder has to be the engine's own, path by path, with no file more, and with its own lists.
#[test]
fn an_update_refuses_a_source_folder_with_one_file_or_line_more_or_with_texts_that_changed_places() {
    let fx = installed();
    let mine = "- My house rule.\n";
    put_file(&fx.root, ".claude/rules/house.md", mine);
    put_file(&fx.root, ".claude/skills/house/SKILL.md", mine);
    let before = tree(&fx);
    let sha = bf::util::sha256_hex(mine.as_bytes());
    let line_more = |copy: &Path, list: &str, line: String| {
        let text = fs::read_to_string(copy.join(list)).unwrap();
        fs::write(copy.join(list), text + &line).unwrap();
    };
    let spoil: [&dyn Fn(&Path); 6] = [
        &|copy| put_file(copy, "rules/house.md", "another\n"),
        &|copy| put_file(copy, "skills/house/SKILL.md", "another\n"),
        &|copy| {
            fs::copy(copy.join("rules/factory.md"), copy.join("ux/x.md")).unwrap();
            fs::write(copy.join("rules/factory.md"), "any text\n").unwrap();
        },
        &|copy| line_more(copy, "retired.txt", format!("rules/house.md {sha}\n")),
        &|copy| line_more(copy, "released.txt", format!("rules/factory.md {sha}\n")),
        &|copy| fs::remove_file(copy.join("ux/accessibility-checklist.md")).unwrap(),
    ];
    for (n, spoil) in spoil.iter().enumerate() {
        let (_dir, copy) = harness_copy();
        spoil(&copy);
        let (code, said) = installs(&fx, &copy, &["--update"]);
        assert_eq!(code, 2, "{n}: {said}");
        assert!(said.contains("not the one of the engine"), "{n}: {said}");
        assert!(tree(&fx) == before, "{n}");
    }
}

/// In a project that never had the harness every file is the person's, also one at the path of a shipped file.
#[test]
fn a_first_install_leaves_the_persons_files_at_the_paths_of_the_harness() {
    let fx = Fx::light_intent();
    let own = [
        ".claude/agents/reviewer.md",
        ".claude/skills/review-unit/SKILL.md",
        RULES,
    ];
    for rel in own {
        put_file(&fx.root, rel, "mine\n");
    }
    for options in [&[][..], &["--update"]] {
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        for rel in own {
            assert_eq!(fs::read_to_string(fx.root.join(rel)).unwrap(), "mine\n");
            assert!(!fx.root.join(format!("{rel}.bak")).exists());
            assert!(said.contains(&format!("left       {rel}")), "{said}");
        }
    }
}

/// A text of the earlier flow as the factory shipped it.
const OLD_SKILL: &str = include_str!("fixtures/skills_bf-commands_old.md");
const OLD_PATH: &str = ".claude/skills/bf-commands/SKILL.md";

#[test]
fn nothing_is_taken_out_through_a_linked_folder() {
    let fx = installed();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("SKILL.md"), OLD_SKILL).unwrap();
    let link = fx.root.join(".claude/skills/bf-commands");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    let claude = fx.root.join(".claude");
    crate::common::list_as_written(&claude, &["skills/bf-commands/SKILL.md".into()]);
    for options in [&[][..], &["--update"]] {
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        let text = fs::read_to_string(outside.path().join("SKILL.md"));
        assert_eq!(text.unwrap(), OLD_SKILL, "{said}");
    }
    assert_eq!(check(&fx)["current"], true, "what lies behind a link is no old file");
}

/// A file is taken out only for a text that the engine knows as released, in every mode, whatever the source folder says.
#[test]
fn a_file_is_taken_out_only_when_the_engine_knows_its_text_as_released() {
    let fx = installed();
    let mine = "- My house rule.\n";
    let sha = bf::util::sha256_hex(mine.as_bytes());
    let (_dir, copy) = harness_copy();
    for list in ["retired.txt", "released.txt"] {
        let text = fs::read_to_string(copy.join(list)).unwrap();
        let more = format!("rules/house.md {sha}\nrules/factory.md {sha}\n");
        fs::write(copy.join(list), text + &more).unwrap();
    }
    for rel in [".claude/rules/house.md", RULES] {
        put_file(&fx.root, rel, mine);
    }
    put_file(&fx.root, OLD_PATH, OLD_SKILL);
    let (code, said) = installs(&fx, &copy, &[]);
    assert_eq!(code, 0, "{said}");
    for rel in [".claude/rules/house.md", RULES] {
        assert_eq!(fs::read_to_string(fx.root.join(rel)).unwrap(), mine, "{said}");
    }
    assert!(!fx.root.join(OLD_PATH).exists(), "{said}");
    // One byte more is somebody's own.
    let own = format!("{OLD_SKILL}\n");
    for options in [&[][..], &["--update"]] {
        put_file(&fx.root, OLD_PATH, &own);
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        assert_eq!(fs::read_to_string(fx.root.join(OLD_PATH)).unwrap(), own);
    }
    // A folder that is no factory yet is told the same by the engine.
    fs::remove_dir_all(fx.root.join("factory")).unwrap();
    put_file(&fx.root, OLD_PATH, OLD_SKILL);
    let (code, said) = installs(&fx, &repo("harness/claude"), &[]);
    assert!(code == 0 && !fx.root.join(OLD_PATH).exists(), "{said}");
}

/// The settings that a release shipped.
fn settings_of(version: &str) -> Value {
    let all: Value = serde_json::from_str(&shipped("released-settings.json")).unwrap();
    let all = all.as_array().unwrap();
    let of = all.iter().find(|one| one["versions"].as_array().unwrap().contains(&json!(version)));
    of.unwrap()["settings"].clone()
}

/// An install of 0.1.5 loses what only the move of old runs used, without a question, also where the human gave the agent
/// another model. A file that somebody changed by hand waits for the answer. The installer takes no entry out of the settings, so
/// the allow rules of the command stay, and they allow nothing but its one sentence.
#[test]
fn an_update_takes_out_what_only_the_move_of_old_runs_used() {
    let fx = installed();
    let file = fx.root.join(".claude/settings.json");
    let read = || -> Value { serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap() };
    let of_the_move = |v: &Value| v.to_string().matches("bf oldrun").count();
    assert_eq!(of_the_move(&read()), 0);
    let gone = |rel: &str| !fx.root.join(rel).exists() && !fx.root.join(format!("{rel}.bak")).exists();
    for model in ["opus", "haiku"] {
        for (rel, text) in OF_THE_MOVE {
            put_file(&fx.root, rel, &text.replacen("\nmodel: opus\n", &format!("\nmodel: {model}\n"), 1));
        }
        fs::write(&file, settings_of("0.1.5").to_string()).unwrap();
        // The list of that install: what it lacks of today's settings nobody took out.
        let list = fx.root.join(".claude/.bf-harness");
        let mut v: Value = serde_json::from_str(&fs::read_to_string(&list).unwrap()).unwrap();
        v["version"] = json!("0.1.5");
        fs::write(&list, v.to_string()).unwrap();
        let rules = of_the_move(&read());
        assert!(rules > 0);
        let v = check(&fx);
        assert_eq!(v["retired_present"], json!(["agents/migrator.md", "skills/factory/rewritten-lines.md"]), "{v}");
        assert_eq!(v["changed_by_hand"], json!([]), "{v}");
        let said = update(&fx, &[]);
        assert!(!said.contains("ask once"), "{said}");
        for (rel, _) in OF_THE_MOVE {
            assert!(gone(rel), "{model} {rel}: {said}");
        }
        assert_eq!(of_the_move(&read()), rules, "{model}: {said}");
        assert_eq!(check(&fx)["current"], true, "{said}");
    }
    let (rel, text) = OF_THE_MOVE[0];
    let own = format!("{text}\nAsk me before each step.\n");
    put_file(&fx.root, rel, &own);
    common::list_as_written(&fx.root.join(".claude"), &["agents/migrator.md".into()]);
    let said = update(&fx, &[]);
    assert!(said.contains("ask once") && said.contains(rel), "{said}");
    assert_eq!(fs::read_to_string(fx.root.join(rel)).unwrap(), own);
}

/// A verification under way stops an update in every kind of folder.
#[test]
fn an_update_stops_in_a_workspace_with_an_ignored_folder_and_in_a_linked_worktree() {
    let line = |kind: &str| format!("{}\n", json!({"kind": kind, "n": 7}));
    let stops = |fx: &Fx, dir: &Path| {
        let tools = tempfile::tempdir().unwrap();
        let o = hermetic(Command::new("bash"))
            .args(["-c", "exec bash \"$0\" \"$@\" 2>&1"])
            .arg(repo("harness/claude/install.sh"))
            .args(["--update", "--engine"])
            .arg(release_like(tools.path()))
            .arg(dir)
            .env("BF_STATE_HOME", &fx.state_base)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&o.stdout).to_string();
        assert_eq!(o.status.code(), Some(2), "{said}");
        assert!(!dir.join(".claude/rules").exists(), "{said}");
        said
    };
    let log = |root: &Path, text: &str| {
        put_file(root, "factory/spaces/default/intents/one/log/events.jsonl", text)
    };

    let ignored = Fx::light_intent();
    fs::write(ignored.root.join(".git/info/exclude"), ".claude/\n").unwrap();
    let workspace = Fx::workspace_real(&["app"]);
    let linked = Fx::light_intent();
    linked.commit_all("all");
    let side = linked.root.parent().unwrap().join("side");
    git(&linked.root, &["worktree", "add", "-q", &side.to_string_lossy(), "-b", "side"]);
    let places = [
        (&ignored, ignored.root.clone()),
        (&workspace, workspace.root.clone()),
        (&linked, side),
    ];
    for (fx, dir) in &places {
        log(&fx.root, &line("verify.started"));
        let said = stops(fx, dir);
        assert!(said.contains("the verification V-7 is under way"), "{said}");
        // A log that does not read is not taken for one with nothing open.
        log(&fx.root, &(line("verify.started") + &line("verify.recorded") + "{\"kind\": \"ver"));
        let said = stops(fx, dir);
        assert!(said.contains("could not be read whole"), "{said}");
    }
}

/// The model of a role is the human's setting, so a change of it is no new question about a kept file.
#[test]
fn a_kept_agent_file_is_not_asked_about_again_after_a_change_of_its_model() {
    let fx = installed();
    let role = fx.root.join(".claude/agents/judge.md");
    let text = fs::read_to_string(&role).unwrap() + "\nMy own line.\n";
    fs::write(&role, &text).unwrap();
    update(&fx, &["--keep", "agents/judge.md"]);
    let other = text.replacen("model: opus\n", "model: haiku\n", 1);
    assert_ne!(other, text);
    fs::write(&role, &other).unwrap();
    assert_eq!(check(&fx)["current"], true, "{}", check(&fx));
    let said = update(&fx, &[]);
    assert!(!said.contains("ask once"), "{said}");
    assert_eq!(fs::read_to_string(&role).unwrap(), other);
}

#[test]
fn two_answers_for_one_file_are_refused() {
    let fx = installed();
    fs::write(fx.root.join(RULES), "mine\n").unwrap();
    let before = tree(&fx);
    for options in [
        ["--keep", RULES, "--replace", "rules/factory.md"],
        ["--replace", "settings.json", "--keep", "settings.json"],
    ] {
        let (code, said) = installs(&fx, &repo("harness/claude"), &options);
        assert_eq!(code, 2, "{said}");
        assert!(said.contains("with --keep and with --replace"), "{said}");
        assert!(tree(&fx) == before);
    }
}

/// A shipped file that an install put there and that is gone was deleted by somebody.
#[test]
fn a_deleted_file_stays_gone_until_the_human_answers() {
    let fx = installed();
    let files = [".claude/agents/reviewer.md", ".claude/settings.json"].map(|f| fx.root.join(f));
    for file in &files {
        fs::remove_file(file).unwrap();
    }
    let v = check(&fx);
    assert_eq!(v["changed_by_hand"], json!(["agents/reviewer.md"]), "{v}");
    for options in [&[][..], &["--update"]] {
        let (code, said) = installs(&fx, &repo("harness/claude"), options);
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("somebody deleted it") && said.contains("ask once"), "{said}");
        assert!(files.iter().all(|f| !f.exists()), "{said}");
    }
    let keep = ["--keep", "agents/reviewer.md", "--keep", "settings.json"];
    for options in [&keep[..], &[]] {
        let said = update(&fx, options);
        assert!(!said.contains("ask once"), "{said}");
        assert!(files.iter().all(|f| !f.exists()), "{said}");
        assert_eq!(check(&fx)["current"], true, "{}", check(&fx));
    }
    update(&fx, &["--replace", "agents/reviewer.md", "--replace", "settings.json"]);
    assert!(files.iter().all(|f| f.is_file()));
    assert_eq!(check(&fx)["current"], true);
}

fn old_panel(fx: &Fx) -> PathBuf {
    let claude = fx.root.join(".claude");
    for (rel, text) in OLD_PANEL {
        put_file(&claude, rel, text);
    }
    claude.join("skills/factory-panel")
}

/// The panel is a plugin now. Its old copy is taken out with no question and no copy, and neither the installer nor the
/// check then speaks of files that somebody deleted.
#[test]
fn an_update_takes_the_old_panel_out_when_nobody_changed_it() {
    let fx = installed();
    let folder = old_panel(&fx);
    let paths = OLD_PANEL.map(|(rel, _)| rel);
    // The list as the installer of an earlier version left it.
    let list = fx.root.join(".claude/.bf-harness");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&list).unwrap()).unwrap();
    let files = v["files"].as_array_mut().unwrap();
    files.extend(OLD_PANEL.map(|(rel, text)| json!({"path": rel, "sha256": bf::util::sha256_hex(text.as_bytes())})));
    fs::write(&list, v.to_string()).unwrap();
    let before = check(&fx);
    assert_eq!(before["retired_present"], json!(paths), "{before}");
    assert_eq!(before["changed_by_hand"], json!([]), "{before}");
    let said = update(&fx, &[]);
    assert!(!folder.exists(), "{said}");
    assert!(!said.contains("by hand") && !said.contains("ask once"), "{said}");
    for run in 0..2 {
        let after = check(&fx);
        assert_eq!(after["current"], true, "{run}: {after}");
        for list in ["missing", "changed_by_hand", "retired_present"] {
            assert_eq!(after[list], json!([]), "{run}: {after}");
        }
        update(&fx, &[]);
    }
    // The removal stands on the list, so that it travels.
    let v: Value = serde_json::from_str(&fs::read_to_string(&list).unwrap()).unwrap();
    let removed = v["files"].as_array().unwrap().iter().filter(|e| e["removed"] == true);
    assert_eq!(removed.map(|e| e["path"].as_str().unwrap()).collect::<Vec<_>>(), paths);
}

/// A panel that somebody changed or added to stays whole. The row, the closing list and the check name it each time, because it
/// wins over the plugin, and no session is told at its start that the harness is behind.
#[test]
fn an_old_panel_with_a_change_stays_whole_until_the_human_says_replace() {
    let fx = installed();
    let folder = old_panel(&fx);
    let (changed, mine) = (OLD_PANEL[1].0, "{\"modules\": []}\n");
    let stays = |said: &str, name: &str| {
        let line: Vec<&str> = said.lines().filter(|l| l.contains("skills/factory-panel")).collect();
        assert_eq!(line.len(), 2, "{said}");
        assert!(line[0].contains(name) && line[0].contains("the whole folder stays"), "{said}");
        assert!(line[1].starts_with("Left too:") && line[1].contains(name), "{said}");
        assert!(line[1].contains("wins over the installed plugin"), "{said}");
        assert!(folder.join(".claude-plugin/plugin.json").is_file(), "{said}");
        let v = check(&fx);
        assert_eq!((&v["current"], &v["changed_by_hand"]), (&json!(false), &json!([])), "{v}");
        assert_eq!(v["old_panel"], json!([format!("skills/factory-panel/{name}")]), "{v}");
        let text = fx.must(&["harness", "check"]).stdout;
        assert!(text.contains("wins over the installed plugin") && text.contains(name), "{text}");
        assert!(!text.contains("--update"), "an update settles nothing here: {text}");
        let start = json!({"session_id": "s", "hook_event_name": "SessionStart", "source": "startup",
            "cwd": fx.root.to_string_lossy()});
        let start = fx.bf_stdin(&fx.root, &["hook", "start"], &start.to_string());
        assert!(!start.stdout.contains("is out of date"), "{}", start.all());
    };
    put_file(&folder, "notes.txt", "mine\n");
    stays(&update(&fx, &[]), "notes.txt");
    fs::remove_file(folder.join("notes.txt")).unwrap();
    put_file(&fx.root.join(".claude"), changed, mine);
    for _ in 0..2 {
        stays(&update(&fx, &[]), "hooks/hooks.json");
    }
    let said = update(&fx, &["--replace", changed]);
    assert!(!folder.join(".claude-plugin").exists() && !folder.join("hooks/hooks.json").exists(), "{said}");
    assert_eq!(fs::read_to_string(folder.join("hooks/hooks.json.bak")).unwrap(), mine);
    // What is left is the copy alone, and it blocks nothing.
    assert!(!update(&fx, &[]).contains("skills/factory-panel"));
    assert_eq!(check(&fx)["current"], true);
}

/// A link is never taken out. The refusal comes before the first change, so that no half of a panel is left.
#[test]
fn an_answer_to_replace_a_linked_file_of_the_old_panel_is_refused_before_anything_is_taken_out() {
    let fx = installed();
    let folder = old_panel(&fx);
    let linked = folder.join("hooks/hooks.json");
    let target = fx.root.join("mine.json");
    fs::rename(&linked, &target).unwrap();
    std::os::unix::fs::symlink(&target, &linked).unwrap();
    // Something else to update, which a refusal leaves too.
    fs::write(fx.root.join(RULES), OLD_RULES).unwrap();
    let (code, said) = installs(&fx, &repo("harness/claude"), &["--replace", OLD_PANEL[1].0]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("symbolic link"), "{said}");
    assert!(folder.join(".claude-plugin/plugin.json").is_file(), "{said}");
    assert!(linked.is_symlink() && target.is_file(), "{said}");
    assert_eq!(fs::read_to_string(fx.root.join(RULES)).unwrap(), OLD_RULES);
    // With no answer the folder stays, as any changed one.
    let said = update(&fx, &[]);
    assert!(said.contains("the whole folder stays"), "{said}");
    assert!(linked.is_symlink() && folder.join(".claude-plugin/plugin.json").is_file());
}

fn pipe(at: &Path) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    assert!(Command::new("mkfifo").arg(at).status().unwrap().success());
}

/// The installer under a limit: a test of something that must not wait has to end when it does.
fn installs_in_time(fx: &Fx, options: &[&str]) -> (i32, String) {
    let (done, comes) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| done.send(installs(fx, &repo("harness/claude"), options)).unwrap());
        let found = comes.recv_timeout(std::time::Duration::from_secs(60));
        if found.is_err() {
            eprintln!("the installer waits for a named pipe");
            std::process::exit(1);
        }
        found.unwrap()
    })
}

/// Nobody writes into the pipes of this test, so whatever opens one waits for good.
#[test]
fn a_named_pipe_in_the_old_panel_holds_nothing_up_and_the_folder_stays() {
    let fx = installed();
    let folder = old_panel(&fx);
    for (rel, is_shipped) in [("mine", false), ("hooks/hooks.json", true)] {
        let at = folder.join(rel);
        let _ = fs::remove_file(&at);
        pipe(&at);
        let (code, said) = installs_in_time(&fx, &["--update"]);
        assert!(code == 0 && said.contains(rel) && said.contains("the whole folder stays"), "{said}");
        let name = format!("skills/factory-panel/{rel}");
        let (code, said) = installs_in_time(&fx, &["--replace", &name]);
        assert_eq!(code, 2, "{said}");
        assert!(!is_shipped || said.contains("no ordinary file"), "{said}");
        assert!(at.exists() && folder.join(".claude-plugin/plugin.json").is_file(), "{said}");
        fs::remove_file(&at).unwrap();
    }
    // One under the name of a copy is looked into by nobody either, also when a changed file beside it is replaced.
    pipe(&folder.join("hooks/hooks.json.bak"));
    put_file(&fx.root.join(".claude"), OLD_PANEL[1].0, "{}\n");
    let (code, said) = installs_in_time(&fx, &["--replace", OLD_PANEL[1].0]);
    assert!(code == 0 && folder.join("hooks/hooks.json.bak.1").is_file(), "{said}");
    // The same at the path of a file that the installer writes.
    let rules = fx.root.join(RULES);
    fs::remove_file(&rules).unwrap();
    pipe(&rules);
    fs::remove_file(fx.root.join(".claude/.bf-harness")).unwrap();
    let (code, said) = installs_in_time(&fx, &[]);
    assert!(code == 1 && said.contains("no ordinary file stands there"), "{said}");
}

#[test]
fn an_empty_folder_that_a_person_made_in_the_old_panel_stays() {
    let fx = installed();
    let folder = old_panel(&fx);
    let mine = [folder.join("mine/deep"), folder.join("hooks/mine")];
    for dir in &mine {
        fs::create_dir_all(dir).unwrap();
    }
    for _ in 0..2 {
        let said = update(&fx, &[]);
        assert!(mine.iter().all(|dir| dir.is_dir()), "{said}");
        assert!(!folder.join(".claude-plugin").exists() && !folder.join("hooks/hooks.json").exists(), "{said}");
    }
    // Also when nothing else is there any more.
    fs::remove_dir_all(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    update(&fx, &[]);
    assert!(folder.is_dir());
}

/// A person who runs the installer reads nothing that is meant for a session, and is told what to do about what was left.
#[test]
fn a_person_is_spoken_to_as_a_person_and_a_session_as_a_session() {
    let fx = installed();
    fs::write(fx.root.join(RULES), "mine\n").unwrap();
    old_panel(&fx);
    put_file(&fx.root.join(".claude"), OLD_PANEL[1].0, "{}\n");
    let of = |is_session| {
        let (code, said) = installs_for(&fx, &repo("harness/claude"), &[], is_session);
        assert_eq!(code, 0, "{said}");
        said
    };
    let (person, session) = (of(false), of(true));
    for words in ["For a session that ran", "the human", "Say so"] {
        // The text of a file that is shown in a difference stands behind four spaces.
        let mut own = person.lines().filter(|l| !l.starts_with("    "));
        assert!(!own.any(|l| l.contains(words)), "{words}: {person}");
    }
    for words in ["--replace <file>", "--keep <file>", "Delete the folder", "Next: "] {
        assert!(person.contains(words), "{words}: {person}");
    }
    for words in ["For a session that ran", "Show the human the difference", "ask the human", "Show the human the files"] {
        assert!(session.contains(words), "{words}: {session}");
    }
}
