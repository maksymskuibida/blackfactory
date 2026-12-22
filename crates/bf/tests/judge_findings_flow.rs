//! U-75 (R-75, D-98): `bf next` gives the conductor `judge-findings` while the run's flag is on, `bf status`
//! and the pages list what the judge accepted until the human saw it, and the set message says what the judge
//! may do.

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

fn token(fx: &Fx, subject: &str) -> String {
    fx.must(&["roles", "token", subject, "judge", "--json"])
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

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

/// U-1 started, its review parked it with F-1 (high) and F-2 (medium).
fn parked_unit() -> Fx {
    parked_with(&[("F-1", "high"), ("F-2", "medium")])
}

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

const UNIT: &[&str] = &["unit", "accept"];

fn directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn judge_directives(fx: &Fx) -> Vec<Value> {
    directives(fx)
        .into_iter()
        .filter(|d| d["action"] == "judge-findings")
        .collect()
}

#[test]
fn judge_findings_flow_is_given_for_a_checkpoint_only_with_the_flag_on() {
    let fx = Fx::new();
    let _k = fix_with_findings(&fx, json!([low("name"), low("comment")]));
    install_role(&fx);
    assert!(judge_directives(&fx).is_empty());
    set_flag(&fx);
    let d = judge_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["subject"], "K-1");
    assert_eq!(d[0]["findings"], json!(["K-1-FF-1.1", "K-1-FF-1.2"]));
    assert_eq!(d[0]["role"], "conductor");
    assert!(
        d[0]["tier"].is_string() && d[0]["effort"].is_string(),
        "{}",
        d[0]
    );
    assert!(d[0]["note"].as_str().unwrap().contains("repair-judge"));
}

#[test]
fn judge_findings_flow_the_directive_names_the_agent_judge_with_the_new_harness() {
    let fx = Fx::new();
    let _k = fix_with_findings(&fx, json!([low("name"), low("comment")]));
    install_new_harness(&fx);
    set_flag(&fx);
    let d = judge_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_agent(&d[0], "judge", "a subagent of type judge");
}

#[test]
fn judge_findings_flow_the_directive_names_the_agent_repair_judge_with_the_old_harness() {
    let fx = Fx::new();
    let _k = fix_with_findings(&fx, json!([low("name"), low("comment")]));
    install_role(&fx);
    set_flag(&fx);
    let d = judge_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_agent(&d[0], "repair-judge", "a subagent of type repair-judge");
}

#[test]
fn judge_findings_flow_names_the_two_lows_beside_a_high_and_the_human_step_waits() {
    let fx = parked_with(&[("F-1", "high"), ("F-2", "low"), ("F-3", "low")]);
    set_flag(&fx);
    let d = judge_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["findings"], json!(["F-2", "F-3"]), "{}", d[0]);
    let human: Vec<Value> = directives(&fx)
        .into_iter()
        .filter(|x| x["role"] == "human")
        .collect();
    assert!(!human.is_empty());
    for h in &human {
        assert_eq!(h["waits"], true, "{h}");
    }
}

#[test]
fn judge_findings_flow_gives_a_parked_unit_its_medium_and_not_the_high_then_nothing_after_the_verdict(
) {
    let fx = parked_unit();
    assert!(judge_directives(&fx).is_empty());
    set_flag(&fx);
    let d = judge_directives(&fx);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["subject"], "U-1");
    assert_eq!(d[0]["findings"], json!(["F-2"]));
    let human: Vec<Value> = directives(&fx)
        .into_iter()
        .filter(|x| x["action"] == "decide-unit")
        .collect();
    assert_eq!(human.len(), 1);
    assert_eq!(human[0]["waits"], true);
    // A token with no verdict yet: the judge is not started twice.
    let tok = token(&fx, "U-1");
    assert!(judge_directives(&fx).is_empty());
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "a rare edge"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(judge_directives(&fx).is_empty());
}

