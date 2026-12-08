//! The space folders (C-13, U-27): a space with no folders reads as empty, a rule's block is written
//! and removed with the other bytes of its layer unchanged, the one write function holds the limit,
//! and the places where the next units plug in are called where they should be.

mod common;
use bf::spacefiles::{self, rules, Change, MAX_BYTES, MAX_FILES};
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
fn space_folders_missing_folders_read_as_empty() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(spacefiles::files_on_disk(&p, SPACE).is_empty());
    assert!(spacefiles::accepted(&p, SPACE).unwrap().is_empty());
    assert_eq!(spacefiles::layer_text(&p, SPACE, "team"), "");
    assert!(spacefiles::layer_rows(&p, SPACE)
        .iter()
        .all(|(_, empty)| *empty));
    // Reading made none of the folders.
    assert!(!spacefiles::space_dir(&p, SPACE).join("rules").exists());
}

#[test]
fn space_folders_a_rule_block_is_written_and_removed_with_other_bytes_unchanged() {
    let fx = Fx::new();
    let human = "# Team rules\n\nWrite short functions.\n";
    write_human(&fx, "rules/team.md", human);
    let p = fx.project();
    assert_eq!(spacefiles::layer_text(&p, SPACE, "team"), human);

    let lock = bf::lock::workspace(&p, "test").unwrap();
    let body = "Name tests after what they prove.";
    rules::write_rule_block(
        &p,
        &lock,
        SPACE,
        "team",
        "RU-1",
        body,
        "rule.accepted",
        serde_json::json!({"rule": "RU-1"}),
    )
    .unwrap();
    let with = spacefiles::layer_text(&p, SPACE, "team");
    assert!(with.starts_with(human));
    assert!(with.contains(&format!(
        "{}\n{}\n{}\n",
        rules::open_line("RU-1"),
        body,
        rules::close_line("RU-1")
    )));
    // The file on disk is the accepted text, and its hash is the accepted one.
    let disk = std::fs::read(spacefiles::space_dir(&p, SPACE).join("rules/team.md")).unwrap();
    assert_eq!(disk, with.as_bytes());
    let acc = spacefiles::accepted(&p, SPACE).unwrap();
    assert_eq!(acc["rules/team.md"].hash, bf::util::sha256_hex(&disk));
    assert_eq!(acc["rules/team.md"].size, disk.len() as u64);

    rules::remove_rule_block(
        &p,
        &lock,
        SPACE,
        "team",
        "RU-1",
        "rule.retired",
        serde_json::json!({"rule": "RU-1"}),
    )
    .unwrap();
    assert_eq!(spacefiles::layer_text(&p, SPACE, "team"), human);
}

#[test]
fn space_folders_block_round_trip_is_exact_with_and_without_a_final_newline() {
    for base in ["", "plain\n", "no newline", "a\n\nb"] {
        let one = rules::put_block(base, "A-1", "one").unwrap();
        let two = rules::put_block(&one, "B-2", "two\nlines\n").unwrap();
        assert_eq!(rules::ids(&two), vec!["A-1", "B-2"]);
        // Either order of removal gives the first text back.
        let a = rules::remove_block(&rules::remove_block(&two, "A-1").unwrap(), "B-2").unwrap();
        let b = rules::remove_block(&rules::remove_block(&two, "B-2").unwrap(), "A-1").unwrap();
        assert_eq!(a, base, "base {base:?}");
        assert_eq!(b, base, "base {base:?}");
        // A block written again takes its old place and changes nothing else.
        let again = rules::put_block(&two, "A-1", "changed").unwrap();
        assert!(again.contains("changed") && !again.contains("one"));
        assert!(again.ends_with(&two[two.find("<!-- bf:rule B-2").unwrap()..]));
    }
}

