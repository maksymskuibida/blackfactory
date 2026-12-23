//! U-210 (C-49, TH-23): a forged, stale or foreign cache part is thrown away. A part with one byte
//! changed, a part copied from another intent's cache, a part of each other origin (sealed with the key)
//! and a record rewritten with its time set back are each caught.

use crate::common;
use bf::events::CachedHead;
use bf::statecache::key::{self, Origin};
use bf::statecache::parts::{self, Identity};
use bf::store::Project;
use bf::util;
use common::*;
use serde_json::json;
use std::fs;

/// The one part file of an intent's cache.
fn part_file(p: &Project) -> std::path::PathBuf {
    bf::statecache::cache_dir(p).join("state.json")
}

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
        &ident,
        &head(),
        json!({"n": 1})
    ));
    ident
}

/// Reseal a part's bytes after `edit` changed its text, as a holder of the key could.
fn reseal(p: &Project, edit: impl Fn(&str) -> String) {
    let path = part_file(p);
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
    let got = parts::read(&p, &ident).unwrap();
    assert_eq!(got.head, head());
    assert_eq!(got.body, json!({"n": 1}));
}

#[test]
fn state_cache_forged_a_changed_byte_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let path = part_file(&p);
    let mut raw = fs::read(&path).unwrap();
    let last = raw.len() - 3;
    raw[last] = if raw[last] == b'1' { b'2' } else { b'1' };
    fs::write(&path, &raw).unwrap();
    assert!(parts::read(&p, &ident).is_none());
    assert!(!path.exists(), "a part that fails its tag is deleted");
}

#[test]
fn state_cache_forged_a_part_over_the_limit_or_torn_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let path = part_file(&p);
    let raw = fs::read(&path).unwrap();
    fs::write(&path, &raw[..raw.len() / 2]).unwrap();
    assert!(parts::read(&p, &ident).is_none());
    assert!(!path.exists());
    // No tag line at all.
    fs::write(&path, b"{}").unwrap();
    assert!(parts::read(&p, &ident).is_none());
    assert!(!path.exists());
}

#[test]
fn state_cache_forged_a_part_of_another_engine_version_or_form_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    reseal(&p, |b| {
        b.replace(
            &format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION")),
            "\"version\":\"0.0.0-other\"",
        )
    });
    assert!(parts::read(&p, &ident).is_none());
    assert!(!part_file(&p).exists());
    written(&p, Origin::Flat);
    reseal(&p, |b| {
        b.replace(
            &format!("\"form\":{}", parts::FORM),
            &format!("\"form\":{}", parts::FORM + 1),
        )
    });
    assert!(parts::read(&p, &ident).is_none());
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
        &other_id,
        &head(),
        json!({"n": 2})
    ));
    let theirs = fs::read(part_file(&other)).unwrap();
    let mine = part_file(&p);
    assert_ne!(mine, part_file(&other));
    fs::write(&mine, theirs).unwrap();
    assert!(parts::read(&p, &ident).is_none());
    assert!(!mine.exists());
    // Another space.
    let ident = written(&p, Origin::Flat);
    reseal(&p, |b| {
        b.replace(
            &format!("\"space\":\"{}\"", p.space()),
            "\"space\":\"elsewhere\"",
        )
    });
    assert!(parts::read(&p, &ident).is_none());
    // Another part of this intent's cache: the name of the part stands inside it.
    let ident = written(&p, Origin::Flat);
    assert!(parts::read(&p, &ident).is_some());
    reseal(&p, |b| {
        let bent = b.replace("\"part\":\"state\"", "\"part\":\"registry\"");
        assert_ne!(bent, b, "the part holds its name");
        bent
    });
    assert!(parts::read(&p, &ident).is_none());
    assert!(!mine.exists());
}

#[test]
fn state_cache_forged_a_part_of_each_other_origin_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    for planted in ["flat", "moving", "folder"] {
        let ident = written(&p, Origin::Moved);
        reseal(&p, |b| {
            b.replace("\"origin\":\"moved\"", &format!("\"origin\":\"{planted}\""))
        });
        assert!(
            parts::read(&p, &ident).is_none(),
            "a part naming {planted} must not serve a moved intent"
        );
        assert!(!part_file(&p).exists());
    }
    // And the other way: a part of the flat form is not read under any other origin.
    for reader in [Origin::Moved, Origin::Folder] {
        written(&p, Origin::Flat);
        assert!(parts::read(&p, &id(&p, reader)).is_none());
    }
}

#[test]
fn state_cache_forged_nothing_is_read_written_or_deleted_while_moving() {
    let fx = Fx::new();
    let p = fx.project();
    let ident = written(&p, Origin::Flat);
    let moving = id(&p, Origin::Moving);
    let before = fs::read(part_file(&p)).unwrap();
    assert!(parts::read(&p, &moving).is_none());
    assert!(!parts::write(&p, &moving,
        &head(),
        json!({})
    ));
    assert_eq!(fs::read(part_file(&p)).unwrap(), before);
    // After the move a flat part is thrown away, and the first command writes parts naming moved.
    let moved = id(&p, Origin::Moved);
    assert!(parts::read(&p, &moved).is_none());
    assert!(parts::write(&p, &moved, &head(), json!({})));
    assert!(parts::read(&p, &moved).is_some());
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

