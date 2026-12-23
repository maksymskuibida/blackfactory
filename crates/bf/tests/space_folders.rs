//! The one function that writes a space's files: its limits, the paths and links it refuses, and the copy
//! for a new space.

use crate::common;
use bf::spacefiles::{self, Change, MAX_BYTES, MAX_FILES};
use common::*;
use std::collections::BTreeMap;

const SPACE: &str = "default";

fn write_human(fx: &Fx, rel: &str, text: &str) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[Change::put(rel, text.as_bytes().to_vec())],
        "space.edit.accepted",
        serde_json::json!({"change": "t"}),
    )
    .unwrap();
}

#[test]
fn space_folders_a_removal_through_a_linked_folder_leaves_the_target_alone() {
    let fx = Fx::new();
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let root = spacefiles::space_dir(&p, SPACE);
    let outside = fx.root.join("elsewhere2");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("team.md"), "keep").unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("rules")).unwrap();
    let r = spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[Change::remove("rules/team.md")],
        "space.edit.accepted",
        serde_json::json!({}),
    );
    assert!(r.is_err());
    assert_eq!(std::fs::read(outside.join("team.md")).unwrap(), b"keep");
}

#[test]
fn space_folders_kept_texts_are_not_written_through_a_linked_seen_folder() {
    let fx = Fx::new();
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let root = spacefiles::space_dir(&p, SPACE);
    let outside = fx.root.join("elsewhere3");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("seen")).unwrap();
    let r = spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[Change::put("rules/team.md", vec![1])],
        "space.edit.accepted",
        serde_json::json!({}),
    );
    assert!(r.is_err());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(!root.join("rules/team.md").exists());
}

#[test]
fn space_folders_a_refusal_on_the_second_change_writes_nothing_of_the_first() {
    let fx = Fx::new();
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let root = spacefiles::space_dir(&p, SPACE);
    let outside = fx.root.join("elsewhere4");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("templates")).unwrap();
    let r = spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[
            Change::put("rules/team.md", vec![1]),
            Change::put("templates/idea.md", vec![2]),
        ],
        "space.edit.accepted",
        serde_json::json!({}),
    );
    assert!(r.is_err());
    assert!(!root.join("rules/team.md").exists());
    assert!(!root.join("rules").exists());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

#[test]
fn space_folders_the_limit_holds_files_and_bytes() {
    let mut acc = BTreeMap::new();
    for i in 0..MAX_FILES {
        acc.insert(
            format!("documents/{i}.md"),
            spacefiles::Accepted {
                hash: String::new(),
                size: 1,
            },
        );
    }
    assert!(spacefiles::check_limit_in(&acc, &[Change::put("documents/0.md", vec![1; 5])]).is_ok());
    assert!(spacefiles::check_limit_in(&acc, &[Change::put("documents/new.md", vec![])]).is_err());
    let swap = [
        Change::remove("documents/0.md"),
        Change::put("documents/new.md", vec![]),
    ];
    assert!(spacefiles::check_limit_in(&acc, &swap).is_ok());
    let big = vec![0u8; MAX_BYTES as usize];
    assert!(
        spacefiles::check_limit_in(&BTreeMap::new(), &[Change::put("documents/b.md", big)]).is_ok()
    );
    let over = vec![0u8; MAX_BYTES as usize + 1];
    assert!(
        spacefiles::check_limit_in(&BTreeMap::new(), &[Change::put("documents/b.md", over)])
            .is_err()
    );
}

#[test]
fn space_folders_the_write_refuses_other_paths_and_links_and_writes_nothing() {
    let fx = Fx::new();
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    for bad in ["policy.toml", "rules/../x.md", "/etc/x", "rules"] {
        let r = spacefiles::write(
            &p,
            &lock,
            SPACE,
            &[Change::put(bad, vec![1])],
            "space.edit.accepted",
            serde_json::json!({}),
        );
        assert!(r.is_err(), "{bad}");
    }
    // A folder that is a link is refused and its target is left alone.
    let root = spacefiles::space_dir(&p, SPACE);
    let outside = fx.root.join("elsewhere");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("rules")).unwrap();
    let r = spacefiles::write(
        &p,
        &lock,
        SPACE,
        &[Change::put("rules/team.md", vec![1])],
        "space.edit.accepted",
        serde_json::json!({}),
    );
    assert!(r.is_err());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(spacefiles::accepted(&p, SPACE).unwrap().is_empty());
}

#[test]
fn space_folders_a_new_space_copies_organisation_and_stage_layers_once() {
    let fx = Fx::new();
    for (rel, text) in [
        ("rules/organisation.md", "org\n"),
        ("rules/build.md", "stage\n"),
        ("rules/team.md", "team\n"),
        ("templates/idea.md", "template\n"),
    ] {
        write_human(&fx, rel, text);
    }
    let p = fx.project();
    let mut names: Vec<String> = spacefiles::new_space_copy(&p)
        .into_iter()
        .map(|c| c.path)
        .collect();
    names.sort();
    assert_eq!(names, vec!["rules/build.md", "rules/organisation.md"]);
}

#[test]
fn space_folders_space_edit_and_put_back_answer_not_built_for_now() {
    // `bf space show` is built and has its own tests in `space_layers.rs`.
    let fx = Fx::new();
    // `bf space show` is built: it lists the layers and no longer answers "not built".
    let o = fx.bf(&["space", "show"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("not built"), "{}", o.all());
    assert!(
        o.stdout
            .contains(&bf::strings::t("spacefiles.show.layers", &[])),
        "{}",
        o.all()
    );
    // `bf space edit` is built: a session of an intent is refused.
    let o = fx.bf(&["space", "edit"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&bf::strings::t(
            "cli.refusal.space_edit.wrong_session.because",
            &[]
        )),
        "{}",
        o.all()
    );
    // `--put-back` is built: a number that names no write put back is refused.
    let o = fx.bf(&["space", "show", "--put-back", "1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&bf::strings::t(
            "cli.refusal.put_back.no_event.because",
            &[("n", "1")]
        )),
        "{}",
        o.all()
    );
}
