//! The instruction files of the one flow and the installer that puts them in place. The shipped files state
//! their goal, what is fixed and what is the reader's call, stay at most 200 lines, name no model, hold no
//! em dash, home path or address, and the installer takes the files of the earlier flow out of an old install
//! and changes nothing on a second run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

/// The two skills that tell a session what to do. Every other skill folder holds knowledge a worker loads when
/// it wants it, and tells nobody to follow it.
const SKILLS: [&str; 2] = ["conductor", "factory"];

const MODEL_WORDS: [&str; 5] = ["opus", "sonnet", "haiku", "fable", "claude-"];

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Every instruction file the harness ships for the one flow: the skill files and the guides in `ux`. The agent
/// files join them when the agent files of the earlier flow are replaced.
fn instruction_files() -> Vec<PathBuf> {
    let mut v = files_below(&repo("harness/claude/skills"));
    v.extend(files_below(&repo("harness/claude/ux")));
    v.retain(|p| p.extension().is_some_and(|e| e == "md"));
    v
}

/// The files that tell a session what to do: the skills of the main session and of the conductor. The agent
/// files join them when they are replaced.
fn role_files() -> Vec<PathBuf> {
    SKILLS
        .iter()
        .map(|s| repo(&format!("harness/claude/skills/{s}/SKILL.md")))
        .collect()
}

/// The retired files but those of the old panel, which are taken out as one folder (see `panel_install.rs`).
fn retired() -> Vec<String> {
    fs::read_to_string(repo("harness/claude/retired.txt"))
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|p| !p.starts_with("skills/factory-panel/"))
        .map(str::to_string)
        .collect()
}

#[test]
fn the_harness_ships_the_two_skills_the_knowledge_skills_and_no_file_of_the_earlier_flow_procedure()
{
    for s in SKILLS {
        assert!(
            repo(&format!("harness/claude/skills/{s}/SKILL.md")).is_file(),
            "{s}"
        );
    }
    for r in retired() {
        assert!(
            !repo("harness/claude").join(&r).exists(),
            "{r} is retired and must not be shipped"
        );
    }
    assert!(!repo("harness/claude/worker-rules.toml").exists());
}

#[test]
fn a_knowledge_skill_has_a_name_and_a_description_and_tells_nobody_to_follow_it() {
    let skills = repo("harness/claude/skills");
    for e in fs::read_dir(&skills).unwrap() {
        let dir = e.unwrap().path();
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        if SKILLS.contains(&name.as_str()) {
            continue;
        }
        let t = fs::read_to_string(dir.join("SKILL.md")).unwrap();
        assert!(t.starts_with("---\nname: "), "{name} has no front matter");
        assert!(
            t.contains(&format!("name: {name}\n")),
            "{name}: the name differs"
        );
        assert!(t.contains("\ndescription: "), "{name} has no description");
        assert!(
            !t.to_lowercase()
                .replace("a rule you must follow", "")
                .contains("you must follow"),
            "{name} tells the reader to follow it"
        );
    }
}

#[test]
fn every_instruction_file_stays_at_most_200_lines() {
    for p in instruction_files() {
        let n = fs::read_to_string(&p).unwrap().lines().count();
        assert!(n <= 200, "{} has {n} lines", p.display());
    }
}

#[test]
fn every_role_and_skill_file_states_goal_fixed_things_and_what_is_the_readers_call() {
    for p in role_files() {
        let t = fs::read_to_string(&p).unwrap();
        for h in ["## Goal", "## What is fixed", "## The rest is your call"] {
            assert!(
                t.lines().any(|l| l.trim_end() == h),
                "{} lacks the heading `{h}`",
                p.display()
            );
        }
    }
}