#[test]
fn judge_findings_flow_status_and_pages_list_an_accept_until_it_is_seen() {
    let fx = parked_unit();
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "a rare edge"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(st["judged_unseen"][0]["finding"], "F-2", "{st}");
    assert_eq!(st["judged_unseen"][0]["reason"], "a rare edge");
    let text = fx.must(&["status"]).stdout;
    assert!(
        text.contains("a rare edge") && text.contains("F-2"),
        "{text}"
    );
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let secs = run["sections"].as_array().unwrap();
    let sec = secs
        .iter()
        .find(|s| s["id"] == "judged-findings")
        .unwrap_or_else(|| panic!("no section: {run}"));
    let page = sec.to_string();
    assert!(
        page.contains("a rare edge") && page.contains("medium"),
        "{page}"
    );
    let unit_row = secs
        .iter()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .find(|r| r["id"] == "U-1")
        .unwrap();
    assert!(
        unit_row.to_string().contains("ccepted by the judge"),
        "{unit_row}"
    );
    let words = "I saw what the judge accepted";
    say(&fx, "c1", words);
    let o = fx.bf(&["unit", "accept", "U-1", "--seen-judged", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let st = fx.must(&["status", "--json"]).json();
    assert!(st["judged_unseen"].as_array().unwrap().is_empty(), "{st}");
}

#[test]
fn judge_findings_flow_set_message_says_what_the_judge_may_accept() {
    let fx = Fx::tiny_run();
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": CMD});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("never a high or critical one"),
        "{}",
        o.stdout
    );
}

fn high(title: &str) -> Value {
    json!({"title": title, "severity": "high", "where": "src/a.txt", "action": "redo"})
}

fn medium(title: &str) -> Value {
    json!({"title": title, "severity": "medium", "where": "src/a.txt", "action": "tidy"})
}

/// A checkpoint whose own review (not a fix's) filed a high, a medium and a low finding and is parked (one review allowed), with the check passing.
fn own_round_parked() -> (Fx, PathBuf) {
    own_round(true, json!([high("wrong"), medium("name"), low("comment")]))
}

/// A checkpoint whose own review filed `findings`; with `park` one review is allowed, so a medium finding parks it.
fn own_round(park: bool, findings: Value) -> (Fx, PathBuf) {
    let fx = Fx::new();
    // One review only: a medium finding parks the checkpoint's review, so the findings wait for the human.
    if park {
        fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    }
    fx.human("Some early words, before the plan.");
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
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
    fx.human("Yes, set the checkpoint review that way.");
    fx.must(&[
        "checks",
        "set",
        "--quote",
        "set the checkpoint review that way",
    ]);
    land_unit(&fx);
    let k = fx.work("K-1");
    fx.must_in(
        &k,
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}],
        "findings": findings});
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
        &body.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    install_role(&fx);
    (fx, k)
}

#[test]
fn judge_findings_flow_the_checkpoint_page_credits_the_judge_for_an_accept_of_its_own_round() {
    let (fx, _k) = own_round_parked();
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "r1.2", "verdict": "accept", "reason": "a rare edge of no harm"},
        {"id": "r1.3", "verdict": "keep", "reason": "unsure"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        &["checkpoint", "finding"],
        "K-1",
        &tok,
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    assert_contract("checkpoint", &page);
    let text = page.to_string();
    assert!(text.contains("a rare edge of no harm"), "{text}");
    assert!(text.contains("Accepted by the judge"), "{text}");
    assert!(
        !text.contains("Accepted by the human. a rare edge"),
        "{text}"
    );
}

#[test]
fn judge_findings_flow_is_withheld_with_the_policy_switch_off() {
    let fx = parked_with(&[("F-1", "low")]);
    set_flag(&fx);
    assert_eq!(judge_directives(&fx).len(), 1);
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
    assert!(judge_directives(&fx).is_empty(), "{:?}", directives(&fx));
    let human: Vec<Value> = directives(&fx)
        .into_iter()
        .filter(|x| x["role"] == "human")
        .collect();
    assert!(!human.is_empty());
}

