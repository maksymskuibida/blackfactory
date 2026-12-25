//! What `install.sh` writes travels with the repository: it names no path of the installing machine, and it lists
//! each file it wrote with its hash.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// Install into a new project below `machine`, which holds the home folder too. `state` is a state folder of this
/// machine's own, or none. Returns the project and what the installer said.
fn install(machine: &Path, state: Option<&str>) -> (PathBuf, String) {
    let o = install_output(machine, state);
    let said = String::from_utf8_lossy(&o.stdout).to_string();
    (machine.join("project"), said)
}

/// The same, with everything the installer said.
fn install_output(machine: &Path, state: Option<&str>) -> std::process::Output {
    let project = machine.join("project");
    let home = machine.join("home");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&home).unwrap();
    if !project.join(".git").exists() {
        assert!(Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&project)
            .status()
            .unwrap()
            .success());
    }
    let mut cmd = Command::new("bash");
    cmd.arg(repo("harness/claude/install.sh"))
        .arg(&project)
        .env("HOME", &home)
        .env_remove("BF_STATE_HOME")
        .env_remove("XDG_STATE_HOME")
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env(
            "BF_INSTALL_BIN",
            repo("crates/bf/tests/fixtures/standin_bf_release.sh"),
        );
    if let Some(s) = state {
        cmd.env("BF_STATE_HOME", machine.join(s));
    }
    let o = cmd.output().unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o
}

/// Every file below `dir`, by its path below it.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(d) = left.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                left.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().to_string();
                out.insert(rel, fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn names_the_machine(written: &BTreeMap<String, Vec<u8>>, machine: &Path) {
    let folder = machine.file_name().unwrap().to_string_lossy().to_string();
    for (name, body) in written {
        assert!(
            !String::from_utf8_lossy(body).contains(&folder),
            "{name} names a folder of the installing machine"
        );
    }
}

#[test]
fn two_machines_get_the_same_files_byte_for_byte() {
    for state in [None, Some("own-state")] {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, said) = install(one.path(), state);
        let (b, _) = install(two.path(), state);
        let (a, b) = (files(&a.join(".claude")), files(&b.join(".claude")));
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
        for (name, body) in &a {
            assert!(&b[name] == body, "{name} differs between the two installs");
        }
        names_the_machine(&a, one.path());
        names_the_machine(&b, two.path());
        // A state folder of the machine's own is named on the screen and written nowhere.
        assert_eq!(said.contains("own-state"), state.is_some(), "{said}");
        let settings = String::from_utf8_lossy(&a["settings.json"]).to_string();
        assert!(settings.contains("Read(~/.local/state/blackfactory/**)"));
        assert!(settings.contains("Edit(~/.local/state/blackfactory/**)"));
        assert!(!settings.contains("own-state"));
    }
}

#[test]
fn the_list_holds_the_version_and_each_written_file_with_its_hash_and_nothing_else() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    fs::create_dir_all(claude.join("agents")).unwrap();
    fs::write(claude.join("settings.local.json"), "{}\n").unwrap();
    fs::write(claude.join("agents/mine.md"), "the project's own\n").unwrap();
    install(machine.path(), None);
    let text = fs::read_to_string(claude.join(".bf-harness")).unwrap();
    let list: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(list["version"], "0.0.0");
    let listed: BTreeMap<String, String> = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let s = |k: &str| f[k].as_str().unwrap().to_string();
            (s("path"), s("sha256"))
        })
        .collect();
    let mut expected = files(&claude);
    for not_ours in ["settings.local.json", "agents/mine.md", ".bf-harness"] {
        assert!(expected.remove(not_ours).is_some(), "{not_ours} is gone");
        assert!(!listed.contains_key(not_ours), "{not_ours} is listed");
    }
    assert_eq!(
        listed.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>()
    );
    for (name, body) in &expected {
        let sum: String = Sha256::digest(body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(listed[name], sum, "{name}");
    }
    // A second run writes the same list.
    install(machine.path(), None);
    assert_eq!(fs::read_to_string(claude.join(".bf-harness")).unwrap(), text);
    assert!(!claude.join(".bf-harness.bak").exists());
}

#[test]
fn installed_files_that_git_ignores_are_named_to_the_human() {
    for ignore in [false, true] {
        let machine = tempfile::tempdir().unwrap();
        let (project, _) = install(machine.path(), None);
        if ignore {
            fs::write(project.join(".gitignore"), ".claude/\n").unwrap();
        }
        let o = install_output(machine.path(), None);
        let said = String::from_utf8_lossy(&o.stderr).to_string();
        assert_eq!(said.contains("git ignores"), ignore, "{said}");
    }
}

