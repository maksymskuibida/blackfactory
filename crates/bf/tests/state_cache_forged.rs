//! U-210 (C-49, TH-23): a forged, stale or foreign cache part is thrown away. A part with one byte
//! changed, a part copied from another intent's cache, a part of each other origin (sealed with the key)
//! and a record rewritten with its time set back are each caught.

mod common;
use bf::events::CachedHead;
use bf::statecache::key::{self, Origin};
use bf::statecache::parts::{self, Identity, Part};
use bf::store::Project;
use bf::util;
use common::*;
use serde_json::json;
use std::fs;

fn head() -> CachedHead {
    CachedHead {
        count: 3,
        len: 120,
        last_hash: "abc".into(),
        first_seq: 1,
    }
}

fn id(p: &Project, origin: Origin) -> Identity {
    Identity {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
        origin,
        first_hash: "first".into(),
    }
}

fn written(p: &Project, origin: Origin) -> Identity {
    let ident = id(p, origin);
    assert!(parts::write(
        p,
        Part::State,
        &ident,
        &head(),
        json!({"n": 1})
    ));
    ident
}

/// Reseal a part's bytes after `edit` changed its text, as a holder of the key could.
fn reseal(p: &Project, part: Part, edit: impl Fn(&str) -> String) {
    let path = part.path(p);
    let raw = fs::read_to_string(&path).unwrap();
    let body = raw.split_once('\n').unwrap().1;
    let body = edit(body);
    let key = p.read_key().unwrap();
    let tag = util::HmacKey::new(key.as_bytes()).hex(body.as_bytes());
    fs::write(&path, format!("{tag}\n{body}")).unwrap();
}

#[test]
fn state_cache_forged_a_part_that_was_written_is_read_back() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let got = parts::read(&p, Part::State, &ident).unwrap();
    assert_eq!(got.head, head());
    assert_eq!(got.body, json!({"n": 1}));
}

#[test]
fn state_cache_forged_a_changed_byte_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let path = Part::State.path(&p);
    let mut raw = fs::read(&path).unwrap();
    let last = raw.len() - 3;
    raw[last] = if raw[last] == b'1' { b'2' } else { b'1' };
    fs::write(&path, &raw).unwrap();
    assert!(parts::read(&p, Part::State, &ident).is_none());
    assert!(!path.exists(), "a part that fails its tag is deleted");
}

#[test]
fn state_cache_forged_a_part_over_the_limit_or_torn_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let path = Part::State.path(&p);
    let raw = fs::read(&path).unwrap();
    fs::write(&path, &raw[..raw.len() / 2]).unwrap();
    assert!(parts::read(&p, Part::State, &ident).is_none());
    assert!(!path.exists());
    // No tag line at all.
    fs::write(&path, b"{}").unwrap();
    assert!(parts::read(&p, Part::State, &ident).is_none());
    assert!(!path.exists());
}

#[test]
fn state_cache_forged_a_part_of_another_engine_version_or_form_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    reseal(&p, Part::State, |b| {
        b.replace(
            &format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION")),
            "\"version\":\"0.0.0-other\"",
        )
    });
    assert!(parts::read(&p, Part::State, &ident).is_none());
    assert!(!Part::State.path(&p).exists());
    written(&p, Origin::Flat);
    reseal(&p, Part::State, |b| {
        b.replace(&format!("\"form\":{}", parts::FORM), "\"form\":9")
    });
    assert!(parts::read(&p, Part::State, &ident).is_none());
}

#[test]
fn state_cache_forged_a_part_copied_from_another_intent_or_part_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    // Another intent of the same workspace, sealed with the same key.
    let mut other = p.clone();
    other.layout = other.layout.with_intent("default", "other").unwrap();
    let other_id = Identity {
        intent: "other".into(),
        ..ident.clone()
    };
    assert!(parts::write(
        &other,
        Part::State,
        &other_id,
        &head(),
        json!({"n": 2})
    ));
    let theirs = fs::read(Part::State.path(&other)).unwrap();
    let mine = Part::State.path(&p);
    assert_ne!(mine, Part::State.path(&other));
    fs::write(&mine, theirs).unwrap();
    assert!(parts::read(&p, Part::State, &ident).is_none());
    assert!(!mine.exists());
    // A part of another name copied over a part: the file's own name is part of what it says.
    written(&p, Origin::Flat);
    fs::copy(Part::State.path(&p), Part::Records.path(&p)).unwrap();
    assert!(parts::read(&p, Part::Records, &ident).is_none());
    // Another space.
    let ident = written(&p, Origin::Flat);
    reseal(&p, Part::State, |b| {
        b.replace(
            &format!("\"space\":\"{}\"", p.space()),
            "\"space\":\"elsewhere\"",
        )
    });
    assert!(parts::read(&p, Part::State, &ident).is_none());
}

