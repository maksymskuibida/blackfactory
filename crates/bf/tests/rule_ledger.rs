//! U-30 (C-15, R-25, R-26, R-27, D-67, S-19, TH-2): the learning loop's rule ledger. The limits on a
//! proposal, the round, and the deciding of rules on the human's own words.

mod common;
use bf::events::{self, Event, Scope};
use bf::rules;
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-rules";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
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

/// Put proposals into the ledger of the default space, as an earlier round left them.
fn seed(fx: &Fx, texts: &[&str]) {
    let p = fx.project();
    for (i, t) in texts.iter().enumerate() {
        let id = format!("P-{}", i + 1);
        events::append_to(
            &p,
            &Scope::Workspace,
            Event::new(
                "rule.proposed",
                json!({"space": "default", "intent": "main", "round": 1, "id": id, "rule": id,
                    "text": t, "hash": bf::util::sha256_hex(t.as_bytes()), "layer": "project",
                    "findings": ["F-1"], "touches": "none"}),
            ),
        )
        .unwrap();
    }
}

/// One proposal of a space, put into the ledger by an earlier round.
fn seed_in(fx: &Fx, space: &str, id: &str, text: &str) {
    events::append_to(
        &fx.project(),
        &Scope::Workspace,
        Event::new(
            "rule.proposed",
            json!({"space": space, "intent": "main", "round": 1, "id": id, "rule": id,
                "text": text, "hash": bf::util::sha256_hex(text.as_bytes()), "layer": "project",
                "findings": ["F-1"], "touches": "none"}),
        ),
    )
    .unwrap();
}

/// A review of checkpoint K-1 that filed one finding, as the log holds it.
fn review_finding(fx: &Fx, round: u64, title: &str) {
    events::append(
        &fx.project(),
        "checkpoint.review.done",
        json!({"checkpoint": "K-1", "round": round, "result": "findings",
            "findings": [{"title": title, "severity": "high", "where": "src/a.rs:1", "action": "Fix it."}]}),
    )
    .unwrap();
}

/// A finding record of a design review: no unit.
fn design_finding(fx: &Fx, id: &str) {
    let p = fx.project();
    fs::write(
        p.records_dir().join(format!("{id}.toml")),
        format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"A design remark\"\nseverity=\"low\"\n"),
    )
    .unwrap();
}

fn open_round(fx: &Fx) -> bf::store::Project {
    let p = fx.project();
    events::append(
        &p,
        "rule.round",
        json!({"round": 1, "findings": ["F-1", "F-2"]}),
    )
    .unwrap();
    p
}

fn item(text: &str) -> serde_json::Value {
    json!({"text": text, "findings": ["F-1"], "touches": "none"})
}

fn proposer_token(p: &bf::store::Project) -> String {
    bf::run::issue_token(p, "design:rule-proposer").unwrap()
}

#[test]
fn rule_ledger_the_form_of_a_text() {
    assert_eq!(rules::text_fault("Keep each function short."), None);
    assert_eq!(rules::text_fault("  "), Some("empty"));
    assert_eq!(rules::text_fault(&"a".repeat(601)), Some("too_long"));
    assert_eq!(rules::text_fault(&"a".repeat(600)), None);
    assert_eq!(rules::text_fault("zero\u{200B}width"), Some("control"));
    assert_eq!(
        rules::text_fault("direction\u{202E}change"),
        Some("control")
    );
    assert_eq!(rules::text_fault("tab\there"), Some("control"));
    assert_eq!(rules::text_fault("a <!-- hidden --> rule"), Some("marker"));
    assert_eq!(rules::text_fault("<!-- bf:end P-1 -->"), Some("marker"));
    assert_eq!(rules::text_fault("use <b>bold</b>"), Some("tag"));
    assert_eq!(rules::text_fault("one\n\ntwo"), Some("paragraph"));
    assert_eq!(rules::text_fault("# Heading"), Some("heading"));
    assert_eq!(rules::text_fault("a < b and c > d"), None);
}

