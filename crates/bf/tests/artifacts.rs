//! U-150 (C-31, R-85 acceptances 1 and 2, D-202): the artifact table, `artifacts::require` and its binding
//! to the new harness. In a project with a stand-in `implementer.md`, an artifact that misses each part
//! of a row in turn is refused with that part named, a row with no part gives its reason, and with no such
//! file the same artifact is taken as at the base.

mod common;
use bf::artifacts::{self, Check, Part, Row};
use bf::refusal::Fail;
use bf::roles::kinds;
use common::*;
use serde_json::{json, Map, Value};
use std::fs;

/// A project with the stand-in file only the new harness installs.
fn new_project() -> Fx {
    let fx = Fx::new();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("implementer.md"), "stand-in\n").unwrap();
    fx
}

/// A value that holds the parts of the row, all but the one named (none to keep every part).
fn value_without(row: &Row, left_out: Option<&str>) -> Value {
    let mut fields: Map<String, Value> = Map::new();
    let mut texts: Map<String, Value> = Map::new();
    // The condition of a part holds in every value, so that a part left out is a part missed.
    for (cond, words) in row.parts.iter().filter_map(|p| p.when) {
        fields.insert(cond.into(), json!(words[0]));
    }
    for part in row.parts.iter().filter(|p| Some(p.name) != left_out) {
        let field = part.reads[0];
        match part.check {
            Check::Filled => {
                fields.insert(field.into(), json!("x"));
            }
            Check::Present => {
                fields.insert(field.into(), json!([]));
            }
            Check::Link(prefix) => {
                fields.insert(field.into(), json!([format!("{prefix}-1")]));
            }
            Check::Heading(heading) => {
                let text = texts
                    .entry(field.to_string())
                    .or_insert(json!(""))
                    .as_str()
                    .unwrap()
                    .to_string();
                let text = format!("{text}## {heading}\nA line.\n\n");
                texts.insert(field.into(), json!(text));
            }
            Check::Each(keys) => {
                let entry = fields.entry(field.to_string()).or_insert(json!([{}]));
                entry[0][keys[0]] = json!("x");
            }
        }
    }
    fields.extend(texts);
    Value::Object(fields)
}

