//! U-205: the record and receipt generation counters move once after each write, after the file is
//! in place, and a counter that cannot move stays behind the files, never ahead (C-49, D-232).

mod common;
use bf::inputsgen as g;
use common::Fx;
use serde_json::json;
use std::fs;


fn rec(id: &str) -> serde_json::Value {
    json!({"id": id, "kind": "unit", "title": "Gen test"})
}

#[test]
fn inputs_gen_a_record_write_moves_the_counter_once_after_the_file() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let before = g::inputs(&p);
    p.write_record(&rec("U-90")).unwrap();
    assert!(p.record_path("U-90").unwrap().exists());
    assert_eq!(g::inputs(&p), before + 1);
    p.write_record(&rec("U-90")).unwrap();
    assert_eq!(g::inputs(&p), before + 2);
}

#[test]
fn inputs_gen_a_new_record_moves_once_and_a_refused_one_moves_nothing() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let before = g::inputs(&p);
    assert!(p.write_record_new(&rec("U-91")).unwrap());
    assert_eq!(g::inputs(&p), before + 1);
    assert!(!p.write_record_new(&rec("U-91")).unwrap());
    assert_eq!(g::inputs(&p), before + 1);
}

#[test]
fn inputs_gen_a_removal_moves_once_after_the_file_is_gone() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    p.write_record(&rec("U-92")).unwrap();
    let before = g::inputs(&p);
    assert!(p.remove_record("U-92").unwrap());
    assert!(!p.record_path("U-92").unwrap().exists());
    assert_eq!(g::inputs(&p), before + 1);
    assert!(!p.remove_record("U-92").unwrap());
    assert_eq!(g::inputs(&p), before + 1);
}

#[test]
fn inputs_gen_a_kill_between_the_write_and_the_move_leaves_the_counter_behind() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    g::move_inputs(&p).unwrap();
    let held = g::inputs(&p);
    assert!(held > 0);
    // A counter that cannot be moved stands for a process killed after the write: the file is in
    // place and the counter still holds what it held. The lock file's name is a directory, so the
    // move fails before it renames anything.
    let lock = g::inputs_path(&p).with_extension("gen.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir_all(&lock).unwrap();
    // The write is durable, so it is no failure: the late move is reported at the end of the command.
    assert!(p.write_record(&rec("U-93")).is_ok());
    assert!(p.record_path("U-93").unwrap().exists());
    assert_eq!(g::inputs(&p), held);
    fs::remove_dir(&lock).unwrap();
}

#[test]
fn inputs_gen_writers_moving_one_counter_at_once_lose_no_move() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let path = g::inputs_path(&p);
    let start = g::inputs(&p);
    let (threads, each) = (8u64, 25u64);
    let hs: Vec<_> = (0..threads)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut seen = vec![];
                for _ in 0..each {
                    seen.push(g::move_at(&path).unwrap());
                }
                seen
            })
        })
        .collect();
    let mut all: Vec<u64> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len() as u64, threads * each);
    assert_eq!(g::inputs(&p), start + threads * each);
}

#[test]
fn inputs_gen_a_receipt_moves_the_receipt_counter_once_and_not_the_record_counter() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let (r0, i0) = (g::receipts(&p), g::inputs(&p));
    let v = bf::evidence::write_receipt(&p, json!({"check": "attached:x", "unit": "U-1"}))
        .unwrap();
    assert!(p
        .receipts_dir()
        .join(format!("{}.toml", v["id"].as_str().unwrap()))
        .exists());
    assert_eq!(g::receipts(&p), r0 + 1);
    assert_eq!(g::inputs(&p), i0);
}

#[test]
fn inputs_gen_the_workspace_counter_moves_by_its_own_call() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let w = g::workspace_inputs(&p);
    assert_eq!(g::move_workspace_inputs(&p).unwrap(), w + 1);
    assert_eq!(g::workspace_inputs(&p), w + 1);
}

/// A counter that cannot move after a write that is durable is no failure of the write: the writer
/// returns Ok, the file is in place and the counter is behind it. The end of the command reports the
/// failed move, and the move is made once when the block is gone (r1.12).
#[test]
fn inputs_gen_a_failed_move_after_a_durable_write_is_reported_apart_from_the_write() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    g::move_inputs(&p).unwrap();
    let held = g::inputs(&p);
    assert!(held > 0);
    let lock = g::inputs_path(&p).with_extension("gen.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir_all(&lock).unwrap();
    p.write_record(&rec("U-94")).expect("the write is durable");
    assert!(p.record_path("U-94").unwrap().exists());
    assert_eq!(g::inputs(&p), held, "the counter is behind the file");
    assert!(
        bf::events::after_command().is_err(),
        "the late failure of the command"
    );
    fs::remove_dir(&lock).unwrap();
    g::settle_due().expect("the block is gone");
    assert_eq!(g::inputs(&p), held + 1, "moved once");
    g::settle_due().unwrap();
    assert_eq!(g::inputs(&p), held + 1, "nothing left due");
    assert!(bf::events::after_command().is_ok());
}

#[test]
fn inputs_gen_a_removal_a_new_record_and_a_receipt_leave_a_failed_move_due() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    p.write_record(&rec("U-95")).unwrap();
    g::move_inputs(&p).unwrap();
    g::move_receipts(&p).unwrap();
    let (i, r) = (g::inputs(&p), g::receipts(&p));
    for path in [g::inputs_path(&p), g::receipts_path(&p)] {
        let lock = path.with_extension("gen.lock");
        let _ = fs::remove_file(&lock);
        fs::create_dir_all(&lock).unwrap();
    }
    assert!(p.write_record_new(&rec("U-96")).unwrap());
    assert!(p.remove_record("U-95").unwrap());
    let v = bf::evidence::write_receipt(&p, json!({"check": "attached:x", "unit": "U-1"}))
        .expect("the receipt is durable");
    assert!(p
        .receipts_dir()
        .join(format!("{}.toml", v["id"].as_str().unwrap()))
        .exists());
    assert_eq!((g::inputs(&p), g::receipts(&p)), (i, r));
    assert!(bf::events::after_command().is_err());
    for path in [g::inputs_path(&p), g::receipts_path(&p)] {
        fs::remove_dir(path.with_extension("gen.lock")).unwrap();
    }
    g::settle_due().unwrap();
    assert_eq!((g::inputs(&p), g::receipts(&p)), (i + 1, r + 1));
}

/// A record put through the context keeps its entry when the counter cannot move.
#[test]
fn inputs_gen_a_context_keeps_the_record_it_wrote_when_the_counter_cannot_move() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    g::move_inputs(&p).unwrap();
    let mut cx = bf::statecache::Cx::new(&p);
    let _ = cx.records(None).unwrap();
    let lock = g::inputs_path(&p).with_extension("gen.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir_all(&lock).unwrap();
    cx.write_record(&rec("U-97")).expect("durable");
    let ids: Vec<String> = cx
        .records(None)
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(ids.contains(&"U-97".to_string()), "{ids:?}");
    fs::remove_dir(&lock).unwrap();
    let _ = bf::events::after_command();
    let _ = g::settle_due();
}
