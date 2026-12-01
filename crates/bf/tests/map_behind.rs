//! The engine reminds the conductor to refresh the unit map once a map page is recorded and the log
//! has moved on: `bf next` carries `map_behind`, and a command that changes a unit says so on stderr.

mod common;
use common::*;

const URL: &str = "https://pages.example/map";

fn note_text() -> &'static str {
    "bf page set map"
}

#[test]
fn a_project_with_no_map_recorded_is_never_reminded() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(!o.stderr.contains(note_text()), "{}", o.stderr);
    let n = fx.must(&["next", "--json"]);
    assert!(n.json().get("map_behind").is_none(), "{}", n.stdout);
    assert!(!fx.must(&["next"]).all().contains(note_text()));
}

#[test]
fn a_unit_change_after_the_map_was_recorded_is_reported_by_next_and_by_the_command() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    let quiet = fx.must(&["next", "--json"]);
    assert!(quiet.json().get("map_behind").is_none(), "{}", quiet.stdout);

    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(o.stderr.contains(note_text()), "{}", o.stderr);
    assert!(o.stderr.contains("bf render map"), "{}", o.stderr);

    let n = fx.must(&["next", "--json"]).json();
    assert!(n["map_behind"]["since"].as_u64().unwrap() > 0, "{n}");
    assert!(n["map_behind"]["note"].as_str().unwrap().contains(note_text()));
    assert!(fx.must(&["next"]).stdout.contains(note_text()));
}

#[test]
fn recording_the_map_again_clears_the_reminder() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    fx.must(&["unit", "start", "U-1", "--json"]);
    assert!(fx.must(&["next", "--json"]).json().get("map_behind").is_some());
    let set = fx.must(&["page", "set", "map", URL]);
    assert!(!set.stderr.contains(note_text()), "{}", set.stderr);
    let n = fx.must(&["next", "--json"]);
    assert!(n.json().get("map_behind").is_none(), "{}", n.stdout);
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
    assert!(n.json().get("map_behind").is_none(), "{}", n.stdout);
}

#[test]
fn the_list_of_map_events_names_unit_and_checkpoint_changes_and_not_pages_or_questions() {
    for k in ["unit.start", "unit.land", "checkpoint.close", "amend.approve", "checkpoint.fix.done"] {
        assert!(bf::events::changes_map(k), "{k}");
    }
    for k in ["page.published", "human.turn", "question.asked", "gate.open", "evidence.run"] {
        assert!(!bf::events::changes_map(k), "{k}");
    }
}