fn refusal_of(r: Result<(), Fail>) -> bf::refusal::Refusal {
    match r {
        Err(Fail::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_artifact_that_misses_each_part_in_turn_is_refused_with_that_part_named() {
    let fx = new_project();
    let p = fx.project();
    let mut checked = 0;
    for row in artifacts::ROWS.iter().filter(|r| !r.parts.is_empty()) {
        assert!(
            artifacts::require(&p, row.name, &value_without(row, None)).is_ok(),
            "{}: a value with every part is taken",
            row.name
        );
        for part in row.parts {
            let r = refusal_of(artifacts::require(
                &p,
                row.name,
                &value_without(row, Some(part.name)),
            ));
            let hint = format!("{} without {}", row.name, part.name);
            assert!(
                r.because.contains(&format!("`{}`", part.name)),
                "{hint}: {r}"
            );
            assert!(r.refused.contains(row.name), "{hint}: {r}");
            assert!(r.refused.contains(row.forms[0]), "{hint}: {r}");
            assert!(!r.do_this.is_empty() && !r.worked_when.is_empty(), "{hint}");
            assert!(r.do_this[0].contains(part.name), "{hint}: {r}");
            checked += 1;
        }
    }
    assert!(checked >= 40, "the table lists {checked} parts");
}

#[test]
fn the_refusal_names_the_first_missing_part_in_the_order_of_the_row() {
    let fx = new_project();
    let r = refusal_of(artifacts::require(
        &fx.project(),
        "record:threat",
        &json!({"attack": "x"}),
    ));
    assert!(r.because.contains("`protects`"), "{r}");
    let r = refusal_of(artifacts::require(
        &fx.project(),
        "record:threat",
        &json!({"protects": "x", "attack": "x"}),
    ));
    assert!(r.because.contains("`mitigation`"), "{r}");
}

#[test]
fn a_row_with_no_part_gives_its_reason_and_takes_any_value() {
    let fx = new_project();
    let p = fx.project();
    let bare: Vec<&Row> = artifacts::ROWS
        .iter()
        .filter(|r| r.parts.is_empty())
        .collect();
    assert!(bare.len() >= 8, "{} rows name no part", bare.len());
    for row in bare {
        let reason = row.reason().unwrap_or_default();
        assert!(reason.len() > 20, "{}: no reason in the strings", row.name);
        assert!(
            artifacts::require(&p, row.name, &json!({})).is_ok(),
            "{}",
            row.name
        );
    }
    for row in artifacts::ROWS.iter().filter(|r| !r.parts.is_empty()) {
        assert!(row.reason().is_none(), "{}", row.name);
    }
}

#[test]
fn the_claim_has_its_row_with_no_part() {
    let row = artifacts::find(artifacts::CLAIM).expect("the claim has a row");
    assert!(row.parts.is_empty());
    assert!(row.forms.contains(&"bf roles claim"));
    assert!(row.reason().is_some_and(|r| r.contains("binds")));
}

#[test]
fn with_no_implementer_file_the_artifact_is_taken_as_at_the_base() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(!kinds::new_harness(&p));
    for row in artifacts::ROWS {
        assert!(
            artifacts::require(&p, row.name, &json!({})).is_ok(),
            "{}",
            row.name
        );
    }
    // Even a name on no row is taken: the old harness keeps today's checks.
    assert!(artifacts::require(&p, "no-such-artifact", &json!({})).is_ok());
    // The old harness's agent files do not bind the parts.
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("builder.md"), "old\n").unwrap();
    assert!(artifacts::require(&p, "record:threat", &json!({})).is_ok());
    // The same value is refused as soon as the new harness's file stands in the project.
    fs::write(agents.join("implementer.md"), "new\n").unwrap();
    assert!(artifacts::require(&p, "record:threat", &json!({})).is_err());
}

#[test]
fn a_name_on_no_row_is_refused_in_the_new_harness() {
    let fx = new_project();
    let r = refusal_of(artifacts::require(
        &fx.project(),
        "no-such-artifact",
        &json!({}),
    ));
    assert!(r.refused.contains("no-such-artifact"), "{r}");
    assert!(r.because.contains("no row"), "{r}");
}

#[test]
fn a_part_with_a_condition_binds_only_when_the_condition_holds() {
    let fx = new_project();
    let p = fx.project();
    // A blocked report says what holds the work; a built one has nothing more to say.
    assert!(artifacts::require(&p, artifacts::REPORT, &json!({"result": "built"})).is_ok());
    assert!(artifacts::require(
        &p,
        artifacts::REPORT,
        &json!({"result": "built", "note": null})
    )
    .is_ok());
    let r = refusal_of(artifacts::require(
        &p,
        artifacts::REPORT,
        &json!({"result": "blocked", "note": "  "}),
    ));
    assert!(r.because.contains("`note`"), "{r}");
    assert!(artifacts::require(
        &p,
        artifacts::REPORT,
        &json!({"result": "blocked", "note": "waits for U-3 to land"})
    )
    .is_ok());
    // A judgment attached to a check needs the sentence that says what was looked at.
    let attach = |v: Value| artifacts::require(&p, artifacts::EVIDENCE_ATTACH, &v);
    assert!(attach(json!({"outcome": null, "says": ""})).is_ok());
    assert!(attach(json!({"outcome": "met", "says": "opened the page"})).is_ok());
    assert!(attach(json!({"outcome": "failed", "says": ""})).is_err());
}

#[test]
fn the_checks_read_the_fields_as_they_are_named() {
    let fx = new_project();
    let p = fx.project();
    let take = |name: &str, v: Value| artifacts::require(&p, name, &v);
    // A requirement links a decision by an ID of that kind, not any record.
    let req = |links: Value| json!({"acceptance": ["a"], "links": links});
    assert!(take("record:requirement", req(json!(["D-12", "C-1"]))).is_ok());
    assert!(take("record:requirement", req(json!(["C-1"]))).is_err());
    assert!(take("record:requirement", req(json!(["D-x"]))).is_err());
    // A component with no dependency holds an empty list; a missing list is a miss.
    let comp = |d: Value| json!({"depends_on": d, "layer": "core"});
    assert!(take("record:component", comp(json!([]))).is_ok());
    assert!(take("record:component", comp(Value::Null)).is_err());
    // A unit names its tests or the sentence that says why it runs the whole suite.
    let unit = |f: &str| {
        let mut v = json!({"files": ["a.rs"], "checkpoint": "K-1", "depends_on": []});
        v[f] = json!("cargo test");
        v
    };
    assert!(take("record:unit", unit("tests")).is_ok());
    assert!(take("record:unit", unit("full_suite")).is_ok());
    assert!(take("record:unit", unit("note")).is_err());
    // A list with a blank entry is no list of parts.
    assert!(take(
        "record:threat",
        json!({"protects": "p", "attack": ["a", " "], "mitigation": "m"})
    )
    .is_err());
    // Every proposal of a rule file holds its text, its findings and its touches.
    let one = json!({"text": "t", "finding": "F-1", "touches": "x"});
    let two = json!({"text": "t", "touches": "x"});
    assert!(take("rule:proposal", json!({"proposals": [one.clone()]})).is_ok());
    assert!(take("rule:proposal", json!({"proposals": [one, two]})).is_err());
}

#[test]
fn a_note_and_an_idea_are_read_by_the_headings_of_their_text() {
    let fx = new_project();
    let p = fx.project();
    let note = [
        "Purpose and users",
        "Main parts and flows",
        "Build test and run",
        "Conventions",
        "Traps",
        "Proposed behaviours",
        "Coverage",
    ]
    .iter()
    .map(|h| format!("## {h}\n\n### an entry\nFiles: `a.rs`\n\n"))
    .collect::<String>();
    assert!(artifacts::require(&p, artifacts::KNOWLEDGE_NOTE, &json!({"note": note})).is_ok());
    // A heading with nothing under it before the next one is a miss, and so is a one-line note.
    let empty = note.replace(
        "## Traps\n\n### an entry\nFiles: `a.rs`\n\n",
        "## Traps\n\n",
    );
    let r = refusal_of(artifacts::require(
        &p,
        artifacts::KNOWLEDGE_NOTE,
        &json!({"note": empty}),
    ));
    assert!(r.because.contains("`traps`"), "{r}");
    let r = refusal_of(artifacts::require(
        &p,
        artifacts::KNOWLEDGE_NOTE,
        &json!({"note": "fine"}),
    ));
    assert!(r.because.contains("`purpose`"), "{r}");
    // The idea method's headings are matched at their start: "Left out of this intent" is the part.
    let idea = "## Problem\np\n## Who it is for\nu\n## Success measures\nm\n## Left out of this intent\nl\n## Risks\nr\n";
    assert!(artifacts::require(&p, "record:idea", &json!({"text": idea})).is_ok());
    let r = refusal_of(artifacts::require(
        &p,
        "record:idea",
        &json!({"text": idea.replace("## Risks\nr\n", "")}),
    ));
    assert!(r.because.contains("`risks`"), "{r}");
}

#[test]
fn the_table_is_well_formed() {
    let mut names: Vec<&str> = artifacts::ROWS.iter().map(|r| r.name).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all, "a name stands on two rows");
    for row in artifacts::ROWS {
        assert!(!row.forms.is_empty() || row.name.is_empty(), "{}", row.name);
        for form in row.forms {
            assert!(form.starts_with("bf "), "{}: {form}", row.name);
        }
        // Every kind of work that writes an artifact is a kind of the table of U-148.
        for w in row.writers {
            assert!(
                kinds::get(w).is_some(),
                "{}: {w} is no kind of work",
                row.name
            );
        }
        let mut parts: Vec<&str> = row.parts.iter().map(|p: &Part| p.name).collect();
        let n = parts.len();
        parts.sort();
        parts.dedup();
        assert_eq!(parts.len(), n, "{}: a part is named twice", row.name);
        assert!(
            row.parts.iter().all(|p| !p.reads.is_empty()),
            "{}",
            row.name
        );
    }
    // Every record kind the schema knows has its row, and every record row is a record kind.
    for k in bf::schema::KINDS {
        assert!(
            artifacts::find(&artifacts::record(k.name)).is_some(),
            "{}",
            k.name
        );
    }
    for row in artifacts::ROWS
        .iter()
        .filter(|r| r.name.starts_with("record:"))
    {
        let kind = row.name.trim_start_matches("record:");
        assert!(bf::schema::kind_by_name(kind).is_some(), "{}", row.name);
    }
}