#[test]
fn rule_ledger_a_proposal_is_taken_with_its_hash_and_numbered_in_its_space() {
    let fx = Fx::new();
    let p = open_round(&fx);
    let tok = proposer_token(&p);
    let v = rules::propose(
        &p,
        &json!([item("Name each test after what it proves.")]),
        Some(&tok),
    )
    .unwrap();
    assert_eq!(v["proposed"], json!(["P-1"]));
    let l = rules::ledger(&p).unwrap();
    let r = &rules::waiting(&l, "default")[0];
    assert_eq!(r.hash, bf::util::sha256_hex(r.text.as_bytes()));
    assert_eq!(r.findings, vec!["F-1".to_string()]);
}

#[test]
fn rule_ledger_a_sixth_proposal_of_a_round_is_refused_whole() {
    let fx = Fx::new();
    let p = open_round(&fx);
    let tok = proposer_token(&p);
    let six: Vec<_> = (1..=6)
        .map(|i| item(&format!("Rule number {i} is plain.")))
        .collect();
    assert!(rules::propose(&p, &json!(six), Some(&tok)).is_err());
    assert!(rules::waiting(&rules::ledger(&p).unwrap(), "default").is_empty());
    let five: Vec<_> = (1..=5)
        .map(|i| item(&format!("Rule number {i} is plain.")))
        .collect();
    rules::propose(&p, &json!(five), Some(&tok)).unwrap();
    // The round holds five: one more, in another file, is the sixth.
    let e = rules::propose(&p, &json!([item("One more rule.")]), Some(&tok)).unwrap_err();
    assert!(!format!("{e:?}").is_empty());
    assert_eq!(
        rules::waiting(&rules::ledger(&p).unwrap(), "default").len(),
        5
    );
}

#[test]
fn rule_ledger_one_bad_proposal_refuses_the_whole_file() {
    let fx = Fx::new();
    let p = open_round(&fx);
    let tok = proposer_token(&p);
    let bad = [
        item("Fine rule."),
        item("A rule with\u{200B}a zero-width character."),
    ];
    assert!(rules::propose(&p, &json!(bad), Some(&tok)).is_err());
    let comment = [item("A rule <!-- bf:rule P-9 --> with a comment.")];
    assert!(rules::propose(&p, &json!(comment), Some(&tok)).is_err());
    let no_finding = [json!({"text": "No finding named.", "touches": "none"})];
    assert!(rules::propose(&p, &json!(no_finding), Some(&tok)).is_err());
    let other = [json!({"text": "Other finding.", "findings": ["F-9"], "touches": "none"})];
    assert!(rules::propose(&p, &json!(other), Some(&tok)).is_err());
    let no_touch = [json!({"text": "Touches nothing said.", "findings": ["F-1"]})];
    assert!(rules::propose(&p, &json!(no_touch), Some(&tok)).is_err());
    let org = [
        json!({"text": "Organisation rule.", "findings": ["F-1"], "touches": "none", "layer": "organisation"}),
    ];
    assert!(rules::propose(&p, &json!(org), Some(&tok)).is_err());
    assert!(rules::waiting(&rules::ledger(&p).unwrap(), "default").is_empty());
}

#[test]
fn rule_ledger_a_text_that_is_not_new_is_refused() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    let p = open_round(&fx);
    let tok = proposer_token(&p);
    // Case and spacing are not told apart.
    let again = [item("keep   each function SHORT.")];
    assert!(rules::propose(&p, &json!(again), Some(&tok)).is_err());
    // Nor are two equal texts of one file.
    let twice = [item("A new rule."), item("a new   rule.")];
    assert!(rules::propose(&p, &json!(twice), Some(&tok)).is_err());
}

