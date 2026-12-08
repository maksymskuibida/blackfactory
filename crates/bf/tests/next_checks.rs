//! U-33: the next step follows the check settings. It does not ask for a check the human switched
//! off, and it offers a close only when the engine would accept it.

mod common;
use common::Fx;

#[allow(clippy::module_inception)]
mod next_checks {
    use super::*;

    fn two_units_landed(fx: &Fx) {
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        fx.build_unit(
            "U-1",
            "src/hello.txt",
            "X-1",
            &["test", "-f", "src/hello.txt"],
        );
        fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
    }

    fn asked(n: &serde_json::Value) -> Vec<String> {
        n["directives"][0]["checks"]
            .as_array()
            .unwrap_or_else(|| panic!("no checks asked for: {n}"))
            .iter()
            .map(|c| c.as_str().unwrap().to_string())
            .collect()
    }

    /// The checkpoint review reports one finding and its fix is aborted: the review has reported (R-36).
    fn review_reported(fx: &Fx) {
        fx.must(&["brief", "K-1", "--role", "reviewer"]);
        let body = serde_json::json!({"areas": [{"area": "the files", "how": "read"}], "confirmed": [], "findings": [
        {"title": "no edge case", "severity": "high", "where": "src/hello.txt:1", "action": "handle it"}]});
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
        fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    }

    #[test]
    fn the_next_step_does_not_ask_for_a_check_the_human_switched_off() {
        let fx = Fx::with_checks();
        two_units_landed(&fx);
        let n = fx.must(&["next", "--json"]).json();
        // Every named check is on, the review included: the review reports before the verifier starts (R-36).
        assert_eq!(n["directives"][0]["action"], "review-checkpoint", "{n}");
        assert!(
            n["directives"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["action"] != "run-checkpoint-checks"),
            "{n}"
        );
        fx.run_checks_all_off();
        let n = fx.must(&["next", "--json"]).json();
        assert_eq!(n["directives"][0]["action"], "run-checkpoint-checks", "{n}");
        assert_eq!(asked(&n), vec!["X-3".to_string()], "{n}");
    }

    #[test]
    fn once_the_review_has_reported_the_verifier_is_asked_for_every_named_check_that_is_on() {
        let fx = Fx::with_checks();
        two_units_landed(&fx);
        review_reported(&fx);
        let n = fx.must(&["next", "--json"]).json();
        let v = n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["action"] == "run-checkpoint-checks")
            .unwrap_or_else(|| panic!("no verifier directive: {n}"));
        let asked: Vec<&str> = v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c.as_str())
            .collect();
        // The accessibility check is asked for too (X-92).
        assert!(asked.contains(&"X-92"), "{n}");
    }

    #[test]
    fn the_next_step_offers_the_close_only_when_the_engine_would_accept_it() {
        let fx = Fx::with_checks();
        two_units_landed(&fx);
        fx.run_checks_all_off();
        fx.must_in(
            &fx.work("K-1"),
            &[
                "evidence",
                "run",
                "X-3",
                "--",
                "ls",
                "src/hello.txt",
                "src/bye.txt",
            ],
        );
        let n = fx.must(&["next", "--json"]).json();
        assert_eq!(n["directives"][0]["action"], "close-checkpoint", "{n}");
        // What was offered is accepted.
        fx.must(&["checkpoint", "close", "K-1"]);
    }

    #[test]
    fn an_on_check_without_a_receipt_still_holds_a_requirement_the_off_checks_also_prove() {
        let fx = Fx::with_checks();
        two_units_landed(&fx);
        // Everything named is off, X-3 is on and has no receipt: R-1 is also proven by the off checks,
        // yet the close is held by X-3.
        fx.run_checks_all_off();
        let o = fx.refused(&["checkpoint", "close", "K-1"]);
        assert!(o.stderr.contains("X-3"), "{}", o.stderr);
    }

    #[test]
    fn a_requirement_proven_only_by_switched_off_checks_does_not_hold_the_close() {
        let fx = Fx::with_checks();
        fx.tiny();
        // X-3 no longer proves R-1: only the named checks (all off) do.
        let f = fx.root.join("x3.toml");
        std::fs::write(&f, "id=\"X-3\"\nkind=\"check\"\ntitle=\"Both files\"\nhow=\"command\"\ncommand=\"ls src/hello.txt src/bye.txt\"\nproves=[\"R-2\",\"C-1\"]\nscope=\"checkpoint\"\n").unwrap();
        let o = fx.bf(&[
            "record",
            "put",
            "check",
            "--file",
            f.to_str().unwrap(),
            "--replace",
        ]);
        assert_eq!(o.code, 0, "{}", o.all());
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        fx.build_unit(
            "U-1",
            "src/hello.txt",
            "X-1",
            &["test", "-f", "src/hello.txt"],
        );
        fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
        fx.run_checks_all_off();
        fx.must_in(
            &fx.work("K-1"),
            &[
                "evidence",
                "run",
                "X-3",
                "--",
                "ls",
                "src/hello.txt",
                "src/bye.txt",
            ],
        );
        fx.must(&["checkpoint", "close", "K-1"]);
    }

    /// C-10: every step for the human in `bf next` is built under a kind of the wait registry and carries
    /// the sentence of that kind, and `bf waiting` lists it.
    #[test]
    fn every_human_step_of_the_next_command_is_listed_under_its_kind() {
        let fx = Fx::with_checks();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.human("yes, make this a test run with simulated approvals");
        fx.must(&[
            "test-mode",
            "grant",
            "--quote",
            "yes, make this a test run with simulated approvals",
        ]);
        fx.must(&["run", "start"]);
        let n = fx.must(&["next", "--json"]).json();
        let human: Vec<&serde_json::Value> = n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["role"] == "human" && d["info"] != true)
            .collect();
        assert!(!human.is_empty(), "{n}");
        let w = fx.must(&["waiting", "--json"]).json();
        for d in human {
            let kind = d["wait_kind"]
                .as_str()
                .unwrap_or_else(|| panic!("no kind: {d}"));
            assert!(bf::waits::Kind::from_name(kind).is_some(), "{kind}");
            assert!(
                w["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["kind"] == kind && e["sentence"] == d["step"]),
                "no entry with the sentence of {d} in {w}"
            );
        }
    }

    /// F-960: a high finding of the checkpoint review whose fix was aborted is a step of the kind
    /// `findings`, and `bf waiting` and `bf status` list it as `bf next` gives it.
    #[test]
    fn the_findings_to_decide_are_listed_as_bf_next_gives_them() {
        let fx = Fx::with_checks();
        two_units_landed(&fx);
        review_reported(&fx);
        let n = fx.must(&["next", "--json"]).json();
        let steps: Vec<&serde_json::Value> = n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["role"] == "human" && d["info"] != true)
            .collect();
        assert!(
            steps.iter().any(|d| d["wait_kind"] == "findings"),
            "no step of the kind findings: {n}"
        );
        let w = fx.must(&["waiting", "--json"]).json();
        let s = fx.must(&["status", "--json"]).json();
        for d in steps {
            for list in [&w["entries"], &s["waits"]] {
                assert!(
                    list.as_array().unwrap().iter().any(|e| {
                        e["kind"] == d["wait_kind"]
                            && e["thing"] == d["wait_thing"]
                            && e["sentence"] == d["step"]
                    }),
                    "no entry for {d}"
                );
            }
        }
    }
}
