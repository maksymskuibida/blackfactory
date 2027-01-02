//! The human-absent flag: set only by the human's own command in a conductor
//! session of the run, released only by their yes there, and kept in the run's log.

use crate::common;
use common::*;
use serde_json::{json, Value};

/// One payload of the `UserPromptSubmit` hook; `extra` adds fields to it.
fn send(fx: &Fx, session: &str, text: &str, extra: Value) -> Out {
    let mut payload = json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        payload[k] = v;
    }
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "the hook exits 0: {}", o.all());
    o
}

fn say(fx: &Fx, session: &str, text: &str) -> Out {
    send(fx, session, text, json!({}))
}

const CMD: &str = "/factory:human-absent";
const BRIEF: &str = "Task (from the session that started this one):\nDo the work.";

fn status(fx: &Fx) -> Value {
    fx.must(&["absent", "status", "--json"]).json()
}

fn on(fx: &Fx) -> bool {
    status(fx)["on"] == true
}

fn kinds(fx: &Fx) -> Vec<String> {
    std::fs::read_to_string(fx.project().log_path())
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["kind"].as_str().map(String::from))
        .collect()
}

fn human_text(o: &Out) -> String {
    o.json()["systemMessage"].as_str().unwrap_or("").to_string()
}

fn context_text(o: &Out) -> String {
    o.json()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[test]
fn command_alone_in_a_conductor_session_sets_the_flag() {
    let fx = Fx::new().light();
    assert!(!on(&fx));
    let o = say(&fx, "s1", CMD);
    assert!(on(&fx));
    let st = status(&fx);
    assert_eq!(st["session"], "s1");
    assert!(st["since"].is_string());
    assert!(kinds(&fx).contains(&"absent.set".to_string()));
    let h = human_text(&o);
    assert!(h.contains("in any words") && h.contains("`I'm here`"), "the set message says how it ends: {h}");
    assert!(h.contains("permission mode"), "default mode asks: {h}");
    assert!(h.contains("approval of a gate"), "it names what still waits: {h}");
    for gone in ["checkpoint", "amendment", "unit plan"] {
        assert!(!h.contains(gone), "{gone}: {h}");
    }
    assert!(context_text(&o).contains("bf next"));
}

#[test]
fn what_is_not_the_humans_command_sets_nothing() {
    let fx = Fx::new().light();
    send(&fx, "a", CMD, json!({"agent_type": "builder"}));
    say(&fx, "b", &format!("<cross-session-message from=\"x\">{CMD}</cross-session-message>"));
    say(&fx, "c", &format!("{BRIEF}\n{CMD}"));
    say(&fx, "d", &format!("please run {CMD} now"));
    assert!(!on(&fx));
    assert!(kinds(&fx).iter().any(|k| k == "absent.refused"));
}

#[test]
fn a_session_started_by_another_session_sets_and_marks_nothing() {
    let fx = Fx::new().light();
    say(&fx, "nested", BRIEF);
    say(&fx, "nested", CMD);
    assert!(!on(&fx));
    say(&fx, "main", CMD);
    assert!(on(&fx));
    let o = say(&fx, "nested", "hello there");
    assert!(status(&fx)["returning"].as_array().unwrap().is_empty());
    assert!(human_text(&o).contains("main session"));
    assert!(!human_text(&o).contains("I'm here"));
}

#[test]
fn im_here_releases_at_once_also_as_the_first_message() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = say(&fx, "s1", "I'm here");
    assert!(!on(&fx), "I'm here as the first message releases");
    assert!(human_text(&o).contains("off"));
    assert!(context_text(&o).contains("Report"));
    assert!(status(&fx)["last_release"]["by"] == "message");
}

#[test]
fn the_typographic_apostrophe_releases_as_the_first_message() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "I\u{2019}M HERE!");
    assert!(!on(&fx));
}

#[test]
fn a_non_word_first_message_asks_and_a_following_word_releases() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = say(&fx, "s1", "what is going on");
    assert!(on(&fx));
    assert!(human_text(&o).contains("I'm here"));
    assert!(status(&fx)["returning"].as_array().unwrap().contains(&json!("s1")));
    say(&fx, "s1", "I'M HERE!");
    assert!(!on(&fx));
}

#[test]
fn a_message_holding_the_set_command_does_not_release() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", &format!("I'm here {CMD}"));
    assert!(on(&fx));
    say(&fx, "s1", &format!("{CMD} I'm here"));
    assert!(on(&fx));
}

#[test]
fn a_nested_sessions_word_does_not_release() {
    let fx = Fx::new().light();
    say(&fx, "nested", BRIEF);
    say(&fx, "main", CMD);
    assert!(on(&fx));
    say(&fx, "nested", "I'm here");
    assert!(on(&fx));
    say(&fx, "main", "I'm here");
    assert!(!on(&fx));
}

