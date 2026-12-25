//! The texts that tell each role where rules come from, and the example checks for a watch: each example is
//! silent below its limit and prints one line past it.

use crate::common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

const WHO_SETS: &str = "Only the main session, or a session it names, sets or takes off a rule";
const NO_HUMAN_WORDS: &str = "No session, agent or script writes or passes words as the human";

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

#[test]
fn each_role_is_told_where_rules_come_from() {
    // Every session and agent of an installed project reads the installed rule file.
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p");
    let home = dir.path().join("home");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&home).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap()
        .success());
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&project)
        .env("HOME", &home)
        .env("BF_STATE_HOME", home.join("state"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rules = fs::read_to_string(project.join(".claude/rules/factory.md")).unwrap();
    for line in [WHO_SETS, NO_HUMAN_WORDS] {
        assert!(rules.contains(line), "the installed rules lack: {line}");
    }
    for part in [
        "none takes up or resumes a session to give it words",
        "A human's approval is only what the human typed or picked",
        "The human's own word does it from any session.",
    ] {
        assert!(rules.contains(part), "the installed rules lack: {part}");
    }
    // The installer's own list holds the file, so it travels with the harness.
    let list = fs::read_to_string(project.join(".claude/.bf-harness")).unwrap();
    assert!(list.contains("rules/factory.md"), "{list}");
    let conductor =
        fs::read_to_string(project.join(".claude/skills/conductor/SKILL.md")).unwrap();
    assert!(conductor.contains(WHO_SETS));
    assert!(conductor.contains("The human's own word does it from any session"));
    let main = fs::read_to_string(project.join(".claude/skills/factory/SKILL.md")).unwrap();
    assert!(main.contains("## You lead the work"));
    for agent in ["implementer", "judge", "migrator", "reviewer", "verifier"] {
        let text =
            fs::read_to_string(project.join(format!(".claude/agents/{agent}.md"))).unwrap();
        assert!(
            text.contains("Run `bf next` for the rules that apply to you."),
            "{agent}"
        );
    }
}

/// Runs one example script in `cwd` with `tmp` as its temporary folder and gives the lines it printed.
fn run(script: &str, args: &[&str], cwd: &Path, tmp: &Path) -> Vec<String> {
    let o = Command::new("sh")
        .arg(repo("harness/claude/skills/ways-to-build/scripts").join(script))
        .args(args)
        .current_dir(cwd)
        .env("TMPDIR", tmp)
        .output()
        .unwrap();
    assert!(
        o.status.success() && o.stderr.is_empty(),
        "{script}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn git(cwd: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Each example is shown with the line that registers it, and that line runs the script that was tried.
#[test]
fn each_watch_example_names_the_line_that_registers_it() {
    let skill = repo("harness/claude/skills/ways-to-build");
    let text = fs::read_to_string(skill.join("watch-examples.md")).unwrap();
    for script in fs::read_dir(skill.join("scripts")).unwrap() {
        let name = script.unwrap().file_name().into_string().unwrap();
        let line = text
            .lines()
            .find(|l| l.starts_with("Register it: ") && l.contains(&name))
            .unwrap_or_else(|| panic!("{name} has no line that registers it"));
        assert!(line.contains("`bf hooks add watch --command "), "{line}");
    }
}

/// The shell of macOS is bash 3.2, which this suite cannot run. It misreads a `case` or a longer program inside
/// a command substitution and it lacks the newer forms of bash, so each script keeps a substitution on its
/// own line and uses none of those forms. Each is also read by the shells at hand without being run.
#[test]
fn watch_examples_are_written_for_the_oldest_shell() {
    let scripts = repo("harness/claude/skills/ways-to-build/scripts");
    for script in fs::read_dir(scripts).unwrap() {
        let path = script.unwrap().path();
        for shell in [&["sh", "-n"][..], &["bash", "--posix", "-n"][..]] {
            let o = Command::new(shell[0])
                .args(&shell[1..])
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                o.status.success(),
                "{shell:?} {}: {}",
                path.display(),
                String::from_utf8_lossy(&o.stderr)
            );
        }
        let text = fs::read_to_string(&path).unwrap();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let at = format!("{}: {line}", path.display());
            for newer in [
                "mapfile",
                "readarray",
                "declare -A",
                ",,}",
                "^^}",
                "[-1]",
                "[[",
            ] {
                assert!(!line.contains(newer), "`{newer}` in {at}");
            }
            for (start, _) in line.match_indices("$(") {
                let mut open = 0;
                let end = line[start..].find(|c| {
                    open += i32::from(c == '(') - i32::from(c == ')');
                    c == ')' && open == 0
                });
                let end = end.unwrap_or_else(|| panic!("a substitution over lines: {at}"));
                let inside = &line[start..start + end];
                assert!(
                    !inside.split_whitespace().any(|w| w == "case"),
                    "a case inside a substitution: {at}"
                );
            }
        }
    }
}

#[test]
fn watch_examples_are_silent_below_their_limit() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p");
    let tmp = dir.path().join("tmp");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&tmp).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "old"]);
    let copy = dir.path().join("worker");
    git(
        &project,
        &["worktree", "add", "-q", "-b", "work", copy.to_str().unwrap()],
    );
    // A limit no real run reaches, in minutes.
    let far = "999999999";

    assert!(run("trunk-still.sh", &[far, "main"], &project, &tmp).is_empty());
    let still = run("trunk-still.sh", &["20", "main"], &project, &tmp);
    assert_eq!(still.len(), 1, "{still:?}");

    // A copy made just now is not quiet, however old its newest commit is.
    assert!(run("quiet-worker.sh", &["60"], &project, &tmp).is_empty());
    assert!(Command::new("touch")
        .args(["-t", "202001010000"])
        .arg(project.join(".git/worktrees/worker/gitdir"))
        .status()
        .unwrap()
        .success());
    let quiet = run("quiet-worker.sh", &["60"], &project, &tmp);
    assert_eq!(quiet.len(), 1, "{quiet:?}");
    assert!(quiet[0].contains("worker"), "{quiet:?}");
    assert!(run("quiet-worker.sh", &[far], &project, &tmp).is_empty());

    assert!(run("load-high.sh", &["100000"], &project, &tmp).is_empty());
    assert_eq!(run("load-high.sh", &["0"], &project, &tmp).len(), 1);

    // A process whose command line holds a text of this test's own.
    let marker = format!("bf-queued-{}", std::process::id());
    assert!(run("check-queued.sh", &["0", &marker], &project, &tmp).is_empty());
    let mut child = Command::new("sh")
        // `read` is the shell's own, so no second process outlives the kill.
        .args(["-c", "read line; :", &marker])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Another watch that looks at the same moment holds the text too, and is not counted.
    let mut other = Command::new("sh")
        .args(["-c", "read line; :", "check-queued.sh", &marker])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let below = run("check-queued.sh", &["1", &marker], &project, &tmp);
    let above = run("check-queued.sh", &["0", &marker], &project, &tmp);
    child.kill().unwrap();
    child.wait().unwrap();
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(below.is_empty(), "{below:?}");
    assert_eq!(above.len(), 1, "{above:?}");

    // The first look only remembers. A remembered value far over the free space stands for a fast loss.
    let at = project.to_str().unwrap();
    assert!(run("disk-shrinks.sh", &["1", at], &project, &tmp).is_empty());
    let seen: Vec<PathBuf> = fs::read_dir(&tmp)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(seen.len(), 1, "one small file of its own: {seen:?}");
    let free: u64 = fs::read_to_string(&seen[0]).unwrap().trim().parse().unwrap();
    fs::write(&seen[0], format!("{}\n", free + 50_000_000)).unwrap();
    assert!(run("disk-shrinks.sh", &["99999999", at], &project, &tmp).is_empty());
    fs::write(&seen[0], format!("{}\n", free + 50_000_000)).unwrap();
    assert_eq!(run("disk-shrinks.sh", &["100", at], &project, &tmp).len(), 1);
}

