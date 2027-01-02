//! An update of the harness changes no product: a verification and a security pass from before it still stand. Only a text
//! that a release shipped is left out. Whatever the project or a person wrote below `.claude` counts.

use crate::common::*;
use crate::harness_update::{installed, shipped, update, OLD_ROLE, OLD_RULES, RULES};
use crate::security_pass::{told, DESIGN, PASS};
use crate::verify_final::{approve, records, verified};
use bf::facts::gather::{gather, Want};
use bf::flow::decide::{decide, Standing};
use bf::statecache::Cx;
use serde_json::{json, Value};
use std::fs;

const SETTINGS: &str = ".claude/settings.json";
const LIST: &str = ".claude/.bf-harness";
const ROLE: &str = ".claude/agents/implementer.md";

fn put(fx: &Fx, rel: &str, text: &str) {
    let path = fx.root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The settings that the oldest release shipped, with a rule, a hook and a status line of the project's own.
fn old_settings() -> Value {
    let all: Value = serde_json::from_str(&shipped("released-settings.json")).unwrap();
    with_own(all[0]["settings"].clone())
}

fn with_own(mut settings: Value) -> Value {
    let add = |list: &mut Value, one: Value| list.as_array_mut().unwrap().push(one);
    add(&mut settings["permissions"]["allow"], json!("Bash(make *)"));
    add(&mut settings["hooks"]["Stop"], json!({"hooks": [{"type": "command", "command": "make lint"}]}));
    settings["statusLine"] = json!({"type": "command", "command": "my-line"});
    settings
}

fn new_settings() -> Value {
    with_own(serde_json::from_str(&shipped("settings.fragment.json")).unwrap())
}

fn on_haiku(role: &str) -> String {
    let lines = role.lines().map(|l| match l.starts_with("model:") {
        true => "model: haiku\n".to_string(),
        false => format!("{l}\n"),
    });
    lines.collect()
}

/// A design that is approved, a harness with texts of old releases, and a verification and a clean security pass on it.
fn checked(fx: Fx) -> Fx {
    let p = fx.project();
    records(&p, DESIGN);
    put(&fx, "label.txt", "Buy");
    put(&fx, RULES, OLD_RULES);
    put(&fx, ROLE, &on_haiku(OLD_ROLE));
    put(&fx, SETTINGS, &old_settings().to_string());
    put(&fx, LIST, "{}");
    fx.commit_all("before");
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, PASS);
    fx.must(&["check", "security", "clean", "--saw", "All of it."]);
    assert!(stands(&fx));
    fx
}

fn standing(fx: &Fx) -> Standing {
    let g = gather(&mut Cx::new(&fx.project()), None, Want { content: true }).unwrap();
    decide(&g.input())
}

/// Whether the verification and the security pass stand, which is the same in every case here.
fn stands(fx: &Fx) -> bool {
    let is_current = standing(fx).verification.unwrap().current;
    assert_eq!(is_current, told(fx).is_none());
    is_current
}

fn update_by_hand(fx: &Fx) {
    put(fx, RULES, &shipped("rules/factory.md"));
    put(fx, ROLE, &on_haiku(&shipped("agents/implementer.md")));
    put(fx, SETTINGS, &serde_json::to_string_pretty(&new_settings()).unwrap());
    put(fx, LIST, "{\"files\": []}");
}

#[test]
fn the_installers_update_makes_no_pass_older_and_the_final_gate_opens() {
    let fx = checked(installed());
    let head = git(&fx.root, &["rev-parse", "HEAD"]).trim()[..12].to_string();
    let said = update(&fx, &[]);
    // Nothing is deleted by hand here: the settings stood in the commit, so the installer leaves no copy of them.
    assert!(said.contains(&format!("git show {head}:./{SETTINGS}")), "{said}");
    assert!(copies(&fx).is_empty(), "{:?}", copies(&fx));
    assert!(stands(&fx), "also before the update is committed");
    fx.commit_all("harness");
    assert!(stands(&fx));
    let p = fx.project();
    approve(&fx, &p, "done", "final");
    // The line names the files that were verified and the commit of now, so an engine that compares the hashes alone
    // finds the approval as good as this one does.
    let lines = fx.intent_log_lines();
    let of = |kind: &str| lines.iter().rev().find(|l| l["kind"] == kind).unwrap()["content"]["repos"][0].clone();
    let (gate, verified) = (of("gate.opened"), of("verify.recorded"));
    assert_eq!(gate["files_hash"], verified["files_hash"]);
    assert_eq!(gate["commit"], git(&fx.root, &["rev-parse", "HEAD"]).trim());
    assert_ne!(gate["commit"], verified["commit"]);
}

fn copies(fx: &Fx) -> Vec<String> {
    let all = git(&fx.root, &["ls-files", "-o", "-c", "--", ".claude"]);
    all.lines().filter(|l| l.contains(".bak")).map(String::from).collect()
}

