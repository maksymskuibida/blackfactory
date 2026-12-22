// R-57, D-27: a finding the human decides while its fix waits for them (parked, or in the low step) leaves the
// fix as it does for a fix at work: it is no work of the fix, its probe is no test the fix must add, the
// briefs and the builder's directive show it as decided and no longer list it among the findings to answer.
// The decision keeps the bound of a parked fix (words after the park). When every finding of a parked fix is
// decided the park stays until the human releases it; the release, the human's or the judge's, then sends a
// fix with commits to its review and ends one with none.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn start(fx: &Fx) {
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, set the checkpoint review that way.");
    fx.must(&[
        "checks",
        "set",
        "--quote",
        "set the checkpoint review that way",
    ]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
    fx.must_in(
        &wc,
        &[
            "evidence",
            "run",
            "X-1",
            "--unit",
            "U-1",
            "--",
            "test",
            "-f",
            "src/a.txt",
        ],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn finding(title: &str) -> Value {
    json!({"title": title, "severity": "high", "where": "src/a.txt:1", "action": "make it right"})
}

/// A finding whose probe no fixed tree can pass: its command exits 0 and the stored answer is exit 1.
fn probe_finding(title: &str) -> Value {
    let mut f = finding(title);
    f["probe"] = json!("p1");
    f
}

/// The checkpoint review files `findings`, and a fix opens for them.
fn review_report(fx: &Fx, findings: Vec<Value>) {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let mut probes: Vec<Value> = Vec::new();
    if findings.iter().any(|f| f.get("probe").is_some()) {
        let copy = fx.work("K-1-review");
        fs::create_dir_all(copy.join("probes")).unwrap();
        fs::write(copy.join("probes/p1.sh"), "# a probe\n").unwrap();
        probes.push(json!({"name": "p1", "meant": "m", "showed": "s", "file": "probes/p1.sh",
            "command": "test -f src/a.txt", "expect": "exit 1", "expect_exit": 1}));
    }
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "probes": probes, "findings": findings})
            .to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn commit(fx: &Fx, text: &str) -> PathBuf {
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), text).unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "work"]);
    k
}

fn builder(fx: &Fx, k: &Path, result: &str) -> Out {
    let mut args = vec!["report", "K-1", "--role", "builder", "--result", result];
    if result == "blocked" {
        args.extend(["--note", "the probe cannot be met"]);
    }
    fx.bf_in(k, &args)
}

/// The builder parks the open fix: its probe contradicts the fix the human chose.
fn park(fx: &Fx) {
    let o = builder(fx, &fx.work("K-1"), "blocked");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(fx).phase, "parked");
}

fn fix(fx: &Fx) -> bf::events::CkFixOpen {
    bf::events::replay(&fx.project())
        .unwrap()
        .ck_fix
        .expect("a fix is open")
}

fn fix_open(fx: &Fx) -> bool {
    bf::events::replay(&fx.project()).unwrap().ck_fix.is_some()
}

fn events(fx: &Fx) -> Vec<Value> {
    bf::events::load_log(&fx.project()).unwrap().events
}

fn settle_event(fx: &Fx) -> Value {
    events(fx)
        .into_iter()
        .rfind(|e| e["kind"] == "checkpoint.finding.settle")
        .expect("a settle event")
}

fn brief_text(fx: &Fx, role: &str) -> String {
    fs::read_to_string(fx.must(&["brief", "K-1", "--role", role]).stdout.trim()).unwrap()
}

fn directive(fx: &Fx) -> Value {
    let n = fx.must(&["next", "--json"]).json();
    first_step(&n).clone()
}

fn accept(fx: &Fx, id: &str, said: &str, quote: &str) -> Out {
    fx.human(said);
    fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        id,
        "--quote",
        quote,
        "--json",
    ])
}

fn release(fx: &Fx) -> Out {
    fx.human("Yes, release the fix of K-1, go on.");
    fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--release",
        "--quote",
        "release the fix of K-1, go on",
        "--json",
    ])
}

/// The replay ignores no event, and the log verifies.
fn no_ignored(fx: &Fx) {
    let ign = fx.must(&["status", "--json"]).json()["ignored_events"].to_string();
    assert!(
        ign == "null" || ign == "[]",
        "no event is ignored in the replay: {ign}"
    );
    fx.must(&["log", "--verify"]);
}

/// A parked fix opened for three findings, the first with a probe that cannot pass.
fn parked_three() -> Fx {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(
        &fx,
        vec![
            probe_finding("one is wrong"),
            finding("two is wrong"),
            finding("three is wrong"),
        ],
    );
    park(&fx);
    fx
}

