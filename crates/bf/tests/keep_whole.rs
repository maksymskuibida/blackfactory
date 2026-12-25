//! The engine takes nothing of the human's away that it cannot give back whole: a text over the limit of one, and one that
//! no longer fits beside the texts kept before, stay where they are and are told with the way on.

use crate::common::*;
use bf::events;
use bf::spacefiles::{self, edit, Change};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const SPACE: &str = "default";
const FILE: &str = "documents/a.md";

fn accept(fx: &Fx, rel: &str, text: &str) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let changes = [Change::put(rel, text.into())];
    let fields = json!({"change": "t"});
    spacefiles::write(&p, &lock, SPACE, &changes, "space.edit.accepted", fields).unwrap();
}

fn in_force(fx: &Fx, rel: &str) -> PathBuf {
    spacefiles::space_dir(&fx.project(), SPACE).join(rel)
}

fn found_dir(fx: &Fx) -> PathBuf {
    fx.state_dir().join("spaces").join(SPACE).join("found")
}

fn put_backs(fx: &Fx) -> Vec<Value> {
    let log = events::load_workspace_log(&fx.project()).unwrap();
    let all = log.events.into_iter();
    all.filter(|e| e["kind"] == "space.edit.put_back").collect()
}

fn refused(o: &Out, rel: &str) -> bool {
    let label = bf::strings::t("cli.refusal.part.refused", &[]);
    o.stdout.contains(&label) && o.stdout.contains(&format!("{rel}`"))
}

#[test]
fn a_new_or_changed_file_over_the_limit_of_one_text_stays() {
    for rel in ["documents/new.md", FILE] {
        for over in [0, 1] {
            let fx = Fx::new();
            accept(&fx, FILE, "Accepted.\n");
            let text = "x".repeat(edit::KEPT_TEXT_MAX + over);
            fs::write(in_force(&fx, rel), &text).unwrap();
            let shown = fx.bf(&["space", "show"]);
            assert_eq!(refused(&shown, rel), over == 1, "{rel} {over}: {}", shown.all());
            let left = fs::read_to_string(in_force(&fx, rel)).ok();
            assert_eq!(left.as_deref() == Some(&text), over == 1, "{rel} {over}");
            assert_eq!(put_backs(&fx).len(), 1 - over, "{rel} {over}");
            let kept = found_dir(&fx).join(bf::util::sha256_hex(text.as_bytes()));
            assert_eq!(fs::read_to_string(kept).ok().as_deref() == Some(&text), over == 0, "{rel} {over}");
        }
    }
}

#[test]
fn a_full_folder_of_kept_texts_loses_none_and_takes_no_new_one() {
    let fx = Fx::new();
    accept(&fx, FILE, "Accepted.\n");
    let found = found_dir(&fx);
    fs::create_dir_all(&found).unwrap();
    let old = fs::File::create(found.join("0ld")).unwrap();
    old.set_len(edit::KEPT_SPACE_MAX - 5).unwrap();
    // Five bytes fit, and the same text again needs no more room.
    for _ in 0..2 {
        fs::write(in_force(&fx, FILE), "five\n").unwrap();
        fx.bf(&["space", "show"]);
        assert_eq!(fs::read_to_string(in_force(&fx, FILE)).unwrap(), "Accepted.\n");
    }
    assert_eq!(put_backs(&fx).len(), 2);

    fs::write(in_force(&fx, FILE), "x").unwrap();
    let shown = fx.bf(&["space", "show"]);
    assert!(refused(&shown, FILE), "{}", shown.all());
    // The steps name the folder that is full.
    assert!(shown.stdout.contains("spaces/default/found`"), "{}", shown.all());
    assert_eq!(fs::read_to_string(in_force(&fx, FILE)).unwrap(), "x");
    assert_eq!(fs::read_dir(&found).unwrap().count(), 2);
    assert_eq!(put_backs(&fx).len(), 2);

    fs::remove_file(found.join("0ld")).unwrap();
    fx.bf(&["space", "show"]);
    assert_eq!(fs::read_to_string(in_force(&fx, FILE)).unwrap(), "Accepted.\n");
}

/// The text printed for the human shows signs as codes, so the print names the file that holds the bytes as they were.
#[test]
fn the_print_of_a_text_found_names_the_file_that_holds_it_whole() {
    let fx = Fx::new();
    accept(&fx, FILE, "Accepted.\n");
    let bytes = [0xff, 0x00, 0x1b, b'a'];
    fs::write(in_force(&fx, "documents/picture.png"), bytes).unwrap();
    fx.bf(&["space", "show"]);
    let n = put_backs(&fx)[0]["seq"].to_string();
    let shown = fx.bf(&["space", "show", "--put-back", &n]);
    let kept = found_dir(&fx).join(bf::util::sha256_hex(&bytes));
    assert!(shown.stdout.contains(&format!("`{}`", kept.display())), "{}", shown.all());
    assert_eq!(fs::read(kept).unwrap(), bytes);
}

#[test]
fn a_new_intent_takes_the_accepted_template_and_never_the_one_in_the_folder() {
    let fx = Fx::new();
    let rel = "templates/idea.md";
    let file = in_force(&fx, rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "Not accepted.\n").unwrap();
    let template = || bf::intents::idea_template(&fx.project(), SPACE);
    assert_eq!(template(), None);
    fs::remove_file(&file).unwrap();
    accept(&fx, rel, "Accepted.\n");
    fs::write(&file, "Not accepted.\n").unwrap();
    assert_eq!(template().as_deref(), Some("Accepted.\n"));
}

#[test]
fn a_link_in_the_place_of_the_folder_of_kept_texts_gets_nothing_and_loses_nothing() {
    let fx = Fx::new();
    accept(&fx, FILE, "Accepted.\n");
    let other = tempfile::tempdir().unwrap();
    let old = fs::File::create(other.path().join("old")).unwrap();
    old.set_len(edit::KEPT_SPACE_MAX + 1).unwrap();
    let found = found_dir(&fx);
    fs::create_dir_all(found.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(other.path(), &found).unwrap();
    fs::write(in_force(&fx, FILE), "mine\n").unwrap();
    let shown = fx.bf(&["space", "show"]);
    assert!(refused(&shown, FILE), "{}", shown.all());
    let why = bf::strings::t("spacefiles.not_put_back.no_real_folder", &[]);
    assert!(!why.is_empty() && shown.stdout.contains(&why), "{}", shown.all());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(in_force(&fx, FILE)).unwrap(), "mine\n");
    assert!(put_backs(&fx).is_empty());
}

/// The target is kept as text, so one that is no UTF-8 could not be given back.
#[test]
fn a_link_whose_target_is_no_text_stays() {
    use std::os::unix::ffi::OsStrExt;
    let target = std::ffi::OsStr::from_bytes(b"to/\xff\xfe");
    for rel in ["documents/new.md", FILE] {
        let fx = Fx::new();
        accept(&fx, FILE, "Accepted.\n");
        let link = in_force(&fx, rel);
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(target, &link).unwrap();
        let shown = fx.bf(&["space", "show"]);
        assert!(refused(&shown, rel), "{rel}: {}", shown.all());
        assert_eq!(fs::read_link(&link).unwrap().as_os_str(), target, "{rel}");
        assert!(put_backs(&fx).is_empty(), "{rel}");
    }
}