/// What no commit holds would be lost, so it gets its copy. The copy is a file of the project, and it counts.
#[test]
fn settings_that_no_commit_holds_get_a_copy_that_counts() {
    let fx = checked(installed());
    let text = old_settings().to_string() + "\n";
    put(&fx, SETTINGS, &text);
    update(&fx, &[]);
    let copy = [SETTINGS, ".bak"].concat();
    assert_eq!(copies(&fx), std::slice::from_ref(&copy));
    assert_eq!(fs::read_to_string(fx.root.join(&copy)).unwrap(), text);
    assert!(!stands(&fx));
    fs::remove_file(fx.root.join(&copy)).unwrap();
    assert!(stands(&fx));
    // Staged is not committed, and a file that git was told to forget is not tracked.
    for args in [&["add", SETTINGS][..], &["rm", "-q", "--cached", SETTINGS]] {
        // The installer's list goes back too: by that of an update, the rules that are missing were taken out by hand.
        git(&fx.root, &["checkout", "-q", "HEAD", "--", ".claude"]);
        if args[0] == "add" {
            put(&fx, SETTINGS, &text);
        }
        git(&fx.root, args);
        update(&fx, &[]);
        assert_eq!(copies(&fx), std::slice::from_ref(&copy), "{args:?}");
        fs::remove_file(fx.root.join(&copy)).unwrap();
    }
}

#[test]
fn an_update_between_the_page_and_the_yes_leaves_the_yes_good() {
    let fx = checked(Fx::light_intent());
    let p = fx.project();
    bf::flowcmd::gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    bf::run::page_set(&p, "gate-done", "https://example.com/pages/done").unwrap();
    update_by_hand(&fx);
    fx.commit_all("harness");
    assert_eq!(fx.human("Yes, I approve the gate done as it stands.").code, 0);
    fx.must(&["word", "--quote", "I approve the gate done as it stands", "--gate", "done"]);
    assert!(standing(&fx).finished);
}

#[test]
fn a_change_that_no_release_made_counts() {
    let fx = checked(Fx::light_intent());
    update_by_hand(&fx);
    fx.commit_all("harness");
    assert!(stands(&fx));
    let own = |change: &dyn Fn(&mut Value)| {
        let mut settings = new_settings();
        change(&mut settings);
        settings.to_string()
    };
    let hand = [shipped("rules/factory.md"), "A line.\n".into()].concat();
    let sha = bf::util::sha256_hex(hand.as_bytes());
    let role = on_haiku(&shipped("agents/implementer.md"));
    let cases = [
        ("the product", "label.txt", "Order".to_string()),
        ("a harness file with a line of the project", RULES, hand.clone()),
        ("a text of a release at another path", ".claude/rules/other.md", OLD_RULES.to_string()),
        ("another file", ".claude/skills/ours/SKILL.md", "Ours.\n".to_string()),
        ("the model that the person set", ROLE, role.replace("haiku", "opus")),
        ("a role with another instruction", ROLE, format!("{role}More.\n")),
        ("a rule of the person's own", SETTINGS, own(&|s| {
            s["permissions"]["allow"].as_array_mut().unwrap().push(json!("Bash(rm *)"));
        })),
        ("a hook of the factory that was taken out", SETTINGS, own(&|s| {
            s["hooks"].as_object_mut().unwrap().remove("PreToolUse");
        })),
        ("a hook of the factory that was changed", SETTINGS, own(&|s| {
            s["hooks"]["PreToolUse"][0]["matcher"] = json!("Bash");
        })),
        ("the status line", SETTINGS, own(&|s| s["statusLine"]["command"] = json!("other"))),
        ("another setting", SETTINGS, own(&|s| s["env"] = json!({"A": "b"}))),
        ("settings that are no JSON", SETTINGS, "{".to_string()),
    ];
    // Anybody can write this list, so a hash in it makes no text a shipped one.
    let list = json!({"version": "0.1.9", "files": [{"path": "rules/factory.md", "sha256": sha, "shipped": sha}]});
    put(&fx, LIST, &list.to_string());
    for (what, rel, text) in cases {
        let before = fs::read(fx.root.join(rel)).ok();
        put(&fx, rel, &text);
        assert!(!stands(&fx), "{what}");
        match before {
            Some(before) => fs::write(fx.root.join(rel), before).unwrap(),
            None => fs::remove_file(fx.root.join(rel)).unwrap(),
        }
        assert!(stands(&fx), "{what}, taken back");
    }
    // What only returns to a release is no change of the product, as the documentation says.
    let newest = json!("Bash(bf intent list *)");
    let without = own(&|s| s["permissions"]["allow"].as_array_mut().unwrap().retain(|rule| *rule != newest));
    assert_ne!(without, own(&|_| ()), "the rule is one that older releases did not have");
    for (rel, text) in [(SETTINGS, without), (SETTINGS, old_settings().to_string()), (RULES, OLD_RULES.to_string())] {
        let before = fs::read(fx.root.join(rel)).unwrap();
        put(&fx, rel, &text);
        assert!(stands(&fx), "{rel}");
        fs::write(fx.root.join(rel), before).unwrap();
    }
    // With the harness, the amount of what changed is that of the product alone.
    put(&fx, RULES, OLD_RULES);
    put(&fx, "label.txt", "Order");
    fx.commit_all("both");
    assert!(told(&fx).unwrap().contains("1 file changed since"), "{:?}", told(&fx));
}

