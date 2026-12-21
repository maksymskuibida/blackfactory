// R-40, R-41, R-57, D-27: the abort of a built fix, round N of the same fix, a finding the human decides while
// the fix is open, and a probe file the fix adds.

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

fn finding(title: &str, severity: &str) -> Value {
    json!({"title": title, "severity": severity, "where": "src/a.txt:1", "action": "make it right"})
}

fn review_report(fx: &Fx, findings: Vec<Value>, probes: Vec<Value>) -> Out {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "probes": probes, "findings": findings})
            .to_string(),
    )
}

/// A project whose checkpoint review filed four findings, so that a fix is open.
fn four() -> Fx {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    let o = review_report(
        &fx,
        vec![
            finding("one is wrong", "high"),
            finding("two is wrong", "high"),
            finding("three is wrong", "high"),
            finding("four is wrong", "high"),
        ],
        vec![],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

fn commit(fx: &Fx, text: &str) -> PathBuf {
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), text).unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "work"]);
    k
}

fn builder_built(fx: &Fx, k: &Path) -> Out {
    fx.bf_in(
        k,
        &["report", "K-1", "--role", "builder", "--result", "built"],
    )
}

fn directive(fx: &Fx) -> Value {
    let n = fx.must(&["next", "--json"]).json();
    first_step(&n).clone()
}

fn brief_text(fx: &Fx, role: &str) -> String {
    fs::read_to_string(fx.must(&["brief", "K-1", "--role", role]).stdout.trim()).unwrap()
}

fn fix_open(fx: &Fx) -> bool {
    !fx.must(&["status", "--json"]).json()["checkpoint_fix"]["open"].is_null()
}

fn events(fx: &Fx) -> Vec<Value> {
    bf::events::load_log(&fx.project()).unwrap().events
}

#[test]
fn a_fix_with_no_built_round_is_aborted_with_no_words() {
    let fx = four();
    assert!(directive(&fx)["abort_command"].is_string());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    assert!(!fix_open(&fx));
}

#[test]
fn a_fix_with_a_built_round_is_aborted_only_in_words_written_after_the_list() {
    let fx = four();
    let k = commit(&fx, "better\n");
    let o = builder_built(&fx, &k);
    assert_eq!(o.code, 0, "{}", o.all());
    // The directives carry no abort command and say that an abort is the human's choice.
    let d = directive(&fx);
    assert!(d["abort_command"].is_null(), "{d}");
    assert!(
        d["abort_note"].as_str().unwrap().contains("human's choice"),
        "{d}"
    );
    // No words: refused, and the refusal lists what is lost and where the work is saved.
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let t = o.stderr.clone();
    assert!(t.contains("Commits lost") && t.contains("work"), "{t}");
    assert!(
        t.contains("Findings that open again") && t.contains("one is wrong"),
        "{t}"
    );
    assert!(t.contains("fix-saves"), "{t}");
    assert!(fix_open(&fx));
    // Words written before the list was shown count for nothing.
    fx.human("Yes, abort the fix of K-1.");
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--abort",
        "--quote",
        "abort the fix of K-1",
    ]);
    // The words came before the latest list: refused.
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(fix_open(&fx));
    // Words written after the list are taken.
    fx.human("Yes, abort the fix of K-1, I saw what is lost.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--abort",
        "--quote",
        "abort the fix of K-1, I saw what is lost",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!fix_open(&fx));
    let ign = fx.must(&["status", "--json"]).json()["ignored_events"].to_string();
    assert!(!ign.contains("aborted"), "{ign}");
}

