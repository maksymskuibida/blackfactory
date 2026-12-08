//! U-32 (S-1, S-3, S-4, D-32, D-33, D-47): the data of the workspace page, the space page and the rules
//! page, validated against the view contract on a workspace with two spaces.

mod common;
use bf::events::{self, Event, Scope};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-pages-ws";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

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

fn new_space(fx: &Fx, name: &str, intent: &str) {
    let words = format!("Make a new space called {name}.");
    say(fx, &words);
    let o = bfs(fx, &["space", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = format!("Start the work {intent} in space {name}.");
    say(fx, &words);
    let o = bfs(
        fx,
        &["--space", name, "intent", "new", intent, "--quote", &words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn section<'a>(page: &'a Value, id: &str) -> &'a Value {
    page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no section {id}: {page}"))
}

fn has_section(page: &Value, id: &str) -> bool {
    page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == id)
}

fn view(fx: &Fx, kind: &str, arg: Option<&str>) -> Value {
    let mut a = vec!["view", kind];
    if let Some(x) = arg {
        a.push(x);
    }
    a.push("--json");
    let page = fx.must(&a).json();
    assert_contract(kind, &page);
    page
}

fn seed_proposal(fx: &Fx, space: &str, id: &str, text: &str) {
    events::append_to(
        &fx.project(),
        &Scope::Workspace,
        Event::new(
            "rule.proposed",
            json!({"space": space, "intent": "main", "round": 1, "id": id, "rule": id,
                "text": text, "hash": bf::util::sha256_hex(text.as_bytes()), "layer": "project",
                "findings": ["K-1:r1.1"], "touches": ""}),
        ),
    )
    .unwrap();
}

fn ws_event(fx: &Fx, kind: &str, data: Value) -> Value {
    events::append_to(&fx.project(), &Scope::Workspace, Event::new(kind, data)).unwrap()
}

fn intent_project(fx: &Fx, space: &str, intent: &str) -> bf::store::Project {
    let mut p = bf::store::Project::discover_in(&fx.root, space, intent).unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

fn rows_of(page: &Value, id: &str) -> Vec<Value> {
    section(page, id)["rows"].as_array().unwrap().clone()
}

fn row_of(page: &Value, sec: &str, id: &str) -> Value {
    rows_of(page, sec)
        .into_iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id} in {sec}: {page}"))
}

fn word(key: &str) -> String {
    bf::strings::t(key, &[])
}

fn new_intent(fx: &Fx, name: &str) {
    let words = format!("Start the {name} work.");
    say(fx, &words);
    let o = bfs(fx, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn ask_stage(fx: &Fx, intent: &str, title: &str) {
    let o = fx.bf(&[
        "--space", "default", "--intent", intent, "ask", "--stage", "idea", "--title", title,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn spend(fx: &Fx, intent: &str, cost: Option<f64>) {
    let p = intent_project(fx, "default", intent);
    let mut ev = json!({"unit": "U-9", "role": "builder"});
    if let Some(c) = cost {
        ev["cost"] = json!(c);
    }
    bf::events::append(&p, "unit.role-report", ev).unwrap();
}

fn set_cap(fx: &Fx, cap: &str, unknown_limit: Option<&str>) {
    let pol = fx.root.join("factory/policy.toml");
    let mut t = fs::read_to_string(&pol).unwrap();
    t = t.replacen("cap = 0.0", &format!("cap = {cap}"), 1);
    if let Some(u) = unknown_limit {
        t = t.replacen("[budget]\n", &format!("[budget]\nunknown_limit = {u}\n"), 1);
    }
    fs::write(&pol, t).unwrap();
    fx.must(&["policy", "diff"]);
    fx.human("Yes, I accept the new policy.");
    fx.must(&[
        "policy",
        "accept",
        "--quote",
        "Yes, I accept the new policy.",
    ]);
}

/// A workspace whose policy, accepted before any intent is made, sets the cap, and the intents of it.
fn under_cap(names: &[&str], cap: &str, unknown_limit: Option<&str>) -> Fx {
    let fx = Fx::new();
    set_cap(&fx, cap, unknown_limit);
    for n in names {
        new_intent(&fx, n);
    }
    fx
}

fn texts(v: &Value) -> String {
    v.to_string()
}

#[allow(clippy::module_inception)]
mod pages_workspace {
    use super::*;

    #[test]
    fn a_workspace_with_two_spaces_validates_and_lists_every_space_and_intent() {
        let fx = Fx::new();
        new_space(&fx, "other", "first");
        let page = view(&fx, "workspace", None);
        assert_eq!(page["kind"], "workspace");
        let spaces = section(&page, "spaces")["rows"].as_array().unwrap().clone();
        let names: Vec<&str> = spaces.iter().filter_map(|r| r["id"].as_str()).collect();
        assert!(
            names.contains(&"default") && names.contains(&"other"),
            "{names:?}"
        );
        let intents = section(&page, "intents")["rows"]
            .as_array()
            .unwrap()
            .clone();
        assert!(intents
            .iter()
            .any(|r| r["id"].as_str().unwrap().starts_with("other/")));
        assert!(page["page"]["as_of"].as_str().unwrap().len() > 3);
        assert_eq!(page["answer"]["how"], "chat");
    }

    #[test]
    fn an_intent_that_waits_has_a_row_with_its_space_and_intent_and_the_tag() {
        let fx = Fx::new();
        new_space(&fx, "other", "first");
        let o = fx.bf(&[
            "--space",
            "other",
            "--intent",
            "first",
            "ask",
            "--stage",
            "idea",
            "--title",
            "Which one?",
        ]);
        assert_eq!(o.code, 0, "{}", o.all());
        let page = view(&fx, "workspace", None);
        let rows = section(&page, "waiting")["rows"]
            .as_array()
            .unwrap()
            .clone();
        let row = rows
            .iter()
            .find(|r| {
                r["id"]
                    .as_str()
                    .is_some_and(|i| i.starts_with("other/first:"))
            })
            .unwrap_or_else(|| panic!("no row: {page}"));
        assert_eq!(row["needs_you"], true);
        assert!(!row["title"].as_str().unwrap().is_empty());
        assert_eq!(page["page"]["status"]["tone"], "wait");
        let waits = section(&page, "intents")["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "other/first")
            .unwrap()
            .clone();
        assert!(waits["tags"]
            .to_string()
            .contains(&bf::strings::t("page.intent.waits", &[])));
    }

    #[test]
    fn nothing_waiting_reads_clear_and_proposals_stand_apart_in_the_tone_for_information() {
        let fx = Fx::new();
        let w = fx.must(&["waiting", "--json"]).json();
        assert!(w["entries"].as_array().unwrap().is_empty(), "{w}");
        let page = view(&fx, "workspace", None);
        assert_eq!(page["page"]["status"]["tone"], "ok");
        assert_eq!(
            page["page"]["status"]["text"],
            bf::strings::t("page.workspace.status.clear", &[])
        );
        assert_eq!(
            section(&page, "waiting")["rows"][0]["title"],
            bf::strings::t("page.workspace.waiting.none", &[])
        );
        assert!(!has_section(&page, "proposals"));
        assert!(!has_section(&page, "space_changes"));
        seed_proposal(&fx, "default", "P-1", "Name every export.");
        let w = fx.must(&["waiting", "--json"]).json();
        assert!(w["entries"].as_array().unwrap().is_empty(), "{w}");
        let page = view(&fx, "workspace", None);
        assert_eq!(page["page"]["status"]["tone"], "info");
        assert_eq!(
            page["page"]["status"]["text"],
            bf::strings::t("page.workspace.status.proposals", &[])
        );
        let rows = section(&page, "proposals")["rows"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(rows.len(), 1);
        assert!(rows[0]["needs_you"].is_null());
    }

    #[test]
    fn the_space_page_validates_and_carries_the_eight_sections_and_its_context() {
        let fx = Fx::new();
        new_space(&fx, "other", "first");
        let page = view(&fx, "space", Some("other"));
        assert_eq!(page["id"], "space-other");
        assert_eq!(page["page"]["context"][0]["value"], "other");
        for id in [
            "policy",
            "budget",
            "intents",
            "change",
            "rules",
            "templates",
            "documents",
            "code",
            "decisions",
        ] {
            assert!(has_section(&page, id), "no section {id}");
        }
        assert_eq!(section(&page, "rules")["rows"].as_array().unwrap().len(), 9);
        assert!(page["sections"]
            .to_string()
            .contains(&bf::strings::t("page.space.budget.no_cap", &[])));
        // The default space reads too.
        view(&fx, "space", None);
        let o = fx.bf(&["view", "space", "nowhere", "--json"]);
        assert_ne!(o.code, 0);
    }

    #[test]
    fn the_rules_page_shows_a_proposal_whole_with_its_findings_in_the_page() {
        let fx = Fx::new();
        let empty = view(&fx, "rules", None);
        assert_eq!(empty["page"]["status"]["tone"], "ok");
        seed_proposal(&fx, "default", "P-1", "Name every export. It helps.");
        let page = view(&fx, "rules", None);
        assert_eq!(page["id"], "rules-default");
        let row = &section(&page, "proposed")["rows"][0];
        assert_eq!(row["id"], "P-1");
        assert_eq!(row["title"], "Name every export");
        assert_eq!(row["needs_you"], true);
        assert_eq!(row["body"][0]["text"], "Name every export. It helps.");
        assert_eq!(row["picks"].as_array().unwrap().len(), 2);
        // The finding is a line of the body and a qualified chip.
        assert!(row["body"].to_string().contains("main:K-1:r1.1"), "{row}");
        assert!(row["refs"].to_string().contains("main:K-1:r1.1"));
        assert_eq!(page["answer"]["how"], "chat");
        for l in bf::spacefiles::LAYERS {
            assert!(has_section(&page, &format!("layer-{l}")));
        }
    }

    // ---- F-1136: no context of a session on a page of no intent (D-32) ----

    fn none_session(fx: &Fx, args: &[&str]) -> Out {
        fx.bf_env(&fx.root, args, "", &[("BF_SESSION", "sess-no-intent")])
    }

    #[test]
    fn the_three_pages_validate_with_no_intent_in_hand_and_carry_no_intent() {
        let fx = Fx::new();
        for kind in ["workspace", "space", "rules"] {
            let o = none_session(&fx, &["view", kind, "--json"]);
            assert_eq!(o.code, 0, "{kind}: {}", o.all());
            let page = o.json();
            assert_contract(kind, &page);
            assert!(page.get("intent").is_none(), "{kind}: {page}");
            if kind == "workspace" {
                assert!(page.get("space").is_none(), "{page}");
            } else {
                assert_eq!(page["space"], "default", "{page}");
            }
        }
    }

    #[test]
    fn a_session_tied_to_an_intent_writes_no_current_intent_into_the_pages() {
        let fx = Fx::new();
        new_intent(&fx, "alpha");
        for kind in ["workspace", "space", "rules"] {
            let o = fx.bf(&[
                "--space", "default", "--intent", "alpha", "view", kind, "--json",
            ]);
            assert_eq!(o.code, 0, "{kind}: {}", o.all());
            let page = o.json();
            assert_contract(kind, &page);
            assert!(page.get("intent").is_none(), "{kind}: {page}");
            if kind == "workspace" {
                assert!(page.get("space").is_none(), "{page}");
            }
            // The session that made the intent is tied to it and reads the same.
            let o = bfs(&fx, &["view", kind, "--json"]);
            assert_eq!(o.code, 0, "{kind}: {}", o.all());
            let page = o.json();
            assert_contract(kind, &page);
            assert!(page.get("intent").is_none(), "{kind}: {page}");
            if kind == "workspace" {
                assert!(page.get("space").is_none(), "{page}");
            }
        }
    }

    #[test]
    fn the_three_pages_are_drawn_with_no_intent_in_hand() {
        let fx = Fx::new();
        let tpl = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../views/templates/page.html");
        for kind in ["workspace", "space", "rules"] {
            let out = fx.root.join(format!("out-{kind}.html"));
            let o = none_session(
                &fx,
                &[
                    "render",
                    kind,
                    "--template",
                    tpl.to_str().unwrap(),
                    "--out",
                    out.to_str().unwrap(),
                ],
            );
            assert_eq!(o.code, 0, "{kind}: {}", o.all());
            let html = fs::read_to_string(&out).unwrap();
            assert!(html.contains("id=\"bf-data\">"), "{kind}");
        }
    }

    // ---- S-1 states ----

    #[test]
    fn a_hold_is_one_row_and_each_stopped_intent_is_counted_and_no_withheld_step_has_a_row() {
        let fx = under_cap(&["alpha", "beta"], "1.0", None);
        ask_stage(&fx, "alpha", "Which greeting?");
        spend(&fx, "alpha", Some(2.0));
        let w = fx.must(&["waiting", "--json"]).json();
        let hold = w["holds"][0].clone();
        assert_eq!(hold["kind"], "budget_cap", "{w}");
        let stopped = hold["intents"].as_array().unwrap().len();
        assert!(stopped >= 2, "{w}");
        let page = view(&fx, "workspace", None);
        let rows = rows_of(&page, "waiting");
        let holds: Vec<&Value> = rows.iter().filter(|r| r["id"] == "default").collect();
        assert_eq!(holds.len(), 1, "{page}");
        assert_eq!(holds[0]["title"], hold["sentence"], "{page}");
        let refs = holds[0]["refs"].to_string();
        for i in ["alpha", "beta"] {
            assert!(refs.contains(i), "{refs}");
        }
        assert!(texts(&holds[0]["body"]).contains("2.00"), "{}", holds[0]);
        // The question of alpha is withheld by the hold: it has no row of its own.
        assert!(
            !rows.iter().any(|r| r["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("default/alpha:"))),
            "{page}"
        );
        assert_eq!(
            page["page"]["status"]["text"],
            bf::strings::t(
                "page.workspace.status.waits",
                &[("count", &w["entries"].as_array().unwrap().len().to_string())]
            )
        );
        assert!(w["entries"].as_array().unwrap().len() >= stopped, "{w}");
        // The space's row carries the tag of a space stopped at its cap.
        let space_row = row_of(&page, "spaces", "default");
        assert!(texts(&space_row["tags"]).contains(&word("page.space.tag.stopped")));
        // The intent rows of the stopped intents wait.
        let alpha = row_of(&page, "intents", "default/alpha");
        assert!(texts(&alpha["tags"]).contains(&word("page.intent.waits")));
    }

    #[test]
    fn a_hold_for_unknown_costs_has_its_own_title_with_the_number_and_the_limit_and_no_cap_wording()
    {
        let fx = under_cap(&["alpha", "beta"], "100.0", Some("1"));
        spend(&fx, "alpha", None);
        spend(&fx, "beta", None);
        let w = fx.must(&["waiting", "--json"]).json();
        let hold = w["holds"][0].clone();
        assert_eq!(hold["cause"], "unknown", "{w}");
        let page = view(&fx, "workspace", None);
        let rows = rows_of(&page, "waiting");
        let row = rows.iter().find(|r| r["id"] == "default").unwrap();
        assert_eq!(row["title"], hold["sentence"]);
        assert!(row["title"].as_str().unwrap().contains("unknown_limit"));
        let body = texts(&row["body"]);
        let line = bf::strings::t(
            "page.waits.hold.unknown",
            &[("unknown", "2"), ("limit", "1")],
        );
        assert!(body.contains(&line), "{body}");
        assert!(!body.contains("Spent"), "{body}");
        assert!(!texts(&row["title"]).contains("at its budget cap"), "{row}");
        let space_row = row_of(&page, "spaces", "default");
        assert!(texts(&space_row["tags"]).contains(&word("page.space.tag.stopped")));
    }

    #[test]
    fn an_entry_of_a_kind_with_no_word_has_a_title_and_no_tag_and_is_counted() {
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        let env = [("BF_TEST_EXTRA_KIND", "1"), ("BF_TEST_NO_PAGE_WORD", "1")];
        let w = fx.bf_env(&fx.root, &["waiting", "--json"], "", &env).json();
        let n = w["entries"].as_array().unwrap().len();
        let o = fx.bf_env(&fx.root, &["view", "workspace", "--json"], "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        let page = o.json();
        assert_contract("workspace", &page);
        let rows = rows_of(&page, "waiting");
        let row = rows
            .iter()
            .find(|r| r["id"].as_str().is_some_and(|i| i.ends_with(":probe-1")))
            .unwrap_or_else(|| panic!("{page}"));
        assert!(!row["title"].as_str().unwrap().is_empty(), "{row}");
        assert_eq!(row["tags"].as_array().unwrap().len(), 0, "{row}");
        assert_eq!(
            page["page"]["status"]["text"],
            bf::strings::t("page.workspace.status.waits", &[("count", &n.to_string())])
        );
        // With the word in place the same row carries its tag.
        let env = [("BF_TEST_EXTRA_KIND", "1")];
        let page = fx
            .bf_env(&fx.root, &["view", "workspace", "--json"], "", &env)
            .json();
        let row = rows_of(&page, "waiting")
            .into_iter()
            .find(|r| r["id"].as_str().is_some_and(|i| i.ends_with(":probe-1")))
            .unwrap();
        assert_eq!(row["tags"][0]["text"], "test probe", "{row}");
    }

    #[test]
    fn a_change_of_a_spaces_files_alone_reads_in_the_pill_the_section_and_the_spaces_row() {
        let fx = Fx::new();
        ws_event(
            &fx,
            "space.edit.listed",
            json!({"space": "default", "change": "c1", "paths": ["rules/a.md", "docs/b.md"]}),
        );
        let page = view(&fx, "workspace", None);
        assert_eq!(page["page"]["status"]["tone"], "info");
        assert_eq!(
            page["page"]["status"]["text"],
            bf::strings::t("page.workspace.status.space_changes", &[])
        );
        assert_eq!(
            rows_of(&page, "waiting")[0]["title"],
            bf::strings::t("page.workspace.waiting.none", &[])
        );
        assert!(!has_section(&page, "proposals"));
        let row = row_of(&page, "space_changes", "default");
        assert!(row["needs_you"].is_null(), "{row}");
        let space_row = row_of(&page, "spaces", "default");
        assert!(texts(&space_row["tags"]).contains(&word("page.space.tag.change_waits")));
    }

    #[test]
    fn archived_intents_and_spaces_stand_in_the_folded_group_and_not_among_the_live_ones() {
        let fx = Fx::new();
        new_space(&fx, "old", "first");
        ws_event(&fx, "space.archived", json!({"space": "old"}));
        ws_event(
            &fx,
            "intent.archived",
            json!({"space": "old", "intent": "first"}),
        );
        let page = view(&fx, "workspace", None);
        let archived = section(&page, "archived");
        assert_eq!(archived["open"], false);
        let space = row_of(&page, "archived", "old");
        assert!(texts(&space["tags"]).contains(&word("page.space.status.archived")));
        let intent = row_of(&page, "archived", "old/first");
        assert!(texts(&intent["tags"]).contains(&word("page.intent.state.archived")));
        assert!(!rows_of(&page, "spaces").iter().any(|r| r["id"] == "old"));
        assert!(!rows_of(&page, "intents")
            .iter()
            .any(|r| r["id"] == "old/first"));
    }

    // ---- S-3 states ----

    #[test]
    fn a_space_at_its_cap_reads_stopped_with_a_full_meter() {
        let fx = under_cap(&["alpha"], "1.0", None);
        spend(&fx, "alpha", Some(2.0));
        let page = view(&fx, "space", None);
        assert_eq!(
            page["page"]["status"]["text"],
            word("page.space.status.stopped")
        );
        assert_eq!(page["page"]["status"]["tone"], "wait");
        let budget = section(&page, "budget");
        let meter = &budget["blocks"][0];
        assert_eq!(meter["value"], meter["max"], "{budget}");
        assert_eq!(
            row_of(&page, "budget", "stopped")["title"],
            word("page.space.budget.stopped")
        );
    }

    #[test]
    fn a_space_held_for_unknown_costs_reads_so_with_a_meter_that_is_not_full() {
        let fx = under_cap(&["alpha", "beta"], "100.0", Some("1"));
        spend(&fx, "alpha", None);
        spend(&fx, "beta", None);
        let page = view(&fx, "space", None);
        assert_eq!(
            page["page"]["status"]["text"],
            word("page.space.status.held_unknown")
        );
        let budget = section(&page, "budget");
        let meter = &budget["blocks"][0];
        assert!(
            meter["value"].as_f64().unwrap() < meter["max"].as_f64().unwrap(),
            "{budget}"
        );
        let line = bf::strings::t(
            "page.space.budget.held_unknown",
            &[("unknown", "2"), ("limit", "1")],
        );
        assert_eq!(row_of(&page, "budget", "stopped")["title"], line);
        assert!(!texts(budget).contains(&word("page.space.budget.stopped")));
    }

    #[test]
    fn a_policy_that_waits_reads_in_the_pill_and_has_its_row_in_the_filter() {
        let fx = Fx::new();
        let pol = fx.root.join("factory/policy.toml");
        let t = fs::read_to_string(&pol).unwrap();
        fs::write(&pol, t.replacen("cap = 0.0", "cap = 3.0", 1)).unwrap();
        let page = view(&fx, "space", None);
        assert_eq!(
            page["page"]["status"]["text"],
            word("page.space.status.policy")
        );
        let row = row_of(&page, "policy", "policy-waits");
        assert_eq!(row["needs_you"], true);
        assert!(texts(&row["tags"]).contains(&word("page.space.tag.policy_waits")));
    }

    #[test]
    fn a_change_that_waits_lists_its_files_with_tags_and_is_part_of_the_filter() {
        let fx = Fx::new();
        ws_event(
            &fx,
            "space.edit.listed",
            json!({"space": "default", "change": "c1",
                "paths": ["rules/a.md", "docs/b.md"],
                "files": {"rules/a.md": "new", "docs/b.md": "deleted"}}),
        );
        let page = view(&fx, "space", None);
        assert_eq!(
            page["page"]["status"]["text"],
            word("page.space.status.change_waits")
        );
        assert_eq!(page["page"]["status"]["tone"], "info");
        let change = row_of(&page, "change", "change");
        assert_eq!(change["needs_you"], true);
        assert!(texts(&change["body"]).contains(&word("page.space.change.hint")));
        let a = row_of(&page, "change", "rules/a.md");
        assert_eq!(a["tags"][0]["text"], word("page.space.change.kind.new"));
        let b = row_of(&page, "change", "docs/b.md");
        assert_eq!(b["tags"][0]["text"], word("page.space.change.kind.deleted"));
        // The line of the file is no code block joined with its word.
        assert!(!texts(&change["body"]).contains("[New]"));
    }

    #[test]
    fn writes_put_back_are_listed_with_their_tags_and_leave_the_pill_unchanged() {
        let fx = Fx::new();
        for (path, word_, found) in [
            ("rules/project.md", "changed", ""),
            ("docs/b.md", "deleted", ""),
            ("rules", "link", "link_folder"),
        ] {
            ws_event(
                &fx,
                "space.edit.put_back",
                json!({"space": "default", "path": path, "word": word_, "found": found,
                    "hash": "", "size": 5}),
            );
        }
        let page = view(&fx, "space", None);
        assert_eq!(page["page"]["status"]["tone"], "ok");
        let rows = rows_of(&page, "put_back");
        assert_eq!(rows.len(), 3, "{page}");
        let kinds: Vec<String> = rows
            .iter()
            .map(|r| r["tags"][0]["text"].as_str().unwrap().to_string())
            .collect();
        assert!(
            kinds.contains(&word("page.put_back.kind.changed")),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&word("page.put_back.kind.deleted")),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&word("page.put_back.kind.link")),
            "{kinds:?}"
        );
        assert!(rows.iter().all(|r| r["needs_you"].is_null()));
        assert!(texts(&rows[0]["body"]).contains("bf space show --put-back"));
        assert!(texts(&rows[0]["body"]).contains(&word("page.put_back.text_removed")));
        assert_eq!(
            section(&page, "put_back")["hint"],
            word("page.put_back.hint")
        );
    }

    #[test]
    fn sessions_of_no_intent_with_an_unknown_cost_show_the_spend_known_and_the_word_for_unknown() {
        let fx = Fx::new();
        for (delta, unknown) in [(1.5, false), (0.5, false), (0.0, true)] {
            ws_event(
                &fx,
                "cost.recorded",
                json!({"space": "default", "what": "session", "delta": delta,
                    "counts_unknown": unknown, "was_unknown": false}),
            );
        }
        let page = view(&fx, "space", None);
        let row = row_of(&page, "budget", "no-intent");
        let meta = row["meta"].as_str().unwrap();
        assert!(meta.contains("2.00"), "{meta}");
        assert!(meta.contains(&word("page.cost.unknown")), "{meta}");
        let line = row_of(&page, "budget", "unknown");
        assert!(line["meta"]
            .as_str()
            .unwrap()
            .contains(&word("page.cost.unknown")));
        assert!(line["meta"].as_str().unwrap().contains('1'));
    }

    #[test]
    fn an_archived_space_reads_archived_with_the_line_to_unarchive() {
        let fx = Fx::new();
        new_space(&fx, "old", "first");
        ws_event(&fx, "space.archived", json!({"space": "old"}));
        let page = view(&fx, "space", Some("old"));
        assert_eq!(
            page["page"]["status"]["text"],
            word("page.space.status.archived")
        );
        assert_eq!(
            row_of(&page, "archived", "archived")["title"],
            word("page.space.archived.note")
        );
    }

    #[test]
    fn the_decisions_of_a_space_have_unique_ids_and_qualified_finding_ids_and_no_wrong_link() {
        let fx = Fx::new();
        new_space(&fx, "other", "first");
        let page = view(&fx, "space", Some("other"));
        let rows = rows_of(&page, "decisions");
        let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "{ids:?}");
        assert!(rows.len() >= 2, "{page}");
        for r in &rows {
            assert_ne!(r["href"], "index.html", "{r}");
        }
        assert!(ids.iter().all(|i| i.starts_with("decision-")), "{ids:?}");
    }

    #[test]
    fn a_decision_of_an_intent_log_is_qualified_linked_to_its_intent_and_never_shares_a_row_id() {
        shared_sequence_case("first");
    }

    #[test]
    fn an_intent_named_workspace_never_shares_a_row_id_with_the_workspace_log() {
        shared_sequence_case("workspace");
    }

    fn shared_sequence_case(name: &str) {
        let fx = Fx::new();
        new_space(&fx, "other", name);
        let ws = fx.project();
        // A message and a decision in the workspace log.
        let turn = events::append_many_at(
            &ws,
            events::Place::Workspace,
            vec![(
                "human.turn".to_string(),
                json!({"text": "Decline P-8.", "space": "other", "intent": "", "session": SESSION}),
            )],
        )
        .unwrap();
        let ws_turn = turn[0]["seq"].as_u64().unwrap();
        let ws_dec = ws_event(
            &fx,
            "rule.declined",
            json!({"space": "other", "turn": ws_turn, "quote": "Decline P-8.", "id": "P-8",
                "rule": "P-8", "findings": ["F-1"]}),
        );
        // The same message and decision in the log of the intent, at the same sequence numbers.
        let scope = Scope::Intent {
            space: "other".into(),
            intent: name.into(),
        };
        let q = intent_project(&fx, "other", name);
        let mut seq = 0;
        while seq + 1 < ws_turn {
            let e = events::append_to(&ws, &scope, Event::new("message.used", json!({}))).unwrap();
            seq = e["seq"].as_u64().unwrap();
            assert!(
                seq < ws_turn + 50,
                "the intent log ran past the workspace log"
            );
        }
        let t = events::append(
            &q,
            "human.turn",
            json!({"text": "Decline P-7.", "space": "other", "intent": name, "session": SESSION}),
        )
        .unwrap();
        let it = t["seq"].as_u64().unwrap();
        let in_dec = events::append_to(
            &ws,
            &scope,
            Event::new(
                "rule.declined",
                json!({"space": "other", "turn": it, "quote": "Decline P-7.", "id": "P-7",
                    "rule": "P-7", "findings": ["F-1"]}),
            ),
        )
        .unwrap();
        assert_eq!(
            in_dec["seq"], ws_dec["seq"],
            "the two logs must share a sequence number"
        );
        // The intent's index page is recorded, so a row of its log can lead there.
        events::append(
            &q,
            "page.published",
            json!({"name": "index", "url": format!("file:///pages/{name}/index.html")}),
        )
        .unwrap();
        let page = view(&fx, "space", Some("other"));
        let rows = rows_of(&page, "decisions");
        let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "{ids:?}");
        let seq = in_dec["seq"].as_u64().unwrap();
        let from_intent = row_of(&page, "decisions", &format!("decision-{name}:{seq}"));
        let from_ws = row_of(&page, "decisions", &format!("decision-workspace-{seq}"));
        // The intent's ids are written with the intent in front (D-47).
        let body = texts(&from_intent["body"]);
        assert!(body.contains(&format!("{name}:P-7")), "{body}");
        assert!(body.contains(&format!("{name}:F-1")), "{body}");
        // It leads to that intent's index page; the workspace's own decision leads nowhere.
        let href = from_intent["href"].as_str().unwrap();
        assert!(href.contains(&format!("/{name}/index.html")), "{href}");
        assert!(
            from_ws.get("href").is_none() || from_ws["href"].is_null(),
            "{from_ws}"
        );
        let body = texts(&from_ws["body"]);
        assert!(body.contains("P-8"), "{body}");
        assert!(!body.contains(&format!("{name}:")), "{body}");
    }

    // ---- S-4 states ----

    fn propose(fx: &Fx, id: &str, text: &str, touches: &str, round: u64, findings: &[&str]) {
        ws_event(
            fx,
            "rule.proposed",
            json!({"space": "default", "intent": "alpha", "round": round, "id": id, "rule": id,
                "text": text, "hash": bf::util::sha256_hex(text.as_bytes()), "layer": "project",
                "findings": findings, "touches": touches}),
        );
    }

    #[test]
    fn what_a_proposal_touches_is_shown_as_the_proposer_wrote_it() {
        let fx = Fx::new();
        propose(&fx, "P-1", "Name every export.", "none", 1, &[]);
        propose(&fx, "P-2", "Keep lines short.", "the record D-47.", 1, &[]);
        propose(&fx, "P-3", "Say why.", "P-9", 1, &[]);
        propose(&fx, "P-4", "Be kind.", "NONE", 1, &[]);
        let page = view(&fx, "rules", None);
        let body = |id: &str| texts(&row_of(&page, "proposed", id)["body"]);
        let none = word("page.rules.touches.none");
        assert!(body("P-1").contains(&none));
        assert!(body("P-4").contains(&none));
        let said = bf::strings::t("page.rules.touches.text", &[("text", "the record D-47.")]);
        assert!(body("P-2").contains(&said), "{}", body("P-2"));
        assert!(!body("P-2").contains("It touches the record"));
        // P-9 is no rule in force: it is the proposer's text, not a rule.
        let said = bf::strings::t("page.rules.touches.text", &[("text", "P-9")]);
        assert!(body("P-3").contains(&said), "{}", body("P-3"));
    }

    #[test]
    fn a_proposal_touching_a_rule_in_force_names_that_rule() {
        let fx = Fx::new();
        propose(&fx, "P-1", "Name every export.", "none", 1, &[]);
        ws_event(
            &fx,
            "rule.accepted",
            json!({"space": "default", "rule": "P-1", "layer": "project", "quote": "yes",
                "message": "Yes, accept P-1.", "hash": ""}),
        );
        propose(&fx, "P-2", "Name every import.", "P-1", 1, &[]);
        let page = view(&fx, "rules", None);
        let body = texts(&row_of(&page, "proposed", "P-2")["body"]);
        assert!(
            body.contains(&bf::strings::t("page.rules.touches.rule", &[("id", "P-1")])),
            "{body}"
        );
    }

    #[test]
    fn the_origin_of_a_round_comes_from_the_log() {
        let fx = Fx::new();
        new_intent(&fx, "alpha");
        let p = intent_project(&fx, "default", "alpha");
        bf::events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
        bf::events::append(&p, "rule.round", json!({"round": 1, "findings": []})).unwrap();
        bf::events::append(&p, "run.stop", json!({})).unwrap();
        bf::events::append(&p, "rule.round", json!({"round": 2, "findings": []})).unwrap();
        propose(&fx, "P-1", "First rule.", "none", 1, &["verifier:R-1"]);
        propose(&fx, "P-2", "Second rule.", "none", 2, &["K-1:r1.1"]);
        propose(&fx, "P-3", "Third rule.", "none", 7, &["K-1:r1.1"]);
        let page = view(&fx, "rules", None);
        let body = |id: &str| texts(&row_of(&page, "proposed", id)["body"]);
        // A checkpoint round whose findings are all verifier findings is still from the checkpoint.
        assert!(body("P-1").contains(&bf::strings::t(
            "page.rules.round.from_checkpoint",
            &[("intent", "alpha"), ("checkpoint", "K-1")]
        )));
        assert!(body("P-2").contains(&bf::strings::t(
            "page.rules.round.from_run_end",
            &[("intent", "alpha")]
        )));
        // A round the log does not show says nothing of where it came from.
        assert!(!body("P-3").contains("It came from"), "{}", body("P-3"));
    }

    #[test]
    fn a_finding_of_a_proposal_reads_with_the_word_of_how_it_ended() {
        let fx = Fx::new();
        new_intent(&fx, "alpha");
        let p = intent_project(&fx, "default", "alpha");
        bf::events::append(
            &p,
            "checkpoint.review.done",
            json!({"checkpoint": "K-1", "round": 1, "result": "findings",
                "findings": [{"severity": "high", "title": "Names are vague", "where": "a.rs",
                    "action": "rename"}]}),
        )
        .unwrap();
        propose(&fx, "P-1", "Name every export.", "none", 1, &["K-1:r1.1"]);
        let page = view(&fx, "rules", None);
        let row = row_of(&page, "proposed", "P-1");
        let line = bf::strings::t(
            "page.rules.findings.line",
            &[
                ("id", "alpha:K-1:r1.1"),
                ("title", "Names are vague"),
                ("state", &word("page.finding.state.open")),
            ],
        );
        assert!(texts(&row["body"]).contains(&line), "{row}");
    }

    #[test]
    fn decided_declined_and_retired_rules_stand_where_the_page_says() {
        let fx = Fx::new();
        for (id, text) in [
            ("P-1", "Keep it. Always."),
            ("P-2", "Drop it."),
            ("P-3", "Retire it."),
        ] {
            propose(&fx, id, text, "none", 1, &[]);
        }
        for id in ["P-1", "P-3"] {
            ws_event(
                &fx,
                "rule.accepted",
                json!({"space": "default", "rule": id, "layer": "project",
                    "quote": "accept it", "message": "Yes, accept it.", "hash": ""}),
            );
        }
        ws_event(
            &fx,
            "rule.declined",
            json!({"space": "default", "rule": "P-2", "quote": "no thanks",
                "message": "No, decline P-2."}),
        );
        ws_event(
            &fx,
            "rule.retired",
            json!({"space": "default", "rule": "P-3", "quote": "retire this",
                "message": "Retire P-3 now."}),
        );
        let page = view(&fx, "rules", None);
        assert_eq!(page["page"]["status"]["tone"], "ok");
        let facts = page["page"]["facts"].to_string();
        assert!(facts.contains("\"value\":\"1\""), "{facts}");
        // In force: P-1 under the project layer, with its day and whole text.
        let project = rows_of(&page, "layer-project");
        let p1 = project
            .iter()
            .find(|r| r["id"] == "P-1")
            .unwrap_or_else(|| panic!("{page}"));
        assert_eq!(p1["body"][0]["text"], "Keep it. Always.");
        assert!(!project.iter().any(|r| r["id"] == "P-3"), "{page}");
        // Closed: the declined one and the retired one, each with its quoted words.
        let closed = section(&page, "closed");
        assert_eq!(closed["open"], false);
        let p2 = row_of(&page, "closed", "P-2");
        assert!(texts(&p2["body"]).contains("no thanks"));
        assert_eq!(p2["tags"][0]["text"], word("page.rules.closed.declined"));
        let p3 = row_of(&page, "closed", "P-3");
        let body = texts(&p3["body"]);
        assert!(
            body.contains("accept it") && body.contains("retire this"),
            "{body}"
        );
        assert!(body.contains("Retire P-3 now."), "{body}");
        assert_eq!(p3["tags"][0]["text"], word("page.rules.closed.retired"));
    }

    #[test]
    fn a_change_that_touches_a_layer_is_one_line_with_a_link_outside_the_filter() {
        let fx = Fx::new();
        let rel = bf::spacefiles::layer_path("project").unwrap();
        ws_event(
            &fx,
            "space.edit.listed",
            json!({"space": "default", "change": "c1", "paths": [rel]}),
        );
        let page = view(&fx, "rules", None);
        assert_eq!(page["page"]["status"]["tone"], "ok");
        let line = row_of(&page, "layer-project", "change-project");
        assert!(line["needs_you"].is_null(), "{line}");
        assert_eq!(
            line["refs"][0]["label"],
            word("page.rules.layer.change_link")
        );
        assert!(line["title"].as_str().unwrap().contains("not in force"));
        // The rows of the layer still show the text in force, and another layer has no such line.
        assert!(rows_of(&page, "layer-project")
            .iter()
            .any(|r| r["id"] == "empty-project"));
        assert!(!rows_of(&page, "layer-team")
            .iter()
            .any(|r| r["id"] == "change-team"));
        // The roles line is a line of its own with the roles as a list.
        let roles = row_of(&page, "layer-project", "roles-project");
        assert_eq!(roles["title"], word("page.rules.layer.roles"));
        assert!(!roles["body"][0]["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn the_three_samples_validate_against_the_contract() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/samples");
        for name in ["workspace", "space", "rules"] {
            let v: Value = serde_json::from_str(
                &fs::read_to_string(dir.join(format!("{name}.json"))).unwrap(),
            )
            .unwrap();
            assert_contract(name, &v);
            assert_eq!(v["kind"], name);
        }
    }
}
