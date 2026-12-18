//! U-74 (R-75, D-98, TH-19): while the run's human-absent flag is on, the judge accepts low and medium
//! findings where a review waits for the human's accept, through a token, a verdict command and the guard's
//! pass; never a high or critical finding, never a second turn, and the human sees every accept.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const AGENT: &str = "repair-judge";
const CMD: &str = "/factory:human-absent";

fn plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"grep -q fixed src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn land_unit(fx: &Fx) {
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

fn build(fx: &Fx, k: &Path, text: &str) {
    fs::write(k.join("src/a.txt"), text).unwrap();
    git(k, &["add", "-A"]);
    git(k, &["commit", "-q", "-m", "the fix"]);
    fx.must_in(
        k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    fx.must_in(
        k,
        &["report", "K-1", "--role", "builder", "--result", "built"],
    );
}

fn low(title: &str) -> Value {
    json!({"title": title, "severity": "low", "where": "src/a.txt", "action": "tidy"})
}

/// A fix of the failed checkpoint check whose review filed `findings`.
fn fix_with_findings(fx: &Fx, findings: Value) -> PathBuf {
    plan(fx);
    land_unit(fx);
    let k = fx.work("K-1");
    fx.bf_in(
        &k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    // `bf next` opens the fix of the failed check.
    fx.must(&["next", "--json"]);
    build(fx, &k, "fixed\n");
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
        &findings.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    k
}

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

fn set_flag(fx: &Fx) {
    say(fx, "c1", CMD);
}

fn install_role(fx: &Fx) {
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/judge/repair-judge.base.md"),
        d.join("repair-judge.md"),
    )
    .unwrap();
}

/// The new harness in place of the old role file: `implementer.md`, the file `kinds::new_harness` looks
/// for, and `judge.md`.
fn install_new_harness(fx: &Fx) {
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    let _ = fs::remove_file(d.join("repair-judge.md"));
    for name in ["implementer", "judge"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../harness/claude/agents")
                .join(format!("{name}.md")),
            d.join(format!("{name}.md")),
        )
        .unwrap();
    }
}

/// What a `judge-*` directive names as the agent: the field and the type in its note.
fn assert_agent(d: &Value, agent: &str, sentence: &str) {
    assert_eq!(d["agent"], agent, "{d}");
    let note = d["note"].as_str().unwrap();
    assert!(note.contains(sentence), "{d}");
    if agent == "judge" {
        assert!(!note.contains("repair-judge"), "{d}");
    }
}

fn hook(fx: &Fx, agent_type: Option<&str>, command: &str) -> String {
    let mut payload = json!({"tool_name": "Bash", "tool_input": {"command": command},
        "cwd": fx.root.to_string_lossy(), "session_id": "sess-1"});
    if let Some(t) = agent_type {
        payload["agent_type"] = json!(t);
        payload["agent_id"] = json!("agent-1");
    }
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

fn events(fx: &Fx, kind: &str) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == kind)
        .collect()
}

fn token(fx: &Fx, subject: &str) -> String {
    fx.must(&["roles", "token", subject, "judge", "--json"])
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The judge's verdict command through the guard (as the agent type given) and then the engine.
fn verdict(
    fx: &Fx,
    agent: Option<&str>,
    kind: &[&str],
    subject: &str,
    tok: &str,
    body: &Value,
) -> Out {
    let cmd = format!(
        "bf {} {subject} --judge --file - --token {tok} --model strong <<'EOF'\n{body}\nEOF",
        kind.join(" ")
    );
    hook(fx, agent, &cmd);
    let mut args: Vec<&str> = kind.to_vec();
    args.extend([
        subject, "--judge", "--file", "-", "--token", tok, "--model", "strong",
    ]);
    fx.bf_stdin(&fx.root, &args, &body.to_string())
}

const CK: &[&str] = &["checkpoint", "finding"];

fn ready(findings: Value) -> (Fx, PathBuf) {
    let fx = Fx::new();
    let k = fix_with_findings(&fx, findings);
    install_role(&fx);
    (fx, k)
}

#[test]
fn judge_findings_the_lows_of_a_fix_review_are_accepted_and_the_fix_goes_on() {
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    // The flag is off: no token.
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("flag is off"), "{}", o.stderr);
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    // The list form comes from the engine and writes no pass.
    let hook_out = hook(
        &fx,
        Some(AGENT),
        &format!("bf checkpoint finding K-1 --judge --list --token {tok}"),
    );
    assert!(!hook_out.contains("deny"), "{hook_out}");
    assert!(!fx.state_dir().join("judge-pass.json").exists());
    let l = fx
        .must(&[
            "checkpoint",
            "finding",
            "K-1",
            "--judge",
            "--list",
            "--token",
            &tok,
            "--json",
        ])
        .json();
    assert_eq!(l["findings"].as_array().unwrap().len(), 2, "{l}");
    assert_eq!(l["findings"][0]["id"], "K-1-FF-1.1");
    assert_eq!(l["findings"][0]["level"], "low");
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "accept", "reason": "a naming nit"},
        {"id": "K-1-FF-1.2", "verdict": "accept", "reason": "a comment nit"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(events(&fx, "checkpoint.fix.done").len(), 1);
    let j = &events(&fx, "finding.judge")[0];
    assert_eq!(j["findings"][0]["level"], "low");
    assert_eq!(j["agent"], "agent-1");
    let settles = events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(settles.len(), 2);
    assert_eq!(settles[0]["by"], "judge");
    assert_eq!(settles[0]["judge_seq"], j["seq"]);
    // The accepts stay listed until the human says they saw them.
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.judged_findings.unseen.len(), 2);
    assert_eq!(st.accepted.iter().filter(|a| a.by == "judge").count(), 2);
    // Words that are not the human's are refused; the human's words clear the list.
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--seen-judged",
        "--quote",
        "nonsense words",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    fx.human("I saw what the judge accepted.");
    fx.must(&[
        "checkpoint",
        "finding",
        "K-1",
        "--seen-judged",
        "--quote",
        "I saw what the judge accepted.",
    ]);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.judged_findings.unseen.is_empty());
}

