//! C-24, S-22, S-24, D-39, D-51: the installer refuses a test build with nothing installed, prints its
//! groups from its own strings file, and the conductor's skill holds the rules of spaces and intents.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The text of a key of a flat strings file of the harness.
fn string_of(file: &str, key: &str) -> Option<String> {
    let doc: toml::Table =
        toml::from_str(&read(&format!("harness/claude/strings/{file}"))).unwrap();
    doc.get(key).and_then(|v| v.as_str()).map(String::from)
}

/// Every file of the skill: its loop and its reference files, as one text.
fn skill() -> String {
    let dir = repo("harness/claude/skills/factory");
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- the installer -----------------------------------------------------------------------------

struct Run {
    code: i32,
    out: String,
    err: String,
    proj: PathBuf,
    _tmp: tempfile::TempDir,
}

/// Run the installer on a new project with the binary `bin` as its built binary.
fn install_with(bin: &Path) -> Run {
    install_opts(bin, |_| {}, None)
}

/// The build command the tests give the installer: a distinctive word after the comment mark, so that a
/// refusal that echoed the variable would be seen.
const MARKER_BUILD: &str = "true # marker-build-command-word";

/// Run the installer on a new project that `setup` prepares first, with `path_front` (a folder) first on PATH.
fn install_opts(bin: &Path, setup: impl Fn(&Path), path_front: Option<&Path>) -> Run {
    let tmp = tempfile::TempDir::new().unwrap();
    let proj = fs::canonicalize(tmp.path()).unwrap().join("proj");
    fs::create_dir_all(&proj).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    setup(&proj);
    let mut cmd = Command::new("bash");
    cmd.arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", MARKER_BUILD)
        .env("BF_INSTALL_BIN", bin);
    if let Some(front) = path_front {
        let old = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{}:{old}", front.display()));
    }
    let o = cmd.output().unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).to_string(),
        err: String::from_utf8_lossy(&o.stderr).to_string(),
        proj,
        _tmp: tmp,
    }
}

/// C-42, TH-24, TH-32: run the installer on a fresh project of its own, after the engine cargo built for the
/// test has run `bf init` there, with the state folder and the home folder in temporary folders, and that built
/// engine first on PATH. The stand-in `bin` is only the binary the installer is told to install, since it
/// refuses a test-seam build.
fn install_isolated(bin: &Path, setup: impl Fn(&Path)) -> Run {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let proj = root.join("proj");
    let home = root.join("home");
    let state = root.join("state-home");
    fs::create_dir_all(&proj).unwrap();
    fs::create_dir_all(&home).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    let built = Path::new(env!("CARGO_BIN_EXE_bf"));
    let init = Command::new(built)
        .arg("init")
        .current_dir(&proj)
        .env("HOME", &home)
        .env("BF_STATE_HOME", &state)
        .output()
        .unwrap();
    assert!(
        init.status.success(),
        "bf init: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    setup(&proj);
    let old = std::env::var("PATH").unwrap_or_default();
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("HOME", &home)
        .env("BF_STATE_HOME", &state)
        .env("BF_INSTALL_BUILD_COMMAND", MARKER_BUILD)
        .env("BF_INSTALL_BIN", bin)
        .env(
            "PATH",
            format!("{}:{old}", built.parent().unwrap().display()),
        )
        .output()
        .unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).to_string(),
        err: String::from_utf8_lossy(&o.stderr).to_string(),
        proj,
        _tmp: tmp,
    }
}

