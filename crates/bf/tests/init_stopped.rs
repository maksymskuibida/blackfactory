//! `bf init` that is stopped before its end leaves no project, and the next one ends as if nothing had been.

use crate::common::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A folder beside the project of the fixture, with a repository in it unless a workspace is to be made there.
fn a_folder(fx: &Fx, name: &str, workspace: bool) -> PathBuf {
    let dir = fx.root.parent().unwrap().join(name);
    fs::create_dir_all(&dir).unwrap();
    if !workspace {
        git(&dir, &["init", "-q", "-b", "main"]);
    }
    dir
}

fn init(fx: &Fx, dir: &Path, workspace: bool) -> Out {
    let args = ["init", "--workspace"];
    fx.bf_in(dir, &args[..1 + usize::from(workspace)])
}

fn state_of(fx: &Fx, dir: &Path) -> PathBuf {
    let config = fs::read_to_string(dir.join("factory/config.toml")).unwrap();
    let config: toml::Table = toml::from_str(&config).unwrap();
    fx.state_base.join(config["project_id"].as_str().unwrap())
}

/// The files of the project and its state folder by name. The text is given where it is the same in every project.
fn all_files(fx: &Fx, dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let state = state_of(fx, dir);
    for (name, top) in [("factory", dir.join("factory")), (".bf", dir.join(".bf")), ("state", state)] {
        let mut stack = vec![top.clone()];
        while let Some(at) = stack.pop() {
            for e in fs::read_dir(&at).unwrap().map(|e| e.unwrap().path()) {
                if e.is_dir() {
                    stack.push(e);
                    continue;
                }
                let of = format!("{name}/{}", e.strip_prefix(&top).unwrap().display());
                // The session of a command that looked at the project.
                if of.contains("session") {
                    continue;
                }
                let is_same = of.starts_with("factory/policy") || of == "factory/workspace.toml";
                let text = if is_same { fs::read_to_string(&e).unwrap() } else { String::new() };
                out.insert(of, text);
            }
        }
    }
    let ignored = fs::read_to_string(dir.join(".gitignore")).unwrap();
    out.insert(".gitignore".into(), ignored);
    out
}

fn init_lines(dir: &Path) -> usize {
    let log = fs::read_to_string(dir.join("factory/spaces/log/events.jsonl")).unwrap();
    log.lines().filter(|l| l.contains("\"project.init\"")).count()
}

/// What `bf init` does, step by step from the last to the first. Each entry takes one step back.
const STEPS: [&str; 9] =
    ["config", "guard", "advice", "policy", "head", "log", "key", "ignored", "half a config"];

fn undo(step: &str, dir: &Path, state: &Path) {
    let gone = |at: PathBuf| fs::remove_file(at).unwrap();
    match step {
        "config" => fs::rename(dir.join("factory/config.toml"), dir.join(".bf/config.toml.new")).unwrap(),
        "guard" => {
            gone(dir.join(".bf/guard.json"));
            gone(state.join("guard.gen"));
        }
        "advice" => gone(dir.join("factory/policy.md")),
        "policy" => gone(dir.join("factory/policy.toml")),
        "head" => {
            gone(state.join("workspace.head.json"));
            gone(state.join("workspace.replay"));
        }
        "log" => fs::remove_dir_all(dir.join("factory/spaces/log")).unwrap(),
        "key" => fs::remove_dir_all(state).unwrap(),
        "ignored" => gone(dir.join(".gitignore")),
        "half a config" => fs::write(dir.join(".bf/config.toml.new"), "project = \"x\"\nproject_id = \"12").unwrap(),
        other => panic!("{other}"),
    }
}

fn a_stop_after_each_step_is_gone_over(workspace: bool) {
    let fx = Fx::new();
    let whole = a_folder(&fx, "whole", workspace);
    let first = init(&fx, &whole, workspace);
    assert_eq!(first.code, 0, "{}", first.all());
    let wanted = all_files(&fx, &whole);
    assert_eq!(wanted.contains_key("factory/workspace.toml"), workspace);
    for n in 1..=STEPS.len() {
        let step = STEPS[n - 1];
        let name = format!("stopped{n}");
        let dir = a_folder(&fx, &name, workspace);
        assert_eq!(init(&fx, &dir, workspace).code, 0);
        let state = state_of(&fx, &dir);
        for step in &STEPS[..n] {
            undo(step, &dir, &state);
        }
        let o = fx.bf_in(&dir, &["status"]);
        assert!(o.code != 0 && !o.all().contains("reader"), "{step}: {}", o.all());
        // Nobody has to say again that it is a workspace.
        let again = init(&fx, &dir, false);
        assert_eq!(again.code, 0, "{step}: {}", again.all());
        assert_eq!(again.stdout, first.stdout.replace("whole", &name), "{step}");
        assert_eq!(all_files(&fx, &dir), wanted, "{step}");
        assert_eq!(init_lines(&dir), 1, "{step}");
        assert_eq!(state_of(&fx, &dir) == state, step != "half a config", "{step}");
        let o = fx.bf_in(&dir, &["log", "verify"]);
        assert_eq!(o.code, 0, "{step}: {}", o.all());
        let o = fx.bf_in(&dir, &["doctor"]);
        assert!(o.stdout.contains("This machine holds the project's key"), "{step}: {}", o.all());
    }
}