#[test]
fn rule_ledger_proposing_needs_the_proposers_own_token_and_an_open_round() {
    let fx = Fx::new();
    // The fixture's policy has tokens off: turn them on, as the checkpoint fix's fixture does.
    fx.set_policy("tokens = false", "tokens = true");
    let p = fx.project();
    assert!(p.policy.roles.tokens);
    // No round is open.
    let tok = proposer_token(&p);
    assert!(rules::propose(&p, &json!([item("A rule.")]), Some(&tok)).is_err());
    let p = open_round(&fx);
    assert!(p.policy.roles.tokens);
    let refused = |r: bf::refusal::R<serde_json::Value>| {
        let e = format!("{:?}", r.unwrap_err());
        // The refusal is the command's own, not a unit report's.
        assert!(!e.contains("report on design"), "{e}");
        assert!(e.contains("rule-proposer"), "{e}");
    };
    refused(rules::propose(&p, &json!([item("A rule.")]), None));
    refused(rules::propose(
        &p,
        &json!([item("A rule.")]),
        Some("not-the-token"),
    ));
    let other = bf::run::issue_token(&p, "U-1:builder").unwrap();
    refused(rules::propose(&p, &json!([item("A rule.")]), Some(&other)));
    assert!(rules::waiting(&rules::ledger(&p).unwrap(), "default").is_empty());
    // The proposer's own token is taken.
    rules::propose(&p, &json!([item("A rule.")]), Some(&tok)).unwrap();
}

#[test]
fn rule_ledger_a_workers_token_retires_no_rule() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    say(&fx, "Accept P-1.");
    let o = bfs(&fx, &["rules", "accept", "P-1", "--quote", "Accept P-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.set_policy("tokens = false", "tokens = true");
    let p = fx.project();
    let worker = bf::run::issue_token(&p, "U-1:builder").unwrap();
    let proposer = proposer_token(&p);
    for tok in [&worker, &proposer] {
        let o = bfs(
            &fx,
            &[
                "rules",
                "retire",
                "P-1",
                "--quote",
                "Retire P-1",
                "--token",
                tok,
            ],
        );
        assert_eq!(o.code, 2, "{}", o.all());
    }
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::in_force(&l, "default", None).len(), 1);
    assert!(
        bf::spacefiles::layer_text(&fx.project(), "default", "project")
            .contains("Keep each function short.")
    );
}

#[test]
fn rule_ledger_no_round_is_due_without_a_finding_of_the_build() {
    let fx = Fx::new();
    let p = fx.project();
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    assert!(rules::next_directive(&p).is_empty());
    assert!(rules::open_round(&p).unwrap().is_none());
}

#[test]
fn rule_ledger_one_message_accepts_two_and_declines_a_third_and_is_used_once() {
    let fx = Fx::new();
    seed(
        &fx,
        &[
            "Keep each function short.",
            "Write the test first.",
            "Name things plainly.",
        ],
    );
    say(
        &fx,
        "Accept P-1 and P-2, put P-2 in the team layer, and decline P-3.",
    );
    let q = "Accept P-1 and P-2, put P-2 in the team layer, and decline P-3.";
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1",
            "P-2:team",
            "--decline",
            "P-3",
            "--quote",
            q,
            "--json",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["decided"].as_array().unwrap().len(), 3);
    let p = fx.project();
    // The block is byte for byte the text the proposal showed.
    let project = bf::spacefiles::layer_text(&p, "default", "project");
    let team = bf::spacefiles::layer_text(&p, "default", "team");
    let (s, e) = bf::spacefiles::rules::find(&project, "P-1")
        .unwrap()
        .unwrap();
    assert_eq!(
        &project[s..e],
        "<!-- bf:rule P-1 -->\nKeep each function short.\n<!-- bf:end P-1 -->\n"
    );
    assert!(team.contains("Write the test first."));
    assert!(!project.contains("Name things plainly."));
    // The event holds the hash its proposal held.
    let ws = fs::read_to_string(bf::store::layout::workspace_log(&fx.root)).unwrap();
    let hash = bf::util::sha256_hex("Keep each function short.".as_bytes());
    assert!(
        ws.lines()
            .any(|l| l.contains("rule.accepted") && l.contains(&hash)),
        "{ws}"
    );
    // The same message decides nothing a second time.
    let again = bfs(&fx, &["rules", "decline", "P-3", "--quote", q]);
    assert_eq!(again.code, 2, "{}", again.all());
    let l = rules::ledger(&p).unwrap();
    assert!(rules::waiting(&l, "default").is_empty());
}

