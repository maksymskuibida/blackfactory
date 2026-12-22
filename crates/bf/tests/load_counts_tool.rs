//! R-111 acceptances 5 to 7, D-211: the load-counts tool. The tests run `tools/load-counts/run.sh` in
//! its `--dry-run` mode and check the steps and the temporary paths it prints. The one ignored test,
//! `write_large_fixture`, is a step of the script: it writes the large fixture to `BF_FIXTURE_OUT`.

#[path = "support/large_fixture.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::*;

fn tool_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/load-counts")
}

fn run(args: &[&str]) -> Output {
    Command::new(tool_dir().join("run.sh"))
        .args(args)
        .output()
        .unwrap()
}

/// The engine's checks start the tool as a program, so the owner execute bit of `run.sh` must be set
/// (a file committed as 100644 fails with exit 126).
#[test]
fn the_tool_is_executable() {
    use std::os::unix::fs::PermissionsExt;
    let p = tool_dir().join("run.sh");
    let mode = std::fs::metadata(&p).unwrap().permissions().mode();
    assert!(
        mode & 0o100 != 0,
        "tools/load-counts/run.sh has no owner execute bit (mode {mode:o}): commit it as 100755"
    );
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// A step of the script: writes the large fixture, the form `large`, to the folder `BF_FIXTURE_OUT` names.
#[test]
#[ignore = "a step of tools/load-counts/run.sh, which sets BF_FIXTURE_OUT"]
fn write_large_fixture() {
    let out = PathBuf::from(std::env::var_os("BF_FIXTURE_OUT").expect("BF_FIXTURE_OUT is not set"));
    std::fs::create_dir_all(&out).unwrap();
    write_to(&out, Form::Large);
}

#[test]
fn a_dry_run_on_a_base_prints_every_step_and_the_temporary_paths() {
    let o = run(&["--dry-run", "--base", "9d9d763"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let t = text(&o);
    let at = |needle: &str| {
        t.find(needle)
            .unwrap_or_else(|| panic!("no `{needle}` in:\n{t}"))
    };
    let order = [
        "git clone --local",
        "git checkout --quiet --detach 9d9d763",
        "counters-9d9d763.patch",
        "--features test_seam",
        "BF_FIXTURE_OUT=",
        "--ignored --exact load_counts_tool::write_large_fixture",
        "git init",
        "print one table",
        "remove the temporary folder",
    ];
    let mut last = 0;
    for n in order {
        let i = at(n);
        assert!(i >= last, "`{n}` is out of order in:\n{t}");
        last = i;
    }
    for name in [
        "status",
        "next",
        "brief",
        "progress",
        "human-turn",
        "hook-stop",
        "hook-idle",
        "guard-bash",
    ] {
        assert!(
            t.contains(&format!("{name}: copy ")),
            "{name} missing:\n{t}"
        );
    }
    assert!(t.contains("BF_TEST_LOAD_STATS") || t.contains("stats-status-cold.json"));
    // Every temporary path is under one `bf-load-counts` folder, the engine clone included.
    for line in t.lines().filter(|l| l.contains("git clone")) {
        assert!(line.contains("bf-load-counts."), "{line}");
        assert!(line.contains("/engine"), "{line}");
    }
    assert!(t.contains("dry run: nothing was run"));
}

#[test]
fn a_dry_run_makes_no_temporary_folder() {
    let tmp = tempfile::TempDir::new().unwrap();
    let o = Command::new(tool_dir().join("run.sh"))
        .args(["--dry-run", "--base", "60515a6"])
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(text(&o).contains("counters-60515a6.patch"));
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn here_applies_no_patch_and_builds_in_the_working_copy() {
    let o = run(&["--dry-run", "--here"]);
    assert!(o.status.success());
    let t = text(&o);
    assert!(!t.contains(".patch"), "{t}");
    assert!(!t.contains("git clone"), "{t}");
    assert!(t.contains("cargo build --package bf"), "{t}");
}

#[test]
fn a_base_without_a_patch_and_a_bad_call_are_refused() {
    let o = run(&["--dry-run", "--base", "deadbee"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("no counters patch"));
    assert_eq!(run(&[]).status.code(), Some(2));
    assert_eq!(run(&["--bogus"]).status.code(), Some(2));
}

#[test]
fn both_patches_exist() {
    for c in ["9d9d763", "60515a6"] {
        let p = tool_dir().join(format!("counters-{c}.patch"));
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains("crates/bf/src/loadstats.rs"), "{c}");
    }
}

fn dry(base: &str) -> String {
    let o = run(&["--dry-run", "--base", base]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    text(&o)
}

#[test]
fn the_tie_comes_first_then_a_fresh_copy_per_command() {
    let t = dry("9d9d763");
    let at = |needle: &str| {
        t.find(needle)
            .unwrap_or_else(|| panic!("no `{needle}` in:\n{t}"))
    };
    let tie = at("load-counts-1 to the intent large");
    assert!(tie < at("step 9: measure each command"), "{t}");
    assert!(t.contains("bf human-turn --intent large"), "{t}");
    assert!(t.contains("\"Use the intent large.\""), "{t}");
    assert!(
        t.contains("BF_SESSION=load-counts-1 bf intent use large"),
        "{t}"
    );
    assert!(t.contains("--quote \"Use the intent large.\""), "{t}");
    // Every counted command starts from a copy of the prepared copy.
    let counted: Vec<&str> = t
        .lines()
        .filter(|l| l.contains(" cold, then again warm"))
        .collect();
    assert_eq!(counted.len(), 14, "{t}");
    for l in counted {
        assert!(l.contains("; remove the copy"), "{l}");
        assert!(l.contains(": copy "), "{l}");
        assert!(l.contains("/work"), "{l}");
    }
    assert!(
        !t.contains("--intent first") && !t.contains("intent first"),
        "{t}"
    );
}

#[test]
fn the_release_is_an_ordinary_turn_then_the_words_then_the_check_before_the_flag_off_counts() {
    let t = dry("60515a6");
    let at = |needle: &str| {
        t.find(needle)
            .unwrap_or_else(|| panic!("no `{needle}` in:\n{t}"))
    };
    let order = [
        "ordinary turn first",
        "\"Go on.\"",
        "then the release words",
        "absent.release_word",
        "check that the flag is off",
        "guard-bash-flag-off: copy ",
        "human-turn-flag-off: copy ",
    ];
    let mut last = 0;
    for n in order {
        let i = at(n);
        assert!(i >= last, "`{n}` is out of order in:\n{t}");
        last = i;
    }
    assert!(at("check that the flag is off") < at("step 10"), "{t}");
}

#[test]
fn every_hook_has_its_own_payload_event_name() {
    let t = dry("9d9d763");
    for (name, event) in [
        ("hook-start", "SessionStart"),
        ("hook-permission", "PermissionRequest"),
        ("hook-elicitation", "Elicitation"),
        ("hook-idle", "Notification"),
        ("hook-ask-answer", "PostToolUse"),
        ("hook-stop", "Stop"),
        ("human-turn", "UserPromptSubmit"),
        ("guard-bash", "PreToolUse"),
    ] {
        let line = t
            .lines()
            .find(|l| l.contains(&format!("{name}: copy ")))
            .unwrap_or_else(|| panic!("no {name}:\n{t}"));
        assert!(line.contains(&format!("hook_event_name {event}")), "{line}");
        assert!(
            line.contains("--intent large") || name == "guard-bash",
            "{line}"
        );
    }
    for c in ["status", "next", "brief", "progress"] {
        assert!(
            t.contains(&format!("bf {c} ")) || t.contains(&format!("bf {c}")),
            "{c}"
        );
    }
}

/// A stand-in for `bf`: answers what the table of the README names, unless `STAND_FAIL` says otherwise.
/// `STAND_AT=base` makes the six hook events end at once, as at a base commit; otherwise they do real work.
const STAND_IN: &str = r#"#!/bin/sh
cmd=$1
shift
payload=$(cat)
state=${BF_STATE_HOME:?}
log="$PWD/factory/spaces/default/intents/large/log/events.jsonl"
stats() {
    if [ -n "${BF_TEST_LOAD_STATS:-}" ]; then
        echo "{\"loads\":$1,\"replays\":$1}" >"$BF_TEST_LOAD_STATS"
    fi
    return 0
}
stats 3
case "$cmd" in
status | next | progress)
    [ -f "$state/released" ] && STAND_FAIL=""
    case "${STAND_FAIL:-}" in
    "$cmd-exit2") echo "something"; exit 2 ;;
    "$cmd-refused") echo "refused: not this"; exit 0 ;;
    esac
    echo "default/large answer of $cmd"
    if [ "$cmd" = status ] && [ ! -f "$state/released" ]; then
        echo "human absent: since a day"
    fi
    ;;
brief)
    case "${STAND_FAIL:-}" in
    brief-refused) echo "refused: no unit"; exit 0 ;;
    esac
    echo "brief" >"$PWD/brief.md"
    echo "$PWD/brief.md"
    ;;
