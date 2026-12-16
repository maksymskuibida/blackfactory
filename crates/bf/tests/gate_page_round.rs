//! A gate is put to the human only once the page of its round is published, and a round whose records
//! an approved amendment changed is closed by the engine, so the human never decides on an old page.

mod common;
use common::Fx;
use serde_json::Value;
use std::fs;

const IDEA: &str = "id=\"I-1\"\nkind=\"idea\"\ntitle=\"A greeting\"\n";

/// The directives of `bf next`, less the unit map's own reminder.
fn steps(fx: &Fx) -> Vec<Value> {
    let n = fx.must(&["next", "--json"]).json();
    n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["action"] != "publish-map")
        .cloned()
        .collect()
}

fn page_set(fx: &Fx, name: &str) {
    fx.must(&[
        "page",
        "set",
        name,
        &format!("https://example.com/p/{name}"),
    ]);
}

#[test]
fn an_open_gate_is_asked_only_after_its_round_page_is_recorded() {
    let fx = Fx::new();
    assert_eq!(fx.put("idea", IDEA).code, 0);
    fx.must(&["gate", "open", "idea"]);
    // No page yet: the conductor renders and publishes it; nothing asks the human.
    let ds = steps(&fx);
    assert_eq!(ds.len(), 1, "{ds:?}");
    let d = &ds[0];
    assert_eq!(d["role"], "conductor", "{d}");
    assert_eq!(d["action"], "publish-gate-page", "{d}");
    assert_eq!(d["gate"], "idea-r1", "{d}");
    assert!(
        d["render_command"]
            .as_str()
            .unwrap()
            .starts_with("bf render gate idea-r1 "),
        "{d}"
    );
    assert_eq!(d["record_command"], "bf page set gate-idea-r1 <url>", "{d}");
    let n = fx.must(&["next", "--json"]).json();
    assert_eq!(n["human_needed"], false, "{n}");
    assert!(fx
        .must(&["next"])
        .stdout
        .contains("bf page set gate-idea-r1 <url>"));
    // The list of what waits does not put the gate to the human either.
    assert!(!fx.must(&["waiting"]).stdout.contains("idea-r1"));
    // A page of another round does not count.
    page_set(&fx, "gate-idea-r0");
    assert_eq!(steps(&fx)[0]["action"], "publish-gate-page");
    // The page of this round is recorded: now the human is asked, with its link.
    page_set(&fx, "gate-idea-r1");
    assert!(fx.must(&["waiting"]).stdout.contains("idea-r1"));
    let ds = steps(&fx);
    assert_eq!(ds[0]["role"], "human", "{ds:?}");
    assert_eq!(ds[0]["action"], "decide-gate", "{ds:?}");
    assert_eq!(
        ds[0]["page_url"], "https://example.com/p/gate-idea-r1",
        "{ds:?}"
    );
}

#[test]
fn a_round_whose_records_changed_otherwise_is_refused_by_its_gate_id_with_the_way_out() {
    let fx = Fx::new();
    assert_eq!(fx.put("idea", IDEA).code, 0);
    fs::write(fx.root.join("factory/idea.md"), "# A greeting\n").unwrap();
    fx.must(&["gate", "open", "idea"]);
    fs::write(
        fx.root.join("factory/idea.md"),
        "# A greeting\n\nAnd a farewell.\n",
    )
    .unwrap();
    let words = "I approve the idea.";
    fx.human(words);
    let o = fx.refused(&["gate", "approve", "idea-r1", "--quote", words]);
    let text = o.all();
    assert!(text.contains("approve gate idea-r1"), "{text}");
    assert!(text.contains("bf gate reject idea-r1"), "{text}");
    assert!(text.contains("bf gate open idea"), "{text}");
}

/// Two checkpoints: K-1 has U-1, K-2 has U-2 and proves R-1 and R-2.
fn two_checkpoints(fx: &Fx) {
    let recs: &[(&str, &str)] = &[
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"a exists\"]\n"),
        ("requirement", "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"B\"\nacceptance=[\"b exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"A\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"B\"\ndelivers=[\"R-2\"]\nfiles=[\"src/b.txt\"]\ncheckpoint=\"K-2\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"a\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"b\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-2\"]\nscope=\"unit\"\nunit=\"U-2\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"a again\"\nhow=\"command\"\ncommand=\"ls src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"both\"\nhow=\"command\"\ncommand=\"ls src/a.txt src/b.txt\"\nproves=[\"R-1\",\"R-2\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"First\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-3\"]\n"),
        ("checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Second\"\nafter=[\"U-2\"]\nproves=[\"R-1\",\"R-2\"]\nchecks=[\"X-4\"]\n"),
    ];
    for (k, t) in recs {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx.commit_all("records");
}

