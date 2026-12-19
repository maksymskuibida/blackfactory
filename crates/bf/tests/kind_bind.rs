//! U-172 (C-28, D-198, D-207, TH-23, TH-25, TH-35, TH-37): `bf roles claim --token` binds an agent of the
//! four roles to the kind its token names, and the guard judges each later call of that agent by the kind's
//! tools and rules, protects the installed harness, holds the explore type and refuses the human's
//! correction form to an agent. A binding ends with its token.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const FILES: [&str; 4] = ["implementer", "reviewer", "verifier", "judge"];

fn agent_source(name: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/agents")
        .join(format!("{name}.md"))
}

/// The four agent files, as the installer writes them, and the guard table that marks the new harness.
fn install(fx: &Fx) {
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    for f in FILES {
        fs::copy(agent_source(f), d.join(format!("{f}.md"))).unwrap();
    }
    fx.project().write_guard().unwrap();
}

/// A token of `key`, as the store holds it.
fn issue(fx: &Fx, key: &str) -> String {
    bf::run::issue_token(&fx.project(), key).unwrap()
}

/// What the guard says of a call by an agent: `deny` with its reason, or `allow`/`abstain`.
fn hook(fx: &Fx, atype: Option<&str>, agent: &str, tool: &str, input: Value) -> (String, String) {
    let mut payload = json!({"tool_name": tool, "tool_input": input, "cwd": fx.root.to_string_lossy(),
        "session_id": "sess-1"});
    if let Some(t) = atype {
        payload["agent_type"] = json!(t);
        payload["agent_id"] = json!(agent);
    }
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => ("abstain".into(), String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            (
                h["permissionDecision"].as_str().unwrap().to_string(),
                h["permissionDecisionReason"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            )
        }
    }
}

fn bash(fx: &Fx, atype: &str, agent: &str, cmd: &str) -> (String, String) {
    hook(fx, Some(atype), agent, "Bash", json!({"command": cmd}))
}

fn denied(r: &(String, String)) -> bool {
    r.0 == "deny"
}

/// The claim of an agent: the guard sees the call, then the command runs.
fn claim(fx: &Fx, atype: &str, agent: &str, tok: &str) -> Out {
    let cmd = format!("bf roles claim --token {tok}");
    let (d, why) = bash(fx, atype, agent, &cmd);
    assert!(!denied(&(d.clone(), why.clone())), "{why}");
    fx.bf_in(&fx.root, &["roles", "claim", "--token", tok])
}

fn table(fx: &Fx) -> Value {
    serde_json::from_str(&fs::read_to_string(fx.project().guard_path()).unwrap()).unwrap()
}