/// Appends a hand-written `absent.release` for the turn that has this text; the replay decides.
fn append_release(fx: &Fx, session: &str, text: &str) {
    let p = fx.project();
    let st = bf::state::fold::replay(&p).unwrap();
    let turn = st.turns.iter().rfind(|t| t.text == text).unwrap().seq;
    bf::context::record::append(
        &p,
        "absent.release",
        json!({"session": session, "by": "message", "turn": turn}),
    )
    .unwrap();
}

#[test]
fn replay_applies_the_same_rule_to_a_recorded_release() {
    // A release for a first-message word stands.
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = say(&fx, "s1", "I'm here");
    assert!(!on(&fx), "{}", o.all());
    let doctor = fx.bf(&["doctor"]).all();
    assert!(!doctor.contains("is not valid"), "no ignored event: {doctor}");
    // A release cited for a turn that is no word is ignored.
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "hello");
    append_release(&fx, "s1", "hello");
    assert!(on(&fx));
    // A release cited for a nested session's word is ignored.
    let fx = Fx::new().light();
    say(&fx, "nested", BRIEF);
    say(&fx, "main", CMD);
    say(&fx, "nested", "I'm here");
    append_release(&fx, "nested", "I'm here");
    assert!(on(&fx));
    // A release cited for a word of another session is ignored.
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s2", "hello");
    append_release(&fx, "s1", "hello");
    assert!(on(&fx));
}

#[test]
fn the_release_word_has_its_forms_and_nothing_else_releases() {
    for word in ["I\u{2019}m here.", "i'm here", "  I AM HERE!  ", "im here", "I\u{2019}m  here..."] {
        let fx = Fx::new().light();
        say(&fx, "s1", CMD);
        say(&fx, "s1", "hello");
        say(&fx, "s1", word);
        assert!(!on(&fx), "{word:?} releases");
    }
    for word in ["yes", "I'm here now", "I'm not here", "stay absent", "ok, I'm here"] {
        let fx = Fx::new().light();
        say(&fx, "s1", CMD);
        say(&fx, "s1", "hello");
        let o = say(&fx, "s1", word);
        assert!(on(&fx), "{word:?} keeps the flag on");
        assert!(human_text(&o).contains("I'm here"), "the line is shown again");
        assert!(!human_text(&o).contains("`stay absent`"), "the old answer is not shown");
    }
}

#[test]
fn a_new_conductor_session_releases_it() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s2", "I am back, tell me more");
    assert!(on(&fx));
    say(&fx, "s2", "I'm here");
    assert!(!on(&fx));
}

#[test]
fn every_message_while_away_says_how_the_flag_ends_and_asks_nothing() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    for text in ["first", "second"] {
        let o = say(&fx, "s1", text);
        assert!(human_text(&o).contains("`I'm here`"));
        assert!(context_text(&o).contains("Never ask them"));
    }
}

#[test]
fn the_command_again_is_a_stay_that_clears_the_marks() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "hello");
    assert!(!status(&fx)["returning"].as_array().unwrap().is_empty());
    let o = say(&fx, "s1", CMD);
    assert!(on(&fx));
    assert!(status(&fx)["returning"].as_array().unwrap().is_empty());
    assert!(human_text(&o).contains("fully on again"));
    assert!(context_text(&o).contains("bf next"));
    assert!(kinds(&fx).contains(&"absent.stay".to_string()));
    assert!(status(&fx)["last_stay"].is_object());
}

#[test]
fn a_hand_written_set_for_another_or_a_nested_session_is_ignored() {
    let fx = Fx::new().light();
    say(&fx, "nested", BRIEF);
    say(&fx, "nested", CMD);
    say(&fx, "main", "hello");
    let p = fx.project();
    let st = bf::state::fold::replay(&p).unwrap();
    let nested_turn = st.turns.iter().find(|t| t.text == CMD).unwrap().seq;
    let main_turn = st.turns.iter().find(|t| t.text == "hello").unwrap().seq;
    for (s, t) in [
        ("nested", nested_turn),
        ("main", nested_turn),
        ("main", main_turn),
    ] {
        bf::context::record::append(&p, "absent.set", json!({"session": s, "turn": t})).unwrap();
    }
    assert!(!on(&fx));
}

#[test]
fn a_session_mark_is_written_once_and_never_changes() {
    let fx = Fx::new().light();
    say(&fx, "s1", "hello");
    say(&fx, "s1", BRIEF);
    say(&fx, "s1", CMD);
    assert!(on(&fx), "the first payload was no brief, so s1 stays a conductor session");
    let n = std::fs::read_to_string(fx.project().log_path())
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["kind"] == "absent.session" && v["session"] == "s1")
        .count();
    assert_eq!(n, 1);
}