#[test]
fn state_cache_forged_a_part_of_each_other_origin_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    for planted in ["flat", "moving", "folder"] {
        let ident = written(&p, Origin::Moved);
        reseal(&p, Part::State, |b| {
            b.replace("\"origin\":\"moved\"", &format!("\"origin\":\"{planted}\""))
        });
        assert!(
            parts::read(&p, Part::State, &ident).is_none(),
            "a part naming {planted} must not serve a moved intent"
        );
        assert!(!Part::State.path(&p).exists());
    }
    // And the other way: a part of the flat form is not read under any other origin.
    for reader in [Origin::Moved, Origin::Folder] {
        written(&p, Origin::Flat);
        assert!(parts::read(&p, Part::State, &id(&p, reader)).is_none());
    }
}

#[test]
fn state_cache_forged_nothing_is_read_written_or_deleted_while_moving() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let moving = id(&p, Origin::Moving);
    let before = fs::read(Part::State.path(&p)).unwrap();
    assert!(parts::read(&p, Part::State, &moving).is_none());
    assert!(!parts::write(
        &p,
        Part::Records,
        &moving,
        &head(),
        json!({})
    ));
    parts::discard_all(&p, Origin::Moving);
    assert_eq!(fs::read(Part::State.path(&p)).unwrap(), before);
    assert!(!Part::Records.path(&p).exists());
    // After the move a flat part is thrown away, and the first command writes parts naming moved.
    let moved = id(&p, Origin::Moved);
    assert!(parts::read(&p, Part::State, &moved).is_none());
    assert!(parts::write(&p, Part::State, &moved, &head(), json!({})));
    assert!(parts::read(&p, Part::State, &moved).is_some());
    let _ = ident;
}

#[test]
fn state_cache_forged_the_origin_follows_the_marker_and_the_event() {
    let fx = Fx::new();
    let p = fx.project();
    assert_ne!(key::origin_with(&p, None), Origin::Moving);
    let marker = key::marker_path(&p);
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(&marker, "").unwrap();
    assert_eq!(key::origin_with(&p, None), Origin::Moving);
    assert_eq!(key::origin_with(&p, Some(7)), Origin::Moved);
    fs::remove_file(&marker).unwrap();
    assert!(matches!(
        key::origin_with(&p, Some(7)),
        Origin::Flat | Origin::Folder
    ));
}

#[test]
fn state_cache_forged_a_record_rewritten_with_its_time_set_back_is_read_again() {
    let fx = Fx::new();
    let dir = fx.root.join("scratch-records");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("U-1.toml");
    fs::write(&file, "title = \"aaaa\"\n").unwrap();
    let old = fs::metadata(&file).unwrap().modified().unwrap();
    let first = key::walk(&dir, None);
    assert_eq!(first.added, vec!["U-1.toml".to_string()]);
    // Rewrite at the same size, put the modified time back.
    fs::write(&file, "title = \"bbbb\"\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let second = key::walk(&dir, Some(&first.facts));
    assert_eq!(second.changed, vec!["U-1.toml".to_string()]);
    // Walked long after, the change time (which cannot be set back) still tells.
    let third = key::walk_at(&dir, Some(&second.facts), key::now_ns() + 60_000_000_000);
    assert!(third.changed.is_empty());
    fs::write(&file, "title = \"cccc\"\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let fourth = key::walk_at(&dir, Some(&third.facts), key::now_ns() + 120_000_000_000);
    assert_eq!(fourth.changed, vec!["U-1.toml".to_string()]);
}
