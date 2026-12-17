//! K-12 checkpoint review probes: how the units fit together (fix design x cost ledger x mid-fix decisions).

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit landed, one checkpoint with a command check and the review; the design switch on.
fn project(fx: &Fx) {
    fx.set_policy("fix_design = false", "fix_design = true");
    let ids = ["\"X-2\"", "\"X-3\""];
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{}]\n", ids.join(","))),
    ];
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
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
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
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
    json!({"title": title, "severity": severity, "where": "src/a.txt:1", "action": "change it"})
}

fn review_with(fx: &Fx, findings: Vec<Value>) {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = fx.bf_stdin(
        &fx.root,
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
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": findings})
            .to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn state(fx: &Fx) -> bf::events::State {
    bf::events::replay(&fx.project()).unwrap()
}

fn fix(fx: &Fx) -> bf::events::CkFixOpen {
    state(fx).ck_fix.expect("a fix is open")
}

fn directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn directive(fx: &Fx, action: &str) -> Option<Value> {
    directives(fx).into_iter().find(|d| d["action"] == action)
}

fn item(id: &str) -> Value {
    json!({"id": id, "what": "change the line", "where": ["src/a.txt"]})
}

fn designed(fx: &Fx, word: Option<&str>, why: &str, items: Value) -> Out {
    let mut a = vec![
        "report",
        "K-1",
        "--result",
        "built",
        "--role",
        "fix-designer",
    ];
    if let Some(w) = word {
        a.extend(["--word", w]);
    }
    if !why.is_empty() {
        a.extend(["--why", why]);
    }
    a.extend(["--findings", "-"]);
    fx.bf_stdin(&fx.root, &a, &items.to_string())
}

/// The review files a high finding (r1.1) and the fix is open at its design.
fn open_design(fx: &Fx) {
    project(fx);
    review_with(fx, vec![finding("the big problem", "high")]);
    assert_eq!(fix(fx).design_step, "work");
}

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "message": {"model": model, "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0}}})
    )
}

/// R-64 last acceptance, R-66: the work of the fix designer is recorded with its cost, read from the
/// harness transcript that carries its token, as for a builder.
#[test]
fn probe_k12_fix_designer_cost_is_read_from_its_transcript() {
    let fx = Fx::new();
    open_design(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    let tok = d["token"].as_str().unwrap().to_string();
    let f = fx.worker_dir().join("agent-designer.jsonl");
    let mut text = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": format!("You are the fix designer. Your token is {tok}.")}})
    );
    text.push_str(&usage_line("model-1", 500, 500));
    fs::write(&f, text).unwrap();
    // The account's home, by the one seam, holds the harness's transcript folder (the fixture's root).
    let home = fx.root.parent().unwrap().join("probe-home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    let link = home.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    let h = home.to_string_lossy().to_string();
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str())];
    let o = fx.bf_env(
        &fx.root,
        &[
            "report",
            "K-1",
            "--result",
            "built",
            "--role",
            "fix-designer",
            "--word",
            "go",
            "--findings",
            "-",
            "--token",
            &tok,
        ],
        &json!([item("r1.1")]).to_string(),
        &env,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(&fx.root, &["next", "--json"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    let c = o.json();
    let row = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "fix-designer")
        .cloned();
    let cost = row.as_ref().and_then(|r| r["cost"].as_f64()).unwrap_or(0.0);
    let unknown = row
        .as_ref()
        .and_then(|r| r["unknown"].as_u64())
        .unwrap_or(0);
    assert!(
        cost >= 1000.0 || unknown > 0,
        "the fix designer's work is shown as {cost} with {unknown} unknown: {c}"
    );
    assert!(
        cost >= 1000.0,
        "the fix designer's transcript (1000 tokens) is not read: {c}"
    );
}

/// R-57 acceptance 1 and 2: while the fix is open the engine shows the human the open findings in `bf next`
/// as information before words may decide one. During the design step the fix is open too.
#[test]
fn probe_k12_findings_are_shown_while_the_fix_is_in_design() {
    let fx = Fx::new();
    open_design(&fx);
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    assert!(
        d["info_for_human"]["findings"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "the design directive shows the human no findings: {d}"
    );
}

/// R-57: a finding the human decides while the fix is open leaves the fix; the designer then need not
/// design it.
#[test]
fn probe_k12_a_finding_decided_during_the_design_needs_no_item() {
    let fx = Fx::new();
    project(&fx);
    review_with(
        &fx,
        vec![
            finding("the big problem", "high"),
            finding("the second problem", "medium"),
        ],
    );
    assert_eq!(fix(&fx).design_step, "work");
    fx.human("I accept finding r1.2 of K-1 as it is.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--accept",
        "r1.2",
        "--reason",
        "the human gave this reason for the accept",
        "--quote",
        "I accept finding r1.2 of K-1 as it is",
        "--json",
    ]);
    assert_eq!(o.code, 0, "the accept during the design: {}", o.all());
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(
        o.code,
        0,
        "a design that leaves out the decided r1.2 is refused: {}",
        o.all()
    );
}

/// R-57 acceptance 7: the last finding decided during the design ends a fix with no commits, with no
/// designer directive left.
#[test]
fn probe_k12_the_last_finding_decided_during_the_design_ends_the_fix() {
    let fx = Fx::new();
    open_design(&fx);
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
    assert!(
        state(&fx).ck_fix.is_none(),
        "the fix stays open: {:?}",
        state(&fx).ck_fix.map(|f| (f.phase, f.design_step))
    );
    assert!(directive(&fx, "design-checkpoint-fix").is_none());
}

/// R-66, TH-12: a checkpoint review whose transcript holds no cost is recorded and shown as unknown, never
/// left out of the count.
#[test]
fn probe_k12_a_checkpoint_review_with_no_transcript_counts_as_unknown() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let before = fx.must(&["cost", "status", "--json"]).json()["unknown"]
        .as_u64()
        .unwrap_or(0);
    let d = directive(&fx, "review-checkpoint").expect("the review directive");
    let tok = d["token"].as_str().unwrap().to_string();
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--token", &tok],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [finding("small", "low")]}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["next", "--json"]);
    let c = fx.must(&["cost", "status", "--json"]).json();
    let after = c["unknown"].as_u64().unwrap_or(0);
    assert!(
        after > before,
        "the checkpoint review with no transcript adds no unknown ({before} -> {after}): {c}"
    );
}

fn snapshot(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().to_string(),
                        fs::read_to_string(e.path()).unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// D-51, TH-5 (kept by U-15): on the spared path (the id refused, `bf status` run with the id unknown) the
/// command writes nothing under `sessions/` and reads no session's cost. U-20 made `bf status` read every
/// session's transcripts first.
#[test]
fn probe_k12_a_spared_status_writes_no_session_file_and_reads_no_cost() {
    let fx = Fx::new();
    let sess = "sess-probe";
    let tr = fx.transcript_root().join("sess-probe.jsonl");
    fs::write(
        &tr,
        format!(
            "{}\n",
            json!({"type": "user", "message": {"role": "user", "content": "Start the beta work."}})
        ),
    )
    .unwrap();
    let payload = json!({"session_id": sess, "transcript_path": tr.to_string_lossy(), "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "Start the beta work."});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(
        &fx.root,
        &["intent", "new", "beta", "--quote", "Start the beta work."],
        "",
        &[("BF_SESSION", sess)],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The session's agent works on: its transcript grows.
    let mut t = fs::read_to_string(&tr).unwrap();
    t.push_str(&format!("{}\n", json!({"type": "assistant", "message": {"model": "m", "usage": {"input_tokens": 50, "output_tokens": 50}}})));
    fs::write(&tr, t).unwrap();
    let sessions = fx.state_dir().join("sessions");
    let before = snapshot(&sessions);
    let log = fx
        .root
        .join("factory/spaces/default/intents/beta/log/events.jsonl");
    let wlog = fx.root.join("factory/log/events.jsonl");
    let lb = (
        fs::read_to_string(&log).unwrap_or_default(),
        fs::read_to_string(&wlog).unwrap_or_default(),
    );
    // Both variables set and different: the id is refused, `bf status` is spared.
    let o = fx.bf_env(
        &fx.root,
        &["status", "--json"],
        "",
        &[
            ("BF_SESSION", sess),
            ("CLAUDE_CODE_SESSION_ID", "another-id"),
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("\"none\"") || o.all().contains("none"),
        "not the spared path: {}",
        o.all()
    );
    let after = snapshot(&sessions);
    assert_eq!(before, after, "the spared status changed the session files");
    let la = (
        fs::read_to_string(&log).unwrap_or_default(),
        fs::read_to_string(&wlog).unwrap_or_default(),
    );
    assert!(
        lb == la,
        "the spared status wrote cost events into a log:\n{}",
        la.0.lines()
            .chain(la.1.lines())
            .filter(|l| l.contains("cost.recorded"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// The probe as the checkpoint review stored it, kept whole and compiled out. The tests above are the
// permanent tests of its probes; the designer's one names the account home by the test seam, as every
// test of the cost reading does, so the transcript folder it writes into is the one the engine reads.
#[rustfmt::skip]
#[cfg(any())]
mod reviewer_probe {
//! K-12 checkpoint review probes: how the units fit together (fix design x cost ledger x mid-fix decisions).

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit landed, one checkpoint with a command check and the review; the design switch on.
fn project(fx: &Fx) {
    fx.set_policy("fix_design = false", "fix_design = true");
    let ids = ["\"X-2\"", "\"X-3\""];
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{}]\n", ids.join(","))),
    ];
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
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
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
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
    json!({"title": title, "severity": severity, "where": "src/a.txt:1", "action": "change it"})
}

fn review_with(fx: &Fx, findings: Vec<Value>) {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = fx.bf_stdin(
        &fx.root,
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
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": findings})
            .to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn state(fx: &Fx) -> bf::events::State {
    bf::events::replay(&fx.project()).unwrap()
}

fn fix(fx: &Fx) -> bf::events::CkFixOpen {
    state(fx).ck_fix.expect("a fix is open")
}

fn directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn directive(fx: &Fx, action: &str) -> Option<Value> {
    directives(fx).into_iter().find(|d| d["action"] == action)
}

fn events_of(fx: &Fx, kind: &str) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == kind)
        .collect()
}

fn item(id: &str) -> Value {
    json!({"id": id, "what": "change the line", "where": ["src/a.txt"]})
}

fn designed(fx: &Fx, word: Option<&str>, why: &str, items: Value) -> Out {
    let mut a = vec![
        "report",
        "K-1",
        "--result",
        "built",
        "--role",
        "fix-designer",
    ];
    if let Some(w) = word {
        a.extend(["--word", w]);
    }
    if !why.is_empty() {
        a.extend(["--why", why]);
    }
    a.extend(["--findings", "-"]);
    fx.bf_stdin(&fx.root, &a, &items.to_string())
}

fn fix_brief(fx: &Fx, role: &str) -> String {
    let o = fx.must(&["brief", "K-1", "--role", role, "--json"]);
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

/// The review files a high finding (r1.1) and the fix is open at its design.
fn open_design(fx: &Fx) {
    project(fx);
    review_with(fx, vec![finding("the big problem", "high")]);
    assert_eq!(fix(fx).design_step, "work");
}

fn yes(fx: &Fx, said: &str, quote: &str) -> Out {
    fx.human(said);
    fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-yes",
        "--quote",
        quote,
        "--json",
    ])
}


fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "message": {"model": model, "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0}}})
    )
}

/// R-64 last acceptance, R-66: the work of the fix designer is recorded with its cost, read from the
/// harness transcript that carries its token, as for a builder.
#[test]
fn probe_k12_fix_designer_cost_is_read_from_its_transcript() {
    let fx = Fx::new();
    open_design(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    let tok = d["token"].as_str().unwrap().to_string();
    let f = fx.worker_dir().join("agent-designer.jsonl");
    let mut text = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": format!("You are the fix designer. Your token is {tok}.")}})
    );
    text.push_str(&usage_line("model-1", 500, 500));
    fs::write(&f, text).unwrap();
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--result", "built", "--role", "fix-designer", "--word", "go",
          "--findings", "-", "--token", &tok],
        &json!([item("r1.1")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["next", "--json"]);
    let c = fx.must(&["cost", "status", "--json"]).json();
    let row = c["roles"].as_array().unwrap().iter().find(|r| r["role"] == "fix-designer").cloned();
    let cost = row.as_ref().and_then(|r| r["cost"].as_f64()).unwrap_or(0.0);
    let unknown = row.as_ref().and_then(|r| r["unknown"].as_u64()).unwrap_or(0);
    assert!(cost >= 1000.0 || unknown > 0, "the fix designer's work is shown as {cost} with {unknown} unknown: {c}");
    assert!(cost >= 1000.0, "the fix designer's transcript (1000 tokens) is not read: {c}");
}

/// R-57 acceptance 1 and 2: while the fix is open the engine shows the human the open findings in `bf next`
/// as information before words may decide one. During the design step the fix is open too.
#[test]
fn probe_k12_findings_are_shown_while_the_fix_is_in_design() {
    let fx = Fx::new();
    open_design(&fx);
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    assert!(
        d["info_for_human"]["findings"].as_array().is_some_and(|a| !a.is_empty()),
        "the design directive shows the human no findings: {d}"
    );
}

/// R-57: a finding the human decides while the fix is open leaves the fix; the designer then need not
/// design it.
#[test]
fn probe_k12_a_finding_decided_during_the_design_needs_no_item() {
    let fx = Fx::new();
    project(&fx);
    review_with(&fx, vec![finding("the big problem", "high"), finding("the second problem", "medium")]);
    assert_eq!(fix(&fx).design_step, "work");
    fx.human("I accept finding r1.2 of K-1 as it is.");
    let o = fx.bf(&["checkpoint", "finding", "K-1", "--accept", "r1.2", "--reason", "the human gave this reason for the accept", "--quote",
        "I accept finding r1.2 of K-1 as it is", "--json"]);
    assert_eq!(o.code, 0, "the accept during the design: {}", o.all());
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "a design that leaves out the decided r1.2 is refused: {}", o.all());
}

/// R-57 acceptance 7: the last finding decided during the design ends a fix with no commits, with no
/// designer directive left.
#[test]
fn probe_k12_the_last_finding_decided_during_the_design_ends_the_fix() {
    let fx = Fx::new();
    open_design(&fx);
    fx.human("Decline r1.1 of K-1, it is not a fault.");
    let o = fx.bf(&["checkpoint", "finding", "K-1", "--decline", "r1.1", "--reason", "not a fault",
        "--quote", "Decline r1.1 of K-1", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(state(&fx).ck_fix.is_none(), "the fix stays open: {:?}", state(&fx).ck_fix.map(|f| (f.phase, f.design_step)));
    assert!(directive(&fx, "design-checkpoint-fix").is_none());
}

/// R-66, TH-12: a checkpoint review whose transcript holds no cost is recorded and shown as unknown, never
/// left out of the count.
#[test]
fn probe_k12_a_checkpoint_review_with_no_transcript_counts_as_unknown() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let before = fx.must(&["cost", "status", "--json"]).json()["unknown"].as_u64().unwrap_or(0);
    let d = directive(&fx, "review-checkpoint").expect("the review directive");
    let tok = d["token"].as_str().unwrap().to_string();
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--token", &tok],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [finding("small", "low")]}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["next", "--json"]);
    let c = fx.must(&["cost", "status", "--json"]).json();
    let after = c["unknown"].as_u64().unwrap_or(0);
    assert!(after > before, "the checkpoint review with no transcript adds no unknown ({before} -> {after}): {c}");
}

fn snapshot(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| (e.file_name().to_string_lossy().to_string(), fs::read_to_string(e.path()).unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// D-51, TH-5 (kept by U-15): on the spared path (the id refused, `bf status` run with the id unknown) the
/// command writes nothing under `sessions/` and reads no session's cost. U-20 made `bf status` read every
/// session's transcripts first.
#[test]
fn probe_k12_a_spared_status_writes_no_session_file_and_reads_no_cost() {
    let fx = Fx::new();
    let sess = "sess-probe";
    let tr = fx.transcript_root().join("sess-probe.jsonl");
    fs::write(&tr, format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": "Start the beta work."}}))).unwrap();
    let payload = json!({"session_id": sess, "transcript_path": tr.to_string_lossy(), "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "Start the beta work."});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(&fx.root, &["intent", "new", "beta", "--quote", "Start the beta work."], "", &[("BF_SESSION", sess)]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The session's agent works on: its transcript grows.
    let mut t = fs::read_to_string(&tr).unwrap();
    t.push_str(&format!("{}\n", json!({"type": "assistant", "message": {"model": "m", "usage": {"input_tokens": 50, "output_tokens": 50}}})));
    fs::write(&tr, t).unwrap();
    let sessions = fx.state_dir().join("sessions");
    let before = snapshot(&sessions);
    let log = fx.root.join("factory/spaces/default/intents/beta/log/events.jsonl");
    let wlog = fx.root.join("factory/log/events.jsonl");
    let lb = (fs::read_to_string(&log).unwrap_or_default(), fs::read_to_string(&wlog).unwrap_or_default());
    // Both variables set and different: the id is refused, `bf status` is spared.
    let o = fx.bf_env(&fx.root, &["status", "--json"], "", &[("BF_SESSION", sess), ("CLAUDE_CODE_SESSION_ID", "another-id")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("\"none\"") || o.all().contains("none"), "not the spared path: {}", o.all());
    let after = snapshot(&sessions);
    assert_eq!(before, after, "the spared status changed the session files");
    let la = (fs::read_to_string(&log).unwrap_or_default(), fs::read_to_string(&wlog).unwrap_or_default());
    assert!(lb == la, "the spared status wrote cost events into a log:\n{}", la.0.lines().chain(la.1.lines()).filter(|l| l.contains("cost.recorded")).collect::<Vec<_>>().join("\n"));
}

}