#[test]
fn rule_ledger_words_that_name_another_rule_decide_nothing() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short.", "Write the test first."]);
    say(&fx, "Yes, accept P-2.");
    let o = bfs(&fx, &["rules", "accept", "P-1", "--quote", "accept P-2"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::waiting(&l, "default").len(), 2);
}

#[test]
fn rule_ledger_words_that_name_no_id_decide_only_all_that_wait() {
    let fx = Fx::new();
    seed(
        &fx,
        &[
            "Keep each function short.",
            "Write the test first.",
            "Name things plainly.",
        ],
    );
    say(&fx, "Yes, accept both.");
    let o = bfs(
        &fx,
        &["rules", "accept", "P-1", "P-2", "--quote", "accept both"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("P-3"), "{}", o.all());
    assert_eq!(
        rules::waiting(&rules::ledger(&fx.project()).unwrap(), "default").len(),
        3
    );
}

#[test]
fn rule_ledger_words_that_name_no_id_accept_the_two_that_wait_and_print_the_ids_read() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short.", "Write the test first."]);
    say(&fx, "Yes, accept both.");
    let o = bfs(
        &fx,
        &["rules", "accept", "P-1", "P-2", "--quote", "accept both"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("P-1, P-2"), "{}", o.all());
    assert!(o.stdout.contains("accept both"), "{}", o.all());
}

#[test]
fn rule_ledger_the_organisation_layer_is_never_written_and_a_missing_quote_is_refused() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    say(&fx, "Accept P-1 into the organisation layer.");
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1:organisation",
            "--quote",
            "Accept P-1 into the organisation layer",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let o = bfs(&fx, &["rules", "accept", "P-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = bfs(&fx, &["rules", "decline", "P-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        rules::waiting(&rules::ledger(&fx.project()).unwrap(), "default").len(),
        1
    );
}

#[test]
fn rule_ledger_a_layer_the_words_do_not_name_is_refused() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    say(&fx, "Accept P-1.");
    let o = bfs(
        &fx,
        &["rules", "accept", "P-1:team", "--quote", "Accept P-1"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        rules::waiting(&rules::ledger(&fx.project()).unwrap(), "default").len(),
        1
    );
}

#[test]
fn rule_ledger_a_retired_rule_leaves_its_layer_and_stays_in_the_audit_view() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short.", "Write the test first."]);
    say(&fx, "Accept P-1 and P-2.");
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1",
            "P-2",
            "--quote",
            "Accept P-1 and P-2",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The words that accepted decide no retiring.
    let o = bfs(
        &fx,
        &["rules", "retire", "P-1", "--quote", "Accept P-1 and P-2"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Retire P-1, that rule is wrong.");
    let o = bfs(&fx, &["rules", "retire", "P-1", "--quote", "Retire P-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let p = fx.project();
    let project = bf::spacefiles::layer_text(&p, "default", "project");
    assert!(!project.contains("Keep each function short."));
    assert!(project.contains("Write the test first."));
    let l = bfs(&fx, &["rules", "list", "--json"]);
    assert_eq!(l.code, 0, "{}", l.all());
    let audit = l.json()["audit"].clone();
    let row = audit
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "P-1")
        .unwrap()
        .clone();
    assert_eq!(row["state"], "retired");
    assert_eq!(row["text"], "Keep each function short.");
    assert!(row["accepted"]["quote"]
        .as_str()
        .unwrap()
        .contains("Accept P-1"));
    assert!(row["retired"]["quote"]
        .as_str()
        .unwrap()
        .contains("Retire P-1"));
    // A later proposal with the retired text is refused.
    let p = open_round(&fx);
    let tok = proposer_token(&p);
    assert!(rules::propose(&p, &json!([item("keep each function short.")]), Some(&tok)).is_err());
}

#[test]
fn rule_ledger_the_lists_print_as_s19_says() {
    let fx = Fx::new();
    let none = bfs(&fx, &["rules", "proposals"]);
    assert_eq!(none.code, 0, "{}", none.all());
    assert!(none
        .stdout
        .contains(&bf::strings::t("cli.rules.proposals.none", &[])));
    let l = bfs(&fx, &["rules", "list"]);
    assert_eq!(l.code, 0, "{}", l.all());
    for layer in [
        "organisation",
        "team",
        "project",
        "idea",
        "requirements",
        "ui",
        "architecture",
        "plan",
        "build",
    ] {
        assert!(
            l.stdout
                .contains(&bf::strings::t(&format!("cli.layer.{layer}"), &[])),
            "{layer}"
        );
    }
    assert!(l
        .stdout
        .contains(&bf::strings::t("cli.holds.guidance", &[])));
    seed(&fx, &["Keep each function short."]);
    let w = bfs(&fx, &["rules", "proposals"]);
    assert!(
        w.stdout.contains("P-1\n  Keep each function short."),
        "{}",
        w.stdout
    );
    assert!(w
        .stdout
        .contains(&bf::strings::t("cli.rules.proposals.footer", &[])));
}

#[test]
fn rule_ledger_waiting_proposals_are_information_and_never_a_directive() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    let p = fx.project();
    assert!(rules::next_directive(&p).is_empty());
    let info = rules::next_info(&p).unwrap();
    assert_eq!(info["count"], 1);
}

#[test]
fn rule_ledger_a_checkpoint_closing_with_a_finding_of_its_own_review_gives_the_directive() {
    let fx = Fx::new();
    review_finding(&fx, 1, "The close rule is missing");
    let p = fx.project();
    // The checkpoint has not closed yet: no round is due.
    assert!(rules::next_directive(&p).is_empty());
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    let d = rules::next_directive(&p);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0]["role"], "rule-proposer");
    assert_eq!(d[0]["action"], "propose-rules");
    assert_eq!(d[0]["findings"], 1);
    // `bf next` gives it too.
    let n = fx.must(&["next", "--json"]).json();
    assert!(
        n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["action"] == "propose-rules"),
        "{n}"
    );
    // The round reads that finding, with its outcome, and a proposal may name it.
    let (round, ids) = rules::open_round(&p).unwrap().unwrap();
    assert_eq!(ids, vec!["K-1:r1.1".to_string()]);
    let brief = rules::proposer_brief(&p, rules::ROLE);
    assert!(brief.contains("K-1:r1.1"), "{brief}");
    assert!(brief.contains("The close rule is missing"), "{brief}");
    assert!(brief.contains("ended as open"), "{brief}");
    let tok = proposer_token(&p);
    let v = rules::propose(
        &p,
        &json!([{"text": "State the close rule in the unit.", "findings": ["K-1:r1.1"], "touches": "none"}]),
        Some(&tok),
    )
    .unwrap();
    assert_eq!(v["round"], round);
    assert_eq!(v["proposed"], json!(["P-1"]));
}