intent) ;;
guard)
    case "${STAND_FAIL:-}" in
    guard-deny) echo '{"hookSpecificOutput":{"permissionDecision":"deny"}}' ;;
    *) echo '{}' ;;
    esac
    ;;
human-turn)
    case "$payload" in *"I'm here"*) touch "$state/released" ;; esac
    echo '{"kind":"human.turn"}' >>"$log"
    echo '{}'
    ;;
hook)
    ev=$1
    if [ "${STAND_AT:-here}" = base ]; then
        case "${STAND_FAIL:-}" in
        base-start-answer) [ "$ev" = start ] && echo '{"answer":1}' ;;
        base-idle-counts) [ "$ev" = idle ] && { stats 2; exit 0; } ;;
        base-idle-journal) [ "$ev" = idle ] && echo "line" >>"$state/waits.journal" ;;
        base-idle-event) [ "$ev" = idle ] && echo '{"kind":"x"}' >>"$log" ;;
        esac
        [ "${STAND_FAIL:-}" = base-idle-counts ] && [ "$ev" = idle ] || stats 0
        exit 0
    fi
    case "${STAND_FAIL:-}" in
    "early-$ev") stats 0; exit 0 ;;
    esac
    case "$ev" in
    start) echo '{"hookSpecificOutput":{"additionalContext":"The human is absent."}}' ;;
    permission)
        if [ "${STAND_FAIL:-}" = permission-wrong ]; then echo '{"other":1}'; else echo '{"deny":"The human is away"}'; fi
        ;;
    elicitation) echo '{"action":"decline"}' ;;
    idle) echo "line" >>"$state/waits.journal" ;;
    ask-answer) ;;
    stop)
        [ "${STAND_FAIL:-}" = stop-silent ] && exit 0
        if [ ! -f "$state/stopped" ]; then
            touch "$state/stopped"
            echo '{"decision": "block", "reason": "next step: builder builds U-1"}'
        fi
        ;;
    esac
    ;;