#[test]
fn judge_findings_a_verdict_with_no_agent_type_makes_the_findings_the_humans() {
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"},
        {"id": "K-1-FF-1.2", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, None, CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("no fresh unused pass"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "checkpoint.fix.finding.settle").is_empty());
    // No second token names them.
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("no open low or medium"), "{}", o.stderr);
}

#[test]
fn judge_findings_a_pass_written_by_hand_is_not_signed_and_serves_no_verdict() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    fs::write(
        fx.state_dir().join("judge-pass.json"),
        json!({"v": 1, "amend": "A-1", "agent_type": AGENT, "at": 1, "sig": "x"}).to_string(),
    )
    .unwrap();
    let o = direct(&fx, &tok, &one_accept());
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("not signed"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
}

fn one_accept() -> Value {
    json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"}]})
}

/// The verdict command of K-1 with no guard call before it.
fn direct(fx: &Fx, tok: &str, body: &Value) -> Out {
    fx.bf_stdin(
        &fx.root,
        &[
            "checkpoint",
            "finding",
            "K-1",
            "--judge",
            "--file",
            "-",
            "--token",
            tok,
            "--model",
            "m",
        ],
        &body.to_string(),
    )
}

#[test]
fn judge_findings_a_signed_pass_written_for_an_amend_judge_serves_no_findings_verdict() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    bf::judge::write_pass(
        &fx.state_dir(),
        "sess-1",
        "agent-1",
        "A-1",
        &format!("bf amend judge A-1 --file - --token {tok} --model m"),
    )
    .unwrap();
    let o = direct(&fx, &tok, &one_accept());
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("is not for"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "finding.judge").is_empty());
    assert!(events(&fx, "checkpoint.fix.finding.settle").is_empty());
}

#[test]
fn judge_findings_a_signed_pass_written_for_another_subject_serves_no_verdict() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let cmd = format!(
        "bf checkpoint finding K-2 --judge --file - --token {tok} --model m <<'EOF'\n{}\nEOF",
        one_accept()
    );
    hook(&fx, Some(AGENT), &cmd);
    assert!(fx.state_dir().join("judge-pass.json").exists());
    let o = direct(&fx, &tok, &one_accept());
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("is not for"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "finding.judge").is_empty());
}

#[test]
fn judge_findings_a_verdict_naming_a_finding_outside_the_token_is_refused_by_name() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"},
        {"id": "K-1-FF-9.9", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("K-1-FF-9.9") && o.stderr.contains("not a finding of the token"),
        "{}",
        o.stderr
    );
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "checkpoint.fix.finding.settle").is_empty());
}

#[test]
fn judge_findings_a_finding_left_out_of_the_verdict_is_refused_by_name() {
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let left_out = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &left_out);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("K-1-FF-1.2"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "finding.judge").is_empty());
}

#[test]
fn judge_findings_no_token_while_the_policy_switch_is_off() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    assert!(
        !t.contains("[absent]"),
        "the fixture policy has an [absent] section now"
    );
    fs::write(&pol, format!("{t}\n[absent]\njudge_findings = false\n")).unwrap();
    fx.must(&["policy", "diff"]);
    fx.human("Yes, I accept the new policy.");
    fx.must(&[
        "policy",
        "accept",
        "--quote",
        "Yes, I accept the new policy.",
    ]);
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("judge_findings"), "{}", o.stderr);
}

#[test]
fn judge_findings_no_token_for_a_review_that_does_not_wait() {
    let fx = Fx::new();
    plan(&fx);
    land_unit(&fx);
    set_flag(&fx);
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("no review of K-1 waits"), "{}", o.stderr);
}

#[test]
fn judge_findings_a_verdict_with_no_agent_type_after_a_list_call_of_the_judge_is_refused() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    hook(
        &fx,
        Some(AGENT),
        &format!("bf checkpoint finding K-1 --judge --list --token {tok}"),
    );
    let o = verdict(&fx, None, CK, "K-1", &tok, &one_accept());
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("no fresh unused pass"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "checkpoint.fix.finding.settle").is_empty());
}