/// An earlier installer wrote the absolute path of one's own state folder into the settings that travel.
#[test]
fn a_rule_with_the_path_of_an_own_state_folder_is_taken_out() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    fs::create_dir_all(&claude).unwrap();
    let folder = machine.path().join("own-state");
    let rule = |tool: &str| {
        format!(
            "{tool}(//{}/**)",
            folder.to_string_lossy().trim_start_matches('/')
        )
    };
    let before = serde_json::json!({"permissions": {"deny": [rule("Read"), rule("Edit"), "Read(mine)"]}});
    fs::write(claude.join("settings.json"), before.to_string()).unwrap();
    let (_, said) = install(machine.path(), Some("own-state"));
    let settings = fs::read_to_string(claude.join("settings.json")).unwrap();
    assert!(!settings.contains("own-state"), "{settings}");
    assert!(settings.contains("Read(mine)"));
    assert!(said.contains("removed  deny rule"), "{said}");
}

#[test]
fn a_retired_file_the_installer_takes_out_stays_on_the_list_as_removed() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    fs::create_dir_all(claude.join("agents")).unwrap();
    fs::write(claude.join("agents/designer.md"), "old\n").unwrap();
    crate::common::list_as_written(&claude, &["agents/designer.md".into()]);
    for _ in 0..2 {
        install(machine.path(), None);
        assert!(!claude.join("agents/designer.md").exists());
        let text = fs::read_to_string(claude.join(".bf-harness")).unwrap();
        let list: serde_json::Value = serde_json::from_str(&text).unwrap();
        let gone = list["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == "agents/designer.md")
            .expect("the removed file is on the list");
        assert_eq!(gone["removed"], true);
    }
}

#[test]
fn a_file_of_your_own_with_the_name_of_an_old_one_stays_and_is_named() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    fs::create_dir_all(claude.join("agents")).unwrap();
    for name in ["designer", "builder", "lawyer"] {
        fs::write(claude.join(format!("agents/{name}.md")), "my own\n").unwrap();
    }
    for _ in 0..2 {
        let (_, said) = install(machine.path(), None);
        for name in ["designer", "builder", "lawyer"] {
            let rel = format!(".claude/agents/{name}.md");
            let text = fs::read_to_string(claude.join(format!("agents/{name}.md"))).unwrap();
            assert_eq!(text, "my own\n");
            assert_eq!(said.matches(&rel).count(), 1, "{said}");
            assert!(!claude.join(format!("agents/{name}.md.bak")).exists());
        }
        let list = fs::read_to_string(claude.join(".bf-harness")).unwrap();
        assert!(!list.contains("designer.md"), "{list}");
    }
}

#[test]
fn an_old_file_with_a_content_the_factory_shipped_is_taken_out() {
    let machine = tempfile::tempdir().unwrap();
    let harness = machine.path().join("harness");
    assert!(Command::new("cp")
        .arg("-R")
        .arg(repo("harness/claude"))
        .arg(&harness)
        .status()
        .unwrap()
        .success());
    // The content of the test stands for one the factory shipped.
    let shipped = "an old role file\n";
    let hash: String = Sha256::digest(shipped)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let retired = fs::read_to_string(harness.join("retired.txt")).unwrap();
    let retired = retired.replace("\nagents/designer.md ", &format!("\nagents/designer.md {hash} "));
    fs::write(harness.join("retired.txt"), retired).unwrap();
    let project = machine.path().join("project");
    fs::create_dir_all(project.join(".claude/agents")).unwrap();
    fs::write(project.join(".claude/agents/designer.md"), shipped).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap()
        .success());
    let o = Command::new("bash")
        .arg(harness.join("install.sh"))
        .arg(&project)
        .env("HOME", machine.path())
        .env_remove("BF_STATE_HOME")
        .env_remove("XDG_STATE_HOME")
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", repo("crates/bf/tests/fixtures/standin_bf_release.sh"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!project.join(".claude/agents/designer.md").exists());
}

#[test]
fn a_second_update_writes_over_no_earlier_copy() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    install(machine.path(), None);
    let file = claude.join("agents/judge.md");
    for (mine, copy) in [("the first edit\n", "bak"), ("the second edit\n", "bak.1"), ("the first edit\n", "bak")] {
        fs::write(&file, mine).unwrap();
        let (_, said) = install(machine.path(), None);
        let named = format!("(old copy: .claude/agents/judge.md.{copy})");
        assert!(said.contains(&named), "{said}");
    }
    let read = |name: &str| fs::read_to_string(claude.join(name)).unwrap();
    assert_eq!(read("agents/judge.md.bak"), "the first edit\n");
    assert_eq!(read("agents/judge.md.bak.1"), "the second edit\n");
    assert!(!claude.join("agents/judge.md.bak.2").exists());
}