#[test]
fn no_instruction_file_or_script_of_the_harness_names_a_model() {
    let mut files = instruction_files();
    files.push(repo("harness/claude/settings.fragment.json"));
    files.push(repo("harness/claude/README.md"));
    for p in files {
        let t = fs::read_to_string(&p).unwrap().to_lowercase();
        for w in MODEL_WORDS {
            assert!(!t.contains(w), "{} names a model (`{w}`)", p.display());
        }
        assert!(
            !t.lines().any(|l| l.starts_with("model:")),
            "{} has a model line",
            p.display()
        );
    }
}

#[test]
fn the_files_hold_no_em_dash_home_path_or_address() {
    let mut files = instruction_files();
    files.push(repo("harness/claude/README.md"));
    files.push(repo("harness/claude/retired.txt"));
    for p in files {
        let t = fs::read_to_string(&p).unwrap();
        assert!(!t.contains('\u{2014}'), "{} has an em dash", p.display());
        assert!(!t.contains("/Users/"), "{} names a home path", p.display());
        assert!(!t.contains("/home/"), "{} names a home path", p.display());
        assert!(
            !t.split_whitespace()
                .any(|w| w.contains('@') && w.contains('.') && !w.starts_with('`')),
            "{} holds an address",
            p.display()
        );
    }
}

#[test]
fn the_commands_table_names_every_command_the_skills_tell_the_reader_to_run() {
    let table = fs::read_to_string(repo("harness/claude/skills/factory/commands.md")).unwrap();
    for p in instruction_files() {
        let t = fs::read_to_string(&p).unwrap();
        for part in t.split('`').skip(1).step_by(2) {
            let words: Vec<&str> = part.split_whitespace().collect();
            if words.first() != Some(&"bf") || words.len() < 2 {
                continue;
            }
            let word = words[1];
            if word.starts_with('-') || word.starts_with('<') || word.starts_with('[') {
                continue;
            }
            assert!(
                table.contains(&format!("bf {word}")),
                "{} tells the reader to run `bf {word}`, which commands.md does not list",
                p.display()
            );
        }
    }
}

#[test]
fn the_settings_fragment_wires_one_guard_one_human_turn_and_no_human_act_in_the_allow_list() {
    let f: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    let pre = f["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(pre.len(), 1, "one guard entry");
    assert_eq!(pre[0]["matcher"], "*");
    assert_eq!(pre[0]["hooks"].as_array().unwrap().len(), 1);
    let mut all = vec![];
    for (_, entries) in f["hooks"].as_object().unwrap() {
        for e in entries.as_array().unwrap() {
            for h in e["hooks"].as_array().unwrap() {
                all.push(h["command"].as_str().unwrap().to_string());
            }
        }
    }
    // The one entry that is no command of the engine speaks when the engine is missing, at two events.
    let no_engine = "sh \"$CLAUDE_PROJECT_DIR/.claude/hooks/no-engine.sh\" ";
    let (spoken, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| c.starts_with(no_engine));
    let events: Vec<&str> = spoken.iter().map(|c| &c[no_engine.len()..]).collect();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events.contains(&"SessionStart") && events.contains(&"UserPromptSubmit"), "{events:?}");
    for c in &all {
        assert!(
            c.starts_with("bf guard ") || c == "bf human-turn" || c.starts_with("bf hook "),
            "a hook entry that is not the engine's own: {c}"
        );
    }
    for rule in f["permissions"]["allow"].as_array().unwrap() {
        let r = rule.as_str().unwrap();
        for human in [
            "bf word",
            "bf gate approve",
            "bf hooks add",
            "bf oldrun",
            "bf human-turn",
            "bf hook ",
            "bf guard",
        ] {
            assert!(!r.contains(human), "the allow list holds `{r}`");
        }
        // The bare form reads the mode. With a mode behind it, or a quote, it sets one.
        let reads_the_mode = ["Bash(bf judge mode)", "Bash(bf judge mode --json)"].contains(&r);
        assert!(reads_the_mode || !r.contains("bf judge"), "the allow list holds `{r}`");
    }
}