#[test]
fn space_folders_a_block_holds_the_body_exactly_as_given() {
    let a = rules::put_block("", "A-1", "one").unwrap();
    let b = rules::put_block("", "A-1", "one\n").unwrap();
    assert_ne!(a, b);
    assert_eq!(a, "<!-- bf:rule A-1 -->\none\n<!-- bf:end A-1 -->\n");
    assert_eq!(b, "<!-- bf:rule A-1 -->\none\n\n<!-- bf:end A-1 -->\n");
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
fn space_folders_a_body_with_a_marker_or_a_bad_id_is_refused() {
    assert!(rules::put_block("", "A-1", "x\n<!-- bf:end A-1 -->\ny").is_err());
    assert!(rules::put_block("", "A-1", "<!-- bf:rule Z -->").is_err());
    assert!(rules::put_block("", "bad id", "x").is_err());
    assert!(rules::remove_block("text\n", "A-1").is_err());
    // An opening line with no closing line is not touched.
    assert!(rules::put_block("<!-- bf:rule A-1 -->\nx\n", "A-1", "y").is_err());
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
fn space_folders_the_text_a_brief_reads_is_the_accepted_one_not_the_disk() {
    let fx = Fx::new();
    write_human(&fx, "rules/build.md", "accepted\n");
    let p = fx.project();
    let path = spacefiles::space_dir(&p, SPACE).join("rules/build.md");
    std::fs::write(&path, "written by another hand\n").unwrap();
    assert_eq!(spacefiles::layer_text(&p, SPACE, "build"), "accepted\n");
}

#[test]
fn space_folders_the_size_note_is_for_a_long_section_only_and_never_cuts() {
    let fx = Fx::new();
    let p = fx.project();
    let limit = p.policy.rules.note_bytes;
    assert!(rules::size_note(&p, limit, &["team"]).is_none());
    let note = rules::size_note(&p, limit + 1, &["team", "build"]).unwrap();
    assert!(note.contains(&(limit + 1).to_string()) && note.contains("team, build"));
    assert!(!rules::judges_sentence().is_empty());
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

fn source(rel: &str) -> String {
    let dir = env!("CARGO_MANIFEST_DIR");
    std::fs::read_to_string(std::path::Path::new(dir).join(rel)).unwrap()
}

#[test]
fn space_folders_the_places_for_the_next_units_are_called_where_they_belong() {
    let calls: &[(&str, &[&str])] = &[
        (
            "src/run/brief.rs",
            &[
                "spacefiles::brief_sections(",
                "knowledge::brief_section(",
                "knowledge::writer_brief(",
                "rules::proposer_brief(",
                "spacefiles::look_quiet(",
            ],
        ),
        ("src/roles/design.rs", &["spacefiles::brief_sections("]),
        (
            "src/run/next.rs",
            &["knowledge::next_directive(", "rules::next_directive("],
        ),
        ("src/run/report.rs", &["spacefiles::look_quiet("]),
        (
            "src/doctor.rs",
            &["spacefiles::look_state(", "knowledge::doctor_lines_in("],
        ),
        (
            "src/cli/space/show.rs",
            &[
                "spacefiles::look(",
                "knowledge::space_show_notes(",
                "spacefiles::edit::put_back(",
            ],
        ),
        ("src/cli/space.rs", &["edit::cmd_edit(", "show::cmd_show("]),
    ];
    for (file, needles) in calls {
        let text = source(file);
        for n in *needles {
            assert!(text.contains(n), "{file} does not call {n}");
        }
    }
    // The stubs live in the files their units fill.
    assert!(source("src/spacefiles/layers.rs").contains("pub fn brief_sections"));
    assert!(source("src/spacefiles/edit.rs").contains("pub fn look"));
    assert!(source("src/spacefiles/edit.rs").contains("pub fn put_back"));
    for f in [
        "brief_section",
        "writer_brief",
        "next_directive",
        "doctor_lines",
        "space_show_notes",
    ] {
        assert!(source("src/knowledge.rs").contains(&format!("pub fn {f}")));
    }
    for f in ["proposer_brief", "next_directive"] {
        assert!(source("src/rules.rs").contains(&format!("pub fn {f}")));
    }
}

#[test]
fn space_folders_space_edit_and_put_back_answer_not_built_for_now() {
    // `bf space show` is built by unit U-41 and has its own tests in `space_layers.rs`.
    let fx = Fx::new();
    // `bf space show` is built (U-41): it lists the layers and no longer answers "not built".
    let o = fx.bf(&["space", "show"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("not built"), "{}", o.all());
    assert!(
        o.stdout
            .contains(&bf::strings::t("spacefiles.show.layers", &[])),
        "{}",
        o.all()
    );
    // `bf space edit` is built (U-28): a session of an intent is refused in the form of S-20.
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
    // `--put-back` is built (U-28): a number that names no write put back is refused.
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
