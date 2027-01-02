//! The tests are skipped on `main`, and a release is made, only for files that passed every required check here. The one
//! script that answers it runs with a stand-in for GitHub.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The commit that is asked about, the last one of its pull request, and what main was before.
const SHA: &str = "1111111111111111111111111111111111111111";
const HEAD: &str = "2222222222222222222222222222222222222222";
const BEFORE: &str = "3333333333333333333333333333333333333333";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn workflow(name: &str) -> String {
    fs::read_to_string(repo().join(".github/workflows").join(name)).unwrap()
}

/// A run of ci.yml with its required jobs green.
fn run(id: u64, event: &str, branch: &str, sha: &str) -> Value {
    json!({"id": id, "path": ".github/workflows/ci.yml", "head_sha": sha, "event": event, "head_branch": branch,
        "head_repository": {"full_name": "o/engine"}, "status": "completed", "conclusion": "success"})
}

fn jobs() -> Value {
    let job = |name: &str| json!({"name": name, "conclusion": "success"});
    json!({"jobs": [job("tested / ask"), job("lint"), job("test-macos (1)"), job("test-macos (2)"), job("check"), job("other")]})
}

/// A workflow in the shape of ours.
const CI: &str = "on: push\njobs:\n  tested:\n    uses: x\n  # A note.\n  lint:\n    needs: [no]\n  test-macos:\n    strategy:\n      fail-fast: false\n      matrix:\n        partition: [1, 2]\n    steps:\n      - run: echo ${{ matrix.partition }}:\n\n  check:\n    if: x\n    needs: [tested, lint, test-macos]\n    steps:\n";

/// What GitHub says of a pull request that was merged with every check green, and the event of the push.
fn merged() -> Value {
    let pull = json!({"number": 7, "merged": true, "merge_commit_sha": SHA, "created_at": "2026-05-01T00:00:00Z",
        "head": {"sha": HEAD, "ref": "work", "repo": {"full_name": "o/engine"}},
        "base": {"ref": "main", "repo": {"full_name": "o/engine"}}});
    json!({
        "event": {"repository": {"fork": false}, "forced": false, "created": false, "before": BEFORE, "after": SHA},
        "runs of the commit": {"workflow_runs": []},
        "pulls of the commit": [pull],
        "pull": pull,
        "commit": {"tree": {"sha": "t1"}, "parents": [{"sha": BEFORE}, {"sha": HEAD}]},
        "head": {"tree": {"sha": "t1"}},
        "compare": {"behind_by": 0, "merge_base_commit": {"sha": BEFORE}},
        "events": [{"event": "merged"}, {"event": "head_ref_deleted"}],
        "pulls of the branch": [pull],
        "force_push": [{"timestamp": "2026-04-01T00:00:00Z"}],
        "branch_deletion": [{"timestamp": "2026-04-01T00:00:00Z"}],
        "branch_creation": [{"timestamp": "2026-04-01T00:00:00Z"}],
        "ci": CI,
        "runs": {"workflow_runs": [run(50, "pull_request", "work", HEAD)]},
        "jobs 50": jobs(),
        "jobs 60": jobs(),
    })
}

/// The same with a whole green run on main for the commit, and no pull request.
fn on_main() -> Value {
    let mut says = merged();
    says["runs of the commit"]["workflow_runs"] = json!([run(60, "push", "main", SHA)]);
    says["pulls of the commit"] = json!([]);
    says
}

/// Who asks: what it is called, the event, the ref and the id of its run.
type Who = (&'static str, &'static str, &'static str, &'static str);
const BEFORE_THE_TESTS: Who = ("before-the-tests", "push", "refs/heads/main", "60");
const RELEASE_OF_MAIN: Who = ("release", "push", "refs/heads/main", "60");
const RELEASE_OF_A_TAG: Who = ("release", "push", "refs/tags/v0.2.0", "70");

/// Ask the script. Gives whether it said yes, and all it printed.
fn asks(who: Who, says: &Value) -> (bool, String) {
    let (ended_well, out, said) = answers(who, says);
    assert!(ended_well, "{said}");
    (out[0] == "tested=true", said)
}