/// Install with the human's yes to replace what was changed by hand.
fn install(project: &Path, home: &Path) -> (i32, String) {
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .args(crate::common::replacing(&project.join(".claude")))
        .arg(project)
        .env("HOME", home)
        .env("BF_STATE_HOME", home.join("state"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}

#[test]
fn the_install_takes_out_an_old_install_keeps_a_backup_and_a_second_run_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p");
    fs::create_dir_all(&project).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap()
        .success());
    // An install of the earlier flow: every retired file, a stale stop script and a file of the project's own.
    let claude = project.join(".claude");
    for r in retired() {
        let p = claude.join(&r);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!("old {r}\n")).unwrap();
    }
    crate::common::list_as_written(&claude, &retired());
    fs::create_dir_all(claude.join("hooks")).unwrap();
    fs::write(claude.join("hooks/map-stale.sh"), "old script\n").unwrap();
    fs::create_dir_all(claude.join("agents")).unwrap();
    fs::write(claude.join("agents/mine.md"), "the project's own agent\n").unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();

    let (code, out) = install(&project, &home);
    assert_eq!(code, 0, "{out}");
    for r in retired() {
        assert!(!claude.join(&r).exists(), "{r} is still installed");
        assert!(
            claude.join(format!("{r}.bak")).exists(),
            "{r} has no backup"
        );
    }
    for s in SKILLS {
        assert!(claude.join(format!("skills/{s}/SKILL.md")).exists(), "{s}");
    }
    assert!(claude.join("skills/factory/commands.md").exists());
    assert!(
        claude.join("agents/mine.md").exists(),
        "the project's own file stays"
    );
    let stub = fs::read_to_string(claude.join("hooks/map-stale.sh")).unwrap();
    assert!(stub.contains("exit 0"), "the stale stop script is a stub");

    let before = files_below(&claude);
    let (code2, out2) = install(&project, &home);
    assert_eq!(code2, 0, "{out2}");
    assert_eq!(before, files_below(&claude), "a second run changes nothing");
    assert!(
        !out2.lines().any(|l| l.trim_start().starts_with("updated")
            || l.trim_start().starts_with("created")
            || l.trim_start().starts_with("removed")),
        "a second run reports a change:\n{out2}"
    );
}

#[test]
fn the_page_tool_is_installed_beside_the_main_session_skill_and_the_old_template_is_taken_out() {
    let dir = tempfile::tempdir().unwrap();
    // A copy of the harness that holds a page tool, so the test does not depend on which files the repository
    // holds at this point.
    let harness = dir.path().join("harness");
    assert!(Command::new("cp")
        .arg("-R")
        .arg(repo("harness/claude"))
        .arg(&harness)
        .status()
        .unwrap()
        .success());
    fs::create_dir_all(harness.join("page/template")).unwrap();
    fs::write(harness.join("page/build.py"), "# build\n").unwrap();
    fs::write(harness.join("page/marks.py"), "# marks\n").unwrap();
    fs::write(harness.join("page/template/shell.html"), "<html></html>\n").unwrap();
    let project = dir.path().join("p");
    fs::create_dir_all(project.join(".claude/skills/factory")).unwrap();
    fs::write(
        project.join(".claude/skills/factory/page.html"),
        "old template\n",
    )
    .unwrap();
    crate::common::list_as_written(&project.join(".claude"), &["skills/factory/page.html".into()]);
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap()
        .success());
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let o = Command::new("bash")
        .arg(harness.join("install.sh"))
        .args(crate::common::replacing(&project.join(".claude")))
        .arg(&project)
        .env("HOME", &home)
        .env("BF_STATE_HOME", home.join("state"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert_eq!(o.status.code(), Some(0), "{out}");
    let page = project.join(".claude/skills/factory/page");
    for f in ["build.py", "marks.py", "template/shell.html"] {
        assert!(page.join(f).is_file(), "{f} is not installed");
    }
    assert!(!project.join(".claude/skills/factory/page.html").exists());
    assert!(project
        .join(".claude/skills/factory/page.html.bak")
        .exists());
}
