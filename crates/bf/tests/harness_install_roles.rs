//! C-42, R-82, TH-24, TH-32, TH-35: the installer puts the four agent files and every skill folder in place,
//! takes out the 13 old role files and keeps each as a `.bak`, leaves the panel and every other agent file
//! of the project alone, and hooks every tool call with the matcher `*`.
//!
//! Each test installs into a fresh temporary project made by the engine cargo built for the test (its own
//! `bf init`, never the `bf` on the path), with the home folder and the engine's state folder in the same
//! temporary tree, so nothing of the live workspace or of the account is read or written (TH-32).

mod common;

use common::Fx;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The stand-in for the release binary that the installer asks for `--version --json` (C-24): the binary
/// cargo builds for a test is a test build, which the installer refuses.
const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

/// The four files the harness ships.
const FOUR: [&str; 4] = ["implementer", "judge", "reviewer", "verifier"];

/// The 13 role files of the first run that the four do not keep.
const OLD_THIRTEEN: [&str; 13] = [
    "builder",
    "design-reviewer",
    "designer",
    "fix-designer",
    "knowledge-writer",
    "lawyer",
    "legal-auditor",
    "repair-judge",
    "rule-proposer",
    "security-auditor",
    "security-expert",
    "uiux-designer",
    "uiux-verifier",
];

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// A project made by the cargo-built engine's own `bf init`, with a git repository the installer wants.
fn project() -> Fx {
    let fx = Fx::new_real();
    if !fx.root.join(".git").exists() {
        assert!(Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&fx.root)
            .status()
            .unwrap()
            .success());
    }
    fx
}

struct Out {
    code: i32,
    out: String,
    err: String,
}

/// Run the shipped installer on the project, with the home folder and the state folder inside the
/// fixture's own temporary tree.
fn install(fx: &Fx) -> Out {
    let home = fx.state_base.parent().unwrap().join("install-home");
    fs::create_dir_all(&home).unwrap();
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&fx.root)
        .env("HOME", &home)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).to_string(),
        err: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