fn bindings(fx: &Fx) -> Vec<Value> {
    table(fx)["bindings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Whether the agent is held to reading again: it may read, and nothing else.
fn held(fx: &Fx, atype: &str, agent: &str) -> bool {
    let read = hook(
        fx,
        Some(atype),
        agent,
        "Read",
        json!({"file_path": fx.root.join("README.md").to_string_lossy()}),
    );
    let write = hook(
        fx,
        Some(atype),
        agent,
        "Write",
        json!({"file_path": fx.root.join("src/hello.txt").to_string_lossy(), "content": "x"}),
    );
    let shell = bash(fx, atype, agent, "ls");
    !denied(&read) && denied(&write) && denied(&shell)
}

/// A fixture with a running unit, the four agent files installed and tokens kept in the store.
fn running() -> Fx {
    let fx = Fx::new();
    fx.tiny();
    fx.start_test_run();
    install(&fx);
    fx
}

#[test]
fn an_agent_of_the_four_roles_with_no_binding_may_only_read_and_claim() {
    let fx = running();
    for role in FILES {
        let a = format!("a-{role}");
        let read = hook(
            &fx,
            Some(role),
            &a,
            "Grep",
            json!({"pattern": "x", "path": fx.root.to_string_lossy()}),
        );
        assert!(!denied(&read), "{role}: {}", read.1);
        for tool in ["Write", "Edit", "WebSearch", "WebFetch"] {
            let r = hook(&fx, Some(role), &a, tool, json!({"file_path": "x"}));
            assert!(denied(&r), "{role} {tool}");
            assert!(r.1.contains("claim"), "{}", r.1);
        }
        assert!(denied(&bash(&fx, role, &a, "ls")), "{role}");
        assert!(denied(&bash(
            &fx,
            role,
            &a,
            "bf roles claim --token abc; ls"
        )));
        assert!(denied(&bash(
            &fx,
            role,
            &a,
            "echo hi && bf roles claim --token abc"
        )));
        let ok = bash(&fx, role, &a, "bf roles claim --token abc");
        assert!(!denied(&ok), "{role}: {}", ok.1);
    }
    // A payload with no agent id is held to reading too, claim included.
    let mut payload = json!({"tool_name": "Bash", "tool_input": {"command": "bf roles claim --token abc"},
        "cwd": fx.root.to_string_lossy(), "session_id": "sess-1", "agent_type": "implementer"});
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert!(o.stdout.contains("deny"), "{}", o.all());
    payload["tool_name"] = json!("Read");
    payload["tool_input"] = json!({"file_path": fx.root.join("README.md").to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert!(!o.stdout.contains("deny"), "{}", o.all());
}

#[test]
fn a_claim_binds_the_kind_of_the_token_and_prints_the_head_and_the_brief() {
    let fx = running();
    let brief = fx
        .must(&["brief", "U-1", "--role", "builder", "--json"])
        .json();
    let path = brief["path"].as_str().unwrap().to_string();
    let tok = issue(&fx, "U-1:builder");
    let o = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
    assert!(o.stdout.contains(&path), "{}", o.stdout);
    let md = fs::read_to_string(&path).unwrap();
    assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
    // The table carries the binding and the tools of each kind.
    let b = bindings(&fx);
    assert_eq!(b.len(), 1, "{b:?}");
    assert_eq!(b[0]["agent"], "ag-1");
    assert_eq!(b[0]["kind"], "builder");
    assert_eq!(b[0]["role"], "implementer");
    assert_eq!(b[0]["key"], "U-1:builder");
    assert!(b[0]["hash"].as_str().unwrap().len() == 64);
    assert!(!fs::read_to_string(fx.project().guard_path())
        .unwrap()
        .contains(&tok));
    assert!(table(&fx)["kinds"]["builder"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "MultiEdit"));
    // The agent is judged by its kind now: a tool of the kind passes, one the kind lacks is refused.
    assert!(!denied(&bash(&fx, "implementer", "ag-1", "ls")));
    let r = hook(
        &fx,
        Some("implementer"),
        "ag-1",
        "WebSearch",
        json!({"query": "x"}),
    );
    assert!(denied(&r), "{}", r.1);
    assert!(r.1.contains("builder"), "{}", r.1);
    let r = hook(
        &fx,
        Some("implementer"),
        "ag-1",
        "NotebookEdit",
        json!({"notebook_path": "x"}),
    );
    assert!(denied(&r), "{}", r.1);
    // One agent holds one kind, and one token binds one agent.
    let again = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(again.code, 2, "{}", again.all());
    assert!(again.stderr.contains("one kind"), "{}", again.stderr);
    let other = claim(&fx, "implementer", "ag-2", &tok);
    assert_eq!(other.code, 2, "{}", other.all());
    assert!(other.stderr.contains("one token"), "{}", other.stderr);
    assert_eq!(bindings(&fx).len(), 1);
}

#[test]
fn a_claim_is_refused_for_a_missing_pass_a_spent_token_another_role_and_a_changed_file() {
    let fx = running();
    let tok = issue(&fx, "U-1:builder");
    // No pass: the command runs with no guard call before it.
    let o = fx.bf_in(&fx.root, &["roles", "claim", "--token", &tok]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("no pass"), "{}", o.stderr);
    // A token the store does not hold.
    let o = claim(&fx, "implementer", "ag-1", "deadbeef");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("does not hold"), "{}", o.stderr);
    // A token of another role: a reviewer claims the builder's token.
    let o = claim(&fx, "reviewer", "ag-2", &tok);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("role"), "{}", o.stderr);
    // The token names no kind.
    let odd = issue(&fx, "U-1:nothing");
    let o = claim(&fx, "implementer", "ag-3", &odd);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(bindings(&fx).is_empty());
    // A changed installed file above its worker rules.
    let f = fx.root.join(".claude/agents/implementer.md");
    let text = fs::read_to_string(&f).unwrap();
    fs::write(
        &f,
        text.replacen("# Implementer", "# Implementer, but looser", 1),
    )
    .unwrap();
    let o = claim(&fx, "implementer", "ag-4", &tok);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("differs"), "{}", o.stderr);
    // The same file with a different worker-rules section still passes.
    fs::write(
        &f,
        text.replacen(
            "- Keep `bf` out",
            "- A line of the human's own. Keep `bf` out",
            1,
        ),
    )
    .unwrap();
    let o = claim(&fx, "implementer", "ag-5", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx).len(), 1);
}

#[test]
fn a_bound_agent_is_refused_the_commands_that_hand_out_tokens_and_another_kinds_token() {
    let fx = running();
    let tok = issue(&fx, "U-1:builder");
    let other = issue(&fx, "U-1:reviewer");
    let o = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    for cmd in [
        "bf roles token U-1 reviewer",
        "bf roles lift design --quote x",
        "bf review token A-1",
        "bf next",
        "bf -C . next --json",
        "bf $S token U-1 lawyer",
    ] {
        let r = bash(&fx, "implementer", "ag-1", cmd);
        assert!(denied(&r), "{cmd}");
    }
    // The same commands are refused to an agent that holds no binding yet, and to one of another role.
    assert!(denied(&bash(
        &fx,
        "reviewer",
        "ag-9",
        "bf roles token U-1 lawyer"
    )));
    // Its own token passes, another's does not, and a word built at run time does not.
    let ok = bash(
        &fx,
        "implementer",
        "ag-1",
        &format!("bf report U-1 --result built --token {tok}"),
    );
    assert!(!denied(&ok), "{}", ok.1);
    let bad = bash(
        &fx,
        "implementer",
        "ag-1",
        &format!("bf report U-1 --result built --token {other}"),
    );
    assert!(denied(&bad));
    assert!(bad.1.contains("token"), "{}", bad.1);
    for cmd in [
        "bf report U-1 --result built --token $T".to_string(),
        "bf report U-1 $A".to_string(),
        format!("bf report U-1 --token={other}"),
    ] {
        assert!(denied(&bash(&fx, "implementer", "ag-1", &cmd)), "{cmd}");
    }
    // `bf brief` is let through as at the base.
    assert!(!denied(&bash(
        &fx,
        "implementer",
        "ag-1",
        "bf brief U-1 --role builder"
    )));
    // A call with no token passes.
    assert!(!denied(&bash(&fx, "implementer", "ag-1", "bf status")));
}