#[test]
fn a_project_whose_init_was_stopped_after_any_step_is_made_by_the_next() {
    a_stop_after_each_step_is_gone_over(false);
}

#[test]
fn a_workspace_whose_init_was_stopped_after_any_step_stays_a_workspace() {
    a_stop_after_each_step_is_gone_over(true);
}

/// The command itself ends early here, so this holds the order of its steps too.
#[test]
fn an_init_that_fails_on_the_way_leaves_no_project_and_the_next_one_ends_well() {
    let fx = Fx::new();
    let whole = a_folder(&fx, "whole", false);
    assert_eq!(init(&fx, &whole, false).code, 0);
    let wanted = all_files(&fx, &whole);
    // A folder where a file is to be written, or a file where a folder is to be made.
    let in_the_way = [
        ("factory/spaces/log", false),
        (".bf/guard.json", true),
        (".bf/config.toml.new", true),
        (".bf/init.new", true),
        ("factory/config.toml", true),
    ];
    for (n, (at, is_dir)) in in_the_way.into_iter().enumerate() {
        let dir = a_folder(&fx, &format!("way{n}"), false);
        let at = dir.join(at);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        match is_dir {
            true => fs::create_dir_all(at.join("x")).unwrap(),
            false => fs::write(&at, "").unwrap(),
        }
        let o = init(&fx, &dir, false);
        assert!(o.code != 0, "{}: {}", at.display(), o.all());
        assert!(!dir.join("factory/config.toml").is_file(), "{}", at.display());
        match is_dir {
            true => fs::remove_dir_all(&at).unwrap(),
            false => fs::remove_file(&at).unwrap(),
        }
        let o = init(&fx, &dir, false);
        assert_eq!(o.code, 0, "{}: {}", at.display(), o.all());
        assert!(o.stdout.contains("initialised way"), "{}", o.all());
        assert_eq!(all_files(&fx, &dir), wanted, "{}", at.display());
    }
}

#[test]
fn a_clone_without_the_key_is_a_reader_and_a_stopped_init_beside_it_is_not() {
    let fx = Fx::new();
    let made = a_folder(&fx, "made", false);
    assert_eq!(init(&fx, &made, false).code, 0);
    git(&made, &["add", "-A"]);
    git(&made, &["commit", "-q", "-m", "a project"]);
    let clone = made.with_file_name("clone");
    git(&made, &["clone", "-q", ".", clone.to_str().unwrap()]);
    // Both lose the key. Only the clone holds the file that says that there is a project.
    let stopped = a_folder(&fx, "stopped", false);
    assert_eq!(init(&fx, &stopped, false).code, 0);
    for dir in [&made, &stopped] {
        fs::remove_dir_all(state_of(&fx, dir)).unwrap();
    }
    for step in ["config", "guard", "advice", "policy", "log"] {
        if step == "guard" {
            fs::remove_file(stopped.join(".bf/guard.json")).unwrap();
        } else {
            undo(step, &stopped, Path::new("/nowhere"));
        }
    }
    let config = fs::read(clone.join("factory/config.toml")).unwrap();
    for _ in 0..2 {
        let o = init(&fx, &clone, false);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(o.stdout.contains("it is a reader"), "{}", o.all());
        assert!(!state_of(&fx, &clone).join("key").exists());
    }
    assert_eq!(fs::read(clone.join("factory/config.toml")).unwrap(), config);
    let o = init(&fx, &stopped, false);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("reader"), "{}", o.all());
    assert!(state_of(&fx, &stopped).join("key").exists());
}

