//! U-148 (C-27, R-83, H-31, H-32): the kind table of the 17 kinds, the kind and the brief file of every
//! shape of token key, the mark of the new harness, and the `kinds` array of `bf roles list --json`.

mod common;
use bf::roles::kinds;
use common::*;
use std::fs;

/// A project whose plan holds a security audit, a legal audit, a UI/UX verification and a plain agent
/// check, under the checkpoint of the tiny plan.
fn audited() -> Fx {
    let fx = Fx::tiny_project();
    for (id, named) in [
        ("X-4", "security-audit"),
        ("X-5", "legal-audit"),
        ("X-6", "built-uiux-verification"),
        ("X-7", ""),
    ] {
        let named_line = if named.is_empty() {
            String::new()
        } else {
            format!("named=\"{named}\"\n")
        };
        let o = fx.put(
            "check",
            &format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"agent check {id}\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n{named_line}"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx
}

/// The kind and the brief file of `key`, as words.
fn of(fx: &Fx, key: &str) -> Option<(&'static str, Option<String>)> {
    kinds::of_key(&fx.project(), key).map(|k| (k.kind.name, k.brief))
}

fn gives(fx: &Fx, key: &str, kind: &str, brief: Option<&str>) {
    let got = of(fx, key);
    assert_eq!(
        got,
        Some((kind_name(kind), brief.map(str::to_string))),
        "the key {key}"
    );
}

/// The table's own spelling of a kind's name.
fn kind_name(kind: &str) -> &'static str {
    kinds::get(kind)
        .unwrap_or_else(|| panic!("{kind} is no kind"))
        .name
}

#[test]
fn a_key_of_each_shape_gives_its_kind_and_its_brief_file() {
    let fx = audited();
    // `<subject>:<role>`: the unit and checkpoint roles, the verifier of a human's check, the roles of
    // the design stage, the fix designer, the rule proposer, the knowledge writer and the repair judge.
    gives(&fx, "U-1:builder", "builder", Some("U-1-builder.md"));
    gives(&fx, "U-1:reviewer", "reviewer", Some("U-1-reviewer.md"));
    gives(&fx, "K-1:reviewer", "reviewer", Some("K-1-reviewer.md"));
    gives(&fx, "K-1:verifier", "verifier", Some("K-1-verifier.md"));
    gives(
        &fx,
        "U-1:security-auditor",
        "security-auditor",
        Some("U-1-security-auditor.md"),
    );
    gives(
        &fx,
        "K-1:legal-auditor",
        "legal-auditor",
        Some("K-1-legal-auditor.md"),
    );
    gives(
        &fx,
        "K-1:uiux-verifier",
        "uiux-verifier",
        Some("K-1-uiux-verifier.md"),
    );
    gives(
        &fx,
        "design:designer",
        "designer",
        Some("design-designer.md"),
    );
    gives(&fx, "A-1:designer", "designer", Some("A-1-designer.md"));
    gives(
        &fx,
        "design:uiux-designer",
        "uiux-designer",
        Some("design-uiux-designer.md"),
    );
    gives(
        &fx,
        "design:security-expert",
        "security-expert",
        Some("design-security-expert.md"),
    );
    gives(&fx, "design:lawyer", "lawyer", Some("design-lawyer.md"));
    gives(
        &fx,
        "K-1:fix-designer",
        "fix-designer",
        Some("K-1-fix-designer.md"),
    );
    gives(
        &fx,
        "design:rule-proposer",
        "rule-proposer",
        Some("design-rule-proposer.md"),
    );
    gives(
        &fx,
        "KN-app:knowledge-writer",
        "knowledge-writer",
        Some("design-knowledge-writer.md"),
    );
    gives(&fx, "A-2:judge", "repair-judge", None);

    // `<K>:audit:<check>`: the kind is the role the plan gives the check.
    gives(
        &fx,
        "K-1:audit:X-4",
        "security-auditor",
        Some("K-1-audit-X-4.md"),
    );
    gives(
        &fx,
        "K-1:audit:X-5",
        "legal-auditor",
        Some("K-1-audit-X-5.md"),
    );
    gives(
        &fx,
        "K-1:audit:X-6",
        "uiux-verifier",
        Some("K-1-audit-X-6.md"),
    );
    gives(&fx, "K-1:audit:X-7", "verifier", Some("K-1-audit-X-7.md"));
    gives(
        &fx,
        "K-1:audit:security-ask",
        "security-auditor",
        Some("K-1-audit-security-ask.md"),
    );

    // The design reviewer of a review kind, the UI/UX verifier of an amendment's screens.
    gives(
        &fx,
        "design:design-reviewer:plan",
        "design-reviewer",
        Some("design-design-reviewer-plan.md"),
    );
    gives(
        &fx,
        "A-1:design-reviewer:agreement",
        "design-reviewer",
        Some("A-1-design-reviewer-agreement.md"),
    );
    gives(
        &fx,
        "A-1:uiux-verifier:ui",
        "uiux-verifier",
        Some("A-1-uiux-verifier-ui.md"),
    );

    // A stage designer of an amendment split.
    gives(
        &fx,
        "A-1:designer:requirements",
        "designer",
        Some("A-1-designer-requirements.md"),
    );
    gives(
        &fx,
        "A-1:uiux-designer:ui",
        "uiux-designer",
        Some("A-1-uiux-designer-ui.md"),
    );
    gives(
        &fx,
        "A-1:security-expert:threats",
        "security-expert",
        Some("A-1-security-expert-threats.md"),
    );
    gives(
        &fx,
        "A-1:lawyer:legal",
        "lawyer",
        Some("A-1-lawyer-legal.md"),
    );

    // The findings judge and the release judge have no brief file.
    gives(&fx, "K-1:judge:3", "findings-judge", None);
    gives(&fx, "U-1:judge-release:2", "release-judge", None);
}

#[test]
fn a_key_of_no_shape_gives_no_kind() {
    let fx = audited();
    for key in [
        "",
        "U-1",
        ":builder",
        "U-1:",
        "U-1:ghost",
        "U-1:repair-judge",
        "U-1:findings-judge",
        "K-1:audit",
        "K-1:audit:",
        "U-1:judge:x",
        "U-1:judge:",
        "U-1:judge-release:x",
        "U-1:builder:ui",
        "A-1:designer:threats",
        "A-1:designer:ghost",
        "U-1:designer:requirements",
        "design:design-reviewer:ghost",
        "design:design-reviewer:agreement",
        "A-1:design-reviewer:idea",
        "A-1:uiux-verifier:plan",
        "a:b:c:d",
        "U-1:builder extra",
    ] {
        assert!(of(&fx, key).is_none(), "the key {key:?} gave a kind");
    }
}

#[test]
fn an_audit_key_follows_the_plan_and_gives_nothing_for_a_check_of_no_plan() {
    // Without the audit checks in the plan, a check of the plan is the verifier's; one the plan does not
    // hold is the verifier's too, as `ckaudit::role_of` reads it.
    let fx = Fx::tiny_project();
    gives(
        &fx,
        "K-1:audit:X-3",
        "verifier",
        Some("K-1-audit-X-3.md"),
    );
    gives(
        &fx,
        "K-1:audit:X-99",
        "verifier",
        Some("K-1-audit-X-99.md"),
    );
}

#[test]
fn the_brief_file_of_a_key_is_the_file_the_engine_writes() {
    let fx = audited();
    for (subject, role) in [
        ("K-1", "security-auditor"),
        ("K-1", "legal-auditor"),
        ("U-1", "security-auditor"),
        ("design", "lawyer"),
        ("design", "security-expert"),
    ] {
        let v = fx
            .must(&["brief", subject, "--role", role, "--json"])
            .json();
        let written = std::path::Path::new(v["path"].as_str().unwrap())
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let key = format!("{subject}:{role}");
        assert_eq!(of(&fx, &key).and_then(|k| k.1), Some(written), "{key}");
    }
}

#[test]
fn the_new_harness_is_told_by_the_implementer_file() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(!kinds::new_harness(&p));
    // The old harness's files do not mark it.
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    for old in ["builder.md", "reviewer.md", "repair-judge.md"] {
        fs::write(agents.join(old), "old\n").unwrap();
    }
    assert!(!kinds::new_harness(&p));
    fs::write(agents.join("implementer.md"), "new\n").unwrap();
    assert!(kinds::new_harness(&p));
}