esac
exit 0
"#;

fn stand_in(mode: &[&str], at: &str, fail: Option<&str>) -> Output {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::TempDir::new().unwrap();
    let bin = dir.path().join("bf");
    std::fs::write(&bin, STAND_IN).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let tmp = dir.path().join("tmp");
    std::fs::create_dir(&tmp).unwrap();
    let mut c = Command::new(tool_dir().join("run.sh"));
    c.args(mode)
        .arg("--stand-in")
        .arg(&bin)
        .env("TMPDIR", &tmp)
        .env("STAND_AT", at);
    if let Some(f) = fail {
        c.env("STAND_FAIL", f);
    }
    let o = c.output().unwrap();
    // The tool removes its temporary folder at the end, failed or not.
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
    o
}

const BASE: [&str; 2] = ["--base", "9d9d763"];
const HERE: [&str; 1] = ["--here"];

fn assert_fails_naming(o: &Output, fail: &str, name: &str) {
    assert_eq!(o.status.code(), Some(1), "{fail}: {}", text(o));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("FAILED"), "{fail}: {e}");
    assert!(e.contains(name), "{fail}: {e}");
}

#[test]
fn on_the_content_in_hand_a_stand_in_that_gives_every_expected_answer_passes_with_a_table_per_command(
) {
    let o = stand_in(&HERE, "here", None);
    assert!(
        o.status.success(),
        "{}{}",
        text(&o),
        String::from_utf8_lossy(&o.stderr)
    );
    let t = text(&o);
    for name in [
        "(status)",
        "(next)",
        "(brief)",
        "(progress)",
        "(guard-bash)",
        "(human-turn)",
        "(hook-start)",
        "(hook-permission)",
        "(hook-elicitation)",
        "(hook-idle)",
        "(hook-ask-answer)",
        "(hook-stop)",
        "(guard-bash-flag-off)",
        "(human-turn-flag-off)",
    ] {
        assert!(t.contains(name), "{name} missing:\n{t}");
    }
    assert!(t.contains("exit code: 0 cold, 0 warm"), "{t}");
    assert!(t.contains("answer: default/large answer of status"), "{t}");
    assert!(!t.contains("branch: early return"), "{t}");
    assert!(!t.contains("not counted at a base commit"), "{t}");
}

