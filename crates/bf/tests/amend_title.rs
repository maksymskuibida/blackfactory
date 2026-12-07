//! An amendment can carry one sentence in plain words that says what it is: it is given at `bf amend open --title`,
//! changed with `bf amend title`, shown on the amendment page, the index and the status, and refused when empty,
//! over 140 characters or over more than one line. An amendment with no title (an older log) is named as before.

mod common;
use common::Fx;

const TITLE: &str = "Intents become current only by the human's words";

fn status_title(fx: &Fx) -> serde_json::Value {
    fx.must(&["status", "--json"]).json()["amendments"][0]["title"].clone()
}

#[test]
fn a_title_given_at_open_shows_on_the_page_the_index_and_the_status() {
    let fx = Fx::tiny_project();
    fx.must(&["amend", "open", "R-2", "--title", TITLE]);
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(v["page"]["title"], TITLE, "{}", v["page"]);
    assert_eq!(v["amendment"]["title"], TITLE);
    assert_eq!(v["amendment"]["id"], "A-1");
    let idx = fx.must(&["view", "index", "--json"]).json().to_string();
    assert!(idx.contains(TITLE), "{idx}");
    assert_eq!(status_title(&fx), TITLE);
}

#[test]
fn the_title_can_be_changed_while_the_amendment_is_open() {
    let fx = Fx::tiny_project();
    fx.must(&["amend", "open", "R-2", "--title", TITLE]);
    fx.must(&["amend", "title", "A-1", "The second requirement says what it means"]);
    assert_eq!(status_title(&fx), "The second requirement says what it means");
    // The open amendment is the default.
    fx.must(&["amend", "title", TITLE]);
    assert_eq!(status_title(&fx), TITLE);
    // A title can be given to an amendment opened without one.
    fx.must(&["amend", "withdraw", "A-1", "--reason", "not now"]);
    fx.must(&["amend", "open", "R-1"]);
    let all = fx.must(&["status", "--json"]).json()["amendments"].clone();
    assert_eq!(all[1]["title"], "");
    fx.must(&["amend", "title", "A-2", TITLE]);
    assert_eq!(fx.must(&["status", "--json"]).json()["amendments"][1]["title"], TITLE);
    // A withdrawn amendment keeps its title.
    fx.refused(&["amend", "title", "A-1", "Changed after it was withdrawn"]);
}

#[test]
fn an_empty_long_or_multi_line_title_is_refused_with_four_parts() {
    let fx = Fx::tiny_project();
    let long = "x".repeat(141);
    for bad in ["", "   ", long.as_str(), "one\ntwo"] {
        fx.refused(&["amend", "open", "R-2", "--title", bad]);
    }
    fx.must(&["amend", "open", "R-2"]);
    for bad in ["", "   ", long.as_str(), "one\ntwo"] {
        let o = fx.refused(&["amend", "title", "A-1", bad]);
        assert!(o.stderr.contains("title"), "{}", o.stderr);
    }
    assert_eq!(status_title(&fx).as_str().unwrap_or(""), "");
    let o = fx.refused(&["amend", "title", "A-9", TITLE]);
    assert!(o.stderr.contains("A-9"), "{}", o.stderr);
}

#[test]
fn an_amendment_without_a_title_is_named_as_before() {
    let fx = Fx::tiny_project();
    fx.must(&["amend", "open", "R-2"]);
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    let title = v["page"]["title"].as_str().unwrap();
    assert!(!title.is_empty(), "{}", v["page"]);
    assert_eq!(status_title(&fx).as_str().unwrap_or(""), "");
}