/// Run the script. Gives whether it ended well, the lines it wrote for the other jobs, and all it printed.
fn answers(who: Who, says: &Value) -> (bool, Vec<String>, String) {
    let tmp = tempfile::tempdir().unwrap();
    let at = |n: &str| tmp.path().join(n);
    fs::write(at("event.json"), says["event"].to_string()).unwrap();
    fs::create_dir_all(at(".github/workflows")).unwrap();
    let ci = says["ci"].as_str().unwrap();
    fs::write(at(".github/workflows/ci.yml"), ci).unwrap();
    let activity = |kind: &str| format!("activity?ref=refs/heads/main&activity_type={kind}&per_page=100");
    let mut gh = String::from("#!/bin/sh\ncase \"$2\" in\n");
    for (path, key) in [
        (
            format!("actions/runs?head_sha={SHA}&per_page=100"),
            "runs of the commit",
        ),
        (
            format!("commits/{SHA}/pulls?per_page=100"),
            "pulls of the commit",
        ),
        ("pulls/7".into(), "pull"),
        (format!("git/commits/{SHA}"), "commit"),
        (format!("git/commits/{HEAD}"), "head"),
        (format!("compare/{BEFORE}...{HEAD}"), "compare"),
        ("issues/7/events?per_page=100".into(), "events"),
        (
            "pulls?state=all&head=o:work&per_page=100".into(),
            "pulls of the branch",
        ),
        (activity("force_push"), "force_push"),
        (activity("branch_deletion"), "branch_deletion"),
        (activity("branch_creation"), "branch_creation"),
        (
            format!("actions/runs?head_sha={HEAD}&event=pull_request&per_page=100"),
            "runs",
        ),
        (
            "actions/runs/50/jobs?filter=latest&per_page=100".into(),
            "jobs 50",
        ),
        (
            "actions/runs/60/jobs?filter=latest&per_page=100".into(),
            "jobs 60",
        ),
        ("actions/runs/61/jobs?filter=latest&per_page=100".into(), "jobs 61"),
        ("actions/runs/51/jobs?filter=latest&per_page=100".into(), "jobs 51"),
        ("actions/runs/61/jobs?filter=latest&per_page=100".into(), "jobs 61"),
    ] {
        if !says[key].is_null() {
            let file = at(&key.replace(' ', "-"));
            fs::write(&file, says[key].to_string()).unwrap();
            gh.push_str(&format!(
                "'repos/o/engine/{path}') cat '{}';;\n",
                file.display()
            ));
        }
    }
    gh.push_str("*) echo \"HTTP 404: $2\" >&2; exit 1;;\nesac\n");
    fs::create_dir(at("bin")).unwrap();
    fs::write(at("bin/gh"), gh).unwrap();
    fs::set_permissions(at("bin/gh"), fs::Permissions::from_mode(0o755)).unwrap();
    let (name, event, branch, id) = who;
    let o = Command::new("python3")
        .arg(repo().join("tools/ci/tested.py"))
        .current_dir(tmp.path())
        .env(
            "PATH",
            format!("{}:{}", at("bin").display(), std::env::var("PATH").unwrap()),
        )
        .env("ASKS", name)
        .env("SHA", SHA)
        .env("TREE", "t1")
        .env("GITHUB_REPOSITORY", "o/engine")
        .env("GITHUB_RUN_ID", id)
        .env("GITHUB_EVENT_NAME", event)
        .env("GITHUB_REF", branch)
        .env("GITHUB_EVENT_PATH", at("event.json"))
        .env("GITHUB_OUTPUT", at("output"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    // A slip in the script is unclear too, and so a no: it must not pass for the right one.
    for slip in ["NameError", "UnboundLocalError", "AttributeError", "not callable", "positional argument"] {
        assert!(!said.contains(slip), "{said}");
    }
    let out = fs::read_to_string(at("output")).unwrap();
    let lines: Vec<String> = out.lines().map(String::from).collect();
    assert!(lines.len() == 4 && lines[2].starts_with("why=") && lines[3] == format!("commit={SHA}"), "{out}");
    let kinds = ["tested=true kind=", "tested=false kind=not-green", "tested=false kind=unread"];
    assert!(kinds.contains(&format!("{} {}", lines[0], lines[1]).as_str()), "{out}");
    (o.status.success(), lines, said)
}

/// What stands in `says`, with the value at `path` changed.
fn with(mut says: Value, path: &str, value: Value) -> Value {
    *says.pointer_mut(path).unwrap_or_else(|| panic!("{path}")) = value;
    says
}

#[test]
fn files_that_passed_in_their_pull_request_are_tested_for_all_who_ask() {
    for who in [BEFORE_THE_TESTS, RELEASE_OF_A_TAG] {
        let (yes, said) = asks(who, &merged());
        assert!(yes, "{who:?}: {said}");
        for part in [
            SHA,
            HEAD,
            "#7",
            "tree of the commit:       t1",
            "green in run 50: tested, lint, test-macos (1), test-macos (2), check",
        ] {
            assert!(said.contains(part), "`{part}` is not in: {said}");
        }
    }
    // The release of a push to main comes after its own run, which is not over as a whole, and skipped its tests.
    let mut says = merged();
    says["runs of the commit"]["workflow_runs"] = json!([run(60, "push", "main", SHA)]);
    says["runs of the commit"]["workflow_runs"][0]["status"] = json!("in_progress");
    says["runs of the commit"]["workflow_runs"][0]["conclusion"] = Value::Null;
    says["jobs 60"]["jobs"][1]["conclusion"] = json!("skipped");
    says["jobs 60"]["jobs"][5] = json!({"name": "release / tested / ask", "conclusion": null});
    let (yes, said) = asks(RELEASE_OF_MAIN, &says);
    assert!(
        yes && said.contains("skipped its tests") && said.contains("green in run 50"),
        "{said}"
    );
    // The run that asks before the tests is no proof of anything.
    assert!(asks(BEFORE_THE_TESTS, &says).0);
}

#[test]
fn a_whole_green_run_on_main_is_enough_for_a_release() {
    let (yes, said) = asks(RELEASE_OF_MAIN, &on_main());
    assert!(yes && said.contains("green in run 60"), "{said}");
    assert!(asks(RELEASE_OF_A_TAG, &on_main()).0);
    assert!(
        !asks(BEFORE_THE_TESTS, &on_main()).0,
        "its own run proves nothing"
    );
    let first = "/runs of the commit/workflow_runs/0";
    for (path, value) in [
        ("status", json!("in_progress")),
        ("conclusion", json!("failure")),
        ("conclusion", json!("cancelled")),
        ("conclusion", json!("skipped")),
        ("path", json!(".github/workflows/easy.yml")),
        ("event", json!("pull_request")),
        ("head_branch", json!("work")),
        ("head_repository", json!({"full_name": "stranger/engine"})),
        ("head_repository", Value::Null),
    ] {
        let says = with(on_main(), &format!("{first}/{path}"), value.clone());
        let (yes, said) = asks(RELEASE_OF_A_TAG, &says);
        assert!(!yes, "{path} = {value}: {said}");
    }
    for who in [RELEASE_OF_MAIN, RELEASE_OF_A_TAG] {
        for how in ["failure", "cancelled", "skipped", "timed_out", "neutral"] {
            for job in 0..5 {
                let says = with(
                    on_main(),
                    &format!("/jobs 60/jobs/{job}/conclusion"),
                    json!(how),
                );
                let (yes, said) = asks(who, &says);
                assert!(!yes, "{who:?} {job} {how}: {said}");
            }
        }
        // A required check that is not there, also when another has a name like it.
        let (yes, said) = asks(
            who,
            &with(on_main(), "/jobs 60/jobs/1/name", json!("lint-more")),
        );
        assert!(!yes && said.contains("lint is not there"), "{said}");
    }
    // A red or unfinished run on main is not made good by the pull request, whichever is newer.
    for (path, value) in [("conclusion", "failure"), ("status", "queued")] {
        let mut says = merged();
        let mut newer = run(61, "schedule", "main", SHA);
        newer[path] = json!(value);
        says["runs of the commit"]["workflow_runs"] = json!([newer, run(60, "push", "main", SHA)]);
        assert!(!asks(RELEASE_OF_A_TAG, &says).0, "{path}");
        assert!(!asks(BEFORE_THE_TESTS, &says).0, "{path}");
    }
}

#[test]
fn whatever_is_not_so_or_not_clear_is_a_no() {
    let other = json!({"full_name": "stranger/engine"});
    let run_is = |key: &str| format!("/runs/workflow_runs/0/{key}");
    for (path, value) in [
        ("/event/repository/fork".to_string(), json!(true)),
        ("/pulls of the commit".into(), json!([])),
        (
            "/pulls of the commit/0/merge_commit_sha".into(),
            json!(HEAD),
        ),
        ("/pull/merged".into(), json!(false)),
        ("/pull/base/ref".into(), json!("other")),
        ("/pull/head/repo".into(), other.clone()),
        ("/pull/head/repo".into(), Value::Null),
        ("/head/tree/sha".into(), json!("t2")),
        ("/commit/parents".into(), json!([])),
        ("/compare/behind_by".into(), json!(1)),
        ("/compare/merge_base_commit/sha".into(), json!(HEAD)),
        ("/events/0/event".into(), json!("base_ref_changed")),
        (
            "/events/0/event".into(),
            json!("automatic_base_change_succeeded"),
        ),
        (
            "/pulls of the branch".into(),
            json!([{"number": 7}, {"number": 8}]),
        ),
        ("/force_push/0/timestamp".into(), json!("2026-05-02T00:00:00Z")),
        ("/branch_deletion/0/timestamp".into(), json!("2026-05-02T00:00:00Z")),
        ("/branch_creation/0/timestamp".into(), json!("2026-05-02T00:00:00Z")),
        // A part of a matrix that is not there, also where one job has the bare name.
        ("/jobs 50/jobs/3/name".into(), json!("test-macos (3)")),
        ("/jobs 50/jobs/3/name".into(), json!("test-macos")),
        // The checks ran for an earlier commit of the pull request: none for its last one.
        ("/runs/workflow_runs".into(), json!([])),
        (run_is("head_sha"), json!(BEFORE)),
        // A check of the same name from another workflow, another event, another branch or a fork.
        (run_is("path"), json!(".github/workflows/easy.yml")),
        (run_is("event"), json!("workflow_dispatch")),
        (run_is("head_branch"), json!("other")),
        (run_is("head_repository"), other),
        (run_is("status"), json!("in_progress")),
        (run_is("conclusion"), json!("failure")),
        (run_is("conclusion"), json!("cancelled")),
        ("/jobs 50/jobs/0/conclusion".into(), json!("skipped")),
        ("/jobs 50/jobs/2/conclusion".into(), json!("cancelled")),
        ("/jobs 50/jobs/3/conclusion".into(), json!("failure")),
        ("/jobs 50/jobs/4/conclusion".into(), Value::Null),
        ("/jobs 50/jobs/4/name".into(), json!("another")),
        // An answer that is missing, cut or of another shape.
        ("/pull".into(), Value::Null),
        ("/force_push".into(), Value::Null),
        ("/runs of the commit".into(), Value::Null),
        ("/jobs 50".into(), json!({"message": "Not Found"})),
        (
            "/events".into(),
            json!(vec![json!({"event": "labeled"}); 100]),
        ),
    ] {
        for who in [BEFORE_THE_TESTS, RELEASE_OF_A_TAG] {
            let (yes, said) = asks(who, &with(merged(), &path, value.clone()));
            assert!(
                !yes && said.contains("tested: false. "),
                "{who:?}: {path} = {value}: {said}"
            );
        }
    }
    for (path, value) in [
        ("forced", json!(true)),
        ("created", json!(true)),
        ("after", json!(HEAD)),
    ] {
        assert!(
            !asks(
                BEFORE_THE_TESTS,
                &with(merged(), &format!("/event/{path}"), value)
            )
            .0,
            "{path}"
        );
    }
    // Another run of the same commit that is not green.
    let mut says = merged();
    let mut newer = run(51, "pull_request", "work", HEAD);
    newer["conclusion"] = json!("cancelled");
    says["runs"]["workflow_runs"]
        .as_array_mut()
        .unwrap()
        .push(newer);
    assert!(!asks(BEFORE_THE_TESTS, &says).0);
    for (event, branch) in [
        ("schedule", "refs/heads/main"),
        ("workflow_dispatch", "refs/heads/main"),
        ("push", "refs/heads/work"),
        ("push", "refs/tags/v0.2.0"),
    ] {
        assert!(
            !asks(("before-the-tests", event, branch, "60"), &merged()).0,
            "{event} {branch}"
        );
    }
}

/// Every run on main for the commit counts, whoever started it and in whatever order: none may be red or still going.
#[test]
fn a_red_run_is_made_good_by_no_other() {
    let says = |runs: Value| with(on_main(), "/runs of the commit/workflow_runs", runs);
    let push = || run(60, "push", "main", SHA);
    let by = |event: &str, key: &str, value: &str| with(run(61, event, "main", SHA), &format!("/{key}"), json!(value));
    for event in ["push", "schedule", "workflow_dispatch"] {
        for (key, value) in [("conclusion", "failure"), ("conclusion", "cancelled"), ("status", "in_progress")] {
            let other = by(event, key, value);
            for runs in [json!([push(), other]), json!([other, push()])] {
                let (yes, said) = asks(RELEASE_OF_A_TAG, &says(runs));
                assert!(!yes && said.contains("run 61"), "{event} {key} {value}: {said}");
            }
        }
        let mut green = says(json!([push(), run(61, event, "main", SHA)]));
        green["jobs 61"] = jobs();
        assert!(asks(RELEASE_OF_A_TAG, &green).0, "{event}");
        green["jobs 61"]["jobs"][2]["conclusion"] = json!("failure");
        assert!(!asks(RELEASE_OF_A_TAG, &green).0, "{event}");
    }
    // The push skipped its tests, a whole run by hand ended red, and then the release of the push is run again.
    let mut skipped = merged();
    skipped["jobs 60"]["jobs"][1]["conclusion"] = json!("skipped");
    let again = with(push(), "/status", json!("in_progress"));
    let again = with(again, "/conclusion", Value::Null);
    skipped["runs of the commit"]["workflow_runs"] = json!([again]);
    assert!(asks(RELEASE_OF_MAIN, &skipped).0);
    skipped["runs of the commit"]["workflow_runs"] = json!([again, by("workflow_dispatch", "conclusion", "failure")]);
    let (yes, said) = asks(RELEASE_OF_MAIN, &skipped);
    assert!(!yes && said.contains("run 61 ended with failure: run it again"), "{said}");
    // The way out that CLAUDE.md names: a whole run by hand that is green is enough, without any pull request.
    let mut by_hand = says(json!([push(), run(61, "workflow_dispatch", "main", SHA)]));
    by_hand["jobs 60"]["jobs"][1]["conclusion"] = json!("skipped");
    by_hand["jobs 61"] = jobs();
    for who in [BEFORE_THE_TESTS, RELEASE_OF_MAIN, RELEASE_OF_A_TAG] {
        let (yes, said) = asks(who, &by_hand);
        assert!(yes && said.contains("green in run 61"), "{who:?}: {said}");
    }
    // Inside its own run the release waits for no other.
    assert!(asks(RELEASE_OF_MAIN, &says(json!([push(), by("schedule", "status", "in_progress")]))).0);
    // The same for the runs of a pull request.
    for (one, other) in [(50, 51), (51, 50)] {
        let red = with(run(one, "pull_request", "work", HEAD), "/conclusion", json!("failure"));
        let runs = json!([red, run(other, "pull_request", "work", HEAD)]);
        let mut says = with(merged(), "/runs/workflow_runs", runs);
        says["jobs 51"] = jobs();
        assert!(!asks(BEFORE_THE_TESTS, &says).0, "{one} red");
    }
}

/// The script reads the real workflow: every job that `check` needs, with each part of its matrix.
#[test]
fn the_required_checks_are_read_from_the_real_workflow() {
    let read = |text: &str| -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join(".github/workflows")).unwrap();
        fs::write(tmp.path().join(".github/workflows/ci.yml"), text).unwrap();
        let code = "import json, sys; sys.path.insert(0, sys.argv[1]); import tested; print(json.dumps(tested.required()))";
        let mut c = Command::new("python3");
        c.args(["-B", "-c", code]).arg(repo().join("tools/ci").canonicalize().unwrap()).current_dir(tmp.path());
        let o = c.output().unwrap();
        let said = String::from_utf8_lossy(&o.stderr).to_string();
        o.status.success().then(|| serde_json::from_slice(&o.stdout).unwrap()).ok_or(said)
    };
    let text = workflow("ci.yml");
    let real = read(&text).unwrap();
    let mut all = jobs_of(&text);
    all.remove("release");
    assert_eq!(real.keys().cloned().collect::<BTreeSet<_>>(), all);
    for (name, parts) in &real {
        let (_, job) = text.split_once(&format!("\n  {name}:")).unwrap();
        let job = job.split("\n\n  ").next().unwrap();
        let row = job.split_once("partition: [").map(|(_, r)| r.split(']').next().unwrap());
        let expected: Vec<String> = match row {
            Some(row) => row.split(", ").map(|n| format!("{name} ({n})")).collect(),
            None => vec![name.clone()],
        };
        assert_eq!(parts, &expected);
    }
    assert!(real["test-macos"].len() == 5 && real["test-rest"].len() == 4, "{real:?}");
    // What the test of the jobs takes for a job is one for the script too.
    for line in ["panel: # a note", "panel:  ", "\"panel\":", "'panel': # a note", "panel :"] {
        let other = text.replace("\n  panel:\n", &format!("\n  {line}\n"));
        assert!(other != text && jobs_of(&other) == jobs_of(&text), "{line}");
        assert_eq!(read(&other).as_ref(), Ok(&real), "{line}");
    }
}

