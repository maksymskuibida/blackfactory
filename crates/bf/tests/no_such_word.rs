//! A word that is no command, and an option that the command does not take, are refused before anything is read or
//! written, and the answer names what is meant or what there is.

use crate::common;
use common::*;
use std::fs;

#[test]
fn a_word_that_is_no_command_names_the_nearest_one() {
    let fx = Fx::new();
    for (given, near) in [
        (&["gate", "opne", "plan", "--kind", "design"][..], "`bf gate open`"),
        (&["statsu"], "`bf status`"),
        (&["ledger", "chck"], "`bf help`"),
        (&["intent", "lst"], "`bf intent list`"),
        (&["gate"], "`bf gate approve`"),
        (&["gate", "zzzzzz"], "`bf gate show`"),
    ] {
        let o = fx.bf(given);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        assert!(o.stderr.contains(near), "{given:?}: {}", o.stderr);
        assert!(!o.stderr.contains("the engine was rebuilt") && !o.stderr.contains("is gone"), "{}", o.stderr);
    }
    // In a folder that is no project too.
    let out = tempfile::tempdir().unwrap();
    let o = fx.bf_in(out.path(), &["intnet", "list"]);
    assert!(o.code == 2 && o.stderr.contains("`bf intent list`"), "{}", o.all());
}

#[test]
fn an_unknown_option_is_refused_and_the_options_are_listed() {
    let fx = Fx::new();
    let log = fx.project().log_path();
    let before = fs::read(&log).unwrap();
    let o = fx.bf(&["cleanup", "add", "build", "/tmp/b", "--why", "a folder", "--sise", "3"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    for words in ["`--sise`", "`--why`, `--key`, `--remote`, `--settle`", "nothing was run"] {
        assert!(o.stderr.contains(words), "{words}: {}", o.stderr);
    }
    assert_eq!(fs::read(&log).unwrap(), before);
    // `--settle` is an option of the form and takes no value: the reason behind it stays the reason.
    let o = fx.must(&["cleanup", "add", "build", "/tmp/no-such-folder", "--settle", "--why", "a folder"]);
    assert!(o.stdout.contains("/tmp/no-such-folder"), "{}", o.all());
    let o = fx.bf(&["status", "--json", "--verbose"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["refused"].as_str().unwrap().contains("--verbose"), "{}", o.all());
    assert!(o.json()["do_this"][0].as_str().unwrap().contains("no option but"), "{}", o.all());
    // The hooks take what the settings of another release give them, and a word of the earlier flow keeps its answer.
    assert_eq!(fx.bf_stdin(&fx.root, &["guard", "--newer"], "{}").code, 0);
    assert!(fx.bf(&["gate", "status", "--x"]).stderr.contains("is gone"));
}