/// A stand-in binary: a shell script that runs `body` whatever its arguments.
fn stand_in(dir: &Path, body: &str) -> PathBuf {
    let p = dir.join("bf-stand-in");
    fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// S-22: a refusal prints no value of a variable: neither the path in BF_INSTALL_BIN nor the build command.
fn prints_no_variable_value(r: &Run, bin: &Path) {
    for text in [&r.err, &r.out] {
        assert!(!text.contains(bin.to_str().unwrap()), "{text}");
        assert!(!text.contains("marker-build-command-word"), "{text}");
    }
    let release = string_of("install.toml", "install.release_build_command").unwrap();
    assert!(r.err.contains(&release), "{}", r.err);
}

fn nothing_installed(r: &Run) {
    assert!(
        !r.proj.join(".claude").exists(),
        "a file was installed: {}",
        r.out
    );
    assert_ne!(r.code, 0);
}

#[test]
fn the_installer_refuses_a_binary_built_with_the_test_feature() {
    let r = install_with(Path::new(env!("CARGO_BIN_EXE_bf")));
    nothing_installed(&r);
    prints_no_variable_value(&r, Path::new(env!("CARGO_BIN_EXE_bf")));
    let want = string_of("install.toml", "install.refuse_test_seam_build").unwrap();
    let head = want.split('{').next().unwrap().to_string();
    assert!(r.err.contains(head.trim()), "{}", r.err);
    assert!(r.err.contains("BF_TEST_ACCOUNT_HOME"), "{}", r.err);
    assert!(!r.out.contains("Role files"), "{}", r.out);
}

#[test]
fn a_stand_in_that_says_true_while_its_plain_version_prints_no_seam_line_is_refused() {
    let d = tempfile::TempDir::new().unwrap();
    let bin = stand_in(
        d.path(),
        "if [ \"$1\" = \"--json\" ] || [ \"$2\" = \"--json\" ]; then echo '{\"test_seam\":true}'; else echo 'bf 1.0.0'; fi",
    );
    let r = install_with(&bin);
    nothing_installed(&r);
    prints_no_variable_value(&r, &bin);
    assert!(r.err.contains("test build"), "{}", r.err);
}

#[test]
fn a_binary_whose_version_cannot_be_read_is_refused_with_its_exit_code() {
    let d = tempfile::TempDir::new().unwrap();
    for (label, body, code) in [
        ("non-zero", "echo '{\"test_seam\":false}'; exit 3", "3"),
        ("nothing", "exit 0", "0"),
        ("no object", "echo 'bf 1.0.0'", "0"),
        ("no field", "echo '{\"version\":\"1\"}'", "0"),
        ("not a boolean", "echo '{\"test_seam\":\"false\"}'", "0"),
        ("an array", "echo '[false]'", "0"),
        ("killed", "kill -9 $$", "137"),
    ] {
        let bin = stand_in(d.path(), body);
        let r = install_with(&bin);
        nothing_installed(&r);
        prints_no_variable_value(&r, &bin);
        assert!(
            r.err.contains("could not read whether the built binary"),
            "{label}: {}",
            r.err
        );
        assert!(
            r.err.contains(&format!("gave {code}")),
            "{label}: {}",
            r.err
        );
    }
}

#[test]
fn a_release_build_stand_in_installs_and_the_output_has_its_groups_in_order() {
    let d = tempfile::TempDir::new().unwrap();
    let bin = stand_in(d.path(), "echo '{\"version\":\"1\",\"test_seam\":false}'");
    let r = install_with(&bin);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    let at = |key: &str| {
        let text = string_of("install.toml", key).unwrap();
        r.out
            .find(text.split('{').next().unwrap())
            .unwrap_or_else(|| panic!("{key} is not in the output: {}", r.out))
    };
    let folder = at("install.folder");
    let roles = at("install.roles.heading");
    let skill = at("install.skill.heading");
    let settings = at("install.settings.heading");
    assert!(
        folder < roles && roles < skill && skill < settings,
        "{}",
        r.out
    );
    let roles_n = fs::read_dir(repo("harness/claude/agents"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "md")
        })
        .count();
    assert!(
        r.out.contains(&format!("  {roles_n} role files installed")),
        "{}",
        r.out
    );
    assert!(r.out.contains("set       status line"), "{}", r.out);
    assert!(r.out.trim_end().ends_with(
        string_of("install.toml", "install.next.project")
            .unwrap()
            .as_str()
    ));
    assert!(r.proj.join(".claude/skills/factory/chat.toml").is_file());
}

