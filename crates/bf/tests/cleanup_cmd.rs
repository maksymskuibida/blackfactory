//! `bf cleanup add|done|stays|list`: the cleanup list of an intent, its events and its lines.

use crate::common;
use common::*;
use serde_json::Value;

fn entries(fx: &Fx) -> Vec<Value> {
    fx.must(&["cleanup", "list", "--json", "--no-size"]).json()["entries"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn an_entry_is_added_listed_and_taken_off() {
    let fx = Fx::new();
    let gone = fx.root.join("scratch-copy");
    let o = fx.must(&[
        "cleanup",
        "add",
        "copy",
        gone.to_str().unwrap(),
        "--why",
        "a copy for a trial",
    ]);
    assert!(o.stdout.contains("C-1"), "{}", o.all());
    let e = entries(&fx);
    assert_eq!(e.len(), 1);
    assert_eq!(e[0]["key"], "C-1");
    assert_eq!(e[0]["state"], "left");
    assert_eq!(e[0]["present"], false, "the path was never made");
    let text = fx.must(&["cleanup", "list", "--no-size"]).stdout;
    assert!(text.contains("bf cleanup done C-1"), "a gone path says so: {text}");
    fx.must(&["cleanup", "done", "C-1"]);
    assert_eq!(entries(&fx)[0]["state"], "done");
}

#[test]
fn done_for_a_path_still_there_is_recorded_with_a_note() {
    let fx = Fx::new();
    let dir = fx.root.join("build-out");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.bin"), vec![0u8; 4096]).unwrap();
    fx.must(&["cleanup", "add", "build", dir.to_str().unwrap(), "--why", "output"]);
    let o = fx.must(&["cleanup", "done", "C-1"]);
    assert!(o.stdout.contains("still there"), "{}", o.all());
    let list = fx.must(&["cleanup", "list", "--no-size"]).stdout;
    assert!(list.contains("Marked done, but the path is still there"), "{list}");
}

#[test]
fn an_entry_that_stays_keeps_its_reason() {
    let fx = Fx::new();
    fx.must(&["cleanup", "add", "session", "helper", "--why", "answers questions"]);
    fx.must(&["cleanup", "stays", "C-1", "--why", "the human wants it open"]);
    let e = entries(&fx);
    assert_eq!(e[0]["state"], "stays");
    assert_eq!(e[0]["stays_why"], "the human wants it open");
}

#[test]
fn a_bad_input_is_refused_with_what_why_and_steps() {
    let fx = Fx::new();
    let o = fx.bf(&["cleanup", "add", "tent", "/x", "--why", "w"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("tent"), "{}", o.all());
    let o = fx.bf(&["cleanup", "done", "C-9"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("C-9"), "{}", o.all());
    let o = fx.bf(&["cleanup", "frobnicate"]);
    assert_ne!(o.code, 0);
    assert!(entries(&fx).is_empty());
}

#[test]
fn the_key_can_be_chosen_and_is_not_used_twice() {
    let fx = Fx::new();
    fx.must(&["cleanup", "add", "other", "x", "--why", "w", "--key", "mine"]);
    let o = fx.bf(&["cleanup", "add", "other", "y", "--why", "w", "--key", "mine"]);
    assert_ne!(o.code, 0);
    fx.must(&["cleanup", "add", "other", "z", "--why", "w"]);
    let keys: Vec<String> = entries(&fx)
        .iter()
        .map(|e| e["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["mine", "C-1"]);
}

/// What a second machine with the key differs by: the id it keeps in its local folder.
fn second_machine(fx: &Fx) {
    std::fs::write(fx.root.join(".bf/machine-id"), "ffff0000\n").unwrap();
}

#[test]
fn a_sealed_entry_of_another_machine_is_not_looked_for_here() {
    let fx = Fx::new();
    let dir = fx.root.join("only-there");
    let path = dir.to_str().unwrap();
    fx.must(&["cleanup", "add", "build", path, "--why", "output"]);
    fx.must(&[
        "cleanup", "add", "copy", "branch-x", "--remote", "--why", "pushed",
    ]);
    let here = fx.must(&["cleanup", "list", "--no-size"]).stdout;
    assert!(here.contains("bf cleanup done C-1"), "{here}");
    assert!(!here.contains("bf cleanup done C-2"), "{here}");
    second_machine(&fx);
    let there = fx.must(&["cleanup", "list", "--no-size"]).stdout;
    assert!(there.contains("on another machine"), "{there}");
    assert!(there.contains("on the remote"), "{there}");
    assert!(!there.contains("bf cleanup done"), "{there}");
    let e = entries(&fx);
    assert_eq!(e[0]["present"], Value::Null, "{e:?}");
    assert_eq!(e[0]["elsewhere"], "machine", "{e:?}");
    assert_eq!(e[1]["elsewhere"], "remote", "{e:?}");
    let next = fx.must(&["next"]).stdout;
    assert!(next.contains("only-there, on another machine"), "{next}");
}

fn worktree(fx: &Fx, name: &str) -> std::path::PathBuf {
    let dir = fx.root.join(name);
    git(
        &fx.root,
        &["worktree", "add", "-q", "--detach", dir.to_str().unwrap()],
    );
    dir
}

fn nobodys(fx: &Fx) -> Vec<String> {
    let v = fx.must(&["cleanup", "list", "--json", "--no-size"]).json();
    let all = v["nobodys"].as_array().unwrap().iter();
    all.map(|x| x.as_str().unwrap().to_string()).collect()
}

#[test]
fn a_worktree_marked_done_and_still_there_is_nobodys() {
    let fx = Fx::new();
    let dir = worktree(&fx, "wt-done");
    let path = dir.to_str().unwrap();
    fx.must(&["cleanup", "add", "worktree", path, "--why", "a branch"]);
    assert!(nobodys(&fx).is_empty(), "{:?}", nobodys(&fx));
    fx.must(&["cleanup", "done", "C-1"]);
    let next = fx.must(&["next"]).stdout;
    assert!(next.contains("wt-done"), "{next}");
    assert_eq!(nobodys(&fx).len(), 1);
}

#[cfg(unix)]
#[test]
fn a_worktree_is_named_through_a_link_and_not_by_a_folder_inside_it() {
    let fx = Fx::new();
    let dir = worktree(&fx, "wt-real");
    let build = dir.join("target");
    std::fs::create_dir_all(&build).unwrap();
    let inside = build.to_str().unwrap();
    fx.must(&["cleanup", "add", "build", inside, "--why", "output"]);
    assert_eq!(nobodys(&fx).len(), 1, "the worktree itself has no entry");
    let link = fx.root.join("wt-link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let through = link.to_str().unwrap();
    fx.must(&["cleanup", "add", "worktree", through, "--why", "a branch"]);
    assert!(nobodys(&fx).is_empty(), "{:?}", nobodys(&fx));
}

#[test]
fn an_entry_that_stays_shows_its_size() {
    let fx = Fx::new();
    let dir = fx.root.join("kept-out");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.bin"), vec![0u8; 2_000_000]).unwrap();
    fx.must(&["cleanup", "add", "build", dir.to_str().unwrap(), "--why", "w"]);
    fx.must(&["cleanup", "stays", "C-1", "--why", "needed"]);
    let mut cx = bf::statecache::Cx::uncached(&fx.project());
    let log = cx.log_lines().unwrap();
    let list = bf::standing::own::whole_cleanup(&fx.project(), &log);
    let size = bf::around::sizes::Size {
        bytes: 2_000_000,
        files: 1,
        partial: false,
    };
    let line = bf::around::cleanup::line(
        &list.entries[0],
        Some(&size),
        bf::around::cleanup::Presence::Still,
    );
    assert!(line.contains("stays: needed") && line.contains("2 MB"), "{line}");
}

#[test]
fn closing_an_entry_of_another_machine_takes_a_sentence_of_why() {
    let fx = Fx::new();
    let dir = fx.root.join("far-away");
    let path = dir.to_str().unwrap();
    fx.must(&["cleanup", "add", "build", path, "--why", "output"]);
    fx.must(&[
        "cleanup", "add", "copy", "branch-x", "--remote", "--why", "pushed",
    ]);
    second_machine(&fx);
    let o = fx.bf(&["cleanup", "done", "C-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("another machine"), "{}", o.all());
    assert_eq!(entries(&fx)[0]["state"], "left");
    let o = fx.must(&["cleanup", "done", "C-1", "--why", "that machine is gone"]);
    assert!(o.stdout.contains("Nothing was looked at here"), "{}", o.all());
    assert_eq!(entries(&fx)[0]["state"], "done");
    // The remote is the same from every machine.
    fx.must(&["cleanup", "done", "C-2"]);
}

/// The cleanup lines of the final page.
fn on_the_final_page(fx: &Fx) -> Vec<String> {
    let mut cx = bf::statecache::Cx::new(&fx.project());
    let want = bf::flowcmd::gather::Want { content: false };
    let g = bf::flowcmd::gather::gather(&mut cx, None, want).unwrap();
    let standing = bf::flow::decide::decide(&g.input());
    let (_, _, sections) = bf::flowcmd::final_page::final_parts(&mut cx, &g, &standing).unwrap();
    let last = sections.last().unwrap().entries.iter();
    last.map(|e| format!("{} {}", e.kind, e.sentence)).collect()
}

#[test]
fn an_entry_of_another_machine_does_not_hide_a_worktree_on_the_final_page() {
    let fx = Fx::new();
    let dir = worktree(&fx, "wt-same-path");
    let records = fx.project().records_dir();
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("design.md"), "# Design\n").unwrap();
    let path = dir.to_str().unwrap();
    fx.must(&["cleanup", "add", "worktree", path, "--why", "a branch"]);
    let unnamed = |fx: &Fx| {
        let page = on_the_final_page(fx);
        page.iter().any(|l| l.contains("no entry names"))
    };
    assert!(!unnamed(&fx), "{:?}", on_the_final_page(&fx));
    second_machine(&fx);
    assert!(unnamed(&fx), "{:?}", on_the_final_page(&fx));
}

#[test]
fn the_list_shows_the_size_of_an_entry_that_stays() {
    let fx = Fx::new();
    let dir = fx.root.join("kept-out");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.bin"), vec![0u8; 2_000_000]).unwrap();
    fx.must(&["cleanup", "add", "build", dir.to_str().unwrap(), "--why", "w"]);
    fx.must(&["cleanup", "stays", "C-1", "--why", "needed"]);
    let said = fx.must(&["cleanup", "list"]).stdout;
    assert!(said.contains("stays: needed") && said.contains("2 MB"), "{said}");
}

#[test]
fn one_call_puts_several_things_on_the_list_and_one_takes_them_off() {
    let fx = Fx::new();
    let v = fx
        .must(&["cleanup", "add", "other", "b/1", "b/2", "b/3", "b/2", "--why", "left over", "--json"])
        .json();
    let keys: Vec<&str> = v["added"].as_array().unwrap().iter().map(|x| x["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["C-1", "C-2", "C-3"], "{v}");
    let e = entries(&fx);
    assert_eq!(e[2]["target"], "b/3", "{e:?}");
    fx.must(&["cleanup", "stays", "C-1", "C-3", "--why", "still used"]);
    // A key that is not there refuses the call before anything is written.
    fx.refused(&["cleanup", "done", "C-2", "C-9"]);
    assert_eq!(entries(&fx)[1]["state"], "left");
    let said = fx.must(&["cleanup", "done", "C-2", "C-3"]).stdout;
    assert!(said.contains("b/2") && said.contains("b/3"), "{said}");
    let states: Vec<String> = entries(&fx).iter().map(|e| e["state"].as_str().unwrap().to_string()).collect();
    assert_eq!(states, ["stays", "done", "done"]);
}

#[test]
fn two_ways_to_write_one_path_are_one_entry() {
    let fx = Fx::new();
    fx.must(&["cleanup", "add", "worktree", "a", "./a", "b/../a/", "--why", "w"]);
    assert_eq!(entries(&fx).len(), 1, "{:?}", entries(&fx));
}

#[test]
fn a_call_with_one_bad_target_or_one_key_for_several_writes_nothing() {
    let fx = Fx::new();
    fx.refused(&["cleanup", "add", "other", "a", "", "--why", "w"]);
    let o = fx.refused(&["cleanup", "add", "other", "a", "b", "--why", "w", "--key", "mine"]);
    assert!(o.stderr.contains("mine"), "{}", o.stderr);
    assert!(entries(&fx).is_empty());
}

#[test]
fn settle_closes_the_entry_that_is_there_and_takes_only_paths_of_this_machine() {
    let fx = Fx::new();
    let path = worktree(&fx, "wt").display().to_string();
    fx.must(&["cleanup", "add", "worktree", &path, "--why", "a branch"]);
    let said = fx.must(&["cleanup", "add", "worktree", &path, "--settle", "--why", "still read"]).stdout;
    assert!(said.contains("C-1") && said.contains("stays"), "{said}");
    let e = entries(&fx);
    assert_eq!((e.len(), &e[0]["state"], &e[0]["stays_why"]), (1, &"stays".into(), &"still read".into()), "{e:?}");
    git(&fx.root, &["worktree", "remove", &path]);
    fx.must(&["cleanup", "add", "worktree", &path, "--settle", "--why", "merged"]);
    assert_eq!(entries(&fx)[0]["state"], "done");
    for more in [&["session", "s1"][..], &["copy", "x", "--remote"], &["copy", "x", "--key", "k"]] {
        let o = fx.refused(&[&["cleanup", "add"], more, &["--settle", "--why", "w"]].concat());
        assert!(o.stderr.contains("--settle"), "{}", o.stderr);
    }
    fx.refused(&["cleanup", "add", "worktree", &path, "--settle"]);
    assert_eq!(entries(&fx).len(), 1);
    // Every open entry of the path is closed, whatever it calls it.
    fx.must(&["cleanup", "add", "worktree", &path, "--why", "one"]);
    fx.must(&["cleanup", "add", "copy", &path, "--why", "two"]);
    let said = fx.must(&["cleanup", "add", "worktree", &path, "--settle", "--why", "merged"]).stdout;
    assert!(said.contains("C-2") && said.contains("C-3") && said.contains("is gone"), "{said}");
    assert!(entries(&fx).iter().all(|e| e["state"] == "done"), "{:?}", entries(&fx));
    // Of a path that nobody listed it is not said that something went away.
    let never = fx.root.join("never").display().to_string();
    let said = fx.must(&["cleanup", "add", "worktree", &never, "--settle", "--why", "merged"]).stdout;
    assert!(said.contains("nothing is on the disk") && !said.contains("is gone"), "{said}");
}