#[test]
fn the_pulse_is_allowed_and_recording_a_remote_check_is_not() {
    let fragment: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    let pulse: Vec<&str> = fragment["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.as_str())
        .filter(|r| r.contains("bf pulse"))
        .collect();
    // A star right after `bf pulse` would take in `record`. A star after `--` takes the flags of the reading
    // form, such as the intent's name, and no `record` that stands where the command is written.
    assert_eq!(pulse, ["Bash(bf pulse)", "Bash(bf pulse --*)"]);
}

#[test]
fn a_worker_may_hand_back_without_a_prompt_and_sets_no_duty_that_way() {
    let fragment: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    let allow: Vec<&str> = fragment["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.as_str())
        .collect();
    for wanted in ["bf job handback", "bf duty list", "bf duty prove"] {
        assert!(
            allow.contains(&format!("Bash({wanted} *)").as_str()),
            "{wanted}"
        );
    }
    // `run` starts any command, and `add` and `drop` set and take off a rule.
    for rule in &allow {
        for never in ["bf duty *", "bf duty run", "bf duty add", "bf duty drop"] {
            assert!(!rule.contains(never), "{rule}");
        }
    }
}

#[test]
fn the_installer_writes_no_rule_file_through_a_link() {
    for linked in ["rules", "rules/factory.md", "rules/factory.md.bak"] {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        let home = dir.path().join("home");
        let outside = dir.path().join("outside");
        for d in [&project, &home, &outside] {
            fs::create_dir_all(d).unwrap();
        }
        git(&project, &["init", "-q", "-b", "main"]);
        let at = project.join(".claude").join(linked);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        let to = if linked == "rules" {
            outside.clone()
        } else {
            outside.join("file")
        };
        std::os::unix::fs::symlink(&to, &at).unwrap();
        let o = Command::new("bash")
            .arg(repo("harness/claude/install.sh"))
            .arg(&project)
            .env("HOME", &home)
            .env("BF_STATE_HOME", home.join("state"))
            .env("BF_INSTALL_BUILD_COMMAND", "true")
            .env("BF_INSTALL_BIN", STAND_IN_BF)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{linked}");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "{linked}");
        assert!(
            !project.join(".claude/agents").exists(),
            "{linked}: nothing is written before the refusal"
        );
    }
}

/// The main session is told when to propose a rule, at which level, and what keeps waking it.
#[test]
fn the_skills_say_how_a_rule_is_proposed_and_what_wakes_a_lead() {
    let skill = |name: &str| {
        fs::read_to_string(repo(&format!("harness/claude/skills/{name}/SKILL.md"))).unwrap()
    };
    let main = skill("factory");
    for part in [
        "`bf rule propose --level factory|space|intent",
        "Do it at any time",
        "closes it without effect",
        "an item of kind `rule` in a record",
        "Prefer `space`",
        "only for what every space must follow",
        "what only this piece of work needs",
        "holds over a factory rule in its space",
        "never overrides a rule the human accepted",
        "read the rules of the factory and of your space and the way of building again, and say what you reuse",
    ] {
        assert!(main.contains(part), "{part}");
    }
    for text in [main, skill("conductor")] {
        for part in [
            "A watch does not last. Start it again every time it ends",
            "keep `--minutes` well under it",
            "repeating scheduled task of the harness",
            "`bf watch --wake slow --every <its minutes>`",
            "In a cloud session prefer",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }
}

/// The lead looks for slowness at every wake: both skills, `bf next` for a lead and the watch's report say what to
/// look at first, and all but the report say what to do about it.
#[test]
fn a_lead_is_told_the_three_looks_of_every_wake() {
    let looks = [
        "look at three things before anything else",
        "the rate now against the hours before",
        "what is finished and waits, and for what",
        "who has been silent, or asked and got no answer",
    ];
    let act = [
        "is a fault in the way of building, not a fact to accept",
        "or split the long check",
        "When the rate fell, find the cause before you go on and say it in one line with the numbers",
        "Then change the team or the flow",
        "when a reader or a verifier is busy, start another",
        "with what you did about it",
        // The loop: list, think, apply, measure, start again.
        "do not fix one thing and go on",
        "List everything that costs time between",
        "For each, think of what would remove or shorten it",
        "Apply what is cheap and safe at once.",
        "Measure again, and repeat from the first step until a round finds nothing worth doing.",
        "When a new slow place shows, start the loop again.",
        "`factory/slowness.md`",
        // Whom a check belongs to.
        "A check belongs to the work it checks, not to a standing checker",
        "stays with its task through all its rounds",
        "After three rounds on one part with the same builder, a fresh reader takes that part.",
    ];
    let fx = Fx::light_intent();
    assert!(!fx.must(&["next"]).stdout.contains(looks[0]), "no job is open");
    let jobs = fx.project().layout.jobs_dir();
    fs::create_dir_all(&jobs).unwrap();
    fs::write(jobs.join("door"), "Fix the door.\n").unwrap();
    let skill = |name: &str| {
        fs::read_to_string(repo(&format!("harness/claude/skills/{name}/SKILL.md"))).unwrap()
    };
    for text in [skill("factory"), skill("conductor"), fx.must(&["next"]).stdout] {
        for part in looks.iter().chain(&act) {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    let report = fx.must(&["watch", "--wake", "time", "--minutes", "0"]).stdout;
    for part in looks {
        assert!(report.to_lowercase().contains(&part.to_lowercase()), "{part}: {report}");
    }
}

/// The lead decides how the work runs and how heavy the checks are: the skill of the main session and `bf next` for a
/// lead say so, what to decide and what holds during the build, and put no question about it to the human.
#[test]
fn the_lead_is_told_to_own_the_flow_and_decide_how_heavy_the_checks_are() {
    let main = fs::read_to_string(repo("harness/claude/skills/factory/SKILL.md")).unwrap();
    let own = [
        "You own how the work runs.",
        "one design gate and one final verification with its gate",
        "is an idea unless they say plainly that it is a must",
        "what you take, what you change and what you leave, each with its reason",
        "what the product does is a requirement",
    ];
    let decide = [
        "show it at the design gate, where the human can object",
        "hard core of this project, where a mistake costs the most",
        "a small change outside the hard core needs before it lands",
        "side by side, as a net.",
        "Which checks run once per piece of work and not once per fix.",
        "the test that showed the defect and the tests of its area",
        "one reader on the difference and the whole suite",
        "independent verification once per piece",
        "full chain only for the hard core",
        "Ask the human only what you cannot decide from the project itself.",
    ];
    let build = [
        "one after another when they do not depend on each other",
        "that is a slow place",
        "`bf pulse` gives the times of the checks",
        "only from measured times, and say which part of it is a guess",
        "is made faster, not skipped",
    ];
    for part in own.iter().chain(&decide).chain(&build) {
        assert!(main.contains(part), "the skill lacks: {part}");
    }

    assert!(!main.contains("How long do you accept to wait"));

    // While the intent begins it hears what to decide, and with an open job what holds during the build.
    let fx = Fx::light_intent();
    let begins = fx.must(&["next"]).stdout;
    for part in own.iter().chain(&decide) {
        assert!(begins.contains(part), "{part}: {begins}");
    }
    assert!(!begins.contains(build[0]), "{begins}");
    let jobs = fx.project().layout.jobs_dir();
    fs::create_dir_all(&jobs).unwrap();
    fs::write(jobs.join("door"), "Fix the door.\n").unwrap();
    let builds = fx.must(&["next"]).stdout;
    for part in own.iter().chain(&build) {
        assert!(builds.contains(part), "{part}: {builds}");
    }
}

/// What a move of an old run may not lose is said where it is written, and whose step the reading is, in every text
/// that tells somebody about a move.
#[test]
fn the_texts_of_a_move_say_what_a_promise_keeps_and_who_reads_it() {
    let read = |rel: &str| fs::read_to_string(repo(rel)).unwrap();
    let migrator = read("harness/claude/agents/migrator.md");
    for part in [
        "The move makes new records out of the approved words",
        "**Keep the approved words.**",
        "## When a line is rewritten",
        "Kept words can be out of date",
        "One promise for each old claim record",
        "`bf oldrun units RUN ID`",
        "[R-12 field acceptance]",
        "stays whole and stays closed",
        "Each unit of an approved text is named",
        "gives one true reason in the same line as the units",
        "\"Carried elsewhere\" is no reason",
        "No promise takes its meaning from another",
        "- W-1 | contradiction |",
        "something none of its named sources says",
        "questions, markets statements, legal findings",
        "`open`, `answered` (a fix took it and no review judged the fix) and `settled by judge` are still work",
        "An id stands once in all the new files",
        "--kind requirement",
        "bf -C PROJECT oldrun",
        "leaves nothing but the reading",
        "You do not judge your own files",
        "A text approved by the judge never counts here",
        "An edit makes its item unread again, and no other",
        "a part `said:` with their words",
        "what the readers are not given",
        "What you compared by yourself",
    ] {
        assert!(migrator.contains(part), "the migrator's file lacks: {part}");
    }
    // What is still open or cannot be read is kept by an item of its own kind.
    assert!(migrator.contains("kind `finding`, `amendment`, `judged`, `unit` or `unread`"));
    // The kinds that are counted are the ones the check counts, and each is named.
    for kind in bf::oldrun::check::MACHINERY {
        assert!(migrator.contains(&format!("`{kind}`")), "{kind}");
    }
    let main = read("harness/claude/skills/factory/SKILL.md");
    let detector = bf::strings::t("oldrun.detect.reason", &[("run", "default/first")]);
    for (name, text) in [("the skill", &main), ("the detector", &detector)] {
        for part in [
            "bf oldrun start",
            "bf oldrun ask",
            "bf oldrun clear",
            "bf oldrun done",
            "agents that wrote none of the files",
            "nothing but the reading",
            "read again",
            "rewritten-lines.md",
            "every promise, every entry that is not carried, and the answers and rules that the ledger keeps",
            "two readers",
            "only when",
            "`request.md`",
        ] {
            assert!(text.contains(part), "{name} lacks: {part}");
        }
    }
    // The human is asked before the gate, because a yes to it closes the proposals.
    let at = |part: &str| detector.find(part).unwrap();
    assert!(at("bf oldrun ask") < at("Ask the human") && at("Ask the human") < at("Open one design gate"));
    // What the human picked stands only in the old record files, so they stay until nothing is read again.
    for text in [&main, &detector] {
        assert!(text.find("bf oldrun done").unwrap() < text.find("may the migrator remove").unwrap(), "{text}");
    }
    let table = read("harness/claude/skills/factory/commands.md");
    for part in ["bf oldrun units RUN", "bf oldrun ask RUN", "bf oldrun read RUN", "bf oldrun clear RUN", "[--kind KIND]", "[--part N/M]"] {
        assert!(table.contains(part), "the table of commands lacks: {part}");
    }
}
