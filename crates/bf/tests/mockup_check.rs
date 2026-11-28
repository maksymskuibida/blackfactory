//! The mockup snapshot store and the gap finder (C-29, D-66, R-23, R-24, TH-6, TH-7).

mod common;
use bf::mockup::{self, GapKind, GapReport, ScreenIn, StateIn};
use common::*;
use serde_json::json;
use std::fs;

const LINK: &str = "https://claude.ai/design/abc";

fn snap(boards: &[&str]) -> Vec<u8> {
    let b: serde_json::Map<String, serde_json::Value> = boards
        .iter()
        .map(|k| (k.to_string(), json!({"x": 0, "y": 0, "w": 1, "h": 1, "is_interactive": true})))
        .collect();
    serde_json::to_vec(&json!({ "boards": b })).unwrap()
}

fn refusal_text(r: Result<impl std::fmt::Debug, bf::refusal::Fail>) -> String {
    match r {
        Err(e) => e.to_string(),
        Ok(v) => panic!("expected a refusal, got {v:?}"),
    }
}

#[test]
fn the_file_is_named_by_the_hash_the_engine_computes() {
    let fx = Fx::new();
    let p = fx.project();
    let bytes = snap(&["a.html"]);
    let a = mockup::attach(&p, &bytes, LINK).unwrap();
    assert_eq!(a.hash, bf::util::sha256_hex(&bytes));
    let path = bf::store::layout::snapshot_path(&p, &a.hash).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(path.starts_with(bf::store::layout::snapshots_dir(&p)));
    assert!(bf::store::layout::snapshot_path(&p, "../../x").is_none());
    let st = bf::events::replay(&p).unwrap();
    let cur = st.current_mockup().unwrap();
    assert_eq!((cur.hash.as_str(), cur.canvas.as_str()), (a.hash.as_str(), LINK));
    assert!(!cur.at.is_empty());
}

#[test]
fn a_then_b_then_a_keeps_two_files_and_the_last_attached_is_current() {
    let fx = Fx::new();
    let p = fx.project();
    let (a, b) = (snap(&["a.html"]), snap(&["b.html"]));
    let ha = mockup::attach(&p, &a, LINK).unwrap();
    assert!(ha.new_file);
    let hb = mockup::attach(&p, &b, LINK).unwrap();
    assert_ne!(ha.hash, hb.hash);
    assert_eq!(bf::events::replay(&p).unwrap().current_mockup().unwrap().hash, hb.hash);
    let again = mockup::attach(&p, &a, LINK).unwrap();
    assert!(!again.new_file);
    assert_eq!(again.hash, ha.hash);
    let st = bf::events::replay(&p).unwrap();
    assert_eq!(st.current_mockup().unwrap().hash, ha.hash);
    assert_eq!(st.mockups.len(), 3);
    let files = fs::read_dir(bf::store::layout::snapshots_dir(&p)).unwrap().count();
    assert_eq!(files, 2);
}

#[test]
fn a_snapshot_over_8_mib_is_refused_before_it_is_parsed() {
    let fx = Fx::new();
    let p = fx.project();
    // Not JSON at all: the size refusal must come first.
    let big = vec![b'x'; mockup::MAX_BYTES + 1];
    let t = refusal_text(mockup::attach(&p, &big, LINK));
    assert!(t.contains("8388608") && !t.contains("not JSON"), "{t}");
    assert!(!bf::store::layout::snapshots_dir(&p).exists());
}

#[test]
fn a_snapshot_nested_deeper_than_128_levels_is_refused() {
    let fx = Fx::new();
    let p = fx.project();
    let deep = format!("{}{}", "[".repeat(300), "]".repeat(300));
    let t = refusal_text(mockup::attach(&p, deep.as_bytes(), LINK));
    assert!(t.contains("128"), "{t}");
    // Nesting within the limit parses.
    let ok = format!(r#"{{"boards":{{}},"x":{}{}}}"#, "[".repeat(100), "]".repeat(100));
    assert!(mockup::attach(&p, ok.as_bytes(), LINK).is_ok());
}

#[test]
fn bad_input_is_refused_naming_what_is_wrong() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(refusal_text(mockup::attach(&p, b"not json", LINK)).contains("not JSON"));
    assert!(refusal_text(mockup::attach(&p, b"{\"a\":1}", LINK)).contains("boards"));
    assert!(refusal_text(mockup::attach(&p, b"{\"boards\":[]}", LINK)).contains("boards"));
    assert!(refusal_text(mockup::attach(&p, &snap(&["a"]), "http://evil/")).contains("http://evil/"));
    assert!(bf::events::replay(&p).unwrap().mockups.is_empty());
}