#[test]
fn a_finding_accepted_while_the_fix_is_parked_leaves_the_fix_and_its_probe_is_not_demanded() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(
        &fx,
        vec![
            probe_finding("one is wrong"),
            finding("two is wrong"),
            finding("three is wrong"),
        ],
    );
    // Words written while the fix is at work come before its park, and a parked fix decides only on words
    // written after the park: the bound a parked fix has.
    fx.human("I accept finding r1.1, accept one of K-1.");
    park(&fx);
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.1",
        "--quote",
        "accept one of K-1",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(fix(&fx).decided.is_empty());
    // Words written after the park take the finding out of the fix.
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["fix_open"], true, "{v}");
    assert_eq!(v["phase"], "parked", "{v}");
    assert!(v.get("message").is_none(), "work is left in the fix: {v}");
    let f = fix(&fx);
    assert_eq!(f.phase, "parked", "the park stays until the human releases");
    assert_eq!(f.findings.len(), 2, "{:?}", f.findings);
    assert_eq!(f.decided.len(), 1, "{:?}", f.decided);
    assert_eq!(f.decided[0]["id"], "r1.1");
    assert_eq!(f.decided[0]["fate"], "accepted");
    // The event keeps the bound of a parked fix: it is no mid-fix decision.
    let ev = settle_event(&fx);
    assert!(ev.get("mid_fix").is_none(), "{ev}");
    assert_eq!(ev["had_commits"], false, "{ev}");
    // The directive no longer offers the decided finding's probe as a way out.
    let d = directive(&fx);
    assert_eq!(d["action"], "decide-checkpoint-fix", "{d}");
    assert!(d["decide_command"].is_null(), "{d}");
    // Released, the fix goes on with the other two findings; the directive lists only those two, and the
    // briefs show r1.1 as decided.
    let o = release(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directive(&fx);
    let listed: Vec<&str> = d["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["id"].as_str())
        .collect();
    assert_eq!(listed, ["r1.2", "r1.3"], "{d}");
    let b = brief_text(&fx, "builder");
    assert!(
        b.contains("The human decided these findings")
            && b.contains("r1.1, accepted by the human: one is wrong"),
        "{b}"
    );
    // It is listed as decided and not among the findings this fix answers.
    assert!(
        b.contains("r1.2 (filed by") && !b.contains("r1.1 (filed by"),
        "{b}"
    );
    // The builder's report is not refused for the probe of the accepted finding.
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    let b = brief_text(&fx, "reviewer");
    assert!(
        b.contains("r1.1, accepted by the human: one is wrong") && !b.contains("r1.1 (filed by"),
        "{b}"
    );
    no_ignored(&fx);
}

#[test]
fn a_finding_declined_with_a_reason_while_the_fix_is_parked_leaves_the_fix_too() {
    let fx = parked_three();
    fx.human("Decline r1.1 of K-1, its probe is not a fault.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--decline",
        "r1.1",
        "--reason",
        "the probe is not a fault",
        "--quote",
        "Decline r1.1 of K-1",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fix(&fx);
    assert_eq!(f.phase, "parked");
    assert_eq!(f.findings.len(), 2, "{:?}", f.findings);
    assert_eq!(f.decided[0]["id"], "r1.1");
    assert_eq!(f.decided[0]["fate"], "declined");
    let o = release(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let b = brief_text(&fx, "builder");
    assert!(
        b.contains("r1.1") && b.contains("declined") && b.contains("one is wrong"),
        "{b}"
    );
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    no_ignored(&fx);
}

// A settle event as an engine from before this change wrote it while the fix was parked: no `mid_fix` and no
// `had_commits`. The replay folds a log with it to a fix without the accepted finding.
fn old_settle(fx: &Fx, ids: &[(u32, u32)], said: &str, quote: &str) {
    fx.human(said);
    let turn = events(fx)
        .iter()
        .rfind(|e| e["kind"] == "human.turn")
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    let read_as: Vec<String> = ids.iter().map(|(r, i)| format!("r{r}.{i}")).collect();
    let ids: Vec<Value> = ids
        .iter()
        .map(|(r, i)| json!({"round": r, "index": i}))
        .collect();
    bf::events::append(
        &fx.project(),
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": ids, "fate": "accepted", "reason": "",
               "turn": turn, "quote": quote, "read_as": read_as}),
    )
    .unwrap();
}

#[test]
fn a_log_with_a_settle_while_the_fix_was_parked_folds_to_a_fix_without_the_accepted_finding() {
    let fx = parked_three();
    old_settle(
        &fx,
        &[(1, 1)],
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    // The event has no mark of a fix, and the replay still takes the finding out of it.
    let ev = settle_event(&fx);
    assert!(ev.get("mid_fix").is_none() && ev.get("had_commits").is_none());
    let f = fix(&fx);
    assert_eq!(f.phase, "parked");
    assert_eq!(f.findings.len(), 2, "{:?}", f.findings);
    assert_eq!(f.decided.len(), 1, "{:?}", f.decided);
    assert_eq!(f.decided[0]["id"], "r1.1");
    // The log has no word on commits and the fix was never built: the replay takes it as having none.
    assert_eq!(f.decided[0]["had_commits"], false, "{:?}", f.decided);
    let o = release(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).phase, "fix");
    // The next report of the builder passes the probe rule with no new word from the human.
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    no_ignored(&fx);
    let log = fx.must(&["log", "--verify"]);
    assert_eq!(log.code, 0, "{}", log.all());
}

#[test]
fn an_old_settle_while_a_built_fix_was_parked_is_read_as_a_fix_with_commits() {
    // Round 1 is built, its review files a finding, and the builder parks round 2: the log shows a build.
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![finding("one is wrong"), finding("two is wrong")]);
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_stdin(
        &k,
        &[
            "report",
            "K-1",
            "--role",
            "reviewer",
            "--result",
            "findings",
            "--findings",
            "-",
        ],
        &json!([finding("five is wrong")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    park(&fx);
    assert_eq!(fix(&fx).built, 1);
    // An older engine's settle carries no word on commits; the fix was built, so the replay takes it as
    // having commits.
    old_settle(
        &fx,
        &[(1, 1)],
        "I accept finding r1.1 of K-1, it is fine as it is.",
        "accept finding r1.1 of K-1",
    );
    let f = fix(&fx);
    assert_eq!(f.decided.len(), 1, "{:?}", f.decided);
    assert_eq!(f.decided[0]["had_commits"], true, "{:?}", f.decided);
    no_ignored(&fx);
}

#[test]
fn a_finding_accepted_while_the_fix_is_at_work_keeps_its_mark_and_leaves_the_fix_the_same_way() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(
        &fx,
        vec![
            probe_finding("one is wrong"),
            finding("two is wrong"),
            finding("three is wrong"),
        ],
    );
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The mark of a decision at work stays: the fix is no hold, and the words need only follow its opening.
    let ev = settle_event(&fx);
    assert_eq!(ev["mid_fix"], true, "{ev}");
    assert_eq!(ev["had_commits"], false, "{ev}");
    let f = fix(&fx);
    assert_eq!(f.phase, "fix");
    assert_eq!(f.findings.len(), 2);
    assert_eq!(f.decided[0]["id"], "r1.1");
    // The directive lists the two findings left, as it does for a fix that was parked.
    let d = directive(&fx);
    let listed: Vec<&str> = d["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["id"].as_str())
        .collect();
    assert_eq!(listed, ["r1.2", "r1.3"], "{d}");
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).phase, "review");
    no_ignored(&fx);
}

#[test]
fn every_finding_of_a_parked_fix_decided_keeps_the_park_and_the_release_ends_a_fix_with_no_commit() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![probe_finding("only")]);
    park(&fx);
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["fix_open"], true, "{v}");
    assert!(
        v["message"].as_str().unwrap().contains("no work is left in it"),
        "{v}"
    );
    // Nothing is left in the fix, and the park stays: the human decides what follows.
    let f = fix(&fx);
    assert_eq!(f.phase, "parked");
    assert!(f.findings.is_empty() && f.failed.is_empty());
    assert!(!events(&fx).iter().any(|e| e["kind"] == "checkpoint.fix.done"));
    let d = directive(&fx);
    assert_eq!(d["action"], "decide-checkpoint-fix", "{d}");
    assert!(
        d["note"].as_str().unwrap().contains("no work is left in it"),
        "{d}"
    );
    // The release ends a fix that made no commit, with no review.
    let o = release(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["fix_ended"], true, "{v}");
    assert_eq!(v["phase"], "done", "{v}");
    assert!(!fix_open(&fx));
    let log = events(&fx);
    let done = log
        .iter()
        .rfind(|e| e["kind"] == "checkpoint.fix.done")
        .expect("the fix ended");
    assert_eq!(done["no_review"], true, "{done}");
    no_ignored(&fx);
}

