//! The one-line progress report (R-37): a sign per state, units sharing a line, the review round.

mod common;
use bf::statusline::{render, sign};
use common::*;

fn it(id: &str, state: &str, round: u32) -> (String, String, u32) {
    (id.into(), state.into(), round)
}

#[test]
fn every_state_has_its_own_sign() {
    let states = [
        "running",
        "review",
        "fixing",
        "landed",
        "blocked",
        "verifying",
        "closed",
    ];
    let signs: Vec<&str> = states.iter().map(|s| sign(s).unwrap().0).collect();
    let mut u = signs.clone();
    u.sort();
    u.dedup();
    assert_eq!(u.len(), states.len(), "{signs:?}");
    assert!(sign("parked").is_some());
    assert!(sign("planned").is_none());
}

#[test]
fn one_line_names_units_state_and_round() {
    let l = render(&[it("U-3", "review", 2)]);
    assert_eq!(l, "◐ U-3 in review, round 2");
    assert!(!l.contains('\n'));
}

#[test]
fn units_in_one_state_share_a_segment() {
    let l = render(&[
        it("U-1", "running", 0),
        it("U-2", "running", 0),
        it("U-4", "landed", 0),
    ]);
    assert_eq!(l, "▶ U-1, U-2 building · ✔ U-4 landed");
    assert!(!l.contains('\n'));
}

#[test]
fn checkpoints_and_idle_runs() {
    assert_eq!(
        render(&[it("K-1", "verifying", 0), it("K-0", "closed", 0)]),
        "◎ K-1 checkpoint being verified · ■ K-0 checkpoint closed"
    );
    assert_eq!(render(&[it("U-9", "planned", 0)]), "no unit has started");
}

#[test]
fn the_engine_prints_the_line_from_the_run() {
    let fx = Fx::tiny_run();
    let o = fx.must(&["progress"]);
    assert_eq!(o.stdout.trim(), "default/first · no unit has started");
    fx.build_unit(
        "U-1",
        "src/hello.txt",
        "X-1",
        &["test", "-f", "src/hello.txt"],
    );
    fx.must(&["unit", "start", "U-2"]);
    let o = fx.must(&["progress"]);
    assert_eq!(o.stdout.trim().lines().count(), 1);
    assert_eq!(
        o.stdout.trim(),
        "default/first · ▶ U-2 building · ✔ U-1 landed"
    );
    let j = fx.must(&["progress", "--json"]).json();
    assert_eq!(j["line"], "default/first · ▶ U-2 building · ✔ U-1 landed");
}

#[test]
fn the_round_follows_the_findings() {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    fx.must(&["report", "U-1", "--result", "built"]);
    assert_eq!(
        fx.must(&["progress"]).stdout.trim(),
        "default/first · ◐ U-1 in review, round 1"
    );
    let f = r#"[{"title":"t","severity":"low","where":"a","action":"b","text":"c"}]"#;
    let o = fx.bf_stdin(
        &fx.root,
        &[
            "report",
            "U-1",
            "--result",
            "findings",
            "--role",
            "reviewer",
            "--findings",
            "-",
        ],
        f,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        fx.must(&["progress"]).stdout.trim(),
        "default/first · ↻ U-1 fixing, round 1"
    );
    fx.must(&["report", "U-1", "--result", "fixed"]);
    assert_eq!(
        fx.must(&["progress"]).stdout.trim(),
        "default/first · ◐ U-1 in review, round 2"
    );
}

#[test]
fn one_segment_per_state_with_the_round_of_each_unit() {
    assert_eq!(
        render(&[
            it("U-3", "review", 2),
            it("U-4", "review", 1),
            it("U-5", "review", 2)
        ]),
        "◐ U-3 (round 2), U-4 (round 1), U-5 (round 2) in review"
    );
    assert_eq!(
        render(&[it("U-3", "review", 2), it("U-5", "review", 2)]),
        "◐ U-3, U-5 in review, round 2"
    );
}