/// S-22 `filled`: a project that holds a factory folder and replaced files. The line that the records are
/// untouched comes before the line of what to say next, and the settings backup and the replaced file are shown.
#[test]
fn a_project_with_a_factory_prints_the_records_untouched_line_and_the_backups() {
    let d = tempfile::TempDir::new().unwrap();
    let bin = stand_in(d.path(), "echo '{\"version\":\"1\",\"test_seam\":false}'");
    let r = install_opts(
        &bin,
        |proj| {
            fs::create_dir_all(proj.join("factory")).unwrap();
            fs::create_dir_all(proj.join(".claude/agents")).unwrap();
            fs::write(proj.join(".claude/agents/builder.md"), "an older copy\n").unwrap();
            fs::write(
                proj.join(".claude/agents/reviewer.md"),
                "an older reviewer\n",
            )
            .unwrap();
            fs::write(proj.join(".claude/settings.json"), "{}\n").unwrap();
        },
        None,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    let text = |key: &str| string_of("install.toml", key).unwrap();
    let untouched = text("install.records_untouched");
    let next = text("install.next.project");
    let (u, n) = (r.out.find(&untouched), r.out.find(&next));
    assert!(u.is_some() && n.is_some() && u < n, "{}", r.out);
    // A file of the four is replaced with its backup kept, and a file of the 13 old ones is taken out with its backup kept.
    let updated = text("install.row.updated").replace("{path}", ".claude/agents/reviewer.md");
    assert!(r.out.contains(&updated), "{}", r.out);
    assert!(proj_file(&r, ".claude/agents/reviewer.md.bak").is_file());
    let removed = text("install.row.removed").replace("{path}", ".claude/agents/builder.md");
    assert!(r.out.contains(&removed), "{}", r.out);
    assert!(!proj_file(&r, ".claude/agents/builder.md").exists());
    assert!(proj_file(&r, ".claude/agents/builder.md.bak").is_file());
    let backup = text("install.backup").replace("{path}", ".claude/settings.json.bak");
    assert!(r.out.contains(&backup), "{}", r.out);
    // A project with no factory folder prints no such line.
    let plain = install_with(&bin);
    assert!(!plain.out.contains(&untouched), "{}", plain.out);
}

fn proj_file(r: &Run, rel: &str) -> PathBuf {
    r.proj.join(rel)
}

/// The 13 role files of the harness before the four (R-82, C-42).
const OLD_ROLE_FILES: [&str; 13] = [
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

/// R-82 acceptance 4, C-42, TH-32: in a fresh project that holds the 15 old role files the installer puts the
/// four files in place, takes out the 13 others with their backups kept, installs every skill folder with its
/// scripts, and sets the guard's matcher to every tool.
#[test]
fn the_installer_puts_the_four_files_and_every_skill_folder_in_place_and_hooks_every_tool() {
    let d = tempfile::TempDir::new().unwrap();
    let bin = stand_in(d.path(), "echo '{\"version\":\"1\",\"test_seam\":false}'");
    let r = install_isolated(&bin, |proj| {
        fs::create_dir_all(proj.join(".claude/agents")).unwrap();
        for name in OLD_ROLE_FILES.iter().chain(["reviewer", "verifier"].iter()) {
            fs::write(
                proj.join(format!(".claude/agents/{name}.md")),
                format!("old {name}\n"),
            )
            .unwrap();
        }
        fs::write(
            proj.join(".claude/agents/mine.md"),
            "the project's own agent\n",
        )
        .unwrap();
    });
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    // The four files are installed, and the two that were there before are replaced with a backup.
    for name in ["implementer", "reviewer", "verifier", "judge"] {
        let installed = proj_file(&r, &format!(".claude/agents/{name}.md"));
        assert!(installed.is_file(), "{name}");
        assert!(
            fs::read_to_string(&installed)
                .unwrap()
                .contains(&format!("name: {name}\n")),
            "{name}"
        );
    }
    for name in ["reviewer", "verifier"] {
        let bak = proj_file(&r, &format!(".claude/agents/{name}.md.bak"));
        assert_eq!(fs::read_to_string(bak).unwrap(), format!("old {name}\n"));
    }
    // The 13 others are gone with their backups kept, and the project's own agent file stays.
    for name in OLD_ROLE_FILES {
        assert!(
            !proj_file(&r, &format!(".claude/agents/{name}.md")).exists(),
            "{name} is still installed"
        );
        let bak = proj_file(&r, &format!(".claude/agents/{name}.md.bak"));
        assert_eq!(fs::read_to_string(bak).unwrap(), format!("old {name}\n"));
    }
    assert!(proj_file(&r, ".claude/agents/mine.md").is_file());
    let mut md: Vec<String> = fs::read_dir(proj_file(&r, ".claude/agents"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".md"))
        .collect();
    md.sort();
    assert_eq!(
        md,
        [
            "implementer.md",
            "judge.md",
            "mine.md",
            "reviewer.md",
            "verifier.md"
        ]
    );
    // Every skill folder of the harness is installed, with its scripts.
    let mut folders = 0;
    for e in fs::read_dir(repo("harness/claude/skills")).unwrap() {
        let p = e.unwrap().path();
        if !p.is_dir() {
            continue;
        }
        folders += 1;
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            proj_file(&r, &format!(".claude/skills/{name}/SKILL.md")).is_file(),
            "{name}"
        );
    }
    assert!(folders >= 20, "{folders} skill folders");
    assert!(proj_file(
        &r,
        ".claude/skills/design-consistency/scripts/consistency.py"
    )
    .is_file());
    // The guard's entry holds every tool.
    let settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(proj_file(&r, ".claude/settings.json")).unwrap())
            .unwrap();
    let pre = settings["hooks"]["PreToolUse"].as_array().unwrap();
    let guard = pre
        .iter()
        .find(|e| {
            e["hooks"].as_array().is_some_and(|h| {
                h.iter()
                    .any(|x| x["command"].as_str().is_some_and(|c| c.contains("guard")))
            }) && e["matcher"] != "AskUserQuestion"
        })
        .unwrap_or_else(|| panic!("{settings}"));
    assert_eq!(guard["matcher"], "*", "{guard}");
}