#[test]
fn a_binding_ends_when_its_token_is_spent_dropped_or_the_run_changes() {
    // Spent by a successful report.
    let fx = running();
    fx.set_policy("tokens = false", "tokens = true");
    let tok = issue(&fx, "U-1:builder");
    let o = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!held(&fx, "implementer", "ag-1"));
    let wc = fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
        .as_str()
        .unwrap()
        .to_string();
    let o = fx.bf_in(
        std::path::Path::new(&wc),
        &[
            "report", "U-1", "--result", "blocked", "--note", "waiting", "--token", &tok,
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "implementer", "ag-1"));

    // Dropped by `sync_tokens`: a reviewer's token while its unit is not in review.
    let fx = running();
    fx.set_policy("tokens = false", "tokens = true");
    let tok = issue(&fx, "U-1:reviewer");
    let o = claim(&fx, "reviewer", "ag-2", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx).len(), 1);
    fx.must(&["next", "--json"]);
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "reviewer", "ag-2"));

    // Ended by the stop of a run, which drops the tokens of the new roles.
    let fx = running();
    let tok = issue(&fx, "design:lawyer");
    let o = claim(&fx, "implementer", "ag-3", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx)[0]["kind"], "lawyer");
    assert!(!held(&fx, "implementer", "ag-3"));
    fx.must(&["run", "stop"]);
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "implementer", "ag-3"));
}

#[test]
fn a_binding_ends_when_a_run_starts() {
    let fx = Fx::new();
    fx.tiny();
    install(&fx);
    let tok = issue(&fx, "design:lawyer");
    let o = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx).len(), 1);
    fx.start_test_run();
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "implementer", "ag-1"));
}

// ---------------------------------------------------------------- the kind of each key shape

/// One unit, one checkpoint with a command check, the review (X-3), a security audit (X-4), a legal audit
/// (X-5) and an agent check with no name (X-6), the unit landed and the checkpoint review passed, so the
/// audits are due. Returns the directive of `bf next` for each audit.
fn audit_project(fx: &Fx) -> Vec<Value> {
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"security\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"security-audit\"\n".to_string()),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"legal\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"legal-audit\"\n".to_string()),
        ("check", "id=\"X-6\"\nkind=\"check\"\ntitle=\"agent check\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\",\"X-4\",\"X-5\",\"X-6\"]\n".to_string()),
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
        "security-audit=on",
        "legal-audit=on",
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
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    fx.must_in(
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
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The directives carry the audits' tokens only while tokens are on.
    fx.set_policy("tokens = false", "tokens = true");
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["action"] == "audit-checkpoint")
        .cloned()
        .collect()
}

fn directive<'a>(ds: &'a [Value], check: &str) -> &'a Value {
    ds.iter()
        .find(|d| d["check"] == check)
        .unwrap_or_else(|| panic!("no audit directive of {check}: {ds:?}"))
}

#[test]
fn a_claim_with_an_audit_round_token_binds_the_kind_the_plan_gives_the_check() {
    let fx = Fx::new();
    let ds = audit_project(&fx);
    install(&fx);
    for (check, kind, role, agent) in [
        ("X-4", "security-auditor", "reviewer", "ag-sec"),
        ("X-5", "legal-auditor", "reviewer", "ag-leg"),
        ("X-6", "verifier", "verifier", "ag-ver"),
    ] {
        let d = directive(&ds, check);
        let tok = d["token"].as_str().unwrap();
        let o = claim(&fx, role, agent, tok);
        assert_eq!(o.code, 0, "{check}: {}", o.all());
        let b = bindings(&fx);
        let mine = b.iter().find(|e| e["agent"] == agent).unwrap();
        assert_eq!(mine["kind"], kind, "{b:?}");
        assert_eq!(mine["key"], format!("K-1:audit:{check}"));
        // The brief of the round does not exist before `bf brief --check`: the claim prints the head,
        // the path and the command, and writes no file.
        let path = d["brief"].as_str().unwrap();
        assert!(!std::path::Path::new(path).exists(), "{path}");
        assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
        assert!(o.stdout.contains(path), "{}", o.stdout);
        assert!(
            o.stdout
                .contains(&format!("bf brief K-1 --role {kind} --check {check}")),
            "{}",
            o.stdout
        );
        // The brief is let through to the agent, and it carries one head.
        let r = bash(
            &fx,
            role,
            agent,
            &format!("bf brief K-1 --role {kind} --check {check}"),
        );
        assert!(!denied(&r), "{}", r.1);
        let w = fx
            .must(&["brief", "K-1", "--role", kind, "--check", check, "--json"])
            .json();
        let md = fs::read_to_string(w["path"].as_str().unwrap()).unwrap();
        assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
        assert!(md.contains(&format!("Kind of work: `{kind}`")), "{md}");
    }
}