fn replace_record(fx: &Fx, kind: &str, toml_text: &str) {
    let f = fx.root.join(".bf/r.toml");
    fs::create_dir_all(fx.root.join(".bf")).unwrap();
    fs::write(&f, toml_text).unwrap();
    let o = fx.bf(&[
        "record",
        "put",
        kind,
        "--file",
        f.to_str().unwrap(),
        "--replace",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn an_approved_amendment_that_changes_a_rounds_records_supersedes_the_round() {
    let fx = Fx::new();
    two_checkpoints(&fx);
    // R-2's amendment covers every design stage: C-9 links R-2, D-91 and D-92 say the screens and the
    // plan are not affected, and K-2 proves them all.
    for (k, t) in [
        ("component", "id=\"C-9\"\nkind=\"component\"\ntitle=\"Farewell wording\"\nlinks=[\"R-2\"]\n"),
        ("decision", "id=\"D-91\"\nkind=\"decision\"\ntitle=\"The screens are not affected: none shows the farewell\"\nmaker=\"agent\"\nstage=\"ui\"\n"),
        ("decision", "id=\"D-92\"\nkind=\"decision\"\ntitle=\"The plan is not affected: the farewell unit exists\"\nmaker=\"agent\"\nstage=\"plan\"\n"),
    ] {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    replace_record(&fx, "unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"B\"\ndelivers=[\"R-2\",\"C-9\",\"D-91\",\"D-92\"]\nfiles=[\"src/b.txt\"]\ncheckpoint=\"K-2\"\nfull_suite=\"fixture\"\n");
    replace_record(&fx, "check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"both\"\nhow=\"command\"\ncommand=\"ls src/a.txt src/b.txt\"\nproves=[\"R-1\",\"R-2\",\"C-9\",\"D-91\",\"D-92\"]\nscope=\"checkpoint\"\n");
    replace_record(&fx, "checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Second\"\nafter=[\"U-2\"]\nproves=[\"R-1\",\"R-2\",\"C-9\",\"D-91\",\"D-92\"]\nchecks=[\"X-4\"]\n");
    fx.commit_all("records");
    fx.start_test_run();
    fx.build_unit("U-1", "src/a.txt", "X-1", &["test", "-f", "src/a.txt"]);
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-3", "--", "ls", "src/a.txt"],
    );
    fx.must(&["checkpoint", "close", "K-1"]);
    // The round of K-2's step lists K-2 and what it proves, R-2 among them.
    fx.must(&["gate", "open", "checkpoint-step", "--ref", "K-2"]);
    page_set(&fx, "gate-checkpoint-step-K-2-r1");
    // An amendment changes R-2 and the human approves it.
    let imp = fx
        .must(&["amend", "open", "R-2", "C-9", "D-91", "D-92", "--json"])
        .json();
    replace_record(
        &fx,
        "requirement",
        "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"B, and louder\"\nacceptance=[\"b exists\"]\n",
    );
    let keep: Vec<String> = imp["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("n.json");
    fs::write(
        &f,
        serde_json::json!({"keep": keep, "waive": [], "reasons": {}}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    fx.human("Yes, approve the change to the second requirement.");
    fx.must(&["amend", "approve", "--quote", "approve the change"]);
    // The engine closed the round with a reason that names the amendment.
    let log = fx.must(&["log", "--json"]).stdout;
    assert!(log.contains("gate.superseded"), "{log}");
    let st = fx.must(&["status", "--json"]).json();
    let gates = &st["gates"];
    let g = gates
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == "checkpoint-step-K-2-r1")
        .cloned()
        .unwrap_or_else(|| panic!("{gates}"));
    assert_eq!(g["status"], "superseded", "{g}");
    // The old round is never put to the human again.
    let n = fx.must(&["next", "--json"]).json();
    assert!(
        !n.to_string().contains("checkpoint-step-K-2-r1"),
        "the superseded round is still offered: {n}"
    );
    // A decision on it names the round, the amendment and the command of the next round.
    let words = "I approve the second checkpoint.";
    fx.human(words);
    let o = fx.refused(&[
        "gate",
        "approve",
        "checkpoint-step-K-2-r1",
        "--quote",
        words,
    ]);
    let text = o.all();
    assert!(text.contains("checkpoint-step-K-2-r1"), "{text}");
    assert!(text.contains("A-1"), "{text}");
    assert!(
        text.contains("bf gate open checkpoint-step --ref K-2"),
        "{text}"
    );
    // The next round opens with a fresh snapshot and needs a page of its own.
    let id = fx
        .must(&["gate", "open", "checkpoint-step", "--ref", "K-2"])
        .stdout;
    assert!(id.contains("checkpoint-step-K-2-r2"), "{id}");
}
