//! The engine reminds the conductor to refresh the unit map once a map page is recorded and the log
//! has moved on: `bf next` lists a `publish-map` directive, and a command that changes a unit says so on
//! stderr.

mod common;
use common::*;

const URL: &str = "https://pages.example/map";

fn note_text() -> &'static str {
    "bf page set map"
}

fn publish_map(n: &serde_json::Value) -> Option<serde_json::Value> {
    n["directives"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["action"] == "publish-map")
        .cloned()
}

#[test]
fn a_plan_with_units_and_no_map_recorded_gets_the_first_publish_directive() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(!o.stderr.contains(note_text()), "{}", o.stderr);
    let n = fx.must(&["next", "--json"]);
    let d = publish_map(&n.json()).expect("a first publish-map directive");
    assert_eq!(d["role"], "conductor", "{d}");
    assert_eq!(d["since"], 0, "{d}");
    assert_eq!(d["page_url"], "", "{d}");
    assert_eq!(d["record_command"], "bf page set map <url>", "{d}");
    assert!(d["note"].as_str().unwrap().contains("first") || d["note"].as_str().unwrap().contains("no unit map"), "{d}");
    let ds = n.json()["directives"].as_array().unwrap().clone();
    assert_eq!(ds.last().unwrap()["action"], "publish-map", "{}", n.stdout);
    let text = fx.must(&["next"]).stdout;
    assert!(text.contains("publish to: a new private artifact"), "{text}");
    // Recording the map clears it.
    fx.must(&["page", "set", "map", URL]);
    let n = fx.must(&["next", "--json"]);
    assert!(publish_map(&n.json()).is_none(), "{}", n.stdout);
}

fn run_to_the_plan_gate(fx: &Fx, open: bool) {
    fx.human("yes, make this a test run with simulated approvals");
    fx.must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, make this a test run with simulated approvals",
    ]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    if open {
        fx.must(&["gate", "open", "plan"]);
    }
}

#[test]
fn the_first_map_is_asked_for_while_the_plan_gate_is_open_but_not_before_it_opens() {
    let fx = Fx::tiny_project();
    run_to_the_plan_gate(&fx, false);
    let n = fx.must(&["next", "--json"]);
    assert!(publish_map(&n.json()).is_none(), "{}", n.stdout);
    fx.must(&["gate", "open", "plan"]);
    let n = fx.must(&["next", "--json"]);
    let d = publish_map(&n.json()).expect("a first publish-map directive at the open plan gate");
    assert_eq!(d["page_url"], "", "{d}");
    assert_eq!(d["since"], 0, "{d}");
}

#[test]
fn a_project_with_no_units_gets_no_publish_map_directive() {
    let fx = Fx::new();
    let n = fx.must(&["next", "--json"]);
    assert!(publish_map(&n.json()).is_none(), "{}", n.stdout);
}

#[test]
fn a_unit_change_after_the_map_was_recorded_lists_publish_map_in_next_and_a_note_from_the_command() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    let quiet = fx.must(&["next", "--json"]);
    assert!(publish_map(&quiet.json()).is_none(), "{}", quiet.stdout); // recorded and current

    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(o.stderr.contains(note_text()), "{}", o.stderr);
    assert!(o.stderr.contains("bf render map"), "{}", o.stderr);

    let n = fx.must(&["next", "--json"]);
    let d = publish_map(&n.json()).expect("a publish-map directive");
    assert_eq!(d["role"], "conductor", "{d}");
    assert!(d["since"].as_u64().unwrap() > 0, "{d}");
    assert_eq!(d["page_url"], URL, "{d}");
    assert_eq!(
        d["render_command"],
        "bf render map --template .claude/skills/factory/page.html --out .bf/pages/map.html",
        "{d}"
    );
    assert_eq!(d["record_command"], format!("bf page set map {URL}"), "{d}");
    assert!(n.json().get("map_behind").is_none(), "{}", n.stdout);
    // The other work stays where it was: the directive is the last step.
    let ds = n.json()["directives"].as_array().unwrap().clone();
    assert_eq!(ds.last().unwrap()["action"], "publish-map", "{}", n.stdout);

    let text = fx.must(&["next"]).stdout;
    assert!(text.contains("publish-map"), "{text}");
    assert!(text.contains(&format!("bf page set map {URL}")), "{text}");
    assert!(!text.contains("The unit map is behind the log: render it with"), "{text}");
}

#[test]
fn recording_the_map_again_removes_the_publish_map_directive() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(publish_map(&fx.must(&["next", "--json"]).json()).is_some());
    let set = fx.must(&["page", "set", "map", URL]);
    assert!(!set.stderr.contains(note_text()), "{}", set.stderr);
    let n = fx.must(&["next", "--json"]);
    assert!(publish_map(&n.json()).is_none(), "{}", n.stdout);
    assert!(!fx.must(&["next"]).all().contains(note_text()));
}

#[test]
fn an_event_that_does_not_change_the_map_does_not_trigger_the_reminder() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    let o = fx.must(&["page", "set", "plan", "https://pages.example/plan"]);
    assert!(!o.stderr.contains(note_text()), "{}", o.stderr);
    let n = fx.must(&["next", "--json"]);
    assert!(publish_map(&n.json()).is_none(), "{}", n.stdout);
}

#[test]
fn the_list_of_map_events_names_unit_and_checkpoint_changes_and_not_pages_or_questions() {
    for k in ["unit.start", "unit.land", "checkpoint.close", "amend.checkpoint", "amend.approve", "checkpoint.fix.done"] {
        assert!(bf::events::changes_map(k), "{k}");
    }
    for k in ["page.published", "human.turn", "question.asked", "gate.open", "evidence.run"] {
        assert!(!bf::events::changes_map(k), "{k}");
    }
}