#[test]
fn a_checkpoint_under_review_or_being_fixed_has_its_own_states() {
    assert_eq!(
        render(&[it("K-1", "fix-fixing", 0)]),
        "↻ K-1 checkpoint being fixed"
    );
    assert_eq!(
        render(&[it("K-1", "fix-review", 2)]),
        "◐ K-1 checkpoint fix in review, round 2"
    );
    assert_eq!(
        render(&[it("K-1", "parked", 0), it("U-1", "landed", 0)]),
        "✔ U-1 landed · ⚠ K-1 parked"
    );
}

#[test]
fn blocked_and_parked_units_share_one_segment() {
    assert_eq!(
        render(&[it("U-1", "blocked", 0), it("U-2", "parked", 0)]),
        "⚠ U-1 blocked, U-2 parked"
    );
    assert_eq!(
        render(&[it("U-1", "parked", 0), it("U-2", "parked", 0)]),
        "⚠ U-1, U-2 parked"
    );
}

// ---- S-23: the line names the session's space and intent ------------------------------------------

use bf::session::files::{self, SessionFile};

fn progress_of(fx: &Fx, session: &str) -> String {
    let input = serde_json::json!({"session_id": session}).to_string();
    let o = fx.bf_stdin(&fx.root, &["progress"], &input);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        o.stdout.trim_end().lines().count(),
        1,
        "one line: {}",
        o.stdout
    );
    o.stdout.trim_end().to_string()
}

#[test]
fn the_line_names_the_space_and_intent_before_the_progress() {
    let fx = Fx::tiny_run();
    let l = fx.must(&["progress"]).stdout;
    assert!(l.trim().starts_with("default/first · "), "{l}");
}

#[test]
fn a_session_tied_to_nothing_shows_the_word_for_no_space_and_nothing_more() {
    let fx = Fx::tiny_run();
    files::write(&fx.project(), "sess-nothing", &SessionFile::default()).unwrap();
    assert_eq!(progress_of(&fx, "sess-nothing"), "no space");
}

#[test]
fn a_session_with_a_space_and_no_intent_shows_the_word_for_no_intent() {
    let fx = Fx::tiny_run();
    let f = SessionFile {
        space: Some("docs".into()),
        ..Default::default()
    };
    files::write(&fx.project(), "sess-space", &f).unwrap();
    assert_eq!(progress_of(&fx, "sess-space"), "docs/no intent");
}

#[test]
fn two_sessions_each_show_their_own_line() {
    // S-23 `two-sessions`: two sessions on two intents of one workspace, each line with its own names
    // and its own segments; a switch of one changes nothing in the other's line.
    let w = TwoIntents::new();
    let p = w.project("default", "alpha");
    for (id, intent) in [("sess-a", "alpha"), ("sess-b", "beta")] {
        files::write(
            &p,
            id,
            &SessionFile {
                space: Some("default".into()),
                intent: Some(intent.into()),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let line = |id: &str| {
        let input = serde_json::json!({"session_id": id}).to_string();
        let o = w.bf_stdin(&["progress"], &input);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.stdout.trim_end().lines().count(), 1, "{}", o.stdout);
        o.stdout.trim_end().to_string()
    };
    let (a, b) = (line("sess-a"), line("sess-b"));
    assert!(a.starts_with("default/alpha"), "{a}");
    assert!(b.starts_with("default/beta"), "{b}");
    // Each line is the one the session gets when the other does not exist: names, then segments.
    assert_eq!(a.replacen("alpha", "beta", 1), b);
    assert_eq!(line("sess-a"), a);
    files::switch(
        &p,
        "sess-a",
        &files::Place {
            space: "default".into(),
            intent: Some("beta".into()),
        },
        Some(files::Words {
            log: "workspace".into(),
            number: 1,
        }),
    )
    .unwrap();
    assert_eq!(line("sess-b"), b);
    assert_eq!(line("sess-a"), b);
}