#[test]
fn every_finding_of_a_parked_fix_decided_and_the_release_sends_a_fix_with_commits_to_its_review() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![probe_finding("only")]);
    commit(&fx, "partly\n");
    park(&fx);
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(settle_event(&fx)["had_commits"], true);
    let f = fix(&fx);
    assert_eq!(f.phase, "parked");
    assert!(f.findings.is_empty());
    let o = release(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["phase"], "review", "{}", o.all());
    assert!(fix_open(&fx));
    assert_eq!(fix(&fx).phase, "review");
    let d = directive(&fx);
    assert_eq!(d["role"], "reviewer", "{d}");
    assert!(brief_text(&fx, "reviewer").contains("r1.1"));
    // The reviewer passes it: the fix ends.
    let k = fx.work("K-1");
    let o = fx.bf_in(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "built"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!fix_open(&fx));
    no_ignored(&fx);
}

#[test]
fn a_finding_decided_while_the_fix_waits_in_the_low_step_leaves_the_fix() {
    // The fix is built, and its review files one low finding: the fix waits in the low step.
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![finding("one is wrong"), finding("two is wrong")]);
    let k = commit(&fx, "better\n");
    let o = builder(&fx, &k, "built");
    assert_eq!(o.code, 0, "{}", o.all());
    brief_text(&fx, "reviewer");
    let o = fx.bf_stdin(
        &k,
        &[
            "report",
            "K-1",
            "--role",
            "reviewer",
            "--result",
            "findings",
            "--findings",
            "-",
        ],
        &json!([{"title": "a small thing", "severity": "low", "where": "src/a.txt:1", "action": "tidy"}])
            .to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).phase, "low");
    let o = accept(
        &fx,
        "r1.2",
        "I accept finding r1.2 of K-1, it is fine as it is.",
        "accept finding r1.2 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fix(&fx);
    assert_eq!(f.phase, "low");
    assert_eq!(f.decided.len(), 1, "{:?}", f.decided);
    assert_eq!(f.decided[0]["id"], "r1.2");
    assert_eq!(f.decided[0]["had_commits"], true, "{:?}", f.decided);
    let ev = settle_event(&fx);
    assert!(ev.get("mid_fix").is_none(), "{ev}");
    no_ignored(&fx);
}