const NAMES: [&str; 17] = [
    "builder",
    "reviewer",
    "verifier",
    "designer",
    "uiux-designer",
    "fix-designer",
    "knowledge-writer",
    "security-expert",
    "lawyer",
    "rule-proposer",
    "design-reviewer",
    "security-auditor",
    "legal-auditor",
    "uiux-verifier",
    "repair-judge",
    "findings-judge",
    "release-judge",
];

#[test]
fn the_table_holds_the_17_kinds_each_with_a_batch_that_starts_with_the_shared_skill() {
    let names: Vec<&str> = kinds::KINDS.iter().map(|k| k.name).collect();
    assert_eq!(names, NAMES);
    for k in kinds::KINDS {
        assert!(
            ["implementer", "reviewer", "verifier", "judge"].contains(&k.role),
            "{}",
            k.name
        );
        assert_eq!(k.batch[0].name, "bf-commands", "{}", k.name);
        assert!(k.batch.len() >= 2, "{} names no skill of its own", k.name);
        assert!(!k.tools.is_empty() && k.tools.contains(&"Read"), "{}", k.name);
        assert!(!k.runs_list().is_empty(), "{} runs nothing", k.name);
        // A guide is one of the batch's skills, and only a reviewer or auditor has one.
        if let Some(g) = k.guide {
            assert!(k.batch.iter().any(|s| s.name == g), "{}", k.name);
            assert_eq!(k.role, "reviewer", "{}", k.name);
        }
    }
    // The roles of D-182.
    let role_of = |n: &str| kinds::get(n).unwrap().role;
    for n in [
        "designer",
        "uiux-designer",
        "fix-designer",
        "knowledge-writer",
        "security-expert",
        "lawyer",
        "rule-proposer",
        "builder",
    ] {
        assert_eq!(role_of(n), "implementer", "{n}");
    }
    for n in ["design-reviewer", "reviewer", "security-auditor", "legal-auditor"] {
        assert_eq!(role_of(n), "reviewer", "{n}");
        assert!(kinds::get(n).unwrap().guide.is_some(), "{n} has no guide");
    }
    for n in ["verifier", "uiux-verifier"] {
        assert_eq!(role_of(n), "verifier", "{n}");
        assert!(kinds::get(n).unwrap().blind, "{n}");
    }
    for n in ["repair-judge", "findings-judge", "release-judge"] {
        assert_eq!(role_of(n), "judge", "{n}");
    }
}

