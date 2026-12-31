//! The installer puts in every role file, names what it wrote and names an old one it leaves.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The stand-in for the release binary that the installer asks for `--version --json`.
const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// The file names of a folder below `harness/claude`, sorted.
fn names_in(rel: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(repo(&format!("harness/claude/{rel}")))
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().is_file() && e.path().extension().is_some_and(|x| x == "md"))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

fn role_files() -> Vec<String> {
    names_in("agents")
}

#[test]
fn the_installer_installs_every_role_file_and_names_each_file_it_wrote() {
    let tmp = tempfile::TempDir::new().unwrap();
    let proj = fs::canonicalize(tmp.path()).unwrap().join("proj");
    fs::create_dir_all(&proj).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(
        o.status.success(),
        "{out}\n{}",
        String::from_utf8_lossy(&o.stderr)
    );

    let installed: Vec<String> = {
        let mut v: Vec<String> = fs::read_dir(proj.join(".claude/agents"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        installed,
        role_files(),
        "the installed and shipped role files differ"
    );
    for f in role_files() {
        assert!(
            out.contains(&format!("created    .claude/agents/{f}")),
            "the output does not name {f}:\n{out}"
        );
    }
    for f in names_in("skills/factory") {
        assert!(
            proj.join(".claude/skills/factory").join(&f).is_file(),
            "{f}"
        );
        assert!(
            out.contains(&format!("created    .claude/skills/factory/{f}")),
            "{f}"
        );
    }
    assert!(out.contains("Next:") && out.contains("/factory"), "{out}");

    // A second run changes nothing and says so for each file.
    let o2 = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    let out2 = String::from_utf8_lossy(&o2.stdout).to_string();
    assert!(o2.status.success());
    assert!(
        !out2.contains("created") && !out2.contains("updated    .claude/agents"),
        "{out2}"
    );
    assert!(out2.contains("unchanged  .claude/agents/implementer.md"));
}

#[test]
fn the_installer_names_an_old_role_file_it_leaves() {
    let tmp = tempfile::TempDir::new().unwrap();
    let proj = fs::canonicalize(tmp.path()).unwrap().join("proj");
    fs::create_dir_all(proj.join(".claude/agents")).unwrap();
    fs::write(proj.join(".claude/agents/ux-verifier.md"), "old\n").unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "{out}");
    assert!(
        out.contains("left       .claude/agents/ux-verifier.md"),
        "{out}"
    );
    assert!(proj.join(".claude/agents/ux-verifier.md").is_file());
}

/// Run the installer on a project and give what it printed.
fn install(tmp: &Path, proj: &Path, harness: &Path) -> String {
    let o = Command::new("bash")
        .arg(harness.join("install.sh"))
        .arg(proj)
        .env("BF_STATE_HOME", tmp.join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "{out}{}", String::from_utf8_lossy(&o.stderr));
    out
}

/// The model and the effort of a role are the human's: an update of the harness carries them over, and says so.
#[test]
fn an_update_keeps_the_model_and_the_effort_the_human_set() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let proj = root.join("proj");
    fs::create_dir_all(&proj).unwrap();
    let git = Command::new("git").args(["init", "-q", "-b", "main"]).current_dir(&proj).status();
    assert!(git.unwrap().success());
    // A copy of the harness, so that a newer one can be made.
    let harness = root.join("factory/harness/claude");
    fs::create_dir_all(harness.parent().unwrap()).unwrap();
    let copy = Command::new("cp").arg("-R").arg(repo("harness/claude")).arg(&harness).status();
    assert!(copy.unwrap().success());
    // One role is shipped with an effort.
    let shipped = harness.join("agents/reviewer.md");
    let text = fs::read_to_string(&shipped).unwrap();
    fs::write(&shipped, text.replacen("model: opus\n", "model: opus\neffort: high\n", 1)).unwrap();
    install(&root, &proj, &harness);
    let judge = proj.join(".claude/agents/judge.md");
    let reviewer = proj.join(".claude/agents/reviewer.md");
    let edit = |file: &Path, from: &str, to: &str| {
        let text = fs::read_to_string(file).unwrap();
        assert!(text.contains(from), "{from:?} is not in {}", file.display());
        fs::write(file, text.replacen(from, to, 1)).unwrap();
    };
    // The human sets one model with an effort, and takes the effort of another role away.
    edit(&judge, "model: opus\n", "model: sonnet\neffort: low\n");
    edit(&reviewer, "effort: high\n", "");
    let mine = fs::read_to_string(&judge).unwrap();
    let said = install(&root, &proj, &harness);
    assert!(said.contains("unchanged  .claude/agents/judge.md"), "{said}");
    assert!(said.contains("kept       .claude/agents/judge.md  (model: sonnet, effort: low, as it stood)"), "{said}");
    assert_eq!(fs::read_to_string(&judge).unwrap(), mine);
    // The version so far is released, and the next one knows its files.
    let released = Command::new("python3")
        .args(["-B"])
        .arg(harness.join("released.py"))
        .arg("9.9.9")
        .arg(&harness)
        .status();
    assert!(released.unwrap().success());
    // A newer harness has other instructions and another model for every role.
    for name in role_files() {
        let file = harness.join("agents").join(&name);
        let old = if name == "verifier.md" { "model: sonnet\n" } else { "model: opus\n" };
        edit(&file, old, "model: haiku\n");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{text}\nOne more line.\n")).unwrap();
    }
    for _ in 0..2 {
        install(&root, &proj, &harness);
        let judge = fs::read_to_string(&judge).unwrap();
        assert!(judge.contains("\nmodel: sonnet\neffort: low\n---\n"), "{judge}");
        assert!(judge.ends_with("One more line.\n"));
        // What the human left alone follows the harness.
        let reviewer = fs::read_to_string(&reviewer).unwrap();
        assert!(reviewer.contains("\nmodel: haiku\n---\n"), "{reviewer}");
    }
}
