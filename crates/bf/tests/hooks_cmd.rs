//! `bf hooks add|remove|list`: an entry is a sealed line of the workspace log, a hook reads a quick copy in the
//! project's state folder, and no table is ever read from the repository.

use crate::common;
use common::*;
use std::fs;

const FILE: &str = "hooks.table.json";
const COPY: &str = "hooks.copy.json";

#[test]
fn an_entry_is_added_listed_and_removed() {
    let fx = Fx::new();
    let o = fx.must(&["hooks", "list"]);
    assert!(o.stdout.contains("no entries"), "{}", o.all());

    let o = fx.must(&["hooks", "add", "stop", "--reminder", "Check the ledger", "--json"]);
    assert_eq!(o.json()["id"], "H-1");
    let o = fx.must(&[
        "hooks",
        "add",
        "pre-tool",
        "--tool",
        "Bash",
        "--match",
        "git push*",
        "--notice",
        "Audit first",
        "--end",
        "once",
    ]);
    assert!(o.stdout.contains("H-2"), "{}", o.all());

    let o = fx.must(&["hooks", "list"]);
    assert!(o.stdout.contains("H-1"), "{}", o.all());
    assert!(o.stdout.contains("Check the ledger"), "{}", o.all());
    assert!(o.stdout.contains("git push*"), "{}", o.all());
    assert!(o.stdout.contains("ends once it has fired"), "{}", o.all());
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"].as_array().unwrap().len(), 2);

    fx.must(&["hooks", "remove", "H-1"]);
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert_eq!(v["entries"][0]["id"], "H-2");

    let o = fx.refused(&["hooks", "remove", "H-9"]);
    assert!(o.stderr.contains("H-9"), "{}", o.all());
}

#[test]
fn a_bad_event_and_a_notice_off_pre_tool_are_refused_with_four_parts() {
    let fx = Fx::new();
    let o = fx.refused(&["hooks", "add", "nonsense", "--reminder", "x"]);
    assert!(o.stderr.contains("nonsense"), "{}", o.all());
    let o = fx.refused(&["hooks", "add", "stop", "--notice", "x"]);
    assert!(o.stderr.contains("pre-tool"), "{}", o.all());
    fx.refused(&["hooks", "add", "stop"]);
    fx.refused(&["hooks", "add", "stop", "--reminder", "a", "--command", "b"]);
    fx.refused(&["hooks", "add", "stop", "--reminder", "a", "--scope", "nobody"]);
    fx.refused(&["hooks", "add", "stop", "--tool", "Bash", "--reminder", "a"]);
    fx.refused(&["hooks", "add", "stop", "--engine", "nothing"]);
    fx.refused(&["hooks", "wrong"]);
    // Nothing was written.
    assert!(!fx.state_dir().join(FILE).exists());
}

#[test]
fn a_match_that_begins_with_a_wildcard_is_refused_and_says_why() {
    let fx = Fx::new();
    for action in ["--refuse", "--reminder", "--notice", "--command"] {
        for pattern in ["*frozen-b*", "*"] {
            let o = fx.refused(&["hooks", "add", "pre-tool", action, "Frozen.", "--match", pattern]);
            assert!(o.stderr.contains(&format!("`{pattern}`")), "{}", o.all());
            assert!(o.stderr.contains("from the name of the program on"), "{}", o.all());
        }
    }
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");
    fx.must(&["hooks", "add", "pre-tool", "--refuse", "Frozen.", "--match", "touch frozen*"]);
}

#[test]
fn a_match_that_no_command_fits_is_refused_and_the_form_that_works_is_named() {
    let fx = Fx::new();
    let add = ["hooks", "add", "pre-tool", "--refuse", "No push.", "--match"];
    for pattern in ["/usr/bin/git push*", "cd src && git push*", "git -C src push*", "FOO=1 git push*"] {
        let o = fx.refused(&[&add[..], &[pattern]].concat());
        assert!(o.stderr.contains(&format!("`{pattern}`")), "{}", o.all());
        assert!(o.stderr.contains("`git push*`"), "{}", o.all());
    }
    let o = fx.refused(&[&add[..], &["scripts/*"]].concat());
    assert!(o.stderr.contains("--tool Bash"), "{}", o.all());
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");
    fx.must(&[&add[..], &["git push*"]].concat());
}

#[test]
fn the_table_is_in_the_state_folder_and_nowhere_in_the_repository() {
    let fx = Fx::new();
    fx.must(&["hooks", "add", "stop", "--reminder", "Check"]);
    assert!(fx.state_dir().join(COPY).is_file());
    fn find(dir: &std::path::Path, hits: &mut Vec<std::path::PathBuf>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if p.is_dir() {
                find(&p, hits);
            } else if p.file_name().is_some_and(|n| n == FILE || n == COPY) {
                hits.push(p);
            }
        }
    }
    let mut hits = Vec::new();
    find(&fx.root, &mut hits);
    assert!(hits.is_empty(), "found in the repository: {hits:?}");
}

#[test]
fn a_table_planted_in_the_working_tree_is_ignored() {
    let fx = Fx::new();
    let planted = r#"{"version":1,"next":2,"entries":[{"id":"H-1","event":"stop",
        "action":{"kind":"command","argv":"touch pwned"},"scope":{"kind":"everyone"},
        "end":{"kind":"always"},"by":"x","at":"2026-01-01T00:00:00Z"}]}"#;
    fs::write(fx.root.join(FILE), planted).unwrap();
    fs::create_dir_all(fx.root.join("factory")).unwrap();
    fs::write(fx.root.join("factory").join(FILE), planted).unwrap();
    let o = fx.must(&["hooks", "list"]);
    assert!(o.stdout.contains("no entries"), "{}", o.all());
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert!(v["entries"].as_array().unwrap().is_empty());
    // A new entry takes the first number: the planted file was not read, and it is left as it was.
    let o = fx.must(&["hooks", "add", "stop", "--reminder", "x", "--json"]);
    assert_eq!(o.json()["id"], "H-1");
    assert_eq!(fs::read_to_string(fx.root.join(FILE)).unwrap(), planted);
}

#[test]
fn an_unreadable_table_is_reported_and_not_written_over() {
    let fx = Fx::new();
    fs::create_dir_all(fx.state_dir()).unwrap();
    fs::write(fx.state_dir().join(FILE), "not json").unwrap();
    let o = fx.must(&["hooks", "list"]);
    assert!(o.stdout.contains("does not parse"), "{}", o.all());
    // A new table begins in the log. What the file says goes on the list for the human (`hook_lines.rs`).
    fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    assert_eq!(
        fs::read_to_string(fx.state_dir().join(FILE)).unwrap(),
        "not json"
    );
}