/// A unit in review, and its working copy: the stand-in file of the new harness is committed before the
/// unit starts, so the copy holds it too.
fn unit_in_review() -> (Fx, std::path::PathBuf) {
    let fx = Fx::tiny_run();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("implementer.md"), "stand-in\n").unwrap();
    fx.commit_all("the new harness");
    let wc = std::path::PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "hello\n").unwrap();
    fx.must_in(
        &wc,
        &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt"],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    (fx, wc)
}

/// A finding of the unit with every part of its row, all but the one named.
fn finding_without(left_out: Option<&str>) -> String {
    let mut s = String::from("id=\"F-9\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\n");
    for (part, line) in [
        ("severity", "severity=\"high\"\n"),
        ("where", "where=\"src/hello.txt:1\"\n"),
        ("action", "action=\"fix it\"\n"),
    ] {
        if Some(part) != left_out {
            s.push_str(line);
        }
    }
    s
}

#[test]
fn a_finding_put_from_a_unit_copy_with_no_token_is_checked_for_each_part_of_its_row() {
    let (fx, wc) = unit_in_review();
    let draft = fx.root.join("finding-draft.toml");
    for part in ["severity", "where", "action"] {
        fs::write(&draft, finding_without(Some(part))).unwrap();
        let o = fx.bf_in(
            &wc,
            &["record", "put", "finding", "--file", draft.to_str().unwrap()],
        );
        assert_ne!(o.code, 0, "{part}: {}", o.all());
        assert_four_parts(&o.stderr);
        assert!(
            o.stderr.contains(&format!("it misses the part `{part}`")),
            "{part}: the refusal names the part:\n{}",
            o.stderr
        );
        let p = fx.project();
        assert!(p.get_record("F-9").unwrap().is_none(), "{part}: nothing is written");
    }
    // A whole finding from the same copy is taken.
    fs::write(&draft, finding_without(None)).unwrap();
    let o = fx.bf_in(
        &wc,
        &["record", "put", "finding", "--file", draft.to_str().unwrap()],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fx.project().get_record("F-9").unwrap().is_some());
}