#[cfg(unix)]
#[test]
fn another_mode_of_a_harness_file_counts() {
    use std::os::unix::fs::PermissionsExt;
    let fx = checked(Fx::light_intent());
    update_by_hand(&fx);
    for rel in [RULES, ROLE, SETTINGS] {
        let set = |mode| fs::set_permissions(fx.root.join(rel), fs::Permissions::from_mode(mode)).unwrap();
        set(0o755);
        assert!(!stands(&fx), "{rel}");
        set(0o644);
        assert!(stands(&fx), "{rel}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_the_place_of_a_harness_file_counts() {
    let fx = checked(Fx::light_intent());
    let path = fx.root.join(RULES);
    fs::remove_file(&path).unwrap();
    assert!(stands(&fx), "a text of a release that is gone is no product either");
    std::os::unix::fs::symlink("../../label.txt", &path).unwrap();
    assert!(!stands(&fx));
}

/// Git drops a tree that no commit holds, and another machine never had it. The commit of the record brings it back.
#[test]
fn a_record_whose_tree_is_gone_is_compared_by_its_commit() {
    let fx = checked(Fx::light_intent());
    update_by_hand(&fx);
    fx.commit_all("harness");
    git(&fx.root, &["prune", "--expire=now"]);
    assert!(stands(&fx));
    put(&fx, "label.txt", "Order");
    git(&fx.root, &["prune", "--expire=now"]);
    assert!(!stands(&fx));
}

/// The installer never touches a code repository of a workspace, so there such files are the product's.
#[test]
fn a_code_repository_of_a_workspace_counts_whole() {
    let fx = Fx::workspace(&["api"]).light();
    let p = fx.project();
    let dir = p.repos[0].path.clone();
    let put = |text: &str| {
        fs::create_dir_all(dir.join(".claude/rules")).unwrap();
        fs::write(dir.join(RULES), text).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "rules"]);
    };
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    put(OLD_RULES);
    let now = || bf::verify::content::started_content(&bf::verify::content::places_of(&p, &[]).unwrap()).unwrap();
    let was = now();
    put(&shipped("rules/factory.md"));
    let places = bf::verify::content::places_of(&p, &[]).unwrap();
    let mut named = now();
    bf::facts::product::name_as(&mut named, &was, &places);
    assert!(!named.same_as(&was));
}

/// A commit in the submodule `lib`, put into the index of the project.
fn library(fx: &Fx, text: &str) {
    let lib = fx.root.join("lib");
    fs::write(lib.join("code.txt"), text).unwrap();
    git(&lib, &["add", "-A"]);
    git(&lib, &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", text]);
    let id = git(&lib, &["rev-parse", "HEAD"]).trim().to_string();
    git(&fx.root, &["update-index", "--add", "--cacheinfo", &format!("160000,{id},lib")]);
}

/// The settings of a repository can tell git to pass over a submodule. Another commit of one is another product all the same.
#[test]
fn a_submodule_that_git_is_told_to_pass_over_counts_beside_an_update() {
    let fx = Fx::light_intent();
    let lib = fx.root.join("lib");
    fs::create_dir_all(&lib).unwrap();
    git(&lib, &["init", "-q"]);
    library(&fx, "one");
    put(&fx, ".gitmodules", "[submodule \"lib\"]\n\tpath = lib\n\turl = ./lib\n\tignore = all\n");
    let fx = checked(fx);
    let lists_it = |fx: &Fx| git(&fx.root, &["ls-files", "-s", "lib"]).starts_with("160000");
    assert!(lists_it(&fx));
    update_by_hand(&fx);
    fx.commit_all("harness");
    assert!(stands(&fx));
    library(&fx, "two");
    git(&fx.root, &["commit", "-q", "-m", "another lib"]);
    for (key, value) in [("submodule.lib.ignore", "all"), ("diff.ignoreSubmodules", "all"), ("diff.relative", "true")] {
        assert!(!stands(&fx), "before {key}");
        git(&fx.root, &["config", key, value]);
        assert!(!stands(&fx), "{key}");
    }
    let open = bf::flowcmd::gate::open(&mut Cx::new(&fx.project()), "done", "final", None);
    assert!(open.is_err(), "the final gate opened on a submodule that nobody verified");
    assert!(told(&fx).unwrap().contains("1 file changed since"), "{:?}", told(&fx));
}