#[test]
fn files_that_were_there_before_a_stopped_init_stay_as_they_are() {
    let fx = Fx::new();
    let dir = a_folder(&fx, "own", false);
    fs::create_dir_all(dir.join("factory")).unwrap();
    let own = [
        ("factory/policy.toml", "[repo]\nsync = \"ask\"\n"),
        ("factory/policy.md", "# Mine\n"),
        ("factory/config.toml.new", "mine"),
        (".gitignore", "target"),
    ];
    for (at, text) in own {
        fs::write(dir.join(at), text).unwrap();
    }
    let o = fx.bf_in(&dir, &["init", "--name", "chosen"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let state = state_of(&fx, &dir);
    // The policy came from elsewhere, so this machine notes its own programs, also when the next command ends the start.
    assert!(state.join("programs.json").exists());
    undo("config", &dir, &state);
    let o = init(&fx, &dir, false);
    assert!(o.stdout.contains("initialised chosen"), "{}", o.all());
    assert!(state.join("programs.json").exists());
    for (at, text) in own {
        let now = fs::read_to_string(dir.join(at)).unwrap();
        let wanted = if at == ".gitignore" { "target\n.bf/\n" } else { text };
        assert_eq!(now, wanted, "{at}");
    }
    assert!(!fs::read_to_string(dir.join("factory/spaces/log/events.jsonl")).unwrap().contains("policy.toml"));
}

/// A folder that holds the log of a project and not its config file is refused, and nothing is made.
#[test]
fn a_project_that_lost_its_config_is_never_taken_for_a_new_one() {
    let fx = Fx::new();
    for (n, workspace) in [false, true].into_iter().enumerate() {
        // The state folder is there or lost, or a clone of the same name has the log and no config.
        for how in ["lost", "lost with its state", "clone", "a foreign id"] {
            let at = format!("{}{n}", how.replace(' ', "-"));
            let mut dir = a_folder(&fx, &at, workspace);
            assert_eq!(init(&fx, &dir, workspace).code, 0);
            let state = state_of(&fx, &dir);
            fs::remove_file(dir.join("factory/config.toml")).unwrap();
            match how {
                "lost with its state" => fs::remove_dir_all(&state).unwrap(),
                "clone" => {
                    git(&dir, &["add", "-A"]);
                    git(&dir, &["commit", "-q", "-m", "no config"]);
                    let to = dir.parent().unwrap().join(format!("other{n}")).join(&at);
                    git(&dir, &["clone", "-q", ".", to.to_str().unwrap()]);
                    dir = to;
                }
                "a foreign id" => {
                    let text = "project = \"x\"\nproject_id = \"0123456789abcdef\"\n";
                    fs::write(dir.join(".bf/config.toml.new"), text).unwrap();
                }
                _ => {}
            }
            let states = || fs::read_dir(&fx.state_base).unwrap().count();
            let log = fs::read(dir.join("factory/spaces/log/events.jsonl")).unwrap();
            let before = states();
            for args in [&["init"][..], &["init", "--workspace"], &["init", "--new-key"]] {
                let o = fx.bf_in(&dir, args);
                assert_eq!(o.code, 2, "{at} {args:?}: {}", o.all());
                assert!(o.all().contains("but not its file `factory/config.toml`"), "{}", o.all());
            }
            assert_eq!(states(), before, "{at}");
            assert!(!dir.join("factory/config.toml").exists(), "{at}");
            assert_eq!(fs::read(dir.join("factory/spaces/log/events.jsonl")).unwrap(), log);
        }
    }
}

/// The log of an intent alone says it too.
#[test]
fn a_project_with_only_the_log_of_an_intent_and_no_config_is_refused() {
    let fx = Fx::new();
    let dir = a_folder(&fx, "intents", false);
    let log = dir.join("factory/spaces/default/intents/one/log");
    fs::create_dir_all(&log).unwrap();
    fs::write(log.join("events.jsonl"), "{}\n").unwrap();
    let o = init(&fx, &dir, false);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!dir.join(".bf").exists() && !dir.join(".gitignore").exists());
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_to_no_file_yet_stays_a_link() {
    let fx = Fx::new();
    let dir = a_folder(&fx, "links", true);
    let away = a_folder(&fx, "away", true);
    fs::create_dir_all(dir.join("factory")).unwrap();
    let names = ["config.toml", "workspace.toml", "policy.toml"];
    for name in names {
        std::os::unix::fs::symlink(Path::new("../../away").join(name), dir.join("factory").join(name)).unwrap();
    }
    let o = init(&fx, &dir, true);
    assert_eq!(o.code, 0, "{}", o.all());
    for name in names {
        assert!(dir.join("factory").join(name).is_symlink() && away.join(name).is_file(), "{name}");
    }
    assert!(init(&fx, &dir, true).stdout.contains("already initialised"));
}

/// `/dev/shm` is a disk of its own on Linux.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_of_the_project_may_lie_on_another_disk() {
    use std::os::unix::fs::MetadataExt;
    let fx = Fx::new();
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let dev = |p: &Path| fs::metadata(p).unwrap().dev();
    if dev(other.path()) == dev(&fx.root) {
        return;
    }
    for name in [".bf", "factory"] {
        for workspace in [false, true] {
            let at = format!("disk{}{workspace}", name.replace('.', "-"));
            let dir = a_folder(&fx, &at, workspace);
            let there = other.path().join(&at);
            fs::create_dir(&there).unwrap();
            std::os::unix::fs::symlink(&there, dir.join(name)).unwrap();
            let o = init(&fx, &dir, workspace);
            assert_eq!(o.code, 0, "{at}: {}", o.all());
            assert!(dir.join("factory/config.toml").is_file(), "{at}");
            assert!(!dir.join(".bf/config.toml.new").exists() && !dir.join(".bf/init.new").exists());
            let o = init(&fx, &dir, workspace);
            assert!(o.stdout.contains("already initialised"), "{at}: {}", o.all());
        }
    }
}