#[test]
fn at_a_base_commit_the_six_hooks_pass_by_their_named_early_return() {
    let o = stand_in(&BASE, "base", None);
    assert!(
        o.status.success(),
        "{}{}",
        text(&o),
        String::from_utf8_lossy(&o.stderr)
    );
    let t = text(&o);
    let named = "branch: early return: no intent in hand (cmd_hook, Project::discover)";
    assert_eq!(t.matches(named).count(), 6, "{t}");
    for name in [
        "start",
        "permission",
        "elicitation",
        "idle",
        "ask-answer",
        "stop",
    ] {
        let at = t.find(&format!("(hook-{name})")).unwrap();
        assert!(t[at..].contains(named), "{name}:\n{t}");
    }
    let note = t
        .lines()
        .find(|l| l.contains("not counted at a base commit"))
        .unwrap_or_else(|| panic!("no line naming the counters not counted at a base:\n{t}"));
    for n in ["stat_walks", "log_bytes_closed", "hold_events_parsed"] {
        assert!(note.contains(n), "{n} missing in `{note}`");
    }
}

#[test]
fn an_answer_that_is_not_the_one_named_fails_the_tool_naming_the_command() {
    for (fail, name) in [
        ("status-exit2", "bf status"),
        ("next-refused", "bf next"),
        ("progress-exit2", "bf progress"),
        ("brief-refused", "bf brief"),
        ("guard-deny", "bf guard-bash"),
        ("stop-silent", "bf hook-stop"),
        ("permission-wrong", "bf hook-permission"),
    ] {
        let o = stand_in(&HERE, "here", Some(fail));
        assert_fails_naming(&o, fail, name);
    }
}

#[test]
fn on_the_content_in_hand_a_hook_that_returns_early_fails_naming_the_hook() {
    for ev in [
        "start",
        "permission",
        "elicitation",
        "idle",
        "ask-answer",
        "stop",
    ] {
        let fail = format!("early-{ev}");
        let o = stand_in(&HERE, "here", Some(&fail));
        assert_fails_naming(&o, &fail, &format!("bf hook-{ev}"));
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("returned early"),
            "{fail}"
        );
    }
}

#[test]
fn at_a_base_commit_a_hook_that_answers_counts_or_writes_fails_naming_the_hook() {
    for (fail, name) in [
        ("base-start-answer", "bf hook-start"),
        ("base-idle-counts", "bf hook-idle"),
        ("base-idle-journal", "bf hook-idle"),
        ("base-idle-event", "bf hook-idle"),
    ] {
        let o = stand_in(&BASE, "base", Some(fail));
        assert_fails_naming(&o, fail, name);
    }
}

#[test]
fn a_comparison_of_an_early_return_with_real_work_is_a_change_of_branch_with_no_gain() {
    let dir = tempfile::TempDir::new().unwrap();
    let table = |name: &str, branch: &str, loads: u32| {
        format!(
            "== bf {name} ({name})\nexit code: 0 cold, 0 warm\nanswer: x\nbranch: {branch}\ncounter                      cold         warm\nloads {loads:>26} {loads:>12}\nreplays {loads:>24} {loads:>12}\n\n"
        )
    };
    let early = "early return: no intent in hand (cmd_hook, Project::discover)";
    let before = dir.path().join("before.txt");
    let after = dir.path().join("after.txt");
    std::fs::write(
        &before,
        table("status", "real work", 10) + &table("hook-start", early, 0),
    )
    .unwrap();
    std::fs::write(
        &after,
        table("status", "real work", 4) + &table("hook-start", "real work", 7),
    )
    .unwrap();
    let o = run(&[
        "--compare",
        before.to_str().unwrap(),
        after.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let t = text(&o);
    let status = &t[t.find("== status").unwrap()..t.find("== hook-start").unwrap()];
    assert!(
        status.contains("-6"),
        "a real-work row shows its change:\n{t}"
    );
    let hook = &t[t.find("== hook-start").unwrap()..];
    assert!(
        hook.contains("branch changed: early return before, real work after"),
        "{t}"
    );
    assert!(!hook.contains("loads"), "no gain is printed:\n{t}");
}