// The judge's release of a parked fix, while the human is absent, goes the same way when every finding of the
// fix is decided: a fix with commits goes on to its review, one with none ends.

const JUDGE: &str = "repair-judge";

/// The human leaves: the flag of an absent human goes on, and the judge's role file is installed.
fn go_absent(fx: &Fx) {
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/judge/repair-judge.base.md"),
        d.join("repair-judge.md"),
    )
    .unwrap();
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit",
        "prompt": "/factory:human-absent"});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The judge takes its token and gives the verdict `release` for the parked fix of K-1, through the guard and
/// then the engine.
fn judge_releases(fx: &Fx) -> Out {
    let tok = fx
        .must(&["roles", "token", "K-1", "judge-release", "--json"])
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let body = json!({"verdict": "release", "reason": "nothing is left in the fix"});
    let cmd = format!(
        "bf checkpoint release K-1 --judge --file - --token {tok} --model strong <<'EOF'\n{body}\nEOF"
    );
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
        "cwd": fx.root.to_string_lossy(), "session_id": "sess-1",
        "agent_type": JUDGE, "agent_id": "agent-1"});
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    fx.bf_stdin(
        &fx.root,
        &[
            "checkpoint",
            "release",
            "K-1",
            "--judge",
            "--file",
            "-",
            "--token",
            &tok,
            "--model",
            "strong",
        ],
        &body.to_string(),
    )
}

#[test]
fn the_judges_release_of_a_parked_fix_with_every_finding_decided_ends_a_fix_with_no_commit() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![probe_finding("only")]);
    park(&fx);
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    go_absent(&fx);
    let o = judge_releases(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = events(&fx);
    let rel = log
        .iter()
        .rfind(|e| e["kind"] == "checkpoint.fix.release")
        .expect("a release");
    assert_eq!(rel["by"], "judge", "{rel}");
    let done = log
        .iter()
        .rfind(|e| e["kind"] == "checkpoint.fix.done")
        .expect("the fix ended");
    assert_eq!(done["no_review"], true, "{done}");
    assert!(!fix_open(&fx));
    no_ignored(&fx);
}

#[test]
fn the_judges_release_of_a_parked_fix_with_every_finding_decided_sends_a_fix_with_commits_to_its_review()
{
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    review_report(&fx, vec![probe_finding("only")]);
    commit(&fx, "partly\n");
    park(&fx);
    let o = accept(
        &fx,
        "r1.1",
        "I accept finding r1.1 of K-1, its probe cannot hold.",
        "accept finding r1.1 of K-1",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    go_absent(&fx);
    let o = judge_releases(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = events(&fx);
    let rel = log
        .iter()
        .rfind(|e| e["kind"] == "checkpoint.fix.release")
        .expect("a release");
    assert_eq!(rel["by"], "judge", "{rel}");
    assert_eq!(rel["to"], "review", "{rel}");
    assert!(!log.iter().any(|e| e["kind"] == "checkpoint.fix.done"));
    assert_eq!(fix(&fx).phase, "review");
    no_ignored(&fx);
}