#[test]
fn the_batches_follow_the_skills_of_the_decision() {
    let skills = |n: &str| -> Vec<&'static str> {
        kinds::get(n).unwrap().batch.iter().map(|s| s.name).collect()
    };
    assert_eq!(
        skills("design-reviewer"),
        ["bf-commands", "review-design", "design-consistency"]
    );
    assert_eq!(
        skills("designer"),
        [
            "bf-commands",
            "design-idea",
            "design-requirements",
            "design-architecture",
            "design-plan",
            "design-amendment",
            "design-consistency"
        ]
    );
    for (kind, own) in [
        ("uiux-designer", "design-uiux"),
        ("security-expert", "threat-model"),
        ("lawyer", "legal-design"),
        ("fix-designer", "fix-design"),
        ("knowledge-writer", "code-knowledge"),
        ("rule-proposer", "rule-proposal"),
        ("builder", "build-unit"),
        ("reviewer", "review-unit"),
        ("security-auditor", "audit-security"),
        ("legal-auditor", "audit-legal"),
        ("verifier", "verify-checks"),
        ("uiux-verifier", "verify-uiux"),
        ("repair-judge", "judge-verdict"),
        ("findings-judge", "judge-verdict"),
        ("release-judge", "judge-verdict"),
    ] {
        assert_eq!(skills(kind), ["bf-commands", own], "{kind}");
    }
    // A brief lists the skills of every task and those of the task at hand.
    let d = kinds::get("designer").unwrap();
    assert_eq!(
        d.skills_for("plan"),
        ["bf-commands", "design-plan", "design-consistency"]
    );
    assert_eq!(
        d.skills_for("amendment"),
        ["bf-commands", "design-amendment", "design-consistency"]
    );
    assert_eq!(
        kinds::get("builder").unwrap().skills_for("anything"),
        ["bf-commands", "build-unit"]
    );
}