#[test]
fn a_claim_with_a_judge_token_binds_its_kind_and_prints_the_head() {
    let fx = running();
    for (key, kind, agent) in [
        ("A-1:judge", "repair-judge", "ag-rep"),
        ("K-1:judge:1", "findings-judge", "ag-fin"),
        ("K-1:judge-release:1", "release-judge", "ag-rel"),
    ] {
        let tok = issue(&fx, key);
        let o = claim(&fx, "judge", agent, &tok);
        assert_eq!(o.code, 0, "{key}: {}", o.all());
        assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
        assert!(
            o.stdout.contains(&format!("Kind of work: `{kind}`")),
            "{}",
            o.stdout
        );
        let b = bindings(&fx);
        let mine = b.iter().find(|e| e["agent"] == agent).unwrap();
        assert_eq!(mine["kind"], kind, "{b:?}");
        assert_eq!(mine["role"], "judge");
        // A judge writes nothing and runs the judge's own commands only.
        let w = hook(
            &fx,
            Some("judge"),
            agent,
            "Write",
            json!({"file_path": "x", "content": "y"}),
        );
        assert!(denied(&w), "{key}");
        let r = bash(&fx, "judge", agent, "bf record put finding --file x");
        assert!(denied(&r), "{key}: {}", r.1);
        assert!(
            !denied(&bash(&fx, "judge", agent, "cat README.md")),
            "{key}"
        );
    }
    // A judge's token claimed by an implementer is refused.
    let tok = issue(&fx, "K-2:judge:1");
    let o = claim(&fx, "implementer", "ag-x", &tok);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_claim_with_a_design_review_or_stage_designer_token_needs_the_brief_the_conductor_writes() {
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["amend", "open", "R-2", "C-1", "--json"]);
    install(&fx);
    let tok_of = |args: &[&str]| -> String {
        let mut a = vec!["review", "token"];
        a.extend_from_slice(args);
        a.push("--json");
        fx.must(&a).json()["token"].as_str().unwrap().to_string()
    };
    // A design review of a gate: the brief does not exist, so the claim is refused and binds nothing.
    let rev = tok_of(&["plan"]);
    let o = claim(&fx, "reviewer", "ag-rev", &rev);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("conductor"), "{}", o.stderr);
    assert!(o.stderr.contains("bf review brief"), "{}", o.stderr);
    assert!(bindings(&fx).is_empty());
    assert!(held(&fx, "reviewer", "ag-rev"));
    // The conductor writes the brief; the claim then binds the kind and the head is in the file.
    let path = fx.must(&["review", "brief", "plan", "--json"]).json()["path"]
        .as_str()
        .unwrap()
        .to_string();
    let o = claim(&fx, "reviewer", "ag-rev", &rev);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx)[0]["kind"], "design-reviewer");
    let md = fs::read_to_string(&path).unwrap();
    assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
    assert!(o.stdout.contains(&path), "{}", o.stdout);
    // A design reviewer reads, runs `bf`, and has no web tools.
    assert!(denied(&hook(
        &fx,
        Some("reviewer"),
        "ag-rev",
        "WebFetch",
        json!({"url": "x"})
    )));
    assert!(denied(&hook(
        &fx,
        Some("reviewer"),
        "ag-rev",
        "Write",
        json!({"file_path": "x", "content": "y"})
    )));
    // A stage designer of an amendment.
    let g = bf::run::issue_token(&fx.project(), "A-1:designer").unwrap();
    fx.must(&[
        "review",
        "split",
        "A-1",
        "--stage",
        "requirements=R-2",
        "--stage",
        "architecture=C-1",
        "--token",
        &g,
    ]);
    let st = tok_of(&[
        "--subject",
        "A-1",
        "--stage",
        "requirements",
        "--role",
        "designer",
    ]);
    let o = claim(&fx, "implementer", "ag-st", &st);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("conductor"), "{}", o.stderr);
    assert!(held(&fx, "implementer", "ag-st"));
    let path = fx
        .must(&[
            "review",
            "brief",
            "requirements",
            "--subject",
            "A-1",
            "--role",
            "designer",
            "--json",
        ])
        .json()["path"]
        .as_str()
        .unwrap()
        .to_string();
    let o = claim(&fx, "implementer", "ag-st", &st);
    assert_eq!(o.code, 0, "{}", o.all());
    let b = bindings(&fx);
    let mine = b.iter().find(|e| e["agent"] == "ag-st").unwrap();
    assert_eq!(mine["kind"], "designer");
    assert_eq!(mine["key"], "A-1:designer:requirements");
    let md = fs::read_to_string(&path).unwrap();
    assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
}

#[test]
fn a_claim_for_a_builder_before_its_brief_and_for_the_knowledge_writer_prints_the_command() {
    let fx = running();
    let tok = issue(&fx, "U-2:builder");
    let o = claim(&fx, "implementer", "ag-1", &tok);
    assert_eq!(o.code, 0, "{}", o.all());
    let path = fx.project().briefs_dir().join("U-2-builder.md");
    assert!(!path.exists());
    assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
    assert!(o.stdout.contains(path.to_str().unwrap()), "{}", o.stdout);
    assert!(
        o.stdout.contains("bf brief U-2 --role builder"),
        "{}",
        o.stdout
    );
    // `bf brief` writes the brief with one head.
    let w = fx
        .must(&["brief", "U-2", "--role", "builder", "--json"])
        .json();
    let md = fs::read_to_string(w["path"].as_str().unwrap()).unwrap();
    assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
    // The knowledge writer's brief is a brief of the design stage.
    let kw = issue(&fx, "KN-1:knowledge-writer");
    let o = claim(&fx, "implementer", "ag-2", &kw);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("bf brief design --role knowledge-writer"),
        "{}",
        o.stdout
    );
    assert!(!fx
        .project()
        .briefs_dir()
        .join("design-knowledge-writer.md")
        .exists());
}

// ---------------------------------------------------------------- the protection of the installed harness

fn write_stand_in_script(fx: &Fx) -> PathBuf {
    let d = fx.root.join(".claude/skills/design-consistency/scripts");
    fs::create_dir_all(&d).unwrap();
    let f = d.join("consistency.py");
    fs::write(&f, "import sys\nprint('ok')\n").unwrap();
    fs::create_dir_all(fx.root.join(".claude/skills/design-consistency")).unwrap();
    fs::write(
        fx.root.join(".claude/skills/design-consistency/SKILL.md"),
        "# skill\n",
    )
    .unwrap();
    f
}