/// The files below a folder, as paths relative to it, sorted.
fn files_below(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(
                    p.strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    out.sort();
    out
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

/// The project's agents folder as the first run left it: the 15 role files, each holding its own name,
/// and an agent file of the project's own.
fn plant_the_old_roles(fx: &Fx) {
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    for name in OLD_THIRTEEN.iter().chain(["reviewer", "verifier"].iter()) {
        fs::write(agents.join(format!("{name}.md")), format!("old {name}\n")).unwrap();
    }
    fs::write(agents.join("mine.md"), "the project's own agent\n").unwrap();
}

#[test]
fn the_install_puts_the_four_files_and_every_skill_folder_and_keeps_a_backup_of_each_old_file() {
    let fx = project();
    plant_the_old_roles(&fx);
    let o = install(&fx);
    assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);

    let agents = fx.root.join(".claude/agents");
    // The four files are there, as the harness ships them (the shipped files are the installer's own output).
    for f in FOUR {
        assert_eq!(
            fs::read_to_string(agents.join(format!("{f}.md"))).unwrap(),
            fs::read_to_string(repo(&format!("harness/claude/agents/{f}.md"))).unwrap(),
            "{f}.md"
        );
    }
    // The 13 are gone and each is kept as `<name>.md.bak` with its old text; the two the four keep are
    // replaced and kept the same way.
    for name in OLD_THIRTEEN {
        assert!(!agents.join(format!("{name}.md")).exists(), "{name}.md");
        assert_eq!(
            fs::read_to_string(agents.join(format!("{name}.md.bak"))).unwrap(),
            format!("old {name}\n"),
            "{name}.md.bak"
        );
        assert!(
            o.out
                .contains(&format!("removed    .claude/agents/{name}.md")),
            "{}",
            o.out
        );
    }
    for name in ["reviewer", "verifier"] {
        assert_eq!(
            fs::read_to_string(agents.join(format!("{name}.md.bak"))).unwrap(),
            format!("old {name}\n")
        );
        assert!(o
            .out
            .contains(&format!("updated    .claude/agents/{name}.md")));
    }
    // An agent file of the project's own is left as it was, named, and gets no copy.
    assert_eq!(
        fs::read_to_string(agents.join("mine.md")).unwrap(),
        "the project's own agent\n"
    );
    assert!(!agents.join("mine.md.bak").exists());
    assert!(
        o.out.contains("left       .claude/agents/mine.md"),
        "{}",
        o.out
    );
    // Nothing else is in the folder: the four, the project's file and the 15 copies.
    let mut want: Vec<String> = FOUR.iter().map(|f| format!("{f}.md")).collect();
    want.push("mine.md".into());
    want.extend(
        OLD_THIRTEEN
            .iter()
            .chain(["reviewer", "verifier"].iter())
            .map(|n| format!("{n}.md.bak")),
    );
    want.sort();
    assert_eq!(names_in(&agents), want);

    // Every skill folder of the harness is installed with every file in it, scripts/ among them.
    let skills_src = repo("harness/claude/skills");
    let folders: Vec<String> = names_in(&skills_src);
    assert!(folders.len() >= 20, "{folders:?}");
    for rel in files_below(&skills_src) {
        let dst = fx.root.join(".claude/skills").join(&rel);
        assert_eq!(
            fs::read(&dst).unwrap_or_else(|e| panic!("{rel}: {e}")),
            fs::read(skills_src.join(&rel)).unwrap(),
            "{rel}"
        );
        assert!(
            o.out.contains(&format!("created    .claude/skills/{rel}")),
            "{rel}"
        );
    }
    let script = "design-consistency/scripts/consistency.py";
    assert_eq!(
        fs::metadata(fx.root.join(".claude/skills").join(script))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        fs::metadata(skills_src.join(script))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        "the mode of {script}"
    );
}

#[test]
fn a_second_install_changes_nothing_and_leaves_the_backups_as_they_were() {
    let fx = project();
    plant_the_old_roles(&fx);
    assert_eq!(install(&fx).code, 0);
    let agents = fx.root.join(".claude/agents");
    let before = names_in(&agents);
    let o = install(&fx);
    assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
    assert!(
        !o.out.contains("created ") && !o.out.contains("updated ") && !o.out.contains("removed "),
        "{}",
        o.out
    );
    assert_eq!(names_in(&agents), before);
    for name in OLD_THIRTEEN {
        assert_eq!(
            fs::read_to_string(agents.join(format!("{name}.md.bak"))).unwrap(),
            format!("old {name}\n")
        );
    }
    assert!(o.out.contains("unchanged  .claude/agents/implementer.md"));
    assert!(o
        .out
        .contains("unchanged  .claude/skills/design-consistency/scripts/consistency.py"));
}

#[test]
fn the_tool_hook_matcher_is_the_star_also_where_the_project_holds_the_old_list() {
    let fx = project();
    let old_list =
        "Write|Edit|MultiEdit|NotebookEdit|Bash|Read|Grep|Glob|AskUserQuestion|WebFetch.*";
    fs::create_dir_all(fx.root.join(".claude")).unwrap();
    fs::write(
        fx.root.join(".claude/settings.json"),
        format!(
            "{{\"hooks\":{{\"PreToolUse\":[{{\"matcher\":\"{old_list}\",\"hooks\":[{{\"type\":\"command\",\"command\":\"bf guard --root \\\"$CLAUDE_PROJECT_DIR\\\"\",\"timeout\":5}}]}},{{\"matcher\":\"Bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"my-own-hook\"}}]}}]}}}}\n"
        ),
    )
    .unwrap();
    let o = install(&fx);
    assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
    let s: Value =
        serde_json::from_str(&fs::read_to_string(fx.root.join(".claude/settings.json")).unwrap())
            .unwrap();
    let pre = s["hooks"]["PreToolUse"].as_array().unwrap();
    let guards: Vec<&Value> = pre
        .iter()
        .filter(|e| {
            e["hooks"][0]["command"]
                .as_str()
                .is_some_and(|c| c.starts_with("bf guard"))
        })
        .collect();
    assert_eq!(guards.len(), 1, "{pre:?}");
    assert_eq!(guards[0]["matcher"], "*");
    // The project's own hook is kept as it was.
    assert!(pre
        .iter()
        .any(|e| e["matcher"] == "Bash" && e["hooks"][0]["command"] == "my-own-hook"));
    // The old list was kept as a backup of the settings.
    assert!(
        fs::read_to_string(fx.root.join(".claude/settings.json.bak"))
            .unwrap()
            .contains(old_list)
    );
    // A fresh project gets the star from the fragment as shipped.
    let frag: Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(frag["hooks"]["PreToolUse"][0]["matcher"], "*");
    assert_eq!(frag["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
}

#[test]
fn the_install_leaves_the_panel_and_the_files_of_the_project_beside_it() {
    let fx = project();
    let panel = fx.root.join(".claude/skills/factory-panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(panel.join("extra.txt"), "a file of the project\n").unwrap();
    let o = install(&fx);
    assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
    // Every file of the panel is installed as the harness ships it, with no test or fixture.
    let src = repo("harness/claude/panel");
    let mut n = 0;
    for rel in files_below(&src) {
        if rel.starts_with("tests/") || rel.starts_with("fixtures/") {
            assert!(!panel.join(&rel).exists(), "{rel}");
            continue;
        }
        assert_eq!(
            fs::read(panel.join(&rel)).unwrap(),
            fs::read(src.join(&rel)).unwrap(),
            "{rel}"
        );
        n += 1;
    }
    assert!(n > 5, "{n} panel files");
    // The project's own file in the panel's folder is named and left.
    assert_eq!(
        fs::read_to_string(panel.join("extra.txt")).unwrap(),
        "a file of the project\n"
    );
    assert!(
        o.out
            .contains("left       .claude/skills/factory-panel/extra.txt"),
        "{}",
        o.out
    );
    // The panel's folder holds no copy of a skill folder, and the skills folder holds the panel beside them.
    assert!(!fx.root.join(".claude/skills/factory-panel/skills").exists());
    assert!(fx
        .root
        .join(".claude/skills/bf-commands/SKILL.md")
        .is_file());
}

#[test]
fn a_symbolic_link_for_a_folder_inside_a_skill_is_refused_and_nothing_is_written_through_it() {
    let fx = project();
    let outside = fx
        .state_base
        .parent()
        .unwrap()
        .join("outside-skill-scripts");
    fs::create_dir_all(&outside).unwrap();
    let skill = fx.root.join(".claude/skills/design-consistency");
    fs::create_dir_all(&skill).unwrap();
    std::os::unix::fs::symlink(&outside, skill.join("scripts")).unwrap();
    let o = install(&fx);
    assert_eq!(o.code, 2, "{}\n{}", o.out, o.err);
    assert!(o.err.contains("is a symbolic link"), "{}\n{}", o.out, o.err);
    assert!(o.err.contains("design-consistency/scripts"), "{}", o.err);
    // Nothing went through the link, and the refusal came before any file was written.
    assert!(names_in(&outside).is_empty(), "{:?}", names_in(&outside));
    assert!(!fx.root.join(".claude/agents/implementer.md").exists());
}