#[test]
fn with_the_switch_off_the_command_sets_nothing() {
    let fx = Fx::new().light();
    fx.set_policy("[guard]", "[absent]\nenabled = false\n\n[guard]");
    let o = say(&fx, "s1", CMD);
    assert!(!on(&fx));
    assert!(human_text(&o).contains("enabled = false"));
}

#[test]
fn the_signed_table_carries_the_flag() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "hello");
    let t: Value =
        serde_json::from_str(&std::fs::read_to_string(fx.project().guard_path()).unwrap()).unwrap();
    // The entry lies in the section of the run's intent.
    let entry = &t["sections"][0]["absent"];
    assert_eq!(entry["on"], true);
    assert_eq!(entry["returning"], json!(["s1"]));
    assert!(t["command_tools"].is_array() && t["input_tools"].is_array());
}

#[test]
fn no_subcommand_sets_the_flag() {
    let fx = Fx::new().light();
    let o = fx.refused(&["absent", "set"]);
    assert!(o.all().contains("bf absent status"));
    assert!(!on(&fx));
}

/// A release an older engine recorded for the whole message `yes` still counts when the log is replayed,
/// while a new `yes` releases nothing.
#[test]
fn a_recorded_yes_release_from_an_older_engine_still_counts_on_replay() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "hello");
    say(&fx, "s1", "yes");
    assert!(on(&fx), "a new yes keeps the flag on");
    let p = fx.project();
    let key = p.read_key().unwrap();
    let text = std::fs::read_to_string(p.log_path()).unwrap();
    let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    let turn = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .rfind(|v| v["kind"] == "human.turn" && v["text"] == "yes")
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    let seq = text.lines().count() as u64 + 1;
    let prev = last["h"].as_str().unwrap().to_string();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(seq));
    m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
    m.insert("kind".into(), json!("absent.release"));
    m.insert("prev".into(), json!(prev));
    m.insert("by".into(), json!("message"));
    m.insert("session".into(), json!("s1"));
    m.insert("turn".into(), json!(turn));
    let h = bf::events::event_hash(&key, &prev, &m);
    m.insert("h".into(), json!(h));
    std::fs::write(p.log_path(), format!("{text}{}\n", Value::Object(m))).unwrap();
    let mut head = bf::events::read_head(&p).unwrap_or_default();
    head.count = seq;
    head.last_hash = h;
    bf::events::write_head(&p, &head).unwrap();
    assert!(!on(&fx), "the recorded release stands");
    assert_eq!(status(&fx)["last_release"]["by"], "message");
    let doctor = fx.bf(&["doctor"]).all();
    assert!(!doctor.contains("is not valid"), "no ignored event: {doctor}");
}

#[test]
fn the_human_never_says_twice_that_they_are_back() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let words = "I'm back, what happened?";
    let o = say(&fx, "s1", words);
    assert!(on(&fx), "only the release word alone ends the flag in the hook");
    let context = context_text(&o);
    assert!(context.contains("--back"), "the hook names the command that records them: {context}");
    for text in [context, human_text(&o)] {
        assert!(!text.contains("Say `I'm here`"), "the human is asked to type again: {text}");
    }
    // What the hook says to run ends the flag on the words as they stand.
    let word = fx.bf_env(
        &fx.root,
        &["word", "--quote", words, "--back"],
        "",
        &[("CLAUDE_CODE_SESSION_ID", "s1")],
    );
    assert_eq!(word.code, 0, "{}", word.all());
    assert!(!on(&fx));
}

/// Words typed in a session that another one started move the flag with `bf word`, which finds them in the transcript. The
/// hook says so, and sends nobody to another session.
#[test]
fn words_typed_in_a_started_session_move_the_flag_with_the_command_that_the_hook_names() {
    let fx = Fx::new().light();
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let word = |quote: &str, how: &str| fx.in_harness("", &["word", "--quote", quote, how]);
    say(&fx, session, &format!("{BRIEF} I'm here"));
    let short = "/human-absent";
    let o = say(&fx, session, short);
    assert!(!on(&fx) && human_text(&o).contains("This session records it now"), "{}", o.all());
    assert!(context_text(&o).contains("`bf word --quote \"/human-absent\" --absent`"), "{}", o.all());
    let o = word(short, "--absent");
    assert!(o.code == 0 && on(&fx), "{}", o.all());
    // The brief is nobody's word.
    assert_eq!(word("I'm here", "--back").code, 2);
    let o = say(&fx, session, short);
    assert!(human_text(&o).contains("on already") && context_text(&o).contains("still away"), "{}", o.all());
    let o = say(&fx, session, "I'm here");
    assert!(on(&fx) && human_text(&o).contains("this session ends the flag"), "{}", o.all());
    assert!(context_text(&o).contains("--back`"), "{}", o.all());
    let o = word("I'm here", "--back");
    assert!(o.code == 0 && !on(&fx), "{}", o.all());
}