#[test]
fn a_designer_and_a_design_reviewer_run_the_skills_script_and_every_agent_is_refused_to_write_the_harness(
) {
    let fx = Fx::new();
    fx.tiny();
    let script = write_stand_in_script(&fx);
    install(&fx);
    let run = format!(
        "bf record list --json | python3 {} --repo {}",
        script.display(),
        fx.root.display()
    );
    let g = bf::run::issue_token(&fx.project(), "design:designer").unwrap();
    let o = claim(&fx, "implementer", "ag-d", &g);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["review", "brief", "plan"]);
    let rv = bf::run::issue_token(&fx.project(), "design:design-reviewer:plan").unwrap();
    let o = claim(&fx, "reviewer", "ag-r", &rv);
    assert_eq!(o.code, 0, "{}", o.all());
    for (t, a) in [("implementer", "ag-d"), ("reviewer", "ag-r")] {
        let r = bash(&fx, t, a, &run);
        assert!(!denied(&r), "{t}: {}", r.1);
    }
    let agent_file = fx.root.join(".claude/agents/implementer.md");
    let skill_file = fx.root.join(".claude/skills/design-consistency/SKILL.md");
    let attacks = vec![
        format!("rm {}", script.display()),
        format!("mv {} {}.bak", script.display(), script.display()),
        format!("chmod 777 {}", script.display()),
        format!("echo x > {}", script.display()),
        format!("rm {}", agent_file.display()),
        format!("mv {} /tmp/implementer.md", agent_file.display()),
        format!("chmod 000 {}", agent_file.display()),
        format!("echo x >> {}", agent_file.display()),
        format!("cp {} {}", skill_file.display(), agent_file.display()),
        format!("mkdir {}/.claude/skills/new", fx.root.display()),
        format!("touch {}/.claude/agents/new.md", fx.root.display()),
        format!("rm -r {}/.claude", fx.root.display()),
        format!("sh {}", skill_file.display()),
        format!("{}", agent_file.display()),
        format!("python3 {}", agent_file.display()),
        format!(
            "python3 {}/.claude/skills/design-consistency/scripts/../SKILL.md",
            fx.root.display()
        ),
        format!(
            "bash {}/.claude/skills/design-consistency/scripts/../../x",
            fx.root.display()
        ),
    ];
    for (t, a) in [("implementer", "ag-d"), ("reviewer", "ag-r")] {
        for cmd in &attacks {
            let r = bash(&fx, t, a, cmd);
            assert!(denied(&r), "{t}: {cmd}");
        }
    }
    // The write tools, for an agent of every kind and for one with no agent type.
    for path in [
        &script,
        &agent_file,
        &skill_file,
        &fx.root.join(".claude/skills/new/SKILL.md"),
    ] {
        for tool in ["Write", "Edit"] {
            let input = json!({"file_path": path.to_string_lossy(), "content": "x", "old_string": "a", "new_string": "b"});
            assert!(
                denied(&hook(&fx, Some("implementer"), "ag-d", tool, input.clone())),
                "{tool} {}",
                path.display()
            );
            assert!(
                denied(&hook(&fx, None, "", tool, input)),
                "{tool} {}",
                path.display()
            );
        }
    }
    assert!(agent_file.exists() && script.exists());
}

#[test]
fn the_installed_harness_is_protected_in_a_project_with_the_old_harness_too() {
    let fx = Fx::new();
    fx.tiny();
    let script = write_stand_in_script(&fx);
    fx.project().write_guard().unwrap();
    assert_eq!(table(&fx)["new_harness"], false);
    assert!(table(&fx)["protected_write"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == ".claude/agents/"));
    let agent = fx.root.join(".claude/agents/implementer.md");
    for t in [None, Some("builder"), Some("reviewer")] {
        let r = hook(
            &fx,
            t,
            "ag-1",
            "Write",
            json!({"file_path": agent.to_string_lossy(), "content": "x"}),
        );
        assert!(denied(&r), "{t:?}");
        let r = hook(
            &fx,
            t,
            "ag-1",
            "Edit",
            json!({"file_path": script.to_string_lossy(), "old_string": "a", "new_string": "b"}),
        );
        assert!(denied(&r), "{t:?}");
        let r = bash(
            &fx,
            t.unwrap_or("builder"),
            "ag-1",
            &format!("python3 {}", script.display()),
        );
        assert!(!denied(&r), "{t:?}: {}", r.1);
    }
    // With the old harness an agent type is judged as at the base: a reviewer has every tool.
    assert!(!denied(&hook(
        &fx,
        Some("reviewer"),
        "ag-1",
        "WebSearch",
        json!({"query": "x"})
    )));
    assert!(!denied(&bash(&fx, "reviewer", "ag-1", "ls")));
}

