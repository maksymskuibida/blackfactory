//! U-41: a space's layers, templates and documents read into briefs from the accepted text, and shown
//! by `bf space show` and `bf roles show` (R-21, R-22, R-23, D-21, D-22, D-23, T-11).

mod common;
use bf::spacefiles::{self, layers, Change};
use common::*;

const SPACE: &str = "default";

fn put(fx: &Fx, rel: &str, bytes: &[u8]) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[Change::put(rel, bytes.to_vec())],
        "space.edit.accepted",
        serde_json::json!({"change": "t"}),
    )
    .unwrap();
}

fn marker(layer: &str) -> String {
    format!("MARK-{}-END", layer.to_uppercase())
}

fn fill_layers(fx: &Fx) {
    for l in spacefiles::LAYERS {
        put(fx, &format!("rules/{l}.md"), marker(l).as_bytes());
    }
}

fn found(md: &str) -> Vec<&'static str> {
    spacefiles::LAYERS
        .iter()
        .copied()
        .filter(|l| md.contains(&marker(l)))
        .collect()
}

fn brief_text(fx: &Fx, subject: &str, role: &str) -> String {
    let v = fx
        .must(&["brief", subject, "--role", role, "--json"])
        .json();
    std::fs::read_to_string(v["path"].as_str().unwrap()).unwrap()
}

#[allow(clippy::module_inception)]
mod space_layers {
    use super::*;

    #[test]
    fn nine_layers_and_every_role_of_the_table_carries_exactly_its_own() {
        assert_eq!(spacefiles::LAYERS.len(), 9);
        let fx = Fx::new();
        fill_layers(&fx);
        let p = fx.project();
        for row in layers::TABLE {
            let md = spacefiles::brief_sections(&p, row.key);
            let want = layers::layers_for(row.key);
            assert_eq!(found(&md), want, "role {}", row.key);
            // The order of a brief: organisation, team, project, then the stage layers.
            let at: Vec<usize> = want.iter().map(|l| md.find(&marker(l)).unwrap()).collect();
            assert!(at.windows(2).all(|w| w[0] < w[1]), "order of {}", row.key);
            for c in layers::COMMON {
                assert!(want.contains(&c), "{} lacks {c}", row.key);
            }
        }
    }

    #[test]
    fn the_table_gives_the_layers_of_d21_and_d22() {
        let l = |k: &str| layers::layers_for(k);
        assert_eq!(
            l("designer:requirements"),
            ["organisation", "team", "project", "requirements"]
        );
        assert_eq!(l("builder"), ["organisation", "team", "project", "build"]);
        for r in [
            "reviewer",
            "verifier",
            "security-auditor",
            "legal-auditor",
            "fix-designer",
            "uiux-verifier",
        ] {
            assert_eq!(l(r).last(), Some(&"build"), "{r}");
            assert_eq!(l(r).len(), 4, "{r}");
        }
        assert!(l("security-expert").contains(&"architecture"));
        assert!(l("lawyer").contains(&"architecture"));
        assert!(l("uiux-designer").contains(&"ui"));
        assert!(l("uiux-verifier:design").contains(&"ui"));
        assert!(!l("uiux-verifier:design").contains(&"build"));
        assert_eq!(l("designer:amendment").len(), 3 + 4);
        assert_eq!(l("rule-proposer").len(), 9);
        assert_eq!(l("knowledge-writer"), ["organisation", "team", "project"]);
        assert!(!l("designer:plan").contains(&"architecture"));
    }

