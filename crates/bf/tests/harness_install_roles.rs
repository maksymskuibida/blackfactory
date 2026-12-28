//! The installer: a second run changes nothing, a link inside a skill is refused, and the tool hook sees
//! every tool.

use crate::common;

use common::Fx;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The stand-in for the release binary that the installer asks for `--version --json`: the binary
/// cargo builds for a test is a test build, which the installer refuses.
const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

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
    install_with(fx, &[])
}

/// The same with the human's yes to replace what was changed by hand.
fn install_replacing(fx: &Fx) -> Out {
    install_with(fx, &common::replacing(&fx.root.join(".claude")))
}

fn install_with(fx: &Fx, answer: &[String]) -> Out {
    let home = fx.state_base.parent().unwrap().join("install-home");
    fs::create_dir_all(&home).unwrap();
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .args(answer)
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
    let old: Vec<String> = OLD_THIRTEEN
        .iter()
        .map(|n| format!("agents/{n}.md"))
        .collect();
    common::list_as_written(&fx.root.join(".claude"), &old);
}

#[test]
fn a_second_install_changes_nothing_and_leaves_the_backups_as_they_were() {
    let fx = project();
    plant_the_old_roles(&fx);
    assert_eq!(install_replacing(&fx).code, 0);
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
    let o = install_replacing(&fx);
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
