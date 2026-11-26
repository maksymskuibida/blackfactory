//! U-7, C-14, R-23, TH-6: `bf mockup attach` refuses a bad file and a bad link, takes no hash from its caller,
//! keeps the file by the hash the engine computes, and `bf mockup check` is only a word.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

const LINK: &str = "https://claude.ai/design/abc";

fn file(fx: &Fx, name: &str, bytes: &[u8]) -> PathBuf {
    let f = fx.root.join(name);
    fs::write(&f, bytes).unwrap();
    f
}

fn snap(board: &str) -> Vec<u8> {
    json!({"boards": {board: {"x": 0, "y": 0, "w": 1, "h": 1}}})
        .to_string()
        .into_bytes()
}

#[test]
fn attach_keeps_the_snapshot_under_the_hash_the_engine_computes() {
    let fx = Fx::new();
    let bytes = snap("a.html");
    let f = file(&fx, "canvas.json", &bytes);
    let o = fx.must(&["mockup", "attach", f.to_str().unwrap(), "--canvas", LINK, "--json"]);
    let v = o.json();
    assert_eq!(v["hash"], bf::util::sha256_hex(&bytes));
    assert_eq!(v["canvas"], LINK);
    // The caller's path names nothing the engine writes: the log shows the hash.
    let log = fx.must(&["log", "--json"]).all();
    assert!(log.contains("mockup.attached") && log.contains(v["hash"].as_str().unwrap()), "{log}");
}

#[test]
fn the_same_bytes_twice_are_kept_once_and_a_hash_flag_is_not_taken() {
    let fx = Fx::new();
    let f = file(&fx, "c.json", &snap("a.html"));
    let a = fx.must(&["mockup", "attach", f.to_str().unwrap(), "--canvas", LINK, "--json"]).json();
    let b = fx
        .must(&["mockup", "attach", f.to_str().unwrap(), "--canvas", LINK, "--hash", "deadbeef", "--json"])
        .json();
    assert_eq!(a["hash"], b["hash"]);
    assert_eq!(b["new_file"], false);
    assert_ne!(b["hash"], "deadbeef");
}

#[test]
fn a_file_that_is_not_json_or_holds_no_boards_is_refused() {
    let fx = Fx::new();
    let f = file(&fx, "bad.txt", b"not json at all");
    let o = fx.refused(&["mockup", "attach", f.to_str().unwrap(), "--canvas", LINK]);
    assert!(o.stderr.contains("not JSON"), "{}", o.stderr);
    let f = file(&fx, "nb.json", b"{\"other\": 1}");
    let o = fx.refused(&["mockup", "attach", f.to_str().unwrap(), "--canvas", LINK]);
    assert!(o.stderr.contains("boards"), "{}", o.stderr);
}

#[test]
fn a_link_outside_the_design_site_is_refused_naming_it() {
    let fx = Fx::new();
    let f = file(&fx, "c.json", &snap("a.html"));
    let o = fx.refused(&["mockup", "attach", f.to_str().unwrap(), "--canvas", "http://example.com/x"]);
    assert!(o.stderr.contains("http://example.com/x"), "{}", o.stderr);
    let o = fx.refused(&["mockup", "attach", f.to_str().unwrap()]);
    assert!(o.stderr.contains("canvas"), "{}", o.stderr);
}

#[test]
fn check_run_by_itself_and_an_unknown_word_are_refused() {
    let fx = Fx::new();
    let o = fx.refused(&["mockup", "check"]);
    assert!(o.stderr.contains("bf evidence run"), "{}", o.stderr);
    let o = fx.refused(&["mockup", "frobnicate"]);
    assert!(o.stderr.contains("frobnicate"), "{}", o.stderr);
}