    #[test]
    fn a_builder_brief_and_a_design_reviewer_brief_carry_their_layers_of_four() {
        let fx = Fx::tiny_project();
        for l in ["project", "plan", "build", "requirements"] {
            put(&fx, &format!("rules/{l}.md"), marker(l).as_bytes());
        }
        let builder = brief_text(&fx, "U-1", "builder");
        assert_eq!(found(&builder), vec!["project", "build"]);
        let o = fx.must(&["review", "brief", "plan", "--json"]);
        let path = o.json()["path"].as_str().unwrap().to_string();
        let md = std::fs::read_to_string(path).unwrap();
        assert_eq!(found(&md), vec!["project", "plan"]);
        // The brief's event records the size and the layers.
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["role"] == "builder")
            .unwrap();
        assert_eq!(ev["rules_layers"], serde_json::json!(["project", "build"]));
        assert_eq!(
            ev["rules_bytes"].as_u64().unwrap() as usize,
            marker("project").len() + marker("build").len()
        );
    }

    #[test]
    fn a_brief_written_before_a_change_stays_and_the_next_one_carries_the_change() {
        let fx = Fx::tiny_project();
        put(&fx, "rules/build.md", b"FIRST-RULE");
        let before = brief_text(&fx, "U-1", "builder");
        put(&fx, "rules/build.md", b"SECOND-RULE");
        // The file of the first brief is as it was until a brief is written again.
        assert!(before.contains("FIRST-RULE"));
        let after = brief_text(&fx, "U-1", "builder");
        assert!(after.contains("SECOND-RULE") && !after.contains("FIRST-RULE"));
    }

    #[test]
    fn a_rule_in_the_plan_layer_is_in_no_builder_brief_and_a_project_rule_is_in_every_brief() {
        let fx = Fx::new();
        put(&fx, "rules/plan.md", b"PLAN-ONLY");
        put(&fx, "rules/project.md", b"PROJECT-WIDE");
        let p = fx.project();
        for row in layers::TABLE {
            let md = spacefiles::brief_sections(&p, row.key);
            assert!(md.contains("PROJECT-WIDE"), "{}", row.key);
            assert_eq!(
                md.contains("PLAN-ONLY"),
                layers::layers_for(row.key).contains(&"plan"),
                "{}",
                row.key
            );
        }
        assert!(!spacefiles::brief_sections(&p, "builder").contains("PLAN-ONLY"));
        assert!(spacefiles::brief_sections(&p, "designer:plan").contains("PLAN-ONLY"));
    }

    #[test]
    fn two_rules_that_disagree_are_both_in_the_brief_in_their_own_words() {
        let fx = Fx::new();
        put(&fx, "rules/organisation.md", b"Always use tabs.");
        put(&fx, "rules/project.md", b"Never use tabs.");
        let md = spacefiles::brief_sections(&fx.project(), "builder");
        assert!(md.contains("Always use tabs.") && md.contains("Never use tabs."));
    }

    #[test]
    fn empty_layers_leave_no_section_and_a_new_install_ships_no_rule_text() {
        let fx = Fx::new();
        let p = fx.project();
        for row in layers::TABLE {
            assert_eq!(spacefiles::brief_sections(&p, row.key), "", "{}", row.key);
        }
        assert!(spacefiles::layer_rows(&p, SPACE).iter().all(|(_, e)| *e));
        let md = brief_text(&Fx::tiny_project(), "U-1", "builder");
        assert!(!md.contains("Rules of the space"));
    }

    #[test]
    fn a_change_of_another_spaces_layer_changes_no_brief_here() {
        let fx = Fx::new();
        let p = fx.project();
        let lock = bf::lock::workspace(&p, "test").unwrap();
        spacefiles::write(
            &p,
            &lock,
            "other",
            &[Change::put("rules/project.md", b"OTHER-SPACE".to_vec())],
            "space.edit.accepted",
            serde_json::json!({"change": "t"}),
        )
        .unwrap();
        assert_eq!(spacefiles::brief_sections(&p, "builder"), "");
    }

    #[test]
    fn a_write_by_another_hand_is_in_no_brief() {
        let fx = Fx::new();
        put(&fx, "rules/build.md", b"ACCEPTED");
        let p = fx.project();
        let path = spacefiles::space_dir(&p, SPACE).join("rules/build.md");
        std::fs::write(&path, "SNEAKED-IN").unwrap();
        let md = spacefiles::brief_sections(&p, "builder");
        assert!(md.contains("ACCEPTED") && !md.contains("SNEAKED-IN"));
        // A layer file put there with no accepted write is read as empty.
        std::fs::write(
            spacefiles::space_dir(&p, SPACE).join("rules/team.md"),
            "SNEAKED-TWO",
        )
        .unwrap();
        assert!(!spacefiles::brief_sections(&p, "builder").contains("SNEAKED-TWO"));
    }

    #[test]
    fn a_section_over_the_limit_gets_the_fixed_note_and_is_never_cut() {
        let fx = Fx::new();
        let big = format!("START {} FINISH", "x".repeat(9000));
        put(&fx, "rules/build.md", big.as_bytes());
        let md = spacefiles::brief_sections(&fx.project(), "builder");
        assert!(md.contains(&big));
        assert!(md.contains("holds in full"), "{md}");
        let small = spacefiles::brief_sections(&Fx::new().project(), "builder");
        assert!(!small.contains("holds in full"));
    }

    #[test]
    fn a_role_that_files_findings_opens_its_rules_with_the_fixed_sentence() {
        let fx = Fx::new();
        put(&fx, "rules/project.md", b"RULE");
        let p = fx.project();
        let s = bf::spacefiles::rules::judges_sentence();
        assert!(!s.is_empty());
        for r in [
            "reviewer",
            "verifier",
            "security-auditor",
            "legal-auditor",
            "design-reviewer",
        ] {
            assert!(spacefiles::brief_sections(&p, r).contains(&s), "{r}");
        }
        assert!(!spacefiles::brief_sections(&p, "builder").contains(&s));
    }

    #[test]
    fn a_template_reaches_its_designer_and_reviewer_and_no_builder() {
        let fx = Fx::new();
        put(&fx, "templates/requirement.md", b"# Title\n## Acceptance\n");
        let p = fx.project();
        for k in [
            "designer:requirements",
            "design-reviewer:requirements",
            "designer:design",
        ] {
            assert!(
                spacefiles::brief_sections(&p, k).contains("## Acceptance"),
                "{k}"
            );
        }
        for k in [
            "builder",
            "reviewer",
            "designer:plan",
            "designer:architecture",
        ] {
            assert!(
                !spacefiles::brief_sections(&p, k).contains("## Acceptance"),
                "{k}"
            );
        }
        assert_eq!(layers::template_kind("templates/foo.md"), Some("foo"));
        assert_eq!(layers::template_kind("templates/a/b.md"), None);
        assert_eq!(layers::TEMPLATE_KINDS.len(), 13);
    }

    #[test]
    fn documents_are_listed_read_or_not_read_for_designers_and_reviewers_only() {
        let fx = Fx::new();
        put(&fx, "documents/notes.md", b"# notes\n");
        put(&fx, "documents/spec.pdf", b"%PDF-1.4 binary");
        let p = fx.project();
        let docs = layers::documents(&p, SPACE);
        let md_doc = docs.iter().find(|d| d.path.ends_with("notes.md")).unwrap();
        let pdf = docs.iter().find(|d| d.path.ends_with("spec.pdf")).unwrap();
        assert!(md_doc.not_read.is_none());
        assert!(pdf.not_read.is_some());
        assert_eq!(pdf.size, 15);
        for k in [
            "designer:requirements",
            "design-reviewer:plan",
            "uiux-designer",
            "lawyer",
        ] {
            let md = spacefiles::brief_sections(&p, k);
            assert!(
                md.contains("documents/notes.md") && md.contains("): read"),
                "{k}"
            );
            assert!(
                md.contains("documents/spec.pdf") && md.contains("not read"),
                "{k}"
            );
        }
        for k in ["builder", "reviewer", "verifier"] {
            assert!(
                !spacefiles::brief_sections(&p, k).contains("documents/"),
                "{k}"
            );
        }
    }

    #[test]
    fn space_show_prints_layers_templates_documents_and_the_unused_template() {
        let fx = Fx::new();
        put(&fx, "rules/team.md", b"TEAM");
        put(&fx, "templates/requirement.md", b"T");
        put(&fx, "templates/poem.md", b"T");
        put(&fx, "documents/a.md", b"hello");
        put(&fx, "documents/b.pdf", b"bin");
        let o = fx.must(&["space", "show"]);
        let all = o.all();
        assert!(all.contains("Team layer: 4 bytes"), "{all}");
        assert!(all.contains("Idea layer: empty"), "{all}");
        assert!(all.contains("templates/requirement.md"), "{all}");
        assert!(all.contains("templates/poem.md: not used"), "{all}");
        assert!(
            all.contains("documents/a.md") && all.contains("read"),
            "{all}"
        );
        assert!(
            all.contains("documents/b.pdf") && all.contains("not read"),
            "{all}"
        );
        let j = fx.must(&["space", "show", "--json"]).json();
        assert_eq!(
            j["templates_not_used"],
            serde_json::json!(["templates/poem.md"])
        );
        assert_eq!(j["documents"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn roles_show_names_the_layers_in_order_and_says_every_rule_is_guidance() {
        let fx = Fx::new();
        for (role, last) in [
            ("security-auditor", "build"),
            ("lawyer", "architecture"),
            ("builder", "build"),
        ] {
            let v = fx.must(&["roles", "show", role, "--json"]).json();
            let names: Vec<&str> = v["layers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap())
                .collect();
            assert_eq!(names[..3], ["organisation", "team", "project"], "{role}");
            assert_eq!(names.last(), Some(&last), "{role}");
            assert!(
                v["guidance"].as_str().unwrap().contains("guidance"),
                "{role}"
            );
        }
    }

    fn brief_via(fx: &Fx, args: &[&str]) -> Option<(String, String)> {
        let mut a = args.to_vec();
        a.push("--json");
        let o = fx.bf(&a);
        if o.code != 0 {
            return None;
        }
        let path = o.json()["path"].as_str()?.to_string();
        Some((o.all(), std::fs::read_to_string(path).ok()?))
    }

    #[test]
    fn the_real_brief_writers_carry_the_layers_of_the_table_and_print_no_size_note() {
        let fx = Fx::tiny_project();
        fill_layers(&fx);
        let cases: Vec<(Vec<&str>, &str)> = vec![
            (vec!["brief", "U-1", "--role", "builder"], "builder"),
            (vec!["brief", "U-1", "--role", "reviewer"], "reviewer"),
            (vec!["brief", "U-1", "--role", "verifier"], "verifier"),
            (
                vec!["brief", "U-1", "--role", "uiux-verifier"],
                "uiux-verifier",
            ),
            (
                vec!["brief", "design", "--role", "designer"],
                "designer:design",
            ),
            (
                vec!["brief", "design", "--role", "security-expert"],
                "security-expert",
            ),
            (vec!["brief", "design", "--role", "lawyer"], "lawyer"),
            (
                vec!["brief", "design", "--role", "uiux-verifier"],
                "uiux-verifier:design",
            ),
            (vec!["review", "brief", "idea"], "design-reviewer:idea"),
            (
                vec!["review", "brief", "requirements"],
                "design-reviewer:requirements",
            ),
            (
                vec!["review", "brief", "architecture"],
                "design-reviewer:architecture",
            ),
            (vec!["review", "brief", "plan"], "design-reviewer:plan"),
        ];
        // Every writer must write its brief: a writer that fails fails the test.
        for (args, key) in &cases {
            let (printed, md) = brief_via(&fx, args)
                .unwrap_or_else(|| panic!("the writer of {args:?} wrote no brief"));
            assert_eq!(found(&md), layers::layers_for(key), "{args:?}");
            assert!(!printed.contains("holds in full"), "{args:?}");
        }
    }

    /// A brief written through the real writer: it must be written, carry the layers `layers_for(key)`
    /// gives and print no size note. A writer that fails fails the test.
    fn must_brief(fx: &Fx, args: &[&str], key: &str) -> String {
        let mut a = args.to_vec();
        a.push("--json");
        let o = fx.bf(&a);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        let path = o.json()["path"].as_str().unwrap().to_string();
        let md = std::fs::read_to_string(path).unwrap();
        assert_eq!(found(&md), layers::layers_for(key), "{args:?} as {key}");
        assert!(!o.all().contains("holds in full"), "{args:?}");
        md
    }

    #[test]
    fn the_split_stage_and_the_proposer_and_writer_briefs_come_from_their_real_writers() {
        let fx = Fx::new();
        fx.tiny();
        fx.must(&[
            "amend", "open", "R-1", "R-2", "C-1", "U-1", "U-2", "H-1", "--json",
        ]);
        fill_layers(&fx);
        let general = bf::run::issue_token(&fx.project(), "A-1:designer").unwrap();
        fx.must(&[
            "review",
            "split",
            "A-1",
            "--stage",
            "requirements=R-1",
            "--stage",
            "ui=R-2",
            "--stage",
            "architecture=C-1",
            "--stage",
            "threats=U-1",
            "--stage",
            "legal=U-2",
            "--stage",
            "plan=H-1",
            "--token",
            &general,
        ]);
        let stage = |s: &str, role: &str, key: &str| {
            must_brief(
                &fx,
                &["review", "brief", s, "--subject", "A-1", "--role", role],
                key,
            )
        };
        stage("requirements", "designer", "designer:requirements");
        stage("architecture", "designer", "designer:architecture");
        stage("plan", "designer", "designer:plan");
        stage("ui", "uiux-designer", "uiux-designer");
        stage("ui", "uiux-verifier", "uiux-verifier:design");
        stage("threats", "security-expert", "security-expert");
        stage("legal", "lawyer", "lawyer");
        // The event of a stage brief records its size and layers.
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["role"] == "lawyer")
            .unwrap();
        assert_eq!(
            serde_json::json!(ev["rules_layers"]),
            serde_json::json!(layers::layers_for("lawyer"))
        );
        // The proposer and the writer of code knowledge. The proposer writes its brief only while a
        // round of the learning loop is open (R-25), so the test opens one.
        bf::events::append(
            &fx.project(),
            "rule.round",
            serde_json::json!({"round": 1, "findings": []}),
        )
        .unwrap();
        let brief = must_brief(
            &fx,
            &["brief", "design", "--role", "rule-proposer"],
            "rule-proposer",
        );
        // The brief carries U-41's own rule section: its heading, then each layer under its heading
        // in the fixed order. The in-force section of the proposer prints the markers too, but not
        // under this heading, so the test fails when the section is not appended.
        let title = format!("## {}\n", bf::strings::t("spacefiles.layers.title", &[]));
        let at = brief
            .find(&title)
            .expect("the rule-proposer brief carries the rule section heading");
        let mut rest = &brief[at + title.len()..];
        for l in layers::layers_for("rule-proposer") {
            let head = format!(
                "### {}\n\n{}",
                bf::strings::t(&format!("spacefiles.layers.heading.{l}"), &[]),
                marker(l)
            );
            let i = rest
                .find(&head)
                .unwrap_or_else(|| panic!("layer {l} under its heading, in order"));
            rest = &rest[i + head.len()..];
        }
        // The event of the proposer's brief records the size and layers its rule section carries.
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["role"] == "rule-proposer")
            .unwrap();
        assert_eq!(
            serde_json::json!(ev["rules_layers"]),
            serde_json::json!(layers::layers_for("rule-proposer"))
        );
        let want: usize = layers::layers_for("rule-proposer")
            .iter()
            .map(|l| marker(l).len())
            .sum();
        assert_eq!(ev["rules_bytes"].as_u64().unwrap() as usize, want);
        must_brief(
            &fx,
            &["brief", "design", "--role", "knowledge-writer"],
            "knowledge-writer",
        );
    }

    /// One unit landed, one checkpoint listing a command check, the review (X-3), a security audit (X-4)
    /// and a legal audit (X-5), with the review and the audits on.
    fn ck_project(fx: &Fx) {
        let recs: Vec<(&str, &str)> = vec![
            ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
            ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n"),
            ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n"),
            ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
            ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n"),
            ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
            ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"security\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"security-audit\"\n"),
            ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"legal\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"legal-audit\"\n"),
            ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\",\"X-4\",\"X-5\"]\n"),
        ];
        for (k, t) in recs {
            let r = fx.put(k, t);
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
        let wc = std::path::PathBuf::from(
            fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
                .as_str()
                .unwrap(),
        );
        std::fs::create_dir_all(wc.join("src")).unwrap();
        std::fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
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

    #[test]
    fn the_checkpoint_reviewer_verifier_and_audit_briefs_come_from_their_real_writers() {
        let fx = Fx::new();
        ck_project(&fx);
        fill_layers(&fx);
        must_brief(&fx, &["brief", "K-1", "--role", "reviewer"], "reviewer");
        fx.must_in(
            &fx.work("K-1-review"),
            &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
        );
        let body = serde_json::json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": []});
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
        must_brief(
            &fx,
            &[
                "brief",
                "K-1",
                "--role",
                "security-auditor",
                "--check",
                "X-4",
            ],
            "security-auditor",
        );
        must_brief(
            &fx,
            &["brief", "K-1", "--role", "legal-auditor", "--check", "X-5"],
            "legal-auditor",
        );
        must_brief(&fx, &["brief", "K-1", "--role", "verifier"], "verifier");
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["role"] == "security-auditor")
            .unwrap();
        assert_eq!(
            ev["rules_layers"],
            serde_json::json!(layers::layers_for("security-auditor"))
        );
    }

    #[test]
    fn the_sync_and_the_checkpoint_fix_briefs_come_from_their_real_writers() {
        let fx = Fx::new();
        ck_project(&fx);
        fill_layers(&fx);
        // A sync of main that meets a conflict is briefed to its resolver and its reviewer.
        std::fs::create_dir_all(fx.root.join("src")).unwrap();
        std::fs::write(fx.root.join("src/a.txt"), "from main\n").unwrap();
        common::git(&fx.root, &["add", "src/a.txt"]);
        common::git(&fx.root, &["commit", "-q", "-m", "work on main"]);
        fx.human("Yes, bring main in now.");
        let o = fx.bf(&[
            "checkpoint",
            "sync",
            "K-1",
            "--local",
            "--quote",
            "bring main in",
        ]);
        assert_eq!(o.code, 0, "{}", o.all());
        must_brief(&fx, &["brief", "K-1", "--role", "builder"], "builder");
        must_brief(&fx, &["brief", "K-1", "--role", "reviewer"], "reviewer");
        let o = fx.bf(&["checkpoint", "sync", "K-1", "--abort"]);
        assert_eq!(o.code, 0, "{}", o.all());
        // A finding of the checkpoint review opens a fix: its builder, reviewer and designer are briefed.
        fx.must(&["brief", "K-1", "--role", "reviewer"]);
        let body = serde_json::json!({
            "areas": [{"area": "the close rule", "how": "read"}],
            "confirmed": [],
            "findings": [{"title": "no edge case", "severity": "high", "where": "src/a.txt:1", "action": "handle it"}]
        });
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
        assert!(
            !fx.must(&["status", "--json"]).json()["checkpoint_fix"]["open"].is_null(),
            "{}",
            fx.must(&["status", "--json"]).stdout
        );
        must_brief(&fx, &["brief", "K-1", "--role", "builder"], "builder");
        must_brief(&fx, &["brief", "K-1", "--role", "reviewer"], "reviewer");
        must_brief(
            &fx,
            &["brief", "K-1", "--role", "fix-designer"],
            "fix-designer",
        );
    }

    #[test]
    fn a_design_reviewer_brief_records_its_size_and_layers_in_an_event() {
        let fx = Fx::tiny_project();
        for l in ["project", "plan", "requirements"] {
            put(&fx, &format!("rules/{l}.md"), marker(l).as_bytes());
        }
        let (_, md) = brief_via(&fx, &["review", "brief", "plan"]).unwrap();
        assert_eq!(found(&md), vec!["project", "plan"]);
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["role"] == "design-reviewer")
            .unwrap();
        assert_eq!(ev["rules_layers"], serde_json::json!(["project", "plan"]));
        assert_eq!(
            ev["rules_bytes"].as_u64().unwrap() as usize,
            marker("project").len() + marker("plan").len()
        );
    }

    #[test]
    fn the_event_of_an_amendment_designer_brief_names_the_layers_it_carries() {
        let fx = Fx::new();
        fx.tiny();
        fx.must(&["amend", "open", "R-2", "--json"]);
        fill_layers(&fx);
        let (_, md) = brief_via(&fx, &["brief", "A-1", "--role", "designer"]).unwrap();
        assert_eq!(
            found(&md),
            vec!["organisation", "team", "project", "requirements"]
        );
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "brief.written" && e["subject"] == "A-1")
            .unwrap();
        assert_eq!(
            ev["rules_layers"],
            serde_json::json!(["organisation", "team", "project", "requirements"])
        );
        let want: usize = ["organisation", "team", "project", "requirements"]
            .iter()
            .map(|l| marker(l).len())
            .sum();
        assert_eq!(ev["rules_bytes"].as_u64().unwrap() as usize, want);
    }

    #[test]
    fn the_size_note_is_in_the_brief_and_in_no_terminal_output() {
        let fx = Fx::tiny_project();
        let big = format!("START {} FINISH", "x".repeat(9000));
        put(&fx, "rules/build.md", big.as_bytes());
        let o = fx.must(&["brief", "U-1", "--role", "builder", "--json"]);
        assert!(!o.all().contains("holds in full"), "{}", o.all());
        let md = std::fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
        assert!(md.contains("holds in full") && md.contains(&big));
    }

    #[test]
    fn after_the_installer_ran_every_layer_is_empty_and_no_brief_has_a_rule_section() {
        let fx = Fx::new_real();
        let p = fx.project();
        assert!(spacefiles::layer_rows(&p, SPACE).iter().all(|(_, e)| *e));
        for row in layers::TABLE {
            assert_eq!(spacefiles::brief_sections(&p, row.key), "", "{}", row.key);
        }
    }

    #[test]
    fn an_amendment_gets_the_layers_and_templates_of_the_stages_it_covers_only() {
        let fx = Fx::new();
        fx.tiny();
        fx.must(&["amend", "open", "R-2", "--json"]);
        fill_layers(&fx);
        put(&fx, "templates/requirement.md", b"REQ-TEMPLATE");
        put(&fx, "templates/unit.md", b"UNIT-TEMPLATE");
        put(&fx, "templates/component.md", b"COMP-TEMPLATE");
        let (_, designer) = brief_via(&fx, &["brief", "A-1", "--role", "designer"]).unwrap();
        let (_, reviewer) =
            brief_via(&fx, &["review", "brief", "amendment", "--subject", "A-1"]).unwrap();
        for md in [&designer, &reviewer] {
            assert_eq!(
                found(md),
                vec!["organisation", "team", "project", "requirements"]
            );
            assert!(md.contains("REQ-TEMPLATE"));
            assert!(!md.contains("UNIT-TEMPLATE") && !md.contains("COMP-TEMPLATE"));
        }
    }

    #[test]
    fn a_new_space_starts_with_no_template() {
        let fx = Fx::new();
        put(&fx, "templates/requirement.md", b"T");
        put(&fx, "rules/build.md", b"B");
        let changes = spacefiles::new_space_copy(&fx.project());
        assert!(!changes.is_empty());
        assert!(changes.iter().all(|c| !c.path.starts_with("templates/")));
        assert!(changes.iter().any(|c| c.path.contains("build")));
    }

    #[test]
    fn a_record_departing_from_the_template_is_put_and_one_missing_a_field_is_refused() {
        let fx = Fx::new();
        put(&fx, "templates/requirement.md", b"# Title\n## Acceptance\n");
        let o = fx.put(
            "requirement",
            "kind=\"requirement\"\ntitle=\"Free form\"\nacceptance=[\"a\"]\n",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let o = fx.put("requirement", "kind=\"requirement\"\n");
        assert_ne!(o.code, 0, "{}", o.all());
    }

    #[test]
    fn a_template_changes_no_page_and_no_brief_other_than_its_own_part() {
        let fx = Fx::tiny_project();
        // The page's build time moves on when the two builds fall in different seconds; it is not content.
        let page = |fx: &Fx| {
            let mut v = fx.must(&["view", "gate", "requirements"]).json();
            v.as_object_mut().unwrap().remove("built_at");
            v
        };
        let view_before = page(&fx);
        let builder_before = spacefiles::brief_sections(&fx.project(), "builder");
        let plan_before = spacefiles::brief_sections(&fx.project(), "designer:plan");
        put(&fx, "templates/requirement.md", b"# Title\n");
        assert_eq!(view_before, page(&fx));
        let p = fx.project();
        assert_eq!(builder_before, spacefiles::brief_sections(&p, "builder"));
        assert_eq!(plan_before, spacefiles::brief_sections(&p, "designer:plan"));
        let own = spacefiles::brief_sections(&p, "designer:requirements");
        assert!(own.contains("# Title"));
    }

    #[test]
    fn the_gate_view_lists_the_document_a_record_names_and_marks_a_missing_one() {
        let fx = Fx::new();
        put(&fx, "documents/notes.md", b"# notes\n");
        let o = fx.put(
            "requirement",
            "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Rests on a note\"\nacceptance=[\"as in documents/notes.md\"]\n",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let o = fx.put(
            "requirement",
            "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"Rests on a gone file\"\nacceptance=[\"as in documents/gone.md\"]\n",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let o = fx.put(
            "requirement",
            "id=\"R-3\"\nkind=\"requirement\"\ntitle=\"Names none\"\nacceptance=[\"plain\"]\n",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let v = fx.must(&["view", "gate", "requirements"]).json();
        let row_text = |id: &str| -> String {
            let rows = v["sections"][0]["rows"].as_array().unwrap();
            let r = rows.iter().find(|r| r["id"] == id).unwrap();
            serde_json::to_string(&r["body"]).unwrap()
        };
        let read = format!(
            "documents/notes.md ({})",
            bf::strings::t("page.gate.document.read", &[])
        );
        let missing = format!(
            "documents/gone.md ({})",
            bf::strings::t("page.gate.document.missing", &[])
        );
        assert!(row_text("R-1").contains(&read), "{v}");
        assert!(row_text("R-2").contains(&missing), "{v}");
        assert!(!row_text("R-3").contains("documents/"));
    }

    #[test]
    fn the_plain_output_of_roles_show_is_text_lines() {
        let fx = Fx::new();
        let o = fx.must(&["roles", "show", "builder"]);
        assert!(!o.stdout.trim_start().starts_with('{'), "{}", o.stdout);
        assert!(o.stdout.contains("Build layer"), "{}", o.stdout);
        assert!(o.stdout.contains("guidance"), "{}", o.stdout);
    }

    #[test]
    fn the_skills_hold_the_two_sentences() {
        let dir = env!("CARGO_MANIFEST_DIR");
        let read = |f: &str| {
            std::fs::read_to_string(
                std::path::Path::new(dir)
                    .join("../../harness/claude/skills")
                    .join(f),
            )
            .unwrap()
        };
        assert!(read("design-requirements/SKILL.md")
            .contains("A record that rests on a knowledge document of the space names that document's file in its text."));
        assert!(read("review-design/SKILL.md").contains(
            "A departure from a space's output template may be filed as a finding. It is never a reason for the engine to refuse."
        ));
    }
}