#[test]
fn old_copies_that_a_commit_would_take_are_named_until_git_ignores_them() {
    let machine = tempfile::tempdir().unwrap();
    let project = machine.path().join("project");
    let claude = project.join(".claude");
    let warns = |count: usize| {
        let said = String::from_utf8(install_output(machine.path(), None).stderr).unwrap();
        let named = format!("git does not ignore the old copies in .claude/ ({count} with a name in .bak)");
        assert_eq!(said.contains(&named), count > 0, "{count}: {said}");
        assert_eq!(said.contains("the old copies"), count > 0, "{count}: {said}");
        said
    };
    let git = |args: &[&str]| {
        let o = Command::new("git").args(args).current_dir(&project).output().unwrap();
        assert!(o.status.success(), "git {args:?}");
        String::from_utf8(o.stdout).unwrap()
    };
    warns(0);
    for text in ["the first edit\n", "the second edit\n"] {
        fs::write(claude.join("agents/judge.md"), text).unwrap();
        fs::write(claude.join("settings.json"), "{}").unwrap();
        install(machine.path(), None);
    }
    // Two copies of each file: `.bak` and `.bak.1`. A run that changes nothing still says that they are there.
    let said = warns(4);
    let rule = said.split("add this line to .gitignore: ").nth(1).unwrap();
    // The line it offers holds back every copy and nothing else.
    fs::write(project.join(".gitignore"), rule.lines().next().unwrap()).unwrap();
    warns(0);
    git(&["add", "."]);
    let staged = git(&["diff", "--cached", "--name-only"]);
    assert!(!staged.contains(".bak"), "{staged}");
    let copies = files(&claude).keys().filter(|f| f.contains(".bak")).count();
    assert_eq!((copies, staged.lines().count()), (4, files(&claude).len() - 4 + 1), "{staged}");
}

#[test]
fn a_hook_of_your_own_keeps_its_matcher_when_the_installer_changes_its_own() {
    let machine = tempfile::tempdir().unwrap();
    let claude = machine.path().join("project/.claude");
    fs::create_dir_all(&claude).unwrap();
    let before = serde_json::json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [
        {"type": "command", "command": "bf guard --root \"$CLAUDE_PROJECT_DIR\"", "timeout": 5},
        {"type": "command", "command": "my-check"}
    ]}]}});
    fs::write(claude.join("settings.json"), before.to_string()).unwrap();
    install(machine.path(), None);
    let text = fs::read_to_string(claude.join("settings.json")).unwrap();
    let after: serde_json::Value = serde_json::from_str(&text).unwrap();
    let groups = after["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{text}");
    assert_eq!(groups[0]["matcher"], "Bash");
    assert_eq!(groups[0]["hooks"].as_array().unwrap().len(), 1);
    assert_eq!(groups[0]["hooks"][0]["command"], "my-check");
    assert_eq!(groups[1]["matcher"], "*");
    assert!(groups[1]["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .starts_with("bf guard"));
}

#[test]
fn the_notice_lists_each_direct_crate_and_names_no_file_that_is_gone() {
    let notice = fs::read_to_string(repo("NOTICE.md")).unwrap();
    let direct = notice.split("## Indirect dependencies").next().unwrap();
    let manifest = fs::read_to_string(repo("crates/bf/Cargo.toml")).unwrap();
    let manifest: toml::Value = toml::from_str(&manifest).unwrap();
    for name in manifest["dependencies"].as_table().unwrap().keys() {
        assert!(direct.contains(&format!("| {name}")), "{name}");
    }
    for word in notice.split('`').skip(1).step_by(2) {
        if word.starts_with("harness/") {
            assert!(repo(word).exists(), "{word}");
        }
    }
}

/// The `mktemp` of macOS puts a file it is given no path for into the system's own folder, whatever `TMPDIR`
/// says. The stand-in does the same, so a call without a path is seen here on any system.
#[test]
fn the_temporary_files_lie_in_the_folder_that_tmpdir_names() {
    use std::os::unix::fs::PermissionsExt;
    let machine = tempfile::tempdir().unwrap();
    let at = |name: &str| {
        let dir = machine.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    };
    let (project, tools, own, system) = (at("project"), at("tools"), at("own tmp"), at("system"));
    let log = machine.path().join("made");
    let real = Command::new("sh")
        .args(["-c", "command -v mktemp"])
        .output()
        .unwrap();
    let real = String::from_utf8(real.stdout).unwrap();
    let script = format!(
        "#!/bin/sh\nif [ $# -eq 0 ]; then set -- '{}/tmp.XXXXXX'; fi\n'{}' \"$@\" | tee -a '{}'\n",
        system.display(),
        real.trim(),
        log.display()
    );
    fs::write(tools.join("mktemp"), script).unwrap();
    fs::set_permissions(tools.join("mktemp"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap()
        .success());
    let path = format!("{}:{}", tools.display(), std::env::var("PATH").unwrap());
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&project)
        .env("HOME", at("home"))
        .env("PATH", path)
        .env("TMPDIR", &own)
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env(
            "BF_INSTALL_BIN",
            repo("crates/bf/tests/fixtures/standin_bf_release.sh"),
        )
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let made = fs::read_to_string(&log).unwrap();
    assert!(!made.is_empty());
    for file in made.lines() {
        assert!(Path::new(file).starts_with(&own), "{file}");
        assert!(!Path::new(file).exists(), "{file} was left behind");
    }
}