#[test]
fn an_edited_stored_file_is_refused_naming_both_hashes() {
    let fx = Fx::new();
    let p = fx.project();
    let a = mockup::attach(&p, &snap(&["a.html"]), LINK).unwrap();
    let st = bf::events::replay(&p).unwrap();
    assert_eq!(mockup::read_current(&p, &st).unwrap().unwrap().hash, a.hash);
    let path = bf::store::layout::snapshot_path(&p, &a.hash).unwrap();
    let edited = snap(&["a.html", "extra.html"]);
    fs::write(&path, &edited).unwrap();
    let t = refusal_text(mockup::read_current(&p, &st));
    assert!(t.contains(&a.hash) && t.contains(&bf::util::sha256_hex(&edited)), "{t}");
    fs::remove_file(&path).unwrap();
    assert!(refusal_text(mockup::read_current(&p, &st)).contains(&a.hash));
}

fn screens() -> Vec<ScreenIn> {
    let s = |n: &str, a: Option<&str>| StateIn { name: n.into(), artboard: a.map(String::from) };
    vec![
        ScreenIn { screen: "S-1".into(), states: vec![s("empty", Some("a.html")), s("full", None)] },
        ScreenIn { screen: "S-2".into(), states: vec![s("only", Some("gone.html"))] },
        ScreenIn { screen: "S-3".into(), states: vec![] },
    ]
}

#[test]
fn each_kind_of_gap_is_found() {
    let fx = Fx::new();
    let p = fx.project();
    mockup::attach(&p, &snap(&["a.html"]), LINK).unwrap();
    let st = bf::events::replay(&p).unwrap();
    let snapshot = mockup::read_current(&p, &st).unwrap().unwrap();
    let GapReport::Read { hash, gaps } = mockup::find_gaps(&screens(), Some(&snapshot)) else {
        panic!("the canvas was read");
    };
    assert_eq!(hash, snapshot.hash);
    let kinds: Vec<_> = gaps.iter().map(|g| (g.kind.clone(), g.screen.as_str(), g.state.as_deref(), g.artboard.as_deref())).collect();
    assert_eq!(
        kinds,
        vec![
            (GapKind::NoArtboard, "S-1", Some("full"), None),
            (GapKind::MissingBoard, "S-2", Some("only"), Some("gone.html")),
            (GapKind::NoStates, "S-3", None, None),
        ]
    );
    assert!(gaps[1].text().contains("gone.html"));
}

#[test]
fn zero_gaps_and_no_states_anywhere() {
    let fx = Fx::new();
    let p = fx.project();
    mockup::attach(&p, &snap(&["a.html"]), LINK).unwrap();
    let st = bf::events::replay(&p).unwrap();
    let snapshot = mockup::read_current(&p, &st).unwrap().unwrap();
    let ok = vec![ScreenIn {
        screen: "S-1".into(),
        states: vec![StateIn { name: "x".into(), artboard: Some("a.html".into()) }],
    }];
    assert!(matches!(mockup::find_gaps(&ok, Some(&snapshot)), GapReport::Read { gaps, .. } if gaps.is_empty()));
    let bare = vec![ScreenIn { screen: "S-9".into(), states: vec![] }];
    assert!(matches!(mockup::find_gaps(&bare, Some(&snapshot)), GapReport::Read { gaps, .. } if gaps.is_empty()));
}

#[test]
fn no_snapshot_means_the_canvas_was_not_read() {
    let fx = Fx::new();
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    assert!(mockup::read_current(&p, &st).unwrap().is_none());
    assert_eq!(mockup::find_gaps(&screens(), None), GapReport::NotRead);
    assert!(GapReport::not_read_text().contains("not read"));
}