/// S-22 `kept`: a project with a status line of its own keeps it, says so, and names the step that sets the
/// engine's.
#[test]
fn a_project_with_its_own_status_line_keeps_it_and_prints_the_note() {
    let d = tempfile::TempDir::new().unwrap();
    let bin = stand_in(d.path(), "echo '{\"version\":\"1\",\"test_seam\":false}'");
    let r = install_opts(
        &bin,
        |proj| {
            fs::create_dir_all(proj.join(".claude")).unwrap();
            fs::write(
                proj.join(".claude/settings.json"),
                "{\"statusLine\":{\"type\":\"command\",\"command\":\"my-own-line\"}}\n",
            )
            .unwrap();
        },
        None,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    let head = |key: &str| {
        let t = string_of("install.toml", key).unwrap();
        t.split('{').next().unwrap().to_string()
    };
    assert!(
        r.out.contains(head("install.status_line.kept").trim_end()),
        "{}",
        r.out
    );
    assert!(
        r.out
            .contains(head("install.status_line.kept.note").trim_start()),
        "{}",
        r.out
    );
    assert!(
        !r.out.contains(head("install.status_line.set").trim()),
        "{}",
        r.out
    );
    let settings = fs::read_to_string(r.proj.join(".claude/settings.json")).unwrap();
    assert!(settings.contains("my-own-line"), "{settings}");
}

/// F-1033: the hooks run the `bf` found on PATH, so a seam build there is named, whichever binary the
/// installer just checked.
#[test]
fn a_seam_build_first_on_the_path_is_named_in_a_warning() {
    let d = tempfile::TempDir::new().unwrap();
    let good = stand_in(d.path(), "echo '{\"version\":\"1\",\"test_seam\":false}'");
    let front = tempfile::TempDir::new().unwrap();
    let on_path = front.path().join("bf");
    fs::write(&on_path, "#!/bin/sh\necho '{\"test_seam\":true}'\n").unwrap();
    fs::set_permissions(&on_path, fs::Permissions::from_mode(0o755)).unwrap();
    let r = install_opts(&good, |_| {}, Some(front.path()));
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    let head = string_of("install.toml", "install.warning.path_bf_test_build").unwrap();
    assert!(r.err.contains(head.split('{').next().unwrap()), "{}", r.err);
    assert!(r.err.contains(on_path.to_str().unwrap()), "{}", r.err);
    // The same folder with a release build first on the PATH gives no such warning.
    fs::write(&on_path, "#!/bin/sh\necho '{\"test_seam\":false}'\n").unwrap();
    let ok = install_opts(&good, |_| {}, Some(front.path()));
    assert!(
        !ok.err.contains(head.split('{').next().unwrap()),
        "{}",
        ok.err
    );
    // A program on the PATH whose answer cannot be read is named too.
    fs::write(&on_path, "#!/bin/sh\nexit 4\n").unwrap();
    let bad = install_opts(&good, |_| {}, Some(front.path()));
    let unread = string_of("install.toml", "install.warning.path_bf_unreadable").unwrap();
    assert!(
        bad.err.contains(unread.split('{').next().unwrap()),
        "{}",
        bad.err
    );
}

#[test]
fn every_line_the_installer_prints_is_a_key_of_its_strings_file() {
    let script = read("harness/claude/install.sh");
    for line in script.lines() {
        let t = line.trim_start();
        assert!(
            !(t.starts_with("echo \"") && t.contains("refused")),
            "a fixed line in the installer: {line}"
        );
        // No text built into the rows of the settings group, and no other fixed echo of a sentence.
        assert!(
            !t.contains("added.append(\"") && !t.contains("added.append('"),
            "fixed text in a settings row: {line}"
        );
        assert!(
            !(t.starts_with("echo \"")
                && t.contains(' ')
                && !t.contains("$(say ")
                && !t.contains("the strings file has no key")),
            "a fixed line in the installer: {line}"
        );
    }
    let doc: toml::Table = toml::from_str(&read("harness/claude/strings/install.toml")).unwrap();
    for key in script
        .split(|c: char| c.is_whitespace() || c == '"' || c == '(' || c == ',')
        .filter(|w| {
            w.starts_with("install.")
                && !w.ends_with(".sh")
                && !w.ends_with('.')
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        })
    {
        assert!(doc.contains_key(key), "the strings file lacks `{key}`");
    }
}

// ---- the skill ---------------------------------------------------------------------------------

#[test]
fn the_skill_holds_the_rule_acting_on_the_hook_notice() {
    let s = skill();
    assert!(s.contains("**Acting on the hook's notice.**"));
    for want in [
        "ask the human one question",
        "no intent as your pick or a default, also when only one is open",
        "`bf intent use <name> --quote \"<words>\"` only on the human's answer",
        "create the intent on those words",
        "`cli.refusal.tie_before_notice`",
        "ask for the idea",
        "offer to bring one back by its name",
        "opened through the harness's own start",
        "in the session the human opens by the step you gave them",
        "is the words that move it, so run it on them and ask no intent question first",
    ] {
        assert!(s.contains(want), "the skill lacks `{want}`");
    }
}

#[test]
fn the_skill_never_ties_on_the_message_the_notice_came_with() {
    let s = skill();
    assert!(s.contains("Never tie the session on the words of the message the notice came with"));
    assert!(s.contains("is tied to a space or an intent only on the human's own words"));
    assert!(s.contains("`choose-intent`") || s.contains("`chat.session.choose_intent`"));
}

#[test]
fn the_choose_intent_key_is_in_the_harness_strings_and_no_copy_is_in_the_skill() {
    let copy = string_of("chat.toml", "chat.session.choose_intent").expect("the key");
    assert!(!copy.trim().is_empty());
    let s = skill();
    assert!(s.contains("`chat.session.choose_intent`"));
    assert!(
        !s.contains(copy.split('{').next().unwrap().trim()),
        "the question's copy is in the skill"
    );
    // The line names no default and no pick.
    let low = copy.to_lowercase();
    assert!(!low.contains("default") && !low.contains("recommend"));
}

#[test]
fn the_skill_uses_do_not_make_current_only_on_the_human_words() {
    let s = skill();
    assert!(s.contains("**Setting and changing the intent.**"));
    let rule = s
        .lines()
        .find(|l| l.contains("--do-not-make-current"))
        .expect("the rule");
    assert!(rule.contains("only when their words say"), "{rule}");
    assert_eq!(s.matches("--do-not-make-current").count(), 1);
}

#[test]
fn the_skill_asks_for_named_words_after_no_id_needs_name_and_the_notice_question_after_tie_before_notice(
) {
    let s = skill();
    let line_with = |k: &str| {
        s.lines()
            .find(|l| l.contains(k) && l.contains("show the refusal"))
            .unwrap_or_else(|| panic!("no line for {k}"))
            .to_string()
    };
    let a = line_with("`cli.refusal.no_id_needs_name`");
    assert!(
        a.contains("four parts")
            && (a.contains("names the intent") || a.contains("name the intent")),
        "the line of no_id_needs_name lacks the four parts or the intent's name: {a}"
    );
    assert!(a.contains("the word space"), "{a}");
    let b = line_with("`cli.refusal.tie_before_notice`");
    assert!(b.contains("four parts"), "{b}");
    assert!(b.contains("tie only on the answer"), "{b}");
    // The notice's question is the line of `chat.session.choose_intent`, said before any tie.
    let acting = s
        .lines()
        .find(|l| l.contains("**Acting on the hook's notice.**"))
        .expect("the rule");
    assert!(acting.contains("`chat.session.choose_intent`"), "{acting}");
}

#[test]
fn the_skill_moves_a_new_session_to_the_space_only_on_a_request_that_names_it_with_the_word_space()
{
    let s = skill();
    assert!(s.contains("`bf space use <space> --quote`"));
    assert!(s.contains("run `bf space use <space> --quote` only on their words"));
    assert!(s.contains("with the word space beside it"));
    assert!(s.contains("never run `bf space edit`"));
    assert!(s.contains("the harness's own start"));
    assert!(s.contains("hand the human the step to open a new session"));
}

#[test]
fn the_skill_holds_every_named_rule_and_named_line_of_c24() {
    let s = skill();
    for rule in [
        "**A workspace with no intent.**",
        "**A new space.**",
        "**The space's files are not yours.**",
        "**Asking again.**",
    ] {
        assert!(s.contains(rule), "the skill lacks {rule}");
    }
    // The conductor mark and the count of the session's own work stay in the skill, in their words.
    assert!(s.contains("carries the conductor mark"));
    assert!(s.contains("Your own work is counted for the intent your session is tied to"));
    for line in [
        "chat.session.first_lines",
        "chat.intent.question",
        "chat.intent.answer.part",
        "chat.intent.answer.new",
        "chat.intent.ask_idea",
        "chat.decision.ask_words",
        "chat.session.move_words",
        "chat.space.change_session.words",
        "chat.space.change_session.start",
        "chat.space.change_session.step",
        "chat.page.link",
        "chat.others.wait",
    ] {
        assert!(s.contains(&format!("`{line}`")), "the skill lacks {line}");
    }
    assert!(s.contains("`bf space edit diff`"));
}

#[test]
fn the_designers_skills_name_the_heavy_tests_decision_and_each_units_tests() {
    let a = read("harness/claude/skills/design-architecture/SKILL.md");
    assert!(a.contains("Record the decision about heavy tests first"));
    let p = read("harness/claude/skills/design-plan/SKILL.md");
    assert!(p.contains("Name each unit's tests"));
}

#[test]
fn every_skill_file_and_role_file_is_at_most_200_lines() {
    // Every folder of every skill, at any depth, and the agents folder: a Markdown file is held to the limit.
    let mut stack = vec![repo("harness/claude/skills"), repo("harness/claude/agents")];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "md") {
                let n = fs::read_to_string(&p).unwrap().lines().count();
                assert!(n <= 200, "{} has {n} lines", p.display());
                seen += 1;
            }
        }
    }
    assert!(seen > 30, "only {seen} instruction files found");
}
