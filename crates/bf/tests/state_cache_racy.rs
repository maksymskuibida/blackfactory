//! U-210 (C-49, R-113 acceptance 1): the stat key sees a change of size, change time or inode, and a
//! record rewritten at the same size within the same tick as the walk, with every stat unchanged.

mod common;
use bf::inputsgen;
use bf::statecache::key::{self, Facts};
use common::*;
use std::fs;
use std::io::{Seek, Write};
use std::path::Path;

fn put(dir: &Path, name: &str, text: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

#[test]
fn state_cache_racy_a_walk_finds_a_change_of_size_inode_added_and_removed() {
    let fx = Fx::new();
    let dir = fx.root.join("scratch");
    put(&dir, "a.toml", "x = 1\n");
    put(&dir, "b.toml", "x = 1\n");
    put(&dir, "c.toml", "x = 1\n");
    let first = key::walk(&dir, None);
    assert!(first.cold);
    assert_eq!(first.added.len(), 3);
    // Judged from facts of long ago, nothing is racy: only the keys decide.
    let later = key::now_ns() + 3_600_000_000_000;
    let base = key::walk_at(&dir, Some(&first.facts), later);
    assert!(!base.moved());
    assert!(base.facts.files.values().all(|e| e.hash.is_none()));
    // A size change.
    put(&dir, "a.toml", "x = 12\n");
    // A new inode at the same size: written elsewhere, renamed over.
    fs::write(dir.join("b.tmp-new"), "x = 2\n").unwrap();
    fs::rename(dir.join("b.tmp-new"), dir.join("b.toml")).unwrap();
    // Added and removed.
    put(&dir, "d.toml", "x = 1\n");
    fs::remove_file(dir.join("c.toml")).unwrap();
    let w = key::walk_at(&dir, Some(&base.facts), later);
    assert_eq!(w.changed, vec!["a.toml", "b.toml"]);
    assert_eq!(w.added, vec!["d.toml"]);
    assert_eq!(w.removed, vec!["c.toml"]);
}

#[test]
fn state_cache_racy_a_rewrite_at_the_same_size_in_the_same_tick_is_read_in_full() {
    let fx = Fx::new();
    let dir = fx.root.join("scratch");
    put(&dir, "r.toml", "title = \"aaaa\"\n");
    // Every walk time is pinned to the file's own change time, so no pause of the machine can age the file.
    let t0 = key::file_key(&dir.join("r.toml")).unwrap().ctime;
    let first = key::walk_at(&dir, None, t0 as u64);
    // Fresh: the walk kept a hash of its content, because its change time is not two seconds old.
    let old_hash = first.facts.files["r.toml"].hash.clone();
    assert!(old_hash.is_some());
    // Rewrite in place, same size.
    let mut f = fs::OpenOptions::new()
        .write(true)
        .open(dir.join("r.toml"))
        .unwrap();
    f.seek(std::io::SeekFrom::Start(0)).unwrap();
    f.write_all(b"title = \"bbbb\"\n").unwrap();
    drop(f);
    // The same tick, built: some file systems move the change time by a tick on a rewrite, so the facts
    // are made as the same tick would leave them, the file's current key with the old content's hash.
    // Only the comparison of content can see the change.
    let now_key = key::file_key(&dir.join("r.toml")).unwrap();
    let mut stale = first.facts.clone();
    stale.files.get_mut("r.toml").unwrap().key = now_key;
    let t1 = now_key.ctime.max(t0) as u64;
    let second = key::walk_at(&dir, Some(&stale), t1);
    assert_eq!(stale.files["r.toml"].key, now_key);
    assert_eq!(second.changed, vec!["r.toml"]);
    assert_ne!(second.facts.files["r.toml"].hash, old_hash);
    // Facts that carry the key and the hash of the content now: not reported, though still racy.
    let third = key::walk_at(&dir, Some(&second.facts), t1);
    assert!(third.changed.is_empty());
    assert!(third.facts.files["r.toml"].hash.is_some());
}

#[test]
fn state_cache_racy_an_old_file_is_not_read_again_and_a_young_one_is() {
    let fx = Fx::new();
    let dir = fx.root.join("scratch");
    put(&dir, "r.toml", "title = \"aaaa\"\n");
    let ctime = key::file_key(&dir.join("r.toml")).unwrap().ctime;
    let first = key::walk_at(&dir, None, ctime as u64);
    assert_eq!(first.facts.files["r.toml"].key.ctime, ctime);
    assert!(key::racy(ctime, ctime as u64));
    assert!(!key::racy(ctime, ctime as u64 + 3_000_000_000));
    let aged = key::walk_at(&dir, Some(&first.facts), ctime as u64 + 3_000_000_000);
    assert!(aged.facts.files["r.toml"].hash.is_none());
}

#[test]
fn state_cache_racy_a_record_change_or_a_walk_with_no_part_moves_the_input_counter() {
    let fx = Fx::new();
    let p = fx.project();
    let before = inputsgen::inputs(&p);
    let w = key::walk_records(&p, None).unwrap();
    assert!(w.cold);
    assert_eq!(inputsgen::inputs(&p), before + 1);
    let facts: Facts = w.facts;
    let w = key::walk_records(&p, Some(&facts)).unwrap();
    // Records written since a walk move the counter; nothing written moves nothing.
    let after_quiet = inputsgen::inputs(&p);
    assert!(!w.moved());
    assert_eq!(after_quiet, before + 1);
    put(&p.records_dir(), "ZZ-1.toml", "id = \"ZZ-1\"\n");
    let w2 = key::walk_records(&p, Some(&w.facts)).unwrap();
    assert!(w2.added.contains(&"ZZ-1.toml".to_string()));
    assert_eq!(inputsgen::inputs(&p), after_quiet + 1);
    fs::remove_file(p.records_dir().join("ZZ-1.toml")).unwrap();
    let w3 = key::walk_records(&p, Some(&w2.facts)).unwrap();
    assert_eq!(w3.removed, vec!["ZZ-1.toml"]);
    assert_eq!(inputsgen::inputs(&p), after_quiet + 2);
    // The receipt folder's walk moves nothing.
    let before = inputsgen::inputs(&p);
    let r = key::walk_receipts(&p, None);
    assert!(r.cold);
    assert_eq!(inputsgen::inputs(&p), before);
}
