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

/// A project, and a place of each kind in which the commands find it and not the folder's own files.
fn nested_places(fx: &Fx, n: usize) -> [(&'static str, PathBuf); 3] {
    let at = |name: &str| a_folder(fx, &format!("{name}{n}"), false);
    let commit = |dir: &Path| git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let main = at("main");
    commit(&main);
    git(&main, &["worktree", "add", "-q", &format!("../tree{n}"), "-b", "tree"]);
    assert_eq!(init(fx, &main, false).code, 0);
    let (part, around) = (at("part"), at("around"));
    commit(&part);
    let part = part.to_str().unwrap();
    git(&around, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", part, "sub"]);
    assert_eq!(init(fx, &around, false).code, 0);
    let space = a_folder(fx, &format!("space{n}"), true);
    assert_eq!(init(fx, &space, true).code, 0);
    let inside = a_folder(fx, &format!("space{n}/inside"), false);
    [("worktree", main.with_file_name(format!("tree{n}"))), ("submodule", around.join("sub")), ("inside", inside)]
}

/// The config names a project of its own, whose key is there whenever the config is.
#[test]
fn a_nested_init_that_is_killed_leaves_no_config_without_its_key() {
    let fx = Fx::new();
    let points = ["config.half", "config.moved", "key.half", "key.ready", "key.moved", "project.ready", "project.moved", "policy.half"];
    for (n, at) in points.into_iter().enumerate() {
        for (kind, dir) in nested_places(&fx, n) {
            let o = fx.bf_env(&dir, &["init"], "", &[("BF_CRASH_AT", at)]);
            assert!(o.code != 0 && o.stderr.ends_with(&format!("{at}\n")), "{kind} {at}: {}", o.all());
            let is_there = dir.join("factory/config.toml").is_file();
            assert_eq!(is_there, ["project.moved", "policy.half"].contains(&at), "{kind} {at}");
            assert!(!is_there || state_of(&fx, &dir).join("key").is_file(), "{kind} {at}");
            let begun = fs::read_to_string(dir.join(".bf/config.toml.new")).ok();
            let o = init(&fx, &dir, false);
            assert_eq!(o.code, 0, "{kind} {at}: {}", o.all());
            assert!(state_of(&fx, &dir).join("key").is_file(), "{kind} {at}");
            // The next one goes on with the same id, and so with the same key.
            let config = fs::read_to_string(dir.join("factory/config.toml")).unwrap();
            assert!(begun.is_none_or(|b| b == config), "{kind} {at}");
            assert!(!dir.join(".bf/config.toml.new").exists(), "{kind} {at}");
        }
    }
}

/// The commands look elsewhere for the project there, so one of its own would never be found.
#[test]
fn a_nested_init_with_no_project_around_it_makes_nothing() {
    let fx = Fx::new();
    for (kind, dir) in nested_places(&fx, 0).into_iter().take(2) {
        let around = match kind {
            "worktree" => dir.with_file_name("main0"),
            _ => dir.parent().unwrap().to_path_buf(),
        };
        fs::remove_dir_all(around.join("factory")).unwrap();
        let states = || fs::read_dir(&fx.state_base).unwrap().count();
        let before = states();
        let o = init(&fx, &dir, false);
        assert_eq!(o.code, 2, "{kind}: {}", o.all());
        assert_four_parts(&o.stderr);
        assert_eq!(o.stderr.contains(&format!("Run `bf init` in {}", around.display())), kind == "worktree", "{}", o.all());
        assert_eq!(git(&dir, &["status", "--porcelain", "--ignored"]), "", "{kind}");
        assert!(!dir.join("factory").exists() && !dir.join(".bf").exists(), "{kind}");
        assert_eq!(states(), before, "{kind}");
        // The step that is named for a worktree works.
        if kind == "worktree" {
            assert_eq!(init(&fx, &around, false).code, 0);
            assert_eq!(fx.bf_in(&dir, &["status"]).code, 0);
        }
    }
}

const HALF_MADE: &str = "was stopped here before it made the key";

/// What an earlier version left when it was stopped before the key.
fn half_made(fx: &Fx, name: &str, workspace: bool) -> PathBuf {
    let dir = a_folder(fx, name, workspace);
    assert_eq!(init(fx, &dir, workspace).code, 0);
    fs::remove_dir_all(state_of(fx, &dir)).unwrap();
    fs::remove_file(dir.join(".bf/guard.json")).unwrap();
    fs::remove_dir_all(dir.join("factory/spaces/log")).unwrap();
    dir
}

#[test]
fn the_doctor_names_a_half_made_project_once_and_its_way_out_works() {
    let fx = Fx::new();
    for (n, workspace) in [false, true].into_iter().enumerate() {
        let dir = half_made(&fx, &format!("half{n}"), workspace);
        for key in ["", "another"] {
            let o = fx.bf_env(&dir, &["doctor"], "", &[("BF_PROJECT_KEY", key)]);
            assert_eq!(o.code, 0, "{}", o.all());
            assert_eq!(o.stdout.matches(HALF_MADE).count(), 1, "{}", o.all());
        }
        fs::rename(dir.join("factory/config.toml"), dir.join("old-config.toml")).unwrap();
        assert_eq!(init(&fx, &dir, workspace).code, 0);
        let o = fx.bf_in(&dir, &["doctor"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(o.stdout.contains("This machine holds the project's key") && !o.stdout.contains(HALF_MADE), "{}", o.all());
        assert_eq!(init_lines(&dir), 1);
        // It is a project of the one flow, with no intent that nobody asked for.
        assert!(!dir.join("factory/log").exists() && dir.join("factory/policy.toml").is_file());
    }
}

/// A project that was whole once has its log somewhere: in the folder, or on a branch that is not checked out.
#[test]
fn a_reader_of_a_whole_project_is_not_called_half_made() {
    let fx = Fx::new();
    let made = a_folder(&fx, "made", false);
    assert_eq!(init(&fx, &made, false).code, 0);
    fs::remove_dir_all(state_of(&fx, &made)).unwrap();
    let said = |when: &str| {
        let o = fx.bf_in(&made, &["doctor"]);
        assert!(o.stdout.contains("it is a reader"), "{when}: {}", o.all());
        o.stdout.contains(HALF_MADE)
    };
    assert!(!said("with its log"));
    git(&made, &["checkout", "-q", "-b", "records"]);
    git(&made, &["add", "-A"]);
    git(&made, &["commit", "-q", "-m", "records"]);
    git(&made, &["checkout", "-q", "--orphan", "code"]);
    git(&made, &["rm", "-rq", "--cached", "factory/spaces"]);
    fs::remove_dir_all(made.join("factory/spaces")).unwrap();
    git(&made, &["commit", "-q", "-m", "code"]);
    assert!(!said("with its log on another branch"));
    // Even an empty folder says nothing beside a log in git.
    fs::create_dir(made.join("factory/spaces")).unwrap();
    assert!(!said("with its log on another branch and an empty folder"));
    // A clone that did not fetch the records cannot know of them, and neither can one from before the first sync.
    let from = format!("file://{}", made.display());
    let clone = |name: &str, how: &[&str]| {
        let to = made.with_file_name(name);
        git(&made, &[&["clone", "-q"], how, &[&from, to.to_str().unwrap()]].concat());
        let o = fx.bf_in(&to, &["doctor"]);
        assert!(o.stdout.contains("it is a reader") && !o.stdout.contains(HALF_MADE), "{name}: {}", o.all());
        // Nor after the commands of a reader wrote their own files there.
        fx.bf_in(&to, &["status"]);
        let o = fx.bf_in(&to, &["doctor"]);
        assert!(!o.stdout.contains(HALF_MADE), "{name}: {}", o.all());
    };
    clone("single", &["--single-branch", "-b", "code"]);
    clone("shallow", &["--depth", "1", "-b", "code"]);
    git(&made, &["branch", "-q", "-D", "records"]);
    clone("unsynced", &[]);
}

/// A machine with the key in its environment stays a writer, and a key file that cannot be read stays as it is.
#[test]
fn a_nested_init_leaves_the_key_of_the_project_around_it_alone() {
    for (n, unreadable) in [false, true].into_iter().enumerate() {
        let fx = Fx::new();
        for (kind, dir) in nested_places(&fx, n) {
            let around = match kind {
                "worktree" => dir.with_file_name(format!("main{n}")),
                _ => dir.parent().unwrap().to_path_buf(),
            };
            let state = state_of(&fx, &around);
            let key = fs::read_to_string(state.join("key")).unwrap();
            if unreadable {
                fs::write(state.join("key"), [0xff, 0xfe, 0x00]).unwrap();
                let before = bytes_below(&dir);
                let o = init(&fx, &dir, false);
                assert!(o.code == 2 && o.stderr.contains("cannot be read"), "{kind}: {}", o.all());
                assert_four_parts(&o.stderr);
                assert_eq!(bytes_below(&dir), before, "{kind}");
                assert_eq!(fs::read(state.join("key")).unwrap(), [0xff, 0xfe, 0x00], "{kind}");
                continue;
            }
            fs::remove_dir_all(&state).unwrap();
            // A wrong one makes a reader, which writes nothing.
            let before = bytes_below(&dir);
            let o = fx.bf_env(&dir, &["init"], "", &[("BF_PROJECT_KEY", "another")]);
            assert!(o.code == 2 && o.stderr.contains("is not the key of this project"), "{kind}: {}", o.all());
            assert_eq!(bytes_below(&dir), before, "{kind}");
            let with_key = [("BF_PROJECT_KEY", key.as_str())];
            let o = fx.bf_env(&dir, &["init"], "", &with_key);
            assert_eq!(o.code, 0, "{kind}: {}", o.all());
            assert!(!state.join("key").exists(), "{kind}");
            let o = fx.bf_env(&around, &["doctor"], "", &with_key);
            assert!(o.stdout.contains("It comes from the variable"), "{kind}: {}", o.all());
        }
    }
}

/// Every file below the folder but those of git, with its bytes.
fn bytes_below(top: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![top.to_path_buf()];
    while let Some(at) = stack.pop() {
        for e in fs::read_dir(&at).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() && !e.ends_with(".git") {
                stack.push(e);
            } else if e.is_file() {
                out.insert(e.clone(), fs::read(&e).unwrap());
            }
        }
    }
    out
}

fn project_around(kind: &str, dir: &Path) -> PathBuf {
    match kind {
        "worktree" => dir.with_file_name("main0"),
        _ => dir.parent().unwrap().to_path_buf(),
    }
}

#[test]
fn a_nested_init_that_is_refused_leaves_nothing_and_no_key_least_of_all() {
    for damaged in [false, true] {
        let fx = Fx::new();
        for (kind, dir) in nested_places(&fx, 0) {
            let around = project_around(kind, &dir);
            let state = state_of(&fx, &around);
            let log = around.join("factory/spaces/log/events.jsonl");
            if damaged {
                let text = fs::read_to_string(&log).unwrap();
                fs::write(&log, text.replace("\"project\":\"", "\"project\":\"not-")).unwrap();
            } else {
                fs::remove_dir_all(&state).unwrap();
            }
            let states = || fs::read_dir(&fx.state_base).unwrap().count();
            let before = (bytes_below(&dir), fs::read(&log).unwrap(), states());
            for args in [&["init"][..], &["init", "--new-key"]] {
                let o = fx.bf_in(&dir, args);
                assert_eq!(o.code, 2, "{kind} {damaged}: {}", o.all());
                let why = if damaged { "does not verify" } else { "does not hold the key of that project" };
                assert!(o.stderr.contains(why), "{kind}: {}", o.all());
                assert_four_parts(&o.stderr);
                assert_eq!((bytes_below(&dir), fs::read(&log).unwrap(), states()), before, "{kind} {damaged}");
                assert!(!dir.join("factory").exists() && !dir.join(".bf").exists(), "{kind} {damaged}");
                assert_eq!(state.join("key").exists(), damaged, "{kind}");
            }
        }
    }
}

/// What the init of an earlier version made for a project that this machine only reads.
#[test]
fn the_doctor_names_a_key_file_that_belongs_to_no_log_and_leaves_it() {
    const STRAY: &str = "belongs to no log here";
    let fx = Fx::new();
    let dir = a_folder(&fx, "read", true);
    assert_eq!(init(&fx, &dir, true).code, 0);
    let state = state_of(&fx, &dir);
    let right = fs::read(state.join("key")).unwrap();
    let doctor = || fx.bf_in(&dir, &["doctor"]);
    assert!(!doctor().stdout.contains(STRAY));
    fs::remove_dir_all(&state).unwrap();
    fs::create_dir(&state).unwrap();
    let key = state.join("key");
    fs::write(&key, "ab".repeat(32)).unwrap();
    for _ in 0..2 {
        let o = doctor();
        assert_eq!(o.code, 2, "{}", o.all());
        assert_eq!(o.stdout.matches(STRAY).count(), 1, "{}", o.all());
        let row = o.stdout.lines().find(|l| l.contains(STRAY)).unwrap();
        assert!(row.contains(key.to_str().unwrap()), "{row}");
        assert!(!o.all().contains(&"ab".repeat(32)), "{}", o.all());
        assert_eq!(fs::read_to_string(&key).unwrap(), "ab".repeat(32));
    }
    // Both ways out that the line names.
    fs::rename(&key, dir.with_file_name("moved-key")).unwrap();
    let o = doctor();
    assert!(o.code == 0 && o.stdout.contains("it is a reader") && !o.stdout.contains(STRAY), "{}", o.all());
    fs::write(&key, &right).unwrap();
    let o = doctor();
    assert!(o.code == 0 && o.stdout.contains("This machine holds the project's key"), "{}", o.all());
}

/// It has sealed no line either. Until the human takes the logs the doctor says that and nothing of the key.
#[test]
fn a_new_key_that_was_asked_for_is_not_called_one_of_no_log() {
    for fx in [Fx::new(), Fx::light_intent()] {
        fs::remove_dir_all(state_of(&fx, &fx.root)).unwrap();
        fx.must(&["init", "--new-key"]);
        let o = fx.bf(&["doctor"]);
        assert!(o.stderr.contains("bf head accept"), "{}", o.all());
        assert!(!o.all().contains("belongs to no log here"), "{}", o.all());
    }
}

/// A project that two machines share, each with a clone and a state folder of its own.
struct Shared {
    fx: Fx,
    first: PathBuf,
    second: PathBuf,
    base: PathBuf,
}

impl Shared {
    /// After a first sync. The second machine has the log of that, and no key.
    fn new() -> Shared {
        let fx = Fx::light_intent();
        // The first commit of the fixture holds a log that is none of this project's.
        git(&fx.root, &["checkout", "-q", "--orphan", "new"]);
        let first = fx.root.clone();
        Shared::of(fx, first)
    }

    /// The same for a project whose only log is the one of the workspace.
    fn with_no_intent() -> Shared {
        let fx = Fx::new();
        let first = a_folder(&fx, "first", true);
        assert_eq!(init(&fx, &first, true).code, 0);
        Shared::of(fx, first)
    }

    fn of(fx: Fx, first: PathBuf) -> Shared {
        let beside = first.parent().unwrap().to_path_buf();
        git(&beside, &["init", "--bare", "-q", "-b", "main", "hub.git"]);
        git(&first, &["add", "-A"]);
        git(&first, &["commit", "-q", "-m", "all"]);
        git(&first, &["branch", "-M", "main"]);
        git(&first, &["remote", "add", "origin", beside.join("hub.git").to_str().unwrap()]);
        git(&first, &["push", "-q", "-u", "origin", "main"]);
        let s = Shared { fx, first, second: beside.join("second"), base: beside.join("second-state") };
        s.on_first(&["sync"]);
        git(&beside, &["clone", "-q", "hub.git", "second"]);
        s
    }

    fn on_first(&self, args: &[&str]) {
        let o = self.fx.bf_in(&self.first, args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }

    /// A message of the human on the machine with this folder and this place of the state folders.
    fn human(&self, dir: &Path, base: &Path, words: &str) {
        let said = serde_json::json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": dir,
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        let env = [("BF_STATE_HOME", base.to_str().unwrap())];
        let o = self.fx.bf_env(dir, &["human-turn"], &said.to_string(), &env);
        assert_eq!(o.code, 0, "{}", o.all());
    }

    fn first_key(&self) -> String {
        fs::read_to_string(state_of(&self.fx, &self.first).join("key")).unwrap()
    }

    fn second_key_file(&self) -> PathBuf {
        let state = state_of(&self.fx, &self.first);
        self.base.join(state.file_name().unwrap()).join("key")
    }

    fn give_second(&self, key: &str) {
        let file = self.second_key_file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, key).unwrap();
    }

    fn second(&self, args: &[&str]) -> Out {
        self.fx.bf_env(&self.second, args, "", &[("BF_STATE_HOME", self.base.to_str().unwrap())])
    }

    /// The key is changed on the first machine, which sends the log that the human took under it.
    fn change_the_key(&self) {
        fs::remove_file(state_of(&self.fx, &self.first).join("key")).unwrap();
        self.on_first(&["init", "--new-key"]);
        self.human(&self.first, &self.fx.state_base, "take the logs");
        self.on_first(&["head", "accept", "--quote", "take the logs"]);
        self.on_first(&["sync"]);
    }

    fn hub(&self) -> String {
        git(&self.first.with_file_name("hub.git"), &["rev-parse", "main"])
    }

    /// The sync brings nothing in and leaves the remote. Gives what it said.
    fn sync_refuses(&self, when: &str) -> String {
        let at = || (self.hub(), git(&self.second, &["rev-parse", "HEAD"]), bytes_below(&self.second.join("factory")));
        let before = at();
        let o = self.second(&["sync"]);
        assert_ne!(o.code, 0, "{when}: {}", o.all());
        assert_four_parts(&o.stderr);
        assert!(at() == before, "{when}: {}", o.all());
        o.stderr
    }

    /// From here a changed key and other logs on the remote look the same: the human says which, before any pull.
    fn sync_asks_who_changed_it(&self, when: &str) {
        let said = self.sync_refuses(when);
        let at = |words: &str| said.find(words).unwrap_or_else(|| panic!("{when}: {words}: {said}"));
        let asked = at("did you change the key of this project on another machine?");
        assert!(asked < at("When they did, put the new key") && asked < at("run `git pull`"), "{when}: {said}");
        assert!(asked < at("When they did not, do not pull"), "{when}: {said}");
        assert!(at("When they did not, do not pull") < at("have to be put back"), "{when}: {said}");
    }
}

/// The new key is here before the new log.
#[test]
fn a_key_that_is_newer_than_the_log_is_brought_together_with_it_and_not_moved() {
    let s = Shared::new();
    s.change_the_key();
    s.give_second(&s.first_key());
    let o = s.second(&["doctor"]);
    let row = o.stdout.lines().find(|l| l.starts_with("key: ")).unwrap();
    let at = |words: &str| row.find(words).unwrap_or_else(|| panic!("{words}: {row}"));
    assert!(at("may be newer than the log here") < at("run `bf sync` there first"), "{row}");
    assert!(at("run `bf sync` there first") < at("`git pull` here"), "{row}");
    assert!(at("`git pull`") < at("Only when this line still comes after that"), "{row}");
    assert!(at("Only when this line still comes after that") < at("move the file"), "{row}");
    // The row of the machine gives the reason of the refusal, whose steps begin the same way.
    let row = o.stdout.lines().find(|l| l.starts_with("machine: ")).unwrap();
    assert!(row.contains("newer than the log here") && !row.contains("aside"), "{row}");
    let step = |n: u8| bf::strings::t(&format!("rebuild.refuse.key.do_this.{n}"), &[("state", "")]);
    assert!(step(1).contains("run `bf sync` there first") && step(1).contains("`git pull` here"), "{}", step(1));
    assert!(step(2).starts_with("Only when") && step(3).contains("aside"), "{}", step(3));
    git(&s.second, &["pull", "-q"]);
    let o = s.second(&["doctor"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("This machine holds the project's key"), "{}", o.all());
    assert!(!o.stdout.contains("newer than the log"), "{}", o.all());
    assert_eq!(s.second(&["sync"]).code, 0);
}

/// The key really is a wrong one, and the remote has good lines that are not here.
#[test]
fn a_stray_key_with_news_on_the_remote_is_still_stray_after_the_pull() {
    let s = Shared::new();
    s.give_second(&"ab".repeat(32));
    s.on_first(&["cleanup", "add", "build", "/tmp/a", "--why", "x"]);
    s.on_first(&["sync"]);
    let said = s.sync_refuses("before the pull");
    assert!(said.contains("Change nothing on origin") && !said.contains("put back"), "{said}");
    assert!(s.second(&["doctor"]).stdout.contains("belongs to no log here"));
    git(&s.second, &["pull", "-q"]);
    let o = s.second(&["doctor"]);
    assert!(o.code == 2 && o.stdout.contains("belongs to no log here"), "{}", o.all());
    // What the line says for then is true: without the file this machine reads, with the right key it writes.
    let file = s.second_key_file();
    fs::rename(&file, s.base.join("moved-key")).unwrap();
    let o = s.second(&["doctor"]);
    assert!(o.code == 0 && o.stdout.contains("it is a reader"), "{}", o.all());
    s.give_second(&s.first_key());
    let o = s.second(&["doctor"]);
    assert!(o.code == 0 && o.stdout.contains("This machine holds the project's key"), "{}", o.all());
    assert_eq!(s.second(&["sync"]).code, 0);
}

/// The steps of the refusal alone: the right key, and no pull by hand.
#[test]
fn a_sync_with_a_stray_key_goes_through_once_the_right_key_is_there() {
    let s = Shared::new();
    s.give_second(&"ab".repeat(32));
    s.on_first(&["cleanup", "add", "build", "/tmp/a", "--why", "x"]);
    s.on_first(&["sync"]);
    assert!(s.sync_refuses("a stray key").contains("Change nothing on origin"));
    s.give_second(&s.first_key());
    let o = s.second(&["sync"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The key that was given up sealed every line here, and none of the log that the human took under the new one.
#[test]
fn a_sync_with_the_key_that_was_given_up_asks_before_anything_is_pulled() {
    for has_news in [false, true] {
        let s = if has_news { Shared::with_no_intent() } else { Shared::new() };
        s.give_second(&s.first_key());
        assert_eq!(s.second(&["doctor"]).code, 0);
        s.change_the_key();
        if has_news {
            // Its log comes before the one that both have, and this machine never had it.
            s.human(&s.first, &s.fx.state_base, "Start an intent apples about apples.");
            s.on_first(&["intent", "new", "apples", "--quote", "Start an intent apples about apples."]);
            // Its first line makes the log.
            s.on_first(&["cleanup", "add", "build", "/tmp/a", "--why", "x"]);
            s.on_first(&["sync"]);
            let logs = git(&s.first, &["ls-tree", "-r", "--name-only", "origin/main", "factory"]);
            let logs: Vec<&str> = logs.lines().filter(|l| l.ends_with("log/events.jsonl")).collect();
            assert!(logs.len() == 2 && logs[0].contains("apples") && logs[1].ends_with("spaces/log/events.jsonl"), "{logs:?}");
        }
        s.sync_asks_who_changed_it("the old key");
        // The steps for a changed key work.
        s.give_second(&s.first_key());
        git(&s.second, &["pull", "-q"]);
        let o = s.second(&["sync"]);
        assert!(o.code == 2 && o.stderr.contains("bf head accept"), "{}", o.all());
        let hub = s.hub();
        s.human(&s.second, &s.base, "take the logs");
        let o = s.second(&["head", "accept", "--quote", "take the logs"]);
        assert_eq!(o.code, 0, "{}", o.all());
        let o = s.second(&["sync"]);
        assert_eq!(o.code, 0, "{}", o.all());
        // The remote only grew, and the first machine goes on with it.
        git(&s.first.with_file_name("hub.git"), &["merge-base", "--is-ancestor", hub.trim(), "main"]);
        s.on_first(&["sync"]);
        s.on_first(&["log", "--verify", "--all"]);
    }
}

/// The key here is the right one, and somebody without it put other logs on the remote.
#[test]
fn a_sync_asks_before_it_has_logs_pulled_that_somebody_else_put_there() {
    let s = Shared::new();
    s.give_second(&s.first_key());
    let third = s.second.with_file_name("third");
    git(s.second.parent().unwrap(), &["clone", "-q", "hub.git", "third"]);
    for log in ["factory/log/events.jsonl", "factory/spaces/log/events.jsonl"] {
        let text = fs::read_to_string(third.join(log)).unwrap();
        fs::write(third.join(log), text.replace("\"h\":\"", "\"h\":\"00")).unwrap();
    }
    git(&third, &["commit", "-qam", "other logs"]);
    git(&third, &["push", "-q"]);
    s.sync_asks_who_changed_it("other logs");
    // The step for a key that nobody changed works.
    git(&third, &["revert", "--no-edit", "HEAD"]);
    git(&third, &["push", "-q"]);
    let o = s.second(&["sync"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A line that nobody with the key wrote is still named as that where the key here is the right one.
#[test]
fn a_line_on_the_remote_that_no_key_sealed_is_still_the_fault_of_the_line() {
    let s = Shared::new();
    s.give_second(&s.first_key());
    let third = s.second.with_file_name("third");
    git(s.second.parent().unwrap(), &["clone", "-q", "hub.git", "third"]);
    let log = bf::events::Place::Workspace.log_path(&s.fx.project());
    let log = third.join(log.strip_prefix(&s.fx.root).unwrap());
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{text}{{\"seq\":99,\"kind\":\"x\",\"prev\":\"\",\"h\":\"00\"}}\n")).unwrap();
    git(&third, &["commit", "-qam", "a line"]);
    git(&third, &["push", "-q"]);
    let o = s.second(&["sync"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("no machine that holds the key wrote it there"), "{}", o.all());
    assert!(!o.stderr.contains("did you change the key") && !o.stderr.contains("Change nothing on"), "{}", o.all());
}