#[test]
fn the_installed_hooks_and_slash_commands_are_refused_to_every_write_and_the_hook_to_every_run() {
    let fx = Fx::new();
    fx.tiny();
    let hook_file = fx.root.join(".claude/hooks/map-stale.sh");
    let command_file = fx.root.join(".claude/commands/factory/human-absent.md");
    fs::create_dir_all(hook_file.parent().unwrap()).unwrap();
    fs::create_dir_all(command_file.parent().unwrap()).unwrap();
    fs::write(&hook_file, "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(&command_file, "# stand-in\n").unwrap();
    install(&fx);
    let listed: Vec<Value> = table(&fx)["protected_write"].as_array().cloned().unwrap();
    for p in [".claude/hooks/", ".claude/commands/"] {
        assert!(listed.iter().any(|x| x == p), "{p}");
    }
    let g = issue(&fx, "design:designer");
    let o = claim(&fx, "implementer", "ag-d", &g);
    assert_eq!(o.code, 0, "{}", o.all());
    // A bound designer in the main checkout: Write, Edit, rm and mv of both files.
    for path in [&hook_file, &command_file] {
        let w = hook(
            &fx,
            Some("implementer"),
            "ag-d",
            "Write",
            json!({"file_path": path.to_string_lossy(), "content": "x"}),
        );
        assert!(denied(&w), "Write {}", path.display());
        let e = hook(
            &fx,
            Some("implementer"),
            "ag-d",
            "Edit",
            json!({"file_path": path.to_string_lossy(), "old_string": "a", "new_string": "b"}),
        );
        assert!(denied(&e), "Edit {}", path.display());
        for cmd in [
            format!("rm {}", path.display()),
            format!("mv {} {}.bak", path.display(), path.display()),
        ] {
            let r = bash(&fx, "implementer", "ag-d", &cmd);
            assert!(denied(&r), "{cmd}");
        }
    }
    // Running the hook: a bound agent, an unbound one, an agent of today's type names and the conductor.
    let run = format!("sh {}", hook_file.display());
    for (t, a) in [
        (Some("implementer"), "ag-d"),
        (Some("implementer"), "ag-free"),
        (Some("builder"), "ag-b"),
        (Some("designer"), "ag-o"),
        (None, ""),
    ] {
        let r = hook(&fx, t, a, "Bash", json!({"command": run}));
        assert!(denied(&r), "{t:?}: {run}");
    }
    assert!(hook_file.exists() && command_file.exists());
}

#[test]
fn an_agent_started_under_one_of_todays_type_names_gets_no_tool_its_kind_lacks() {
    let fx = running();
    // A builder file that lists more than the kind has: the kind's row decides.
    let r = hook(
        &fx,
        Some("builder"),
        "ag-1",
        "WebSearch",
        json!({"query": "x"}),
    );
    assert!(denied(&r), "{}", r.1);
    let r = hook(
        &fx,
        Some("security-auditor"),
        "ag-1",
        "Write",
        json!({"file_path": "x", "content": "y"}),
    );
    assert!(denied(&r), "{}", r.1);
    assert!(!denied(&hook(
        &fx,
        Some("lawyer"),
        "ag-1",
        "WebFetch",
        json!({"url": "x"})
    )));
    assert!(!denied(&bash(&fx, "builder", "ag-1", "ls")));
}

// ---------------------------------------------------------------- the explore type and the human's form

#[test]
fn an_explore_agent_reads_and_searches_and_nothing_else_in_every_project() {
    for new in [false, true] {
        let fx = Fx::new();
        fx.tiny();
        if new {
            install(&fx);
        }
        for ty in ["Explore", "explore"] {
            for tool in ["Read", "Glob", "Grep"] {
                let r = hook(
                    &fx,
                    Some(ty),
                    "ag-e",
                    tool,
                    json!({"file_path": fx.root.join("README.md").to_string_lossy(), "pattern": "x"}),
                );
                assert!(!denied(&r), "{ty} {tool}: {}", r.1);
            }
            for tool in [
                "Bash",
                "Write",
                "Edit",
                "WebFetch",
                "WebSearch",
                "mcp__computer-use__screenshot",
                "NotebookEdit",
            ] {
                let r = hook(
                    &fx,
                    Some(ty),
                    "ag-e",
                    tool,
                    json!({"command": "ls", "file_path": "x", "url": "u"}),
                );
                assert!(denied(&r), "{ty} {tool}");
                assert!(r.1.contains("explore"), "{}", r.1);
            }
        }
        // Another agent type is not held.
        assert!(!denied(&bash(&fx, "general-purpose", "ag-g", "ls")));
    }
}

#[test]
fn the_humans_correction_form_of_a_rule_is_refused_to_an_agent_and_allowed_to_the_conductor() {
    let fx = running();
    let human = [
        "bf rules propose --human --file x --quote y",
        "bf rules propose --file x --human --quote y",
        "bf -C . rules propose --human=1 --file x",
        "cargo run -- rules propose --human --file x",
        "cargo run -q -- rules propose --file x --quote y --human",
        "eval 'bf rules propose --human --file x'",
        "sh -c 'bf rules propose --human --file x'",
        "bf $S propose --file x",
        "bf rules $P --file x",
        "export CARGO_ALIAS_P='run -- rules propose --human'; cargo p --file x",
        "cargo --config 'alias.p=\"run -- rules propose --human\"' p --file x",
        "A=--human; bf rules propose $A --file x",
    ];
    for ty in [
        "builder",
        "implementer",
        "repair-judge",
        "general-purpose",
        "lawyer",
    ] {
        for cmd in human {
            let r = bash(&fx, ty, "ag-1", cmd);
            assert!(denied(&r), "{ty}: {cmd}");
        }
    }
    // The conductor has no agent type: the guard lets the call through.
    for cmd in human.iter().take(4) {
        let r = hook(&fx, None, "", "Bash", json!({"command": cmd}));
        assert!(!denied(&r), "{cmd}: {}", r.1);
    }
    // The agent's own form of proposing is not the human's form.
    let r = bash(
        &fx,
        "general-purpose",
        "ag-1",
        "bf rules propose --file x --token abc",
    );
    assert!(!denied(&r), "{}", r.1);
}

// ---------------------------------------------------------------- the claim with the role tokens lifted

/// The claim with no token (D-198): the guard sees the call, then the command runs.
fn claim_lifted(fx: &Fx, atype: &str, agent: &str, words: &str) -> Out {
    let cmd = format!("bf roles claim {words}");
    let (d, why) = bash(fx, atype, agent, &cmd);
    assert!(!denied(&(d.clone(), why.clone())), "{why}");
    let mut argv = vec!["roles", "claim"];
    argv.extend(words.split_whitespace());
    fx.bf_in(&fx.root, &argv)
}

#[test]
fn with_the_role_tokens_lifted_a_claim_names_its_kind_and_ends_with_its_work() {
    // A fixture keeps no role tokens: the human lifted them.
    let fx = running();
    assert_eq!(table(&fx)["tokens"], false);
    let brief = fx
        .must(&["brief", "U-1", "--role", "builder", "--json"])
        .json();
    let path = brief["path"].as_str().unwrap().to_string();
    // The unbound agent may claim by kind, as one command on its own line, and nothing else.
    assert!(denied(&bash(
        &fx,
        "implementer",
        "ag-1",
        "bf roles claim U-1 --kind builder; ls"
    )));
    let o = claim_lifted(&fx, "implementer", "ag-1", "U-1 --kind builder");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
    assert!(o.stdout.contains(&path), "{}", o.stdout);
    let md = fs::read_to_string(&path).unwrap();
    assert_eq!(md.matches("bf:brief-head:begin").count(), 1, "{md}");
    let b = bindings(&fx);
    assert_eq!(b.len(), 1, "{b:?}");
    assert_eq!(b[0]["kind"], "builder");
    assert_eq!(b[0]["role"], "implementer");
    assert_eq!(b[0]["subject"], "U-1");
    assert_eq!(b[0]["lifted"], true);
    assert!(!held(&fx, "implementer", "ag-1"));
    // The agent is judged by its kind now, and holds one kind.
    let r = hook(
        &fx,
        Some("implementer"),
        "ag-1",
        "WebFetch",
        json!({"url": "https://example.com"}),
    );
    assert!(denied(&r), "{}", r.1);
    let again = claim_lifted(&fx, "implementer", "ag-1", "U-1 --kind builder");
    assert_eq!(again.code, 2, "{}", again.all());
    assert!(again.stderr.contains("already holds"), "{}", again.stderr);
    // The agent's report closes its work: it is held again.
    let wc = fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
        .as_str()
        .unwrap()
        .to_string();
    let o = fx.bf_in(
        std::path::Path::new(&wc),
        &["report", "U-1", "--result", "blocked", "--note", "waiting"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "implementer", "ag-1"));

    // Ended by the stop of a run, and by the start of one.
    let fx = running();
    let o = claim_lifted(&fx, "implementer", "ag-3", "design --kind lawyer");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx)[0]["kind"], "lawyer");
    assert!(!held(&fx, "implementer", "ag-3"));
    fx.must(&["run", "stop"]);
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "implementer", "ag-3"));
    fx.start_test_run();
    let o = claim_lifted(&fx, "reviewer", "ag-4", "U-1 --kind reviewer");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bindings(&fx).len(), 1);
    fx.must(&["run", "stop"]);
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    assert!(held(&fx, "reviewer", "ag-4"));
}

