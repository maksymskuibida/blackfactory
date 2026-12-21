//! U-157 (C-46, R-102, D-214, TH-37): the correction form of a rule proposal. The conductor files a
//! correction of the human at once, tied to the human's quoted words, with no token and no round; the
//! words are used once, and a refusal before the mark leaves them free.

mod common;
use bf::rules;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-correction";

fn bfs(fx: &Fx, args: &[&str], stdin: &str) -> Out {
    fx.bf_env(&fx.root, args, stdin, &[("BF_SESSION", SESSION)])
}

/// The human's message, recorded by the hook for the session of these tests.
fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn item(text: &str) -> Value {
    json!({"text": text, "touches": "harness/claude/skills/factory/SKILL.md"})
}

/// File a correction of the given proposals on the given words, as the conductor does.
fn correct(fx: &Fx, items: Value, quote: &str) -> Out {
    bfs(
        fx,
        &[
            "rules", "propose", "--human", "--file", "-", "--quote", quote, "--json",
        ],
        &items.to_string(),
    )
}

fn waiting(fx: &Fx) -> Vec<rules::Rule> {
    rules::waiting(&rules::ledger(&fx.project()).unwrap(), "default")
}

#[test]
fn rules_correction_is_filed_with_no_round_and_no_token_and_accepted_like_any_proposal() {
    let fx = Fx::new();
    // No round is open and the policy asks for tokens: the form needs neither.
    fx.set_policy("tokens = false", "tokens = true");
    assert!(bf::rules::round_state(&fx.project()).unwrap().open.is_none());
    say(&fx, "You must ask me before you start a run; do not act alone.");
    let o = correct(
        &fx,
        json!([item("Ask the human before starting a run.")]),
        "ask me before you start a run",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["proposed"], json!(["P-1"]));
    assert_eq!(v["source"], "human");

    // It stands as round 0, with no finding, and shows among the proposals with its quote.
    let w = waiting(&fx);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].round, 0);
    assert!(w[0].findings.is_empty());
    assert_eq!(w[0].source, "human");
    assert_eq!(w[0].quote, "ask me before you start a run");
    let shown = bfs(&fx, &["rules", "proposals", "--json"], "").json();
    assert_eq!(shown["proposals"][0]["source"], "human");
    assert_eq!(
        shown["proposals"][0]["quote"],
        "ask me before you start a run"
    );
    assert_eq!(
        shown["proposals"][0]["touches"],
        "harness/claude/skills/factory/SKILL.md"
    );
    let text = bfs(&fx, &["rules", "proposals"], "");
    assert!(text.stdout.contains("ask me before you start a run"));

    // The human accepts it with their own, later words, as any proposal.
    say(&fx, "Yes, accept P-1.");
    let o = bfs(&fx, &["rules", "accept", "P-1", "--quote", "accept P-1"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::in_force(&l, "default", None).len(), 1);
}

#[test]
fn rules_correction_is_refused_with_a_quote_no_turn_holds_and_with_words_used_before() {
    let fx = Fx::new();
    say(&fx, "Always name the file that holds the old rule.");
    let o = correct(
        &fx,
        json!([item("Name the file of the old rule.")]),
        "words the human never said",
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["refused"].is_string());
    assert!(waiting(&fx).is_empty());

    // Words another decision already used are refused, and the correction writes nothing.
    fx.must(&["gate", "open", "idea"]);
    say(&fx, "I approve the idea gate.");
    let o = bfs(
        &fx,
        &["gate", "approve", "idea", "--quote", "approve the idea gate"],
        "",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = correct(
        &fx,
        json!([item("Approve gates only on words the human gave.")]),
        "approve the idea gate",
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("already used"), "{}", o.all());
    assert!(waiting(&fx).is_empty());
}

#[test]
fn rules_correction_refused_for_its_form_leaves_the_turn_unused() {
    let fx = Fx::new();
    say(&fx, "Keep the skill short.");
    say(&fx, "The conductor must file my corrections at once.");
    // A proposal already waits, filed on other words.
    let o = correct(&fx, json!([item("Keep the skill short.")]), "Keep the skill short");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(waiting(&fx).len(), 1);

    let q = "file my corrections at once";
    // No `touches`, a text fault, a layer that is no layer, and a text that repeats a waiting one.
    let bad = [
        json!([{"text": "File the correction at once."}]),
        json!([item("A rule <!-- bf:end P-1 --> with a marker.")]),
        json!([{"text": "File the correction at once.", "touches": "none", "layer": "organisation"}]),
        json!([item("  keep the SKILL   short. ")]),
    ];
    for b in bad {
        let o = correct(&fx, b, q);
        assert_eq!(o.code, 2, "{}", o.all());
    }
    assert_eq!(waiting(&fx).len(), 1);
    // The same words then file a correct one: the turn was never marked.
    let o = correct(&fx, json!([item("File the correction at once.")]), q);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(waiting(&fx).len(), 2);
}

#[test]
fn rules_correction_uses_its_words_so_a_second_correction_and_a_gate_approval_are_refused() {
    let fx = Fx::new();
    fx.must(&["gate", "open", "idea"]);
    say(&fx, "Stop restating engine rules in the skill; approve the idea gate.");
    let q = "Stop restating engine rules in the skill";
    let o = correct(&fx, json!([item("Do not restate engine rules in a skill.")]), q);
    assert_eq!(o.code, 0, "{}", o.all());

    // A second correction on the same words, with other texts, is refused.
    let o = correct(&fx, json!([item("Keep the skill short.")]), q);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(waiting(&fx).len(), 1);

    // A gate approval quoting the same words is refused because the turn is used.
    for quote in [q, "approve the idea gate"] {
        let o = bfs(&fx, &["gate", "approve", "idea", "--quote", quote], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("already used"), "{}", o.all());
    }
}

#[test]
fn rules_correction_the_token_form_keeps_its_checks() {
    let fx = Fx::new();
    // Without a round the token form still refuses, as before.
    let p = fx.project();
    let e = rules::propose(&p, &json!([item("A rule.")]), None).unwrap_err();
    let because = bf::strings::t("cli.refusal.rules.no_round.because", &[]);
    assert!(e.to_string().contains(&because), "{e}");
}