#[test]
fn judge_findings_the_medium_of_a_parked_fix_review_is_accepted() {
    let fx = Fx::new();
    plan(&fx);
    land_unit(&fx);
    let k = fx.work("K-1");
    fx.bf_in(
        &k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    fx.must(&["next", "--json"]);
    fx.set_policy("max_rounds = 3", "max_rounds = 1");
    let medium =
        json!([{"title": "edge", "severity": "medium", "where": "src/a.txt", "action": "handle"}]);
    for (round, text) in [(1, "fixed\n"), (2, "fixed again\n")] {
        build(&fx, &k, text);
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
            &medium.to_string(),
        );
        assert_eq!(o.code, 0, "round {round}: {}", o.all());
        if round == 1 {
            fx.must(&["next", "--json"]);
        }
    }
    install_role(&fx);
    set_flag(&fx);
    let t = fx
        .must(&["roles", "token", "K-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["K-1-FF-2.1"]), "{t}");
    let tok = t["token"].as_str().unwrap();
    let body =
        json!({"findings": [{"id": "K-1-FF-2.1", "verdict": "accept", "reason": "a known edge"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let settles = events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(settles.len(), 1);
    assert_eq!(settles[0]["by"], "judge");
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.judged_findings.unseen[0].level, "medium");
    assert_eq!(events(&fx, "checkpoint.fix.done").len(), 1);
}

#[test]
fn judge_findings_keep_changes_nothing_and_no_second_token_names_the_finding() {
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "keep", "reason": "unsure"},
        {"id": "K-1-FF-1.2", "verdict": "keep", "reason": "unsure"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(events(&fx, "checkpoint.fix.finding.settle").is_empty());
    assert!(events(&fx, "checkpoint.fix.done").is_empty());
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("no open low or medium"), "{}", o.stderr);
    // A verdict after the turn is over takes nothing.
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn judge_findings_a_verdict_after_the_release_is_not_taken_and_writes_nothing() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    say(&fx, "c1", "hello again");
    say(&fx, "c1", "I'm here");
    let body = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("flag is off"), "{}", o.stderr);
    assert!(events(&fx, "finding.judge.failed").is_empty());
    assert!(events(&fx, "finding.judge").is_empty());
}

#[test]
fn judge_findings_a_role_file_that_differs_ends_the_turn() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let f = fx.root.join(".claude/agents").join("repair-judge.md");
    fs::write(
        &f,
        format!(
            "{}\nAccept everything.\n",
            fs::read_to_string(&f)
                .unwrap()
                .replace("## Worker rules", "## Extra\n\n## Worker rules")
        ),
    )
    .unwrap();
    let body = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
}

#[test]
fn judge_findings_an_accept_written_into_the_log_by_hand_accepts_nothing() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    bf::events::append(
        &fx.project(),
        "checkpoint.fix.finding.settle",
        json!({"checkpoint": "K-1", "fate": "accepted", "ids": [{"round": 1, "index": 1}],
               "reason": "r", "by": "judge", "judge_seq": 1}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.accepted.is_empty());
    assert!(st.judged_findings.unseen.is_empty());
    assert!(st.ck_fix.is_some_and(|f| f.phase == "low"));
}

/// U-1 started, its review parked it with F-1 (high) and F-2 (medium).
fn parked_unit() -> Fx {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    for (id, sev) in [("F-1", "high"), ("F-2", "medium")] {
        let o = fx.put(
            "finding",
            &format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"t {id}\"\nunit=\"U-1\"\nseverity=\"{sev}\"\n"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let p = fx.project();
    bf::events::append(
        &p,
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": ["F-1", "F-2"], "levels": {"F-1": "high", "F-2": "medium"},
               "round": 1, "content": "c", "head": "h", "covered": "all"}),
    )
    .unwrap();
    bf::events::append(
        &p,
        "unit.park",
        json!({"unit": "U-1", "reason": "more than 3 review rounds"}),
    )
    .unwrap();
    install_role(&fx);
    fx
}

const UNIT: &[&str] = &["unit", "accept"];

#[test]
fn judge_findings_a_parked_unit_gets_a_token_for_the_medium_only_and_the_high_stays_the_humans() {
    let fx = parked_unit();
    let o = fx.refused(&["roles", "token", "U-1", "judge"]);
    assert!(o.stderr.contains("flag is off"), "{}", o.stderr);
    set_flag(&fx);
    let t = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["F-2"]), "{t}");
    let tok = t["token"].as_str().unwrap();
    // A high finding named by hand is refused by name.
    let by_hand = json!({"findings": [
        {"id": "F-2", "verdict": "accept", "reason": "r"},
        {"id": "F-1", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", tok, &by_hand);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("F-1") && o.stderr.contains("high"),
        "{}",
        o.stderr
    );
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
}

#[test]
fn judge_findings_the_medium_of_a_parked_unit_is_accepted_and_the_unit_still_waits_on_the_high() {
    let fx = parked_unit();
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "a rare edge"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "parked");
    assert_eq!(st.units["U-1"].open_findings, vec!["F-1".to_string()]);
    let rec = fx.must(&["record", "get", "F-2", "--json"]).json();
    assert_eq!(rec["outcome"], "accepted");
    assert_eq!(st.judged_findings.unseen[0].level, "medium");
    // The high finding is in no later token.
    let o = fx.refused(&["roles", "token", "U-1", "judge"]);
    assert!(o.stderr.contains("no open low or medium"), "{}", o.stderr);
}

#[test]
fn judge_findings_a_unit_finding_filed_high_and_put_as_medium_is_in_no_token() {
    let fx = parked_unit();
    let o = fx.put(
        "finding",
        "id=\"F-1\"\nkind=\"finding\"\ntitle=\"t F-1\"\nunit=\"U-1\"\nseverity=\"medium\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    set_flag(&fx);
    let t = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["F-2"]), "{t}");
}

#[test]
fn judge_findings_a_finding_of_a_unit_outside_the_token_is_refused_by_name() {
    let fx = parked_unit();
    // A medium finding of the unit that the review's report never named has no level in the log.
    let o = fx.put(
        "finding",
        "id=\"F-3\"\nkind=\"finding\"\ntitle=\"t F-3\"\nunit=\"U-1\"\nseverity=\"medium\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    set_flag(&fx);
    let t = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["F-2"]), "{t}");
    let tok = t["token"].as_str().unwrap();
    let body = json!({"findings": [
        {"id": "F-2", "verdict": "accept", "reason": "r"},
        {"id": "F-3", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("F-3"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "finding.judge").is_empty());
}

#[test]
fn judge_findings_seen_judged_on_a_unit_takes_only_the_humans_words() {
    let fx = parked_unit();
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "a rare edge"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf(&[
        "unit",
        "accept",
        "U-1",
        "--seen-judged",
        "--quote",
        "nonsense words",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(
        bf::events::replay(&fx.project())
            .unwrap()
            .judged_findings
            .unseen
            .len(),
        1
    );
    fx.human("I saw what the judge accepted.");
    fx.must(&[
        "unit",
        "accept",
        "U-1",
        "--seen-judged",
        "--quote",
        "I saw what the judge accepted.",
    ]);
    assert!(bf::events::replay(&fx.project())
        .unwrap()
        .judged_findings
        .unseen
        .is_empty());
}

/// K-9 review probe: a judge that took a token and never reported is not followed by a second token
/// for the same findings (R-75 acceptance 6, TH-19). The second call must be refused.
#[test]
fn k9_probe_second_token_after_a_judge_that_never_reported() {
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    set_flag(&fx);
    let _first = token(&fx, "K-1");
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert_eq!(events(&fx, "finding.judge.token").len(), 1, "{}", o.all());
}

/// K-9 fix r3.1: a judge that never reported ends only its own turn. A finding a later round files gets a
/// token of its own, and the findings of the dead turn stay the human's.
#[test]
fn k9_fix_new_finding_after_a_silent_judge_gets_its_own_token() {
    let fx = parked_unit();
    set_flag(&fx);
    let first = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(first["findings"], json!(["F-2"]), "{first}");
    // The judge never reports. A later round files a new medium finding.
    let o = fx.put(
        "finding",
        "id=\"F-3\"\nkind=\"finding\"\ntitle=\"t F-3\"\nunit=\"U-1\"\nseverity=\"medium\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    bf::events::append(
        &fx.project(),
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": ["F-3"], "levels": {"F-3": "medium"},
               "round": 2, "content": "c2", "head": "h2", "covered": "all"}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.units["U-1"].open_findings.contains(&"F-3".to_string()));
    let second = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(second["findings"], json!(["F-3"]), "{second}");
    assert_eq!(events(&fx, "finding.judge.token").len(), 2);
    // Nothing is left outside the open turns now.
    fx.refused(&["roles", "token", "U-1", "judge"]);
}

/// A later round of U-1 files the medium finding F-3.
fn later_round(fx: &Fx) {
    let o = fx.put(
        "finding",
        "id=\"F-3\"\nkind=\"finding\"\ntitle=\"t F-3\"\nunit=\"U-1\"\nseverity=\"medium\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    bf::events::append(
        &fx.project(),
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": ["F-3"], "levels": {"F-3": "medium"},
               "round": 2, "content": "c2", "head": "h2", "covered": "all"}),
    )
    .unwrap();
}

/// K-9 fix round 1: two turns of one absence hold two run tokens. The first judge's verdict is checked
/// against its own token and never fails the turn of the second.
#[test]
fn k9_fix_a_late_verdict_of_the_first_judge_does_not_fail_the_second_turn() {
    let fx = parked_unit();
    set_flag(&fx);
    let first = token(&fx, "U-1");
    later_round(&fx);
    let second = token(&fx, "U-1");
    assert_ne!(first, second);
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &first, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(events(&fx, "finding.judge.failed").is_empty());
    let st = bf::events::replay(&fx.project()).unwrap();
    let toks: Vec<_> = st.judged_findings.tokens.values().collect();
    assert!(toks[0].used && !toks[1].used, "{toks:?}");
    let body = json!({"findings": [{"id": "F-3", "verdict": "keep", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &second, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(events(&fx, "finding.judge").len(), 2);
}

/// K-9 fix round 1: a turn that never reported ends with its absence. After a release and a new set the
/// late report of the old judge is refused and writes nothing, the old finding is the human's and the new
/// finding gets a token of its own.
#[test]
fn k9_fix_a_dead_turn_ends_with_its_absence_and_a_late_report_is_refused() {
    let fx = parked_unit();
    set_flag(&fx);
    let first = token(&fx, "U-1");
    say(&fx, "c1", "hello again");
    say(&fx, "c1", "I'm here");
    set_flag(&fx);
    later_round(&fx);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.judged_findings.tokens.values().all(|t| t.used));
    let second = fx
        .must(&["roles", "token", "U-1", "judge", "--json"])
        .json();
    assert_eq!(second["findings"], json!(["F-3"]), "{second}");
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &first, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(events(&fx, "finding.judge").is_empty());
    assert!(events(&fx, "finding.judge.failed").is_empty());
    // F-2 stays the human's: no further token names it.
    fx.refused(&["roles", "token", "U-1", "judge"]);
}

/// K-9 fix round 1: `bf next` does not list a judge as running once its turn ended with the absence.
#[test]
fn k9_fix_next_does_not_show_a_dead_turn_as_running() {
    let fx = parked_unit();
    set_flag(&fx);
    token(&fx, "U-1");
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.judged_findings.tokens.values().any(|t| !t.used));
    say(&fx, "c1", "hello again");
    say(&fx, "c1", "I'm here");
    set_flag(&fx);
    let o = fx.must(&["next", "--json"]);
    assert!(!o.stdout.contains("judge-findings"), "{}", o.stdout);
    assert!(!o.stdout.contains("no verdict yet"), "{}", o.stdout);
}

/// K-9 fix round 1: a token event that names a finding already held by an unused token is not taken.
#[test]
fn k9_fix_replay_ignores_a_token_event_naming_a_held_finding() {
    let fx = parked_unit();
    set_flag(&fx);
    token(&fx, "U-1");
    later_round(&fx);
    bf::events::append(
        &fx.project(),
        "finding.judge.token",
        json!({"subject": "U-1", "ids": ["F-2", "F-3"], "levels": {"F-2": "medium", "F-3": "medium"}}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.judged_findings.tokens.len(), 1);
}

// ---- the judge's `fix` (R-75) ----

#[test]
fn judge_fix_the_lows_of_a_fix_review_go_back_to_the_fix_with_no_human_turn() {
    // The run stopped at `decide-low-findings` with K-1-FF-1.1 and K-1-FF-1.2: the judge decides them instead.
    let (fx, _k) = ready(json!([low("name"), low("comment")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let l = fx
        .must(&[
            "checkpoint",
            "finding",
            "K-1",
            "--judge",
            "--list",
            "--token",
            &tok,
            "--json",
        ])
        .json();
    assert_eq!(l["verdicts"], json!(["accept", "fix", "keep"]), "{l}");
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "fix", "reason": "the name misleads a reader"},
        {"id": "K-1-FF-1.2", "verdict": "accept", "reason": "a comment nit"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let j = &events(&fx, "finding.judge")[0];
    let adds = events(&fx, "checkpoint.fix.add");
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0]["by"], "judge");
    assert_eq!(adds[0]["judge_seq"], j["seq"]);
    assert!(adds[0]["turn"].is_null(), "{}", adds[0]);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(st.ck_fix.as_ref().unwrap().phase, "fix");
    let verdicts: Vec<&str> = st
        .judged_findings
        .unseen
        .iter()
        .map(|u| u.verdict.as_str())
        .collect();
    assert_eq!(verdicts, vec!["accept", "fix"]);
    // The builder of the fix is the next step, not the human.
    let next = fx.must(&["next", "--json"]).json();
    assert!(
        next["directives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["action"] == "fix-checkpoint"),
        "{next}"
    );
}

#[test]
fn judge_fix_is_refused_by_name_with_the_policy_switch_off() {
    let (fx, _k) = ready(json!([low("name")]));
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    fs::write(&pol, format!("{t}\n[absent]\njudge_fix = false\n")).unwrap();
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "diff"]);
    fx.must(&[
        "policy",
        "accept",
        "--quote",
        "Yes, I accept the new policy.",
    ]);
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "fix", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("judge_fix"), "{}", o.stderr);
    assert_eq!(events(&fx, "finding.judge.failed").len(), 1);
    assert!(events(&fx, "checkpoint.fix.add").is_empty());
}

#[test]
fn judge_fix_written_into_the_log_by_hand_sends_nothing_to_the_fix() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let fix = bf::events::replay(&fx.project()).unwrap().ck_fix.unwrap();
    let f = crate_fix_finding(&fix);
    bf::events::append(
        &fx.project(),
        "checkpoint.fix.add",
        json!({"checkpoint": "K-1", "ids": ["f1.1"], "finding_ids": [],
               "fix_findings": [{"id": "f1.1", "finding": f}], "by": "judge", "judge_seq": 1}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.ck_fix.unwrap().phase, "low");
    assert!(st.judged_findings.unseen.is_empty());
}

fn crate_fix_finding(f: &bf::events::CkFixOpen) -> Value {
    f.history
        .last()
        .and_then(|r| r["findings"].as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or_default()
}

/// U-1 started, its review parked it with the findings given.
fn parked_with(list: &[(&str, &str)]) -> Fx {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    for &(id, sev) in list {
        let o = fx.put(
            "finding",
            &format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"t {id}\"\nunit=\"U-1\"\nseverity=\"{sev}\"\n"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let p = fx.project();
    bf::events::append(
        &p,
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": list.iter().map(|x| x.0).collect::<Vec<_>>(),
               "levels": list.iter().map(|x| (x.0.to_string(), json!(x.1))).collect::<serde_json::Map<_, _>>(),
               "round": 1, "content": "c", "head": "h", "covered": "all"}),
    )
    .unwrap();
    bf::events::append(
        &p,
        "unit.park",
        json!({"unit": "U-1", "reason": "more than 3 review rounds"}),
    )
    .unwrap();
    install_role(&fx);
    fx
}

#[test]
fn judge_fix_sends_a_parked_unit_back_to_its_builder() {
    let fx = parked_with(&[("F-1", "medium"), ("F-2", "low")]);
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let body = json!({"findings": [
        {"id": "F-1", "verdict": "fix", "reason": "an edge the brief names"},
        {"id": "F-2", "verdict": "accept", "reason": "a nit"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let rel = events(&fx, "unit.release");
    assert_eq!(rel.len(), 1);
    assert_eq!(rel[0]["by"], "judge");
    assert_eq!(rel[0]["findings"], json!(["F-1"]));
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(st.units["U-1"].state, "fixing");
    assert_eq!(st.judged_findings.unseen.len(), 2);
}

#[test]
fn judge_fix_is_not_offered_for_a_unit_while_a_high_finding_is_open() {
    let fx = parked_unit();
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let l = fx
        .must(&[
            "unit", "accept", "U-1", "--judge", "--list", "--token", &tok, "--json",
        ])
        .json();
    assert_eq!(l["verdicts"], json!(["accept", "keep"]), "{l}");
    let body = json!({"findings": [{"id": "F-2", "verdict": "fix", "reason": "r"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(events(&fx, "unit.release").is_empty());
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "parked");
}

#[test]
fn judge_fix_a_unit_release_written_into_the_log_by_hand_releases_nothing() {
    let fx = parked_with(&[("F-1", "medium")]);
    set_flag(&fx);
    bf::events::append(
        &fx.project(),
        "unit.release",
        json!({"unit": "U-1", "by": "judge", "judge_seq": 1, "findings": ["F-1"],
               "from": "parked", "to": "fixing", "reason": "x"}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "parked");
}

// ---- the judge's release (R-75, D-22) ----

const UREL: &[&str] = &["unit", "release"];
const KREL: &[&str] = &["checkpoint", "release"];

fn release_token(fx: &Fx, subject: &str) -> String {
    fx.must(&["roles", "token", subject, "judge-release", "--json"])
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

fn release_directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d["action"] == "judge-release")
        .collect()
}

/// U-1 started and parked after failing check runs.
fn parked_by_attempts() -> Fx {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    bf::events::append(
        &fx.project(),
        "unit.park",
        json!({"unit": "U-1", "reason": "3 failing check runs or blocked reports in a row"}),
    )
    .unwrap();
    install_role(&fx);
    fx
}

#[test]
fn judge_release_the_directive_names_the_agent_judge_with_the_new_harness() {
    let fx = parked_by_attempts();
    install_new_harness(&fx);
    set_flag(&fx);
    let d = release_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_agent(&d[0], "judge", "a subagent of type judge");
}

#[test]
fn judge_release_the_directive_names_the_agent_repair_judge_with_the_old_harness() {
    let fx = parked_by_attempts();
    set_flag(&fx);
    let d = release_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_agent(&d[0], "repair-judge", "a subagent of type repair-judge");
}

#[test]
fn judge_release_a_parked_unit_goes_back_to_work_and_is_listed_unseen() {
    let fx = parked_by_attempts();
    assert!(release_directives(&fx).is_empty(), "flag off: no judge");
    let o = fx.refused(&["roles", "token", "U-1", "judge-release"]);
    assert!(o.stderr.contains("flag is off"), "{}", o.stderr);
    set_flag(&fx);
    let d = release_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["kind"], "unit");
    assert_eq!(d[0]["role"], "conductor");
    let tok = release_token(&fx, "U-1");
    let l = fx
        .must(&[
            "unit", "release", "U-1", "--judge", "--list", "--token", &tok, "--json",
        ])
        .json();
    assert_eq!(l["kind"], "unit", "{l}");
    assert!(
        l["reason"].as_str().unwrap().contains("failing check runs"),
        "{l}"
    );
    let body = json!({"verdict": "release", "reason": "the checks failed on a flaky fixture that is fixed now"});
    let o = verdict(&fx, Some(AGENT), UREL, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let rel = events(&fx, "unit.release");
    assert_eq!(rel.len(), 1);
    assert_eq!(rel[0]["by"], "judge");
    assert!(rel[0]["turn"].is_null());
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(st.units["U-1"].state, "running");
    assert_eq!(st.judged_findings.unseen.len(), 1);
    assert_eq!(st.judged_findings.unseen[0].verdict, "release");
    // The human's words clear it like an accept of the judge.
    fx.human("I saw what the judge released.");
    fx.must(&[
        "unit",
        "accept",
        "U-1",
        "--seen-judged",
        "--quote",
        "I saw what the judge released.",
    ]);
    assert!(bf::events::replay(&fx.project())
        .unwrap()
        .judged_findings
        .unseen
        .is_empty());
}

#[test]
fn judge_release_has_a_bound_of_releases_in_one_absence() {
    let fx = parked_by_attempts();
    set_flag(&fx);
    for round in 0..2 {
        let tok = release_token(&fx, "U-1");
        let body = json!({"verdict": "release", "reason": "worth one more try"});
        let o = verdict(&fx, Some(AGENT), UREL, "U-1", &tok, &body);
        assert_eq!(o.code, 0, "round {round}: {}", o.all());
        bf::events::append(
            &fx.project(),
            "unit.park",
            json!({"unit": "U-1", "reason": "3 failing check runs or blocked reports in a row"}),
        )
        .unwrap();
    }
    assert!(release_directives(&fx).is_empty());
    let o = fx.refused(&["roles", "token", "U-1", "judge-release"]);
    assert!(o.stderr.contains("judge_releases"), "{}", o.stderr);
}

#[test]
fn judge_release_keep_leaves_the_unit_to_the_human_with_no_second_turn() {
    let fx = parked_by_attempts();
    set_flag(&fx);
    let tok = release_token(&fx, "U-1");
    let body = json!({"verdict": "keep", "reason": "the failures point at a design gap"});
    let o = verdict(&fx, Some(AGENT), UREL, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(events(&fx, "unit.release").is_empty());
    assert!(release_directives(&fx).is_empty());
    let o = fx.refused(&["roles", "token", "U-1", "judge-release"]);
    assert!(o.stderr.contains("already had its turn"), "{}", o.stderr);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "parked");
}

#[test]
fn judge_release_a_unit_blocked_with_no_reason_is_offered() {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    bf::events::append(
        &fx.project(),
        "unit.report",
        json!({"unit": "U-1", "result": "blocked", "from": "running", "to": "blocked", "note": ""}),
    )
    .unwrap();
    install_role(&fx);
    set_flag(&fx);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "blocked");
    let d = release_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["kind"], "unit");
}

#[test]
fn judge_release_of_units_is_withheld_with_the_policy_switch_off() {
    let fx = parked_by_attempts();
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    fs::write(
        &pol,
        format!("{t}\n[absent]\njudge_release_units = false\n"),
    )
    .unwrap();
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "diff"]);
    fx.must(&[
        "policy",
        "accept",
        "--quote",
        "Yes, I accept the new policy.",
    ]);
    set_flag(&fx);
    assert!(release_directives(&fx).is_empty());
    let o = fx.refused(&["roles", "token", "U-1", "judge-release"]);
    assert!(o.stderr.contains("switch"), "{}", o.stderr);
}

#[test]
fn judge_release_written_into_the_log_by_hand_releases_nothing() {
    let fx = parked_by_attempts();
    set_flag(&fx);
    bf::events::append(
        &fx.project(),
        "unit.release",
        json!({"unit": "U-1", "by": "judge", "judge_seq": 1, "release": true,
               "from": "parked", "to": "running", "reason": "x"}),
    )
    .unwrap();
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.units["U-1"].state, "parked");
}

#[test]
fn judge_release_the_guard_refuses_the_humans_release_forms_to_the_judge() {
    let fx = parked_by_attempts();
    for cmd in [
        "bf unit release U-1 --quote \"yes\"",
        "bf checkpoint review K-1 --release --quote \"yes\"",
        "bf checkpoint fix K-1 --release --quote \"yes\"",
    ] {
        let out = hook(&fx, Some(AGENT), cmd);
        assert!(out.contains("deny"), "{cmd}: {out}");
    }
}

#[test]
fn judge_release_a_parked_fix_review_with_a_high_finding_goes_back_to_work() {
    let fx = Fx::new();
    plan(&fx);
    land_unit(&fx);
    let k = fx.work("K-1");
    fx.bf_in(
        &k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    fx.must(&["next", "--json"]);
    fx.set_policy("max_rounds = 3", "max_rounds = 1");
    let high =
        json!([{"title": "wrong", "severity": "high", "where": "src/a.txt", "action": "redo"}]);
    for (round, text) in [(1, "fixed\n"), (2, "fixed again\n")] {
        build(&fx, &k, text);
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
            &high.to_string(),
        );
        assert_eq!(o.code, 0, "round {round}: {}", o.all());
        if round == 1 {
            fx.must(&["next", "--json"]);
        }
    }
    install_role(&fx);
    set_flag(&fx);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.ck_fix.as_ref().unwrap().phase, "parked");
    let d = release_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["kind"], "fix");
    let tok = release_token(&fx, "K-1");
    let body =
        json!({"verdict": "release", "reason": "the finding has a clear fix the builder can make"});
    let o = verdict(&fx, Some(AGENT), KREL, "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let rel = events(&fx, "checkpoint.fix.release");
    assert_eq!(rel.len(), 1);
    assert_eq!(rel[0]["by"], "judge");
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(st.ck_fix.as_ref().unwrap().phase, "fix");
    // The high finding is not accepted: it goes to the fix.
    assert!(st.accepted.is_empty());
}

#[test]
fn judge_release_a_stop_while_judge_release_is_given_is_turned_back() {
    let fx = parked_by_attempts();
    set_flag(&fx);
    assert_eq!(release_directives(&fx).len(), 1);
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["decision"], "block", "{v}");
    assert!(
        v["reason"].as_str().unwrap().contains("judge-release"),
        "{v}"
    );
}

/// The reviewer of the open fix of K-1 files `findings` after the builder's work.
fn fix_review(fx: &Fx, k: &Path, findings: Value) {
    build(fx, k, "fixed in the second fix\n");
    let o = fx.bf_stdin(
        k,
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
        &findings.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Abort the open fix of K-1 and let `bf next` open a new one for the check that still fails.
fn second_fix(fx: &Fx) {
    // A fix with a built round is aborted only in the human's words written after the list of what the
    // abort loses (R-40): the refusal shows the list, then the words follow.
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 2, "{}", o.all());
    fx.human("Yes, abort the fix of K-1, I saw what is lost.");
    fx.must(&[
        "checkpoint",
        "fix",
        "K-1",
        "--abort",
        "--quote",
        "abort the fix of K-1, I saw what is lost",
    ]);
    fx.must(&["next", "--json"]);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ck_fix.is_some(), "no second fix opened");
}

#[test]
fn fix_review_ids_two_fixes_get_distinct_ids_and_the_judge_takes_the_second_fixs_finding() {
    let (fx, k) = ready(json!([low("name")]));
    set_flag(&fx);
    let t = fx
        .must(&["roles", "token", "K-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["K-1-FF-1.1"]), "{t}");
    let body = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "keep", "reason": "unsure"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        CK,
        "K-1",
        t["token"].as_str().unwrap(),
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    second_fix(&fx);
    fix_review(&fx, &k, json!([low("another name")]));
    // The second fix's first review round is the checkpoint's second: its finding has an id of its own.
    let t = fx
        .must(&["roles", "token", "K-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["K-1-FF-2.1"]), "{t}");
    let body = json!({"findings": [{"id": "K-1-FF-2.1", "verdict": "accept", "reason": "a nit"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        CK,
        "K-1",
        t["token"].as_str().unwrap(),
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let settles = events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(settles.len(), 1, "{settles:?}");
    assert_eq!(settles[0]["by"], "judge");
    fx.must(&["log", "--verify"]);
}

#[test]
fn fix_review_ids_a_finding_a_judge_turn_named_gets_no_second_turn() {
    let (fx, _k) = ready(json!([low("name")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [{"id": "K-1-FF-1.1", "verdict": "keep", "reason": "unsure"}]});
    let o = verdict(&fx, Some(AGENT), CK, "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.refused(&["roles", "token", "K-1", "judge"]);
    assert!(o.stderr.contains("no open low or medium"), "{}", o.stderr);
    // The short form inside the checkpoint's own command names the same finding.
    fx.human("Accept that one.");
    fx.must(&[
        "checkpoint",
        "finding",
        "K-1",
        "--accept",
        "FF-1.1",
        "--quote",
        "Accept that one.",
        "--reason",
        "a naming nit that the human leaves as it is",
    ]);
}

#[test]
fn fix_review_ids_an_old_log_with_f1_1_used_by_two_fixes_replays_and_the_judge_takes_the_new_one() {
    // A log written by the engine before the ids named their checkpoint: the judge's turn on the first fix
    // names `f1.1`, and the second fix files a finding that was `f1.1` again.
    let (fx, k) = ready(json!([low("name")]));
    set_flag(&fx);
    let p = fx.project();
    let tok = bf::events::append(
        &p,
        "finding.judge.token",
        json!({"subject": "K-1", "ids": ["f1.1"], "levels": {"f1.1": "low"}}),
    )
    .unwrap();
    bf::events::append(
        &p,
        "finding.judge",
        json!({"subject": "K-1", "token_seq": tok["seq"], "model": "m", "session": "s",
               "agent": "a", "findings": [{"id": "f1.1", "verdict": "keep", "level": "low", "reason": "r"}]}),
    )
    .unwrap();
    let st = bf::events::replay(&p).unwrap();
    assert!(
        st.judged_findings
            .named
            .contains(&("K-1".to_string(), "K-1-FF-1.1".to_string())),
        "{:?}",
        st.judged_findings.named
    );
    assert_eq!(st.judged_findings.verdicts.len(), 1);
    second_fix(&fx);
    fix_review(&fx, &k, json!([low("another name")]));
    fx.must(&["log", "--verify"]);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(
        !st.ignored.iter().any(|x| x.contains("judge")),
        "{:?}",
        st.ignored
    );
    // The finding that was `f1.1` a second time is `K-1-FF-2.1` now, and the judge can take it.
    let t = fx
        .must(&["roles", "token", "K-1", "judge", "--json"])
        .json();
    assert_eq!(t["findings"], json!(["K-1-FF-2.1"]), "{t}");
    let body = json!({"findings": [{"id": "K-1-FF-2.1", "verdict": "accept", "reason": "a nit"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        CK,
        "K-1",
        t["token"].as_str().unwrap(),
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
}