#[test]
fn the_note_rule_and_the_review_kinds_follow_the_requirements() {
    for k in kinds::KINDS {
        let yes = [
            "builder",
            "reviewer",
            "security-auditor",
            "legal-auditor",
            "designer",
            "uiux-designer",
            "security-expert",
            "lawyer",
            "design-reviewer",
        ];
        assert_eq!(k.note, yes.contains(&k.name), "{}", k.name);
    }
    let r = kinds::get("design-reviewer").unwrap();
    assert_eq!(r.review_kinds, ["idea", "requirements", "architecture", "plan"]);
    assert_eq!(
        r.amendment_review_kinds,
        [
            "amendment",
            "requirements",
            "architecture",
            "legal",
            "plan",
            "agreement"
        ]
    );
    // The role row of the design reviewer keeps its lists as at the base, less the agreement review.
    let row = bf::roles::get("design-reviewer").unwrap();
    assert_eq!(row.kinds, r.review_kinds);
    assert_eq!(
        row.amendment_kinds,
        &r.amendment_review_kinds[..r.amendment_review_kinds.len() - 1]
    );
}

#[test]
fn a_kind_with_a_role_row_reads_writes_and_runs_what_the_row_does() {
    for row in bf::roles::ROLES {
        let k = kinds::get(row.name).unwrap_or_else(|| panic!("{} is no kind", row.name));
        assert_eq!(k.reads_list(), row.reads_list(), "{} reads", row.name);
        assert_eq!(k.writes_list(), row.writes_list(), "{} writes", row.name);
        assert_eq!(k.runs_list(), row.runs_list(), "{} runs", row.name);
        assert_eq!(k.blind, row.blind, "{} blind", row.name);
    }
}

#[test]
fn the_text_a_kind_adds_lives_in_the_strings() {
    for n in ["builder", "reviewer", "verifier"] {
        assert!(!kinds::get(n).unwrap().reads_list().is_empty(), "{n} reads");
    }
    assert!(!kinds::get("builder").unwrap().writes_list().is_empty());
    for n in ["repair-judge", "findings-judge", "release-judge"] {
        assert!(!kinds::get(n).unwrap().reads_list().is_empty(), "{n}");
        assert!(kinds::get(n).unwrap().writes_list().is_empty(), "{n}");
    }
    // A judge reads and judges: it gains no tool of a writer.
    for n in ["repair-judge", "findings-judge", "release-judge"] {
        assert_eq!(
            kinds::get(n).unwrap().tools,
            ["Read", "Glob", "Grep", "Bash"],
            "{n}"
        );
    }
}

#[test]
fn the_list_shows_the_kinds_and_keeps_the_roles_as_at_the_base() {
    let fx = Fx::new();
    let v = fx.must(&["roles", "list", "--json"]).json();
    assert_eq!(v["roles"].as_array().unwrap().len(), 11);
    let list = v["kinds"].as_array().unwrap();
    assert_eq!(list.len(), 17);
    let names: Vec<&str> = list.iter().map(|k| k["name"].as_str().unwrap()).collect();
    assert_eq!(names, NAMES);
    for k in list {
        for f in [
            "role", "batch", "guide", "tier", "tools", "note", "reads", "writes", "runs",
        ] {
            assert!(!k[f].is_null() || f == "guide", "{} lacks {f}", k["name"]);
        }
        assert_eq!(k["batch"][0]["skill"], "bf-commands", "{}", k["name"]);
    }
    let d = list.iter().find(|k| k["name"] == "design-reviewer").unwrap();
    assert_eq!(d["role"], "reviewer");
    assert_eq!(d["guide"], "review-design");
    assert_eq!(d["batch"][1]["skill"], "review-design");
    assert_eq!(d["batch"][2]["skill"], "design-consistency");
    assert_eq!(d["tools"], serde_json::json!(["Read", "Glob", "Grep", "Bash"]));
    let b = list.iter().find(|k| k["name"] == "builder").unwrap();
    assert!(b["tools"].as_array().unwrap().iter().any(|t| t == "Write"));
}