#[test]
fn rule_ledger_a_run_that_ends_with_a_finding_of_a_fix_review_gives_the_directive() {
    let fx = Fx::new();
    let p = fx.project();
    events::append(
        &p,
        "checkpoint.fix.reviewed",
        json!({"checkpoint": "K-1", "round": 1, "result": "findings",
            "findings": [{"title": "The fix leaves a gap", "severity": "medium", "where": "src/b.rs:2", "action": "Close it."}]}),
    )
    .unwrap();
    assert!(rules::next_directive(&p).is_empty());
    events::append(&p, "run.stop", json!({})).unwrap();
    assert_eq!(rules::next_directive(&p).len(), 1);
    let (_, ids) = rules::open_round(&p).unwrap().unwrap();
    assert_eq!(ids, vec!["K-1:f1.1".to_string()]);
    assert!(rules::proposer_brief(&p, rules::ROLE).contains("The fix leaves a gap"));
}

#[test]
fn rule_ledger_a_unit_review_finding_record_gives_the_directive_after_a_checkpoint_closes() {
    let fx = Fx::new();
    fs::write(
        fx.project().records_dir().join("F-7.toml"),
        "id=\"F-7\"\nkind=\"finding\"\ntitle=\"A unit remark\"\nunit=\"U-1\"\nseverity=\"low\"\noutcome=\"fixed\"\n",
    )
    .unwrap();
    let p = fx.project();
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    assert_eq!(rules::next_directive(&p).len(), 1);
    rules::open_round(&p).unwrap();
    let brief = rules::proposer_brief(&p, rules::ROLE);
    assert!(
        brief.contains("F-7") && brief.contains("ended as fixed"),
        "{brief}"
    );
}