#[test]
fn judge_findings_flow_the_release_message_gives_the_number_of_unseen_accepts() {
    let fx = parked_unit();
    set_flag(&fx);
    let tok = token(&fx, "U-1");
    let body = json!({"findings": [{"id": "F-2", "verdict": "accept", "reason": "a rare edge"}]});
    let o = verdict(&fx, Some(AGENT), UNIT, "U-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "c1", "I am back, hello");
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "I'm here"});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("accepted 1 finding(s)"), "{}", o.stdout);
}

#[test]
fn judge_findings_flow_the_release_message_has_no_unseen_line_when_nothing_is_unseen() {
    let fx = Fx::tiny_run();
    set_flag(&fx);
    say(&fx, "c1", "I am back, hello");
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "I'm here"});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("finding(s)"), "{}", o.stdout);
}

// ---- the judge's `fix` and the conductor's stop (R-75) ----

#[test]
fn judge_fix_a_low_of_the_checkpoint_review_opens_the_fix_the_humans_pick_would() {
    let (fx, _k) = own_round(false, json!([low("name"), low("comment")]));
    set_flag(&fx);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "r1.1", "verdict": "fix", "reason": "the name misleads"},
        {"id": "r1.2", "verdict": "keep", "reason": "a choice of wording for the human"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        &["checkpoint", "finding"],
        "K-1",
        &tok,
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let opens: Vec<Value> = fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == "checkpoint.fix.open")
        .collect();
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0]["opened_by"], "judge");
    assert_eq!(opens[0]["finding_ids"], json!([{"round": 1, "index": 1}]));
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(st.ck_fix.as_ref().unwrap().phase, "fix");
    assert_eq!(st.judged_findings.unseen[0].verdict, "fix");
}

#[test]
fn judge_fix_is_not_offered_while_the_checkpoint_review_is_parked() {
    let (fx, _k) = own_round_parked();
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
    assert_eq!(l["verdicts"], json!(["accept", "keep"]), "{l}");
}

fn stop(fx: &Fx) -> Out {
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

#[test]
fn judge_fix_a_stop_while_judge_findings_is_given_is_turned_back_three_times() {
    let fx = Fx::new();
    let _k = fix_with_findings(&fx, json!([low("name"), low("comment")]));
    install_role(&fx);
    set_flag(&fx);
    assert_eq!(judge_directives(&fx).len(), 1);
    for i in 0..3 {
        let v = stop(&fx).json();
        assert_eq!(v["decision"], "block", "stop {i}: {v}");
        let why = v["reason"].as_str().unwrap();
        assert!(
            why.contains("judge-findings") && why.contains("never the human's"),
            "{why}"
        );
    }
    assert_eq!(
        stop(&fx).stdout.trim(),
        "",
        "the fourth stop at the same head passes"
    );
}

#[test]
fn judge_release_a_parked_review_comes_after_the_findings_judge_and_opens_the_fix() {
    let (fx, _k) = own_round_parked();
    set_flag(&fx);
    let release = |fx: &Fx| {
        directives(fx)
            .into_iter()
            .filter(|d| d["action"] == "judge-release")
            .count()
    };
    // The findings judge goes first.
    assert_eq!(judge_directives(&fx).len(), 1);
    assert_eq!(release(&fx), 0);
    let tok = token(&fx, "K-1");
    let body = json!({"findings": [
        {"id": "r1.2", "verdict": "accept", "reason": "a rare edge"},
        {"id": "r1.3", "verdict": "accept", "reason": "a comment"}]});
    let o = verdict(
        &fx,
        Some(AGENT),
        &["checkpoint", "finding"],
        "K-1",
        &tok,
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The high finding is left: the judge may release the review so a fix takes it.
    assert_eq!(release(&fx), 1);
    let rt = fx
        .must(&["roles", "token", "K-1", "judge-release", "--json"])
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let body = json!({"verdict": "release", "reason": "the high finding names a fix in the code"});
    let o = verdict(
        &fx,
        Some(AGENT),
        &["checkpoint", "release"],
        "K-1",
        &rt,
        &body,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert!(st.ck_fix.is_some());
    assert!(!st.ck_review_parked.contains("K-1"));
}