// F-976: words written after a list that was shown before a later built round do not take the abort.
#[test]
fn an_abort_on_a_list_shown_before_a_later_build_is_refused_with_a_fresh_list() {
    let fx = four();
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // The review of round 1 finds more, and the builder builds round 2.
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
        &json!([finding("five is wrong", "medium")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let k = commit(&fx, "better still\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
    fx.human("Yes, abort the fix of K-1, go on.");
    let quote = [
        "checkpoint",
        "fix",
        "K-1",
        "--abort",
        "--quote",
        "abort the fix of K-1, go on",
    ];
    let o = fx.bf(&quote);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("Commits lost"), "{}", o.stderr);
    assert!(fix_open(&fx));
    // Words written after the fresh list are taken.
    fx.human("Yes, abort the fix of K-1, I saw the new list.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--abort",
        "--quote",
        "abort the fix of K-1, I saw the new list",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!fix_open(&fx));
}

#[test]
fn a_later_round_is_round_n_of_the_same_fix() {
    let fx = four();
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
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
        &json!([finding("five is wrong", "medium")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directive(&fx);
    assert_eq!(d["round"], 2, "{d}");
    assert!(
        d["round_note"]
            .as_str()
            .unwrap()
            .contains("round 2 of the same fix"),
        "{d}"
    );
    let b = brief_text(&fx, "builder");
    assert!(
        b.contains("Round 2 of the same fix") && b.contains("round 2 of the same fix"),
        "{b}"
    );
}

#[test]
fn a_finding_accepted_mid_fix_leaves_the_fix_and_the_fix_goes_on() {
    let fx = four();
    // The open findings are shown as information.
    let d = directive(&fx);
    assert_eq!(
        d["info_for_human"]["findings"].as_array().unwrap().len(),
        4,
        "{d}"
    );
    // Words written before the findings were shown are refused.
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.2",
        "--quote",
        "accept two",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    fx.human("I accept finding r1.2, accept two of K-1.");
    // The fix is at work, and no abort is needed.
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.2",
        "--quote",
        "accept two of K-1",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fix_open(&fx));
    let b = brief_text(&fx, "builder");
    assert!(
        b.contains("The human decided these findings")
            && b.contains("r1.2")
            && b.contains("two is wrong"),
        "{b}"
    );
    // Its commits stay, and the record shows the fix had none when it was decided.
    let log = events(&fx);
    let ev = log
        .iter()
        .find(|e| e["kind"] == "checkpoint.finding.settle")
        .unwrap();
    assert_eq!(ev["mid_fix"], true, "{ev}");
    assert_eq!(ev["had_commits"], false, "{ev}");
    // A finding sent to the fix at work is refused, naming the fix.
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--fix-findings",
        "r1.3",
        "--quote",
        "fix three",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    // The fix goes on with the other findings: built, then reviewed with everything it changed.
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
    assert!(brief_text(&fx, "reviewer").contains("r1.2"));
}

#[test]
fn the_last_finding_decided_ends_a_fix_with_no_commit_and_reviews_one_with_commits() {
    // No commit: the fix closes with no review.
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    assert_eq!(
        review_report(&fx, vec![finding("only", "high")], vec![]).code,
        0
    );
    fx.human("Decline r1.1 of K-1, it is not a fault.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--decline",
        "r1.1",
        "--reason",
        "not a fault",
        "--quote",
        "Decline r1.1 of K-1",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!fix_open(&fx));
    assert!(events(&fx)
        .iter()
        .any(|e| e["kind"] == "checkpoint.fix.done"));
    // With commits: the fix goes to its review.
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    assert_eq!(
        review_report(&fx, vec![finding("only", "high")], vec![]).code,
        0
    );
    commit(&fx, "partly\n");
    fx.human("Accept r1.1 of K-1 as it is.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.1",
        "--quote",
        "Accept r1.1 of K-1",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fix_open(&fx));
    let d = directive(&fx);
    assert_eq!(d["role"], "reviewer", "{d}");
    let ev = events(&fx)
        .into_iter()
        .find(|e| e["kind"] == "checkpoint.finding.settle")
        .unwrap();
    assert_eq!(ev["had_commits"], true, "{ev}");
}

#[test]
fn a_finding_with_the_same_title_and_place_counts_as_already_filed() {
    let a = finding("Small thing", "low");
    let b = finding("small   thing", "high");
    assert!(bf::ckreview::same_finding(&a, &b));
    let mut c = finding("small thing", "low");
    c["where"] = json!("src/b.txt:1");
    assert!(!bf::ckreview::same_finding(&a, &c));
}

#[test]
fn a_probe_file_in_a_folder_no_unit_lists_is_no_gap_and_no_question() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let copy = fx.work("K-1-review");
    fs::create_dir_all(copy.join("probes")).unwrap();
    fs::write(copy.join("probes/p1.sh"), "# a probe\n").unwrap();
    let probe = json!({"name": "p1", "meant": "m", "showed": "s", "file": "probes/p1.sh",
        "command": "test -f probes/p1.sh", "expect": "the file is there"});
    let f = json!({"title": "t", "severity": "high", "where": "src/a.txt:1", "action": "a", "probe": "p1"});
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "probes": [probe], "findings": [f]}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    fs::create_dir_all(k.join("probes")).unwrap();
    fs::write(k.join("probes/p1.sh"), "# a probe\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "the probe"]);
    let o = builder_built(&fx, &k);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!events(&fx)
        .iter()
        .any(|e| e["kind"] == "checkpoint.fix.gap"));
    assert_eq!(directive(&fx)["role"], "reviewer");
}

// F-954/F-956: the directives of a fix with a built round carry no abort command in any phase, also the
// human's directive after a review that filed low findings only.
#[test]
fn the_low_findings_directive_of_a_built_fix_carries_no_abort_command() {
    let fx = four();
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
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
        &json!([finding("a small thing", "low")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directive(&fx);
    assert_eq!(d["action"], "decide-low-findings", "{d}");
    assert!(d["abort_command"].is_null(), "{d}");
    assert!(
        d["abort_note"].as_str().unwrap().contains("human's choice"),
        "{d}"
    );
    assert!(!d.to_string().contains("--abort"), "{d}");
}

// The gap directive of a built fix offers no abort, neither as `abort_command` nor as `command`.
#[test]
fn the_gap_directive_of_a_built_fix_offers_no_abort_in_any_field() {
    let fx = four();
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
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
        &json!([finding("a real thing", "high")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_in(
        &k,
        &[
            "report",
            "K-1",
            "--role",
            "builder",
            "--result",
            "gap",
            "--note",
            "src/new_module.txt: behaviour no record describes",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let d = directive(&fx);
    assert_eq!(d["action"], "plan-gap", "{d}");
    assert!(d["abort_command"].is_null(), "{d}");
    assert!(d["command"].is_null(), "{d}");
    assert!(!d.to_string().contains("--abort"), "{d}");
    for cmd in [
        &["next", "--json"][..],
        &["waiting", "--json"][..],
        &["status"][..],
    ] {
        let out = fx.must(cmd);
        assert!(!out.stdout.contains("--abort"), "{cmd:?}: {}", out.stdout);
    }
}

// F-953: an abort of a built fix written before the abort needed a list and words (no listing, no turn) is
// still an abort when the log is replayed.
#[test]
fn an_old_abort_of_a_built_fix_replays_as_an_abort() {
    let fx = four();
    let k = commit(&fx, "better\n");
    assert_eq!(builder_built(&fx, &k).code, 0);
    assert!(fix_open(&fx));
    bf::events::append(
        &fx.project(),
        "checkpoint.fix.abort",
        json!({"checkpoint": "K-1", "saved": ""}),
    )
    .unwrap();
    assert!(
        !fix_open(&fx),
        "the old-style abort ended the fix in the replay"
    );
    let ign = fx.must(&["status", "--json"]).json()["ignored_events"].to_string();
    assert!(!ign.contains("aborted"), "{ign}");
}

// F-957: the checkpoint's page shows, while a fix is open, which findings the fix took and that the human may
// decide them, and shows a finding decided mid-fix with its fate and whether the fix had commits.
#[test]
fn the_checkpoint_page_shows_the_findings_the_human_may_decide_and_those_decided_mid_fix() {
    let fx = four();
    let page = fx.must(&["view", "checkpoint", "K-1"]).json().to_string();
    assert!(
        page.contains(
            "You may still accept or decline it in your own words while the fix is at work"
        ),
        "{page}"
    );
    fx.human("I accept finding r1.2, accept two of K-1.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.2",
        "--quote",
        "accept two of K-1",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = fx.must(&["view", "checkpoint", "K-1"]).json();
    // The fate of the decided finding stays on its row: its state is accepted, beside the left-fix line.
    let row = pg["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "findings")
        .expect("the findings section")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "r1.2")
        .cloned()
        .expect("the row of r1.2");
    assert_eq!(row["state"], "accepted", "{row}");
    assert_eq!(
        row["state_text"],
        bf::strings::t("page.finding.state.accepted", &[]),
        "{row}"
    );
    let page = pg.to_string();
    // U-33 (S-7, R-57): the finding says it left the fix and that the changes already made for it stay and are
    // reviewed; this fix had no commit when it was decided, so its row does not say the fix had commits.
    assert!(page.contains("You decided this while a fix was open. It left the fix; the changes already made for it stay and are reviewed."), "{page}");
    assert!(
        !page.contains("This fix had commits when you decided one of its findings."),
        "{page}"
    );
}

// A probe is a new test file that stays in the suite (R-41, D-72): a path the checkpoint's commit already
// holds is refused at the review report, whether or not the reviewer changed it.
fn report_probe_on(fx: &Fx, file: &str, body: Option<&str>) -> Out {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    if let Some(b) = body {
        fs::write(fx.work("K-1-review").join(file), b).unwrap();
    }
    let probe = json!({"name": "p1", "meant": "m", "showed": "s", "file": file,
        "command": "test -f src/a.txt", "expect": "exit 1", "expect_exit": 1});
    let f = json!({"title": "t", "severity": "high", "where": "src/a.txt:1", "action": "a", "probe": "p1"});
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "probes": [probe], "findings": [f]}).to_string(),
    )
}

#[test]
fn a_probe_naming_an_unchanged_existing_file_is_refused_at_the_review() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    let o = report_probe_on(&fx, "src/a.txt", None);
    assert_ne!(o.code, 0, "{}", o.all());
    let all = o.all();
    assert!(all.contains("nothing was changed"), "{all}");
    assert!(all.contains("new test file"), "{all}");
    assert!(all.contains("stand-in script"), "{all}");
}

#[test]
fn a_probe_naming_a_changed_existing_file_is_refused_at_the_review() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    let o = report_probe_on(&fx, "src/a.txt", Some("changed by the reviewer\n"));
    assert_ne!(o.code, 0, "{}", o.all());
    let all = o.all();
    assert!(all.contains("never a changed existing file"), "{all}");
    assert!(all.contains("stand-in script"), "{all}");
}

#[test]
fn a_parked_fix_for_a_probe_names_the_human_deciding_the_finding() {
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let copy = fx.work("K-1-review");
    fs::create_dir_all(copy.join("probes")).unwrap();
    fs::write(copy.join("probes/p1.sh"), "# a probe\n").unwrap();
    let probe = json!({"name": "p1", "meant": "m", "showed": "s", "file": "probes/p1.sh",
        "command": "test -f probes/p1.sh", "expect": "the file is there"});
    let f = json!({"title": "t", "severity": "high", "where": "src/a.txt:1", "action": "a", "probe": "p1"});
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "probes": [probe], "findings": [f]}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    let o = fx.bf_in(&k, &["report", "K-1", "--role", "builder", "--result", "blocked", "--note", "the probe cannot be met"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directive(&fx);
    assert_eq!(d["action"], "decide-checkpoint-fix", "{d}");
    assert_eq!(
        d["decide_command"],
        "bf checkpoint finding K-1 --accept r1.1 --quote \"<the human's words>\"",
        "{d}"
    );
    let note = d["note"].as_str().unwrap();
    assert!(note.contains("--release"), "{d}");
    assert!(note.contains("--abort"), "{d}");
    assert!(note.contains("needs no probe test"), "{d}");
}