#[test]
fn rule_ledger_findings_of_design_reviews_alone_give_no_directive() {
    let fx = Fx::new();
    design_finding(&fx, "F-5");
    let p = fx.project();
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    events::append(&p, "run.stop", json!({})).unwrap();
    assert!(rules::next_directive(&p).is_empty());
    assert!(rules::open_round(&p).unwrap().is_none());
    // Once the build files one, the round reads the design finding as well.
    review_finding(&fx, 1, "A build finding");
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-2"})).unwrap();
    let (_, ids) = rules::open_round(&p).unwrap().unwrap();
    assert!(ids.contains(&"F-5".to_string()) && ids.contains(&"K-1:r1.1".to_string()));
}

#[test]
fn rule_ledger_the_brief_holds_the_outcomes_the_declined_and_the_retired_and_no_waiting_rule() {
    let fx = Fx::new();
    seed(
        &fx,
        &[
            "Keep each function short.",
            "Write the test first.",
            "Name things plainly.",
        ],
    );
    say(&fx, "Accept P-1 and decline P-2.");
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1",
            "--decline",
            "P-2",
            "--quote",
            "Accept P-1 and decline P-2",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Retire P-1.");
    let o = bfs(&fx, &["rules", "retire", "P-1", "--quote", "Retire P-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Accept P-3.");
    let o = bfs(&fx, &["rules", "accept", "P-3", "--quote", "Accept P-3"]);
    assert_eq!(o.code, 0, "{}", o.all());
    review_finding(&fx, 1, "The close rule is missing");
    let p = fx.project();
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    rules::open_round(&p).unwrap().unwrap();
    let brief = rules::proposer_brief(&p, rules::ROLE);
    let at = |h: &str| {
        brief
            .find(&bf::strings::t(h, &[]))
            .unwrap_or_else(|| panic!("{h}: {brief}"))
    };
    let (force, declined, retired) = (
        at("cli.rules.brief.in_force"),
        at("cli.rules.brief.declined"),
        at("cli.rules.brief.retired"),
    );
    assert!(force < declined && declined < retired);
    // In force: the accepted P-3. Declined: P-2. Retired: P-1.
    assert!(
        brief[force..declined].contains("Name things plainly."),
        "{brief}"
    );
    assert!(!brief[force..declined].contains("Write the test first."));
    assert!(
        brief[declined..retired].contains("Write the test first."),
        "{brief}"
    );
    assert!(
        brief[retired..].contains("Keep each function short."),
        "{brief}"
    );
    assert!(brief.contains("K-1:r1.1") && brief.contains("ended as open"));
    // The declined text is in no layer, so in no brief of any other role.
    for layer in bf::spacefiles::LAYERS {
        assert!(!bf::spacefiles::layer_text(&p, "default", layer).contains("Write the test first."));
    }
    // A waiting proposal is in no brief: this one is not shown to the proposer either.
    seed_in(&fx, "default", "P-9", "A waiting rule nobody read.");
    assert!(
        !rules::proposer_brief(&fx.project(), rules::ROLE).contains("A waiting rule nobody read.")
    );
    // And no other role gets the proposer's brief.
    assert!(rules::proposer_brief(&p, "builder").is_empty());
}

#[test]
fn rule_ledger_a_message_written_before_a_proposal_was_listed_decides_nothing() {
    let fx = Fx::new();
    seed(&fx, &["Keep each function short."]);
    say(&fx, "Accept P-1 and P-2.");
    // P-2 is listed after the message was written.
    seed_in(&fx, "default", "P-2", "Write the test first.");
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1",
            "P-2",
            "--quote",
            "Accept P-1 and P-2",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::waiting(&l, "default").len(), 2);
    assert!(rules::in_force(&l, "default", None).is_empty());
    // A message written after the listing decides both.
    say(&fx, "Accept P-1 and P-2, please.");
    let o = bfs(
        &fx,
        &[
            "rules",
            "accept",
            "P-1",
            "P-2",
            "--quote",
            "Accept P-1 and P-2",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn rule_ledger_a_proposal_of_another_space_is_not_decided() {
    let fx = Fx::new();
    seed_in(&fx, "elsewhere", "P-1", "Keep each function short.");
    say(&fx, "Accept P-1.");
    let o = bfs(&fx, &["rules", "accept", "P-1", "--quote", "Accept P-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::waiting(&l, "elsewhere").len(), 1);
    assert!(rules::in_force(&l, "elsewhere", None).is_empty());
    assert!(
        !bf::spacefiles::layer_text(&fx.project(), "default", "project")
            .contains("Keep each function short.")
    );
}

#[test]
fn rule_ledger_words_that_name_no_id_are_refused_while_proposals_wait_in_two_spaces() {
    let fx = Fx::new();
    seed_in(&fx, "default", "P-1", "Keep each function short.");
    seed_in(&fx, "elsewhere", "P-1", "Write the test first.");
    say(&fx, "Yes, accept it.");
    let o = bfs(&fx, &["rules", "accept", "P-1", "--quote", "accept it"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // The refusal lists each proposal that waits by its id and its space.
    assert!(o.all().contains("elsewhere"), "{}", o.all());
    let l = rules::ledger(&fx.project()).unwrap();
    assert_eq!(rules::waiting(&l, "default").len(), 1);
    assert_eq!(rules::waiting(&l, "elsewhere").len(), 1);
}

// ---- the verifier's findings and the outcome of a fix-review finding ----

#[test]
fn rule_ledger_a_checkpoint_closing_with_only_a_verifier_fail_outcome_gives_the_directive() {
    let fx = Fx::new();
    let p = fx.project();
    events::append(
        &p,
        "evidence.outcome",
        json!({"receipt": "R-9", "check": "X-1", "outcome": "fail", "unit": "U-1"}),
    )
    .unwrap();
    // An unreachable check is no finding.
    events::append(
        &p,
        "evidence.outcome",
        json!({"receipt": "R-10", "check": "X-2", "outcome": "unreachable", "unit": "U-1"}),
    )
    .unwrap();
    assert!(rules::next_directive(&p).is_empty());
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    let d = rules::next_directive(&p);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0]["findings"], 1);
    let (_, ids) = rules::open_round(&p).unwrap().unwrap();
    assert_eq!(ids, vec!["verifier:R-9".to_string()]);
    let brief = rules::proposer_brief(&p, rules::ROLE);
    assert!(brief.contains("verifier:R-9"), "{brief}");
    assert!(
        brief.contains(&bf::strings::t("cli.rules.brief.outcome.open", &[])),
        "{brief}"
    );
    let tok = proposer_token(&p);
    let v = rules::propose(
        &p,
        &json!([{"text": "Say what the check proves.", "findings": ["verifier:R-9"], "touches": "none"}]),
        Some(&tok),
    )
    .unwrap();
    assert_eq!(v["proposed"], json!(["P-1"]));
}

#[test]
fn rule_ledger_a_verifier_fail_that_a_later_run_passed_is_shown_as_fixed() {
    let fx = Fx::new();
    let p = fx.project();
    events::append(
        &p,
        "evidence.outcome",
        json!({"receipt": "R-9", "check": "X-1", "outcome": "fail", "unit": "U-1"}),
    )
    .unwrap();
    events::append(
        &p,
        "evidence.run",
        json!({"receipt": "R-11", "check": "X-1", "unit": "U-1", "exit": 0}),
    )
    .unwrap();
    events::append(&p, "run.stop", json!({})).unwrap();
    rules::open_round(&p).unwrap().unwrap();
    let brief = rules::proposer_brief(&p, rules::ROLE);
    assert!(
        brief.contains(&bf::strings::t(
            "cli.rules.brief.outcome.verifier_fixed",
            &[]
        )),
        "{brief}"
    );
}

const K_CHECK: &str = "grep -q fixed src/a.txt";

fn fix_plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", format!("id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"{K_CHECK}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n")),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn fix_land_unit(fx: &Fx) {
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    let wc = std::path::PathBuf::from(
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

/// A fix of the failed checkpoint check, built and waiting for its review.
fn fix_in_review(fx: &Fx) -> std::path::PathBuf {
    fix_plan(fx);
    fix_land_unit(fx);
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
    // `bf next` opens the fix of the failed checkpoint check.
    let n = fx.must(&["next", "--json"]).json();
    assert_eq!(first_step(&n)["action"], "fix-checkpoint", "{n}");
    fix_build(fx, &k, "fixed\n");
    k
}

fn fix_build(fx: &Fx, k: &std::path::Path, text: &str) {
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

fn fix_review(fx: &Fx, k: &std::path::Path, result: &str, findings: serde_json::Value) {
    let o = fx.bf_stdin(
        k,
        &[
            "report",
            "K-1",
            "--role",
            "reviewer",
            "--result",
            result,
            "--findings",
            "-",
        ],
        &findings.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn low(title: &str) -> serde_json::Value {
    json!({"title": title, "severity": "low", "where": "src/a.txt", "action": "tidy"})
}

/// The outcome the proposer's brief shows for a finding id of a round that reads `ids`.
fn brief_line(fx: &Fx, ids: &[&str], id: &str) -> String {
    let p = fx.project();
    events::append(&p, "rule.round", json!({"round": 1, "findings": ids})).unwrap();
    let brief = rules::proposer_brief(&p, rules::ROLE);
    brief
        .lines()
        .find(|l| l.contains(id))
        .unwrap_or_else(|| panic!("{id}: {brief}"))
        .to_string()
}

#[test]
fn rule_ledger_a_fix_review_finding_that_is_still_open_is_shown_as_open() {
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    fix_review(&fx, &k, "findings", json!([low("name"), low("comment")]));
    let line = brief_line(&fx, &["K-1:f1.1", "K-1:f1.2"], "K-1:f1.1");
    assert!(
        line.contains(&format!(
            "ended as {}",
            bf::strings::t("cli.rules.brief.outcome.open", &[])
        )),
        "{line}"
    );
}

#[test]
fn rule_ledger_a_fix_review_finding_the_human_accepted_is_shown_as_accepted() {
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    fix_review(&fx, &k, "findings", json!([low("name"), low("comment")]));
    fx.human("Both are fine, accept them.");
    fx.must(&[
        "checkpoint",
        "finding",
        "K-1",
        "--accept",
        "low",
        "--reason",
        "the human gave this reason for the accept",
        "--quote",
        "Both are fine, accept them.",
    ]);
    let want = bf::strings::t("cli.rules.brief.outcome.fix_accepted", &[]);
    for id in ["K-1:f1.1", "K-1:f1.2"] {
        let line = brief_line(&fx, &["K-1:f1.1", "K-1:f1.2"], id);
        assert!(line.contains(&format!("ended as {want}")), "{line}");
    }
}

#[test]
fn rule_ledger_a_fix_review_finding_the_builder_fixed_is_shown_as_fixed() {
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    let mut small = low("a test is missing");
    small["small"] = json!(true);
    fix_review(&fx, &k, "findings", json!([small]));
    fix_build(&fx, &k, "fixed again\n");
    fx.must_in(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "built"],
    );
    let line = brief_line(&fx, &["K-1:f1.1"], "K-1:f1.1");
    let want = bf::strings::t("cli.rules.brief.outcome.fix_review", &[]);
    assert!(line.contains(&format!("ended as {want}")), "{line}");
}