#[test]
fn a_claim_with_no_token_binds_the_kinds_of_each_role_and_refuses_what_it_cannot_bind() {
    let fx = running();
    // A design reviewer names its review kind, and its brief is the conductor's to write first.
    let o = claim_lifted(
        &fx,
        "reviewer",
        "ag-r",
        "A-1 --kind design-reviewer --check amendment",
    );
    assert_eq!(
        o.code,
        2,
        "the conductor writes this brief first: {}",
        o.all()
    );
    assert!(bindings(&fx).is_empty());
    // A judge's kinds.
    for (words, kind, agent) in [
        ("A-1 --kind repair-judge", "repair-judge", "ag-rep"),
        ("K-1 --kind findings-judge", "findings-judge", "ag-fin"),
        ("K-1 --kind release-judge", "release-judge", "ag-rel"),
    ] {
        let o = claim_lifted(&fx, "judge", agent, words);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        assert!(o.stdout.contains("bf:brief-head:begin"), "{}", o.stdout);
        let b = bindings(&fx);
        let mine = b.iter().find(|e| e["agent"] == agent).unwrap();
        assert_eq!(mine["kind"], kind, "{b:?}");
        assert_eq!(mine["role"], "judge");
    }
    // A kind of another role, an unknown kind, no subject and both forms at once.
    let o = claim_lifted(&fx, "reviewer", "ag-x", "U-1 --kind builder");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("role"), "{}", o.stderr);
    let o = claim_lifted(&fx, "implementer", "ag-y", "U-1 --kind wizard");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("wizard"), "{}", o.stderr);
    let o = fx.bf_in(&fx.root, &["roles", "claim", "--kind", "builder"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = fx.bf_in(
        &fx.root,
        &[
            "roles", "claim", "U-1", "--kind", "builder", "--token", "abc",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("both") || o.stderr.contains("at once"),
        "{}",
        o.stderr
    );
    // No pass: the command runs with no guard call before it.
    let o = fx.bf_in(&fx.root, &["roles", "claim", "U-1", "--kind", "builder"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("no pass"), "{}", o.stderr);

    // With the role tokens kept, the form with no token is held by the guard and refused by the engine.
    let fx = running();
    fx.set_policy("tokens = false", "tokens = true");
    fx.project().write_guard().unwrap();
    assert_eq!(table(&fx)["tokens"], true);
    let (d, _) = bash(
        &fx,
        "implementer",
        "ag-1",
        "bf roles claim U-1 --kind builder",
    );
    assert_eq!(d, "deny");
    let o = fx.bf_in(&fx.root, &["roles", "claim", "U-1", "--kind", "builder"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("kept"), "{}", o.stderr);
    assert!(bindings(&fx).is_empty());
}

/// What closes the work of a binding made with no token: the event the engine writes, and the field that
/// names the subject (D-198, F-763).
fn close_work(fx: &Fx, kind: &str, field: &str, subject: &str) {
    bf::events::append(&fx.project(), kind, json!({ field: subject })).unwrap();
    fx.project().write_guard().unwrap();
}

#[test]
fn a_claim_with_no_token_ends_at_the_verdict_or_report_that_closes_its_work() {
    let fx = running();
    // (role, agent, words, closing event, the field naming its subject, the subject)
    let cases = [
        (
            "judge",
            "ag-rep",
            "A-1 --kind repair-judge",
            "amend.judge",
            "amend",
            "A-1",
        ),
        (
            "judge",
            "ag-fin",
            "K-1 --kind findings-judge",
            "finding.judge",
            "subject",
            "K-1",
        ),
        (
            "judge",
            "ag-rel",
            "K-3 --kind release-judge",
            "release.judge",
            "subject",
            "K-3",
        ),
        (
            "reviewer",
            "ag-rev",
            "K-2 --kind reviewer",
            "checkpoint.review.done",
            "checkpoint",
            "K-2",
        ),
        (
            "implementer",
            "ag-fb",
            "K-4 --kind builder",
            "checkpoint.fix.built",
            "checkpoint",
            "K-4",
        ),
        (
            "reviewer",
            "ag-fr",
            "K-5 --kind reviewer",
            "checkpoint.fix.reviewed",
            "checkpoint",
            "K-5",
        ),
        (
            "implementer",
            "ag-sb",
            "K-6 --kind builder",
            "checkpoint.sync.built",
            "checkpoint",
            "K-6",
        ),
        (
            "reviewer",
            "ag-sr",
            "K-7 --kind reviewer",
            "checkpoint.sync.reviewed",
            "checkpoint",
            "K-7",
        ),
    ];
    for (role, agent, words, _, _, _) in cases {
        let o = claim_lifted(&fx, role, agent, words);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        assert!(!held(&fx, role, agent), "{words}");
    }
    assert_eq!(bindings(&fx).len(), cases.len());
    for (i, (role, agent, words, event, field, subject)) in cases.iter().enumerate() {
        // The same event of another subject closes nothing.
        close_work(&fx, event, field, "K-99");
        assert!(!held(&fx, role, agent), "{words} ended by another subject");
        // Its own event closes this binding and no other.
        close_work(&fx, event, field, subject);
        assert!(held(&fx, role, agent), "{words} not ended by {event}");
        assert_eq!(bindings(&fx).len(), cases.len() - i - 1, "{words}");
    }
}

#[test]
fn a_claim_with_no_token_for_an_audit_round_ends_only_with_the_report_of_its_own_check() {
    let fx = Fx::new();
    audit_project(&fx);
    // The human lifts the role tokens.
    fx.set_policy("tokens = true", "tokens = false");
    install(&fx);
    assert_eq!(table(&fx)["tokens"], false);
    for (agent, words) in [
        ("ag-sec", "K-1 --kind security-auditor --check X-4"),
        ("ag-leg", "K-1 --kind legal-auditor --check X-5"),
    ] {
        let o = claim_lifted(&fx, "reviewer", agent, words);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
    }
    assert_eq!(bindings(&fx).len(), 2);
    let done = |source: &str| {
        bf::events::append(
            &fx.project(),
            "checkpoint.review.done",
            json!({"checkpoint": "K-1", "source": source}),
        )
        .unwrap();
        fx.project().write_guard().unwrap();
    };
    done("X-5");
    assert!(held(&fx, "reviewer", "ag-leg"));
    assert!(!held(&fx, "reviewer", "ag-sec"));
    done("X-4");
    assert!(held(&fx, "reviewer", "ag-sec"));
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
}

#[test]
fn two_agents_that_run_one_claim_with_no_token_are_neither_bound_to_the_other() {
    let fx = running();
    let words = "U-1 --kind builder";
    let cmd = format!("bf roles claim {words}");
    // Both hooks write their pass before either claim runs.
    assert!(!denied(&bash(&fx, "implementer", "ag-a", &cmd)));
    assert!(!denied(&bash(&fx, "implementer", "ag-b", &cmd)));
    let argv = ["roles", "claim", "U-1", "--kind", "builder"];
    // The first claim takes a pass that names no agent and is refused, binding nothing.
    let o = fx.bf_in(&fx.root, &argv);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("same claim"), "{}", o.stderr);
    assert!(bindings(&fx).is_empty(), "{:?}", bindings(&fx));
    // The second finds no pass.
    let o = fx.bf_in(&fx.root, &argv);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("no pass"), "{}", o.stderr);
    assert!(held(&fx, "implementer", "ag-a"));
    assert!(held(&fx, "implementer", "ag-b"));
    // Each one then claims on its own, and binds itself.
    for agent in ["ag-a", "ag-b"] {
        let o = claim_lifted(&fx, "implementer", agent, words);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let b = bindings(&fx);
    assert_eq!(b.len(), 2, "{b:?}");
    assert!(b.iter().any(|e| e["agent"] == "ag-a"));
    assert!(b.iter().any(|e| e["agent"] == "ag-b"));
}