/// Each job of the release runs also after tests that were skipped, and only after the jobs it names are green.
#[test]
fn no_job_of_a_release_is_skipped_in_silence_and_a_failed_gate_still_stops_it() {
    let text = workflow("release.yml");
    let order = ["plan", "tested", "gate", "build", "publish"];
    assert_eq!(jobs_of(&text), order.iter().map(|n| n.to_string()).collect());
    let condition = |text: &str, name: &str| {
        let (_, job) = text.split_once(&format!("\n  {name}:")).unwrap();
        let (_, rest) = job.split_once("\n    if: ").unwrap();
        let (found, _) = rest.split_once(" }}\n").unwrap();
        let words = found.trim_start_matches(">-").trim().trim_start_matches("${{ ").to_string();
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for name in ["plan", "tested"] {
        assert_eq!(condition(&text, name), "!cancelled()", "{name}");
    }
    assert_eq!(condition(&workflow("tested.yml"), "ask"), "!cancelled()");
    for (name, after) in [("gate", vec!["plan", "tested"]), ("build", vec!["plan", "tested", "gate"]), ("publish", vec!["plan", "build"])] {
        let (_, job) = text.split_once(&format!("\n  {name}:\n")).unwrap();
        assert_eq!(names(job, "needs:"), after.iter().map(|n| n.to_string()).collect(), "{name}");
        let green: String = after.iter().map(|n| format!(" && needs.{n}.result == 'success'")).collect();
        let expected = format!("!cancelled(){green} && needs.plan.outputs.make == 'true'");
        assert_eq!(condition(&text, name), expected, "{name}");
    }
}

/// A no says whether the checks are not green, or GitHub's answer could not be read.
#[test]
fn a_no_tells_what_is_not_green_from_what_could_not_be_read() {
    let kind = |says: &Value| answers(RELEASE_OF_A_TAG, says).1[1].clone();
    let red = with(on_main(), "/runs of the commit/workflow_runs/0/conclusion", json!("failure"));
    assert_eq!(kind(&red), "kind=not-green");
    assert_eq!(kind(&with(on_main(), "/jobs 60/jobs/2/conclusion", json!("failure"))), "kind=not-green");
    assert_eq!(kind(&with(merged(), "/pulls of the commit", json!([]))), "kind=not-green");
    for (path, value) in [
        ("/runs of the commit", Value::Null),
        ("/runs of the commit", json!({"message": "Resource not accessible by integration"})),
        ("/jobs 60", Value::Null),
        ("/jobs 60", json!([])),
    ] {
        assert_eq!(kind(&with(on_main(), path, value.clone())), "kind=unread", "{path} {value}");
    }
}

/// In a pull request the same question is a dry run: it says what the answer would be, and is red only when the runs
/// cannot be read.
#[test]
fn a_pull_request_shows_the_answer_and_fails_only_when_the_runs_cannot_be_read() {
    const DRY: Who = ("before-the-tests", "pull_request", "refs/pull/7/merge", "50");
    let mut open = merged();
    open["event"] = json!({"repository": {"fork": false}, "pull_request": {"number": 7, "head": {"sha": HEAD},
        "base": {"sha": BEFORE}}});
    open["pull"]["merged"] = json!(false);
    open["runs"]["workflow_runs"][0]["status"] = json!("in_progress");
    open["runs"]["workflow_runs"][0]["conclusion"] = Value::Null;
    for job in [1, 2, 3, 4] {
        open["jobs 50"]["jobs"][job]["conclusion"] = Value::Null;
    }
    let (ended_well, out, said) = answers(DRY, &open);
    assert!(ended_well && said.contains("the answer would be yes, when this run ends green"), "{said}");
    assert_eq!(out[0], "tested=false", "a dry run skips no test: {said}");
    let other_red = with(run(51, "pull_request", "work", HEAD), "/conclusion", json!("failure"));
    let runs = json!([open["runs"]["workflow_runs"][0], other_red]);
    for (path, value, why) in [
        ("/head/tree/sha", json!("t2"), "the files differ"),
        ("/compare/behind_by", json!(2), "does not hold what main was"),
        ("/pull/base/ref", json!("other"), "not for main"),
        ("/pull/head/repo", json!({"full_name": "stranger/engine"}), "another repository"),
        ("/events/0/event", json!("base_ref_changed"), "another base"),
        ("/runs/workflow_runs", runs, "run 51 ended with failure"),
        // Not the runs: said, and no reason to stop a pull request.
        ("/force_push", Value::Null, "could not be read: GitHub did not answer"),
    ] {
        let (ended_well, out, said) = answers(DRY, &with(open.clone(), path, value));
        assert!(ended_well && out[0] == "tested=false", "{path}: {said}");
        assert!(said.contains("the answer would be no") && said.contains(why), "{path}: {said}");
    }
    for (path, value) in [
        ("/runs", Value::Null),
        ("/runs", json!({"message": "Resource not accessible by integration"})),
        ("/jobs 50", Value::Null),
    ] {
        let (ended_well, out, said) = answers(DRY, &with(open.clone(), path, value));
        assert!(!ended_well && out[1] == "kind=unread", "{path}: {said}");
        assert!(said.contains("::error::The runs of the checks could not be read"), "{path}: {said}");
    }
}

/// Every job that reads the runs is given the right to, also through the workflows that call it.
#[test]
fn whoever_asks_may_read_the_runs() {
    let job = |file: &str, name: &str| {
        let text = workflow(file);
        let (_, job) = text.split_once(&format!("\n  {name}:\n")).unwrap();
        let (_, rights) = job.split_once("\n    permissions:\n").unwrap();
        rights.lines().take_while(|l| l.starts_with("      ")).map(|l| l.trim().to_string()).collect::<Vec<_>>()
    };
    let text = workflow("tested.yml");
    let (_, rights) = text.split_once("\npermissions:\n").unwrap();
    let own = rights.lines().take_while(|l| l.starts_with("  ")).map(|l| l.trim().to_string()).collect();
    for rights in [own, job("ci.yml", "tested"), job("ci.yml", "release"), job("release.yml", "tested")] {
        for right in ["actions: read", "pull-requests: read", "issues: read"] {
            assert!(rights.iter().any(|r| r == right), "{right}: {rights:?}");
        }
        assert!(rights.iter().any(|r| r.starts_with("contents: ")), "{rights:?}");
    }
}

#[test]
fn a_workflow_whose_checks_cannot_be_read_is_a_no() {
    for (from, to) in [
        ("needs: [tested, lint, test-macos]", "needs:\n      - lint"),
        ("needs: [tested, lint, test-macos]", "needs: [tested, lint, gone]"),
        ("  check:\n", "  last:\n"),
        ("partition: [1, 2]", "partition: [1, 2]\n        os: [a, b]"),
        ("partition: [1, 2]", "include:\n          - partition: 1"),
        ("matrix:\n        partition: [1, 2]", "matrix: ${{ fromJSON(x) }}"),
        ("matrix:\n        partition: [1, 2]", "matrix: {partition: [1, 2]}"),
        ("partition: [1, 2]", "partition: [1, 2, 3]"),
    ] {
        assert!(CI.contains(from), "{from}");
        let (yes, said) = asks(BEFORE_THE_TESTS, &with(merged(), "/ci", json!(CI.replace(from, to))));
        assert!(!yes, "{to}: {said}");
    }
}

/// The names behind `key` on its line of the workflow.
fn names(text: &str, key: &str) -> BTreeSet<String> {
    let line = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(key))
        .unwrap();
    let words = line.split(|c: char| !(c.is_alphanumeric() || c == '-'));
    words.filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The name of every job of a workflow: each key two spaces in, whatever stands behind it on its line.
fn jobs_of(text: &str) -> BTreeSet<String> {
    let (_, jobs) = text.split_once("\njobs:\n").unwrap();
    let inside = jobs.lines().take_while(|l| l.is_empty() || l.starts_with([' ', '#']));
    let keys = inside.filter_map(|l| l.strip_prefix("  ").filter(|k| !k.starts_with([' ', '#']) && !k.is_empty()));
    let name = |k: &str| {
        let (name, _) = k.split_once(':').unwrap_or_else(|| panic!("no key: {k}"));
        name.trim().trim_matches(['"', '\'']).to_string()
    };
    keys.map(name).collect()
}

#[test]
fn every_job_counts_for_the_check_so_none_can_be_forgotten() {
    let text = workflow("ci.yml");
    let mut all = jobs_of(&text);
    assert!(all.remove("release") && all.remove("check") && all.len() > 10, "{all:?}");
    let (_, check) = text.split_once("\n  check:\n").unwrap();
    assert_eq!(names(check, "needs:"), all);
    // Each way to write one more job is seen.
    for line in ["new:", "new: # a note", "new:  ", "new: {runs-on: x, steps: []}", "\"new\":", "'new': # a note", "new :"] {
        let more = jobs_of(&format!("{text}\n  {line}\n    runs-on: x\n"));
        assert!(more.contains("new") && more.len() == all.len() + 3, "{line}: {more:?}");
    }
}

/// The step in which a build compares its commit with the one that was asked about.
#[test]
fn a_build_of_another_commit_than_the_judged_one_stops() {
    let text = workflow("release.yml");
    let (_, build) = text.split_once("\n  build:\n").unwrap();
    assert!(names(build, "needs:").contains("tested"));
    let (before, step) = build.split_once("- name: This is the commit whose checks were looked at").unwrap();
    assert!(before.contains("actions/checkout") && !before.contains("run:"), "it comes before all else");
    let (_, run) = step.split_once("run: |\n").unwrap();
    let run: String = run.lines().take_while(|l| l.starts_with("          ")).map(|l| format!("{}\n", &l[10..])).collect();
    let tmp = tempfile::tempdir().unwrap();
    crate::common::git(tmp.path(), &["init", "-q"]);
    crate::common::git(tmp.path(), &["commit", "-q", "--allow-empty", "-m", "one"]);
    let here = crate::common::git(tmp.path(), &["rev-parse", "HEAD"]);
    let goes = |judged: &str| {
        let mut c = Command::new("bash");
        c.args(["-e", "-c", &run]).current_dir(tmp.path()).env("JUDGED", judged).env("TAG", "v0.2.0");
        c.output().unwrap().status.success()
    };
    assert!(goes(&here) && !goes(SHA) && !goes(""));
}

/// The step of the release that stops it, run with an answer.
fn releases(tested: &str, kind: &str) -> (bool, String) {
    let text = workflow("release.yml");
    let (_, step) = text
        .split_once("- name: Stop unless these files passed every required check")
        .unwrap();
    let (_, run) = step.split_once("run: |\n").unwrap();
    let run: String = run
        .lines()
        .take_while(|l| l.starts_with("          "))
        .map(|l| format!("{}\n", &l[10..]))
        .collect();
    let mut c = Command::new("bash");
    c.args(["-e", "-c", &run])
        .env("TESTED", tested)
        .env("KIND", kind)
        .env("WHY", "in run 5, lint is $(failure)")
        .env("TAG", "v0.2.0");
    let o = c.output().unwrap();
    (o.status.success(), String::from_utf8(o.stdout).unwrap())
}

#[test]
fn nothing_is_released_without_a_yes_and_the_refusal_is_one_line_with_what_to_do() {
    assert_eq!(releases("true", ""), (true, String::new()));
    let red = ["checks of its files are not green", "Merge them into main", "the release makes itself"];
    let unread = ["could not be read", "says nothing about its files", "actions: read", "run all jobs again"];
    for no in ["false", "", "True", "yes"] {
        for (kind, parts, others) in [("not-green", &red[..], &unread[..]), ("unread", &unread, &red), ("", &unread, &red)] {
            let (goes, said) = releases(no, kind);
            assert!(!goes && said.lines().count() == 1, "{said}");
            for part in parts.iter().chain(&["v0.2.0", "in run 5, lint is $(failure)"]) {
                assert!(said.contains(part), "`{part}` is not in: {said}");
            }
            assert!(!others.iter().any(|o| said.contains(o)), "{said}");
        }
    }
    // The builds wait for that step, and the job that publishes waits for the builds. Both workflows ask the one job.
    let text = workflow("release.yml");
    let job = |name: &str| {
        let (_, job) = text.split_once(&format!("\n  {name}:\n")).unwrap();
        job.to_string()
    };
    assert!(
        names(&job("gate"), "needs:").contains("tested")
            && names(&job("build"), "needs:").contains("gate")
    );
    assert!(names(&job("publish"), "needs:").contains("build"));
    for (text, asks) in [
        (&text, "asks: release"),
        (&workflow("ci.yml"), "asks: before-the-tests"),
    ] {
        assert!(
            text.contains("uses: ./.github/workflows/tested.yml") && text.contains(asks),
            "{asks}"
        );
    }
}

/// The step that makes the run red or green, run with what GitHub would give it.
fn is_green(is_main: bool, results: &[(&str, &str)], tested: &str) -> bool {
    let text = workflow("ci.yml");
    let (_, step) = text
        .split_once("python3 - <<'PY'\n          import json, os\n")
        .unwrap();
    let (body, _) = step.split_once("\n          PY\n").unwrap();
    let body: String = body
        .lines()
        .map(|l| format!("{}\n", l.get(10..).unwrap_or("")))
        .collect();
    let mut needs = serde_json::Map::new();
    for (name, result) in results {
        needs.insert(name.to_string(), json!({"result": result, "outputs": {}}));
    }
    needs["tested"]["outputs"] = json!({"tested": tested});
    let mut c = Command::new("python3");
    c.arg("-c")
        .arg(format!("import json, os\n{body}"))
        .env("NEEDS", Value::Object(needs).to_string());
    c.env("IS_MAIN", is_main.to_string())
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn the_check_takes_a_job_that_was_left_out_only_on_main_and_only_for_tested_files() {
    let ran = [
        ("tested", "success"),
        ("panel", "success"),
        ("lint", "success"),
        ("test-macos", "success"),
    ];
    let left = [
        ("tested", "success"),
        ("panel", "success"),
        ("lint", "skipped"),
        ("test-macos", "skipped"),
    ];
    assert!(is_green(false, &ran, "false") && is_green(true, &ran, "false"));
    assert!(is_green(true, &left, "true"));
    assert!(
        !is_green(false, &left, "true")
            && !is_green(true, &left, "false")
            && !is_green(true, &left, "")
    );
    for (at, result) in [
        (0, "failure"),
        (1, "skipped"),
        (2, "failure"),
        (3, "cancelled"),
    ] {
        for (row, tested) in [(ran, "false"), (left, "true")] {
            let mut row = row;
            row[at].1 = result;
            assert!(!is_green(true, &row, tested), "{row:?}");
        }
    }
}
