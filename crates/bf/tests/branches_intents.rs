//! U-16 (C-7, R-6, R-13, D-9, D-54, D-55, TH-8, J-2): the engine's git acts serve several intents.
//! Every test builds on the two-intent fixture of `tests/common/` (`TwoIntents`, U-8): `alpha` and
//! `beta` of the space `default`, both building in the one code repository.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

/// The one code repository of the fixture.
fn repo_of(p: &bf::store::Project) -> bf::store::Repo {
    p.repos[0].clone()
}

fn tip(w: &TwoIntents, branch: &str) -> String {
    git(&w.root, &["rev-parse", branch])
}

/// Start `U-1` of an intent, so its checkpoint branch `K-1` is cut from the main branch, and commit one
/// file on that branch in the checkpoint's working copy.
fn start_and_commit(p: &bf::store::Project, file: &str) -> PathBuf {
    bf::run::unit_start(p, "U-1").unwrap();
    let wt = p.work_dir().join("K-1");
    fs::write(wt.join(file), format!("{file}\n")).unwrap();
    git(&wt, &["add", "-A"]);
    git(&wt, &["commit", "-q", "-m", file]);
    wt
}

fn files_on(w: &TwoIntents, branch: &str) -> String {
    git(&w.root, &["ls-tree", "-r", "--name-only", branch])
}

fn merge(p: &bf::store::Project) -> bf::refusal::R<Vec<bf::run::MergeDone>> {
    let repos = vec![repo_of(p)];
    bf::run::merge_onto_main(p, "K-1", "both", &repos, None).map(|(done, _locks)| done)
}

#[test]
fn branches_intents_names_come_from_the_layout_and_keep_two_intents_apart() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    assert_eq!(a.unit_branch("U-1"), "bf/default/alpha/U-1");
    assert_eq!(b.checkpoint_branch("K-1"), "bf/default/beta/K-1");
    assert_ne!(a.work_dir(), b.work_dir());
}

#[test]
fn branches_intents_the_first_unit_start_records_the_base_and_the_tips() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let main = tip(&w, "main");
    bf::run::unit_start(&a, "U-1").unwrap();
    let st = bf::events::replay(&a).unwrap();
    let repo = repo_of(&a);
    assert_eq!(st.base.get(&repo.name), Some(&main));
    let ck = tip(&w, &a.checkpoint_branch("K-1"));
    let ub = tip(&w, &a.unit_branch("U-1"));
    assert_eq!(st.tips.get(&(repo.name.clone(), "K-1".into())), Some(&ck));
    assert_eq!(st.tips.get(&(repo.name.clone(), "U-1".into())), Some(&ub));
    // The other intent holds nothing of it.
    let b = w.project("default", "beta");
    let stb = bf::events::replay(&b).unwrap();
    assert!(stb.base.is_empty() && stb.tips.is_empty());
}

#[test]
fn branches_intents_a_unit_branch_moved_by_hand_is_not_landed() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    bf::run::unit_start(&a, "U-1").unwrap();
    bf::events::append(
        &a,
        "unit.report",
        json!({"unit": "U-1", "result": "built", "role": "reviewer", "from": "review",
            "to": "reviewed", "note": "", "cost": 0.0, "findings": []}),
    )
    .unwrap();
    // The branch is put on a commit that has nothing to do with the one the engine left it at.
    let ub = a.unit_branch("U-1");
    let orphan = git(&w.root, &["commit-tree", "main^{tree}", "-m", "by hand"]);
    git(&w.root, &["update-ref", &format!("refs/heads/{ub}"), &orphan]);
    let main = tip(&w, "main");
    let e = bf::run::unit_land(&a, "U-1").unwrap_err();
    assert!(e.to_string().contains(&ub), "{e}");
    assert_eq!(tip(&w, "main"), main);
    assert_eq!(
        bf::events::replay(&a).unwrap().unit_state("U-1"),
        "reviewed"
    );
}

#[test]
fn branches_intents_the_note_of_the_main_branch_is_one_for_the_workspace() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let repo = repo_of(&a);
    git(&w.root, &["commit", "-q", "--allow-empty", "-m", "merged work"]);
    let moved = tip(&w, "main");
    bf::events::set_commits(&a, &[(repo.name.clone(), moved.clone())]).unwrap();
    // The other intent reads the same note, and says who moved the branch.
    let hb = bf::events::read_head(&b).unwrap();
    assert_eq!(hb.commit_of(&repo.name), Some(moved.clone()));
    assert_eq!(
        hb.repos[&repo.name].by.as_deref(),
        Some("default/alpha")
    );
    // The main branch stands where the note says: in order for every intent, whoever merged last.
    for p in [&a, &b] {
        let st = bf::events::replay(p).unwrap();
        let m = bf::run::repo_main_position(p, &st, &repo).unwrap();
        assert!(!m.moved && m.note.is_empty(), "{}", m.note);
    }
    // A commit by hand is told to both, and held by neither as work that should not be there.
    git(&w.root, &["commit", "-q", "--allow-empty", "-m", "by hand"]);
    for p in [&a, &b] {
        let st = bf::events::replay(p).unwrap();
        let m = bf::run::repo_main_position(p, &st, &repo).unwrap();
        assert!(!m.moved && !m.note.is_empty());
    }
}

#[test]
fn branches_intents_two_intents_build_to_their_merges_and_neither_sees_the_other_before() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let m0 = tip(&w, "main");
    let repo = repo_of(&a);
    start_and_commit(&a, "alpha.txt");
    start_and_commit(&b, "beta.txt");
    let (ca, cb) = (a.checkpoint_branch("K-1"), b.checkpoint_branch("K-1"));
    assert!(!files_on(&w, &ca).contains("beta.txt"));
    assert!(!files_on(&w, &cb).contains("alpha.txt"));
    // The first merge goes through and the note moves with the main branch.
    let done = merge(&a).unwrap();
    assert_eq!(done.len(), 1);
    let m1 = tip(&w, "main");
    assert_ne!(m1, m0);
    assert_eq!(done[0].tip, m1);
    assert!(files_on(&w, "main").contains("alpha.txt"));
    assert_eq!(
        bf::events::read_head(&b).unwrap().commit_of(&repo.name),
        Some(m1.clone())
    );
    // The second intent still has not seen it, and its merge is refused with the way to take main in.
    assert!(!files_on(&w, &cb).contains("alpha.txt"));
    let cb_before = tip(&w, &cb);
    let e = merge(&b).unwrap_err().to_string();
    assert!(e.contains("bf checkpoint sync K-1"), "{e}");
    assert!(e.contains("default/alpha"), "{e}");
    assert_eq!(tip(&w, "main"), m1, "the main branch stands where it stood");
    assert_eq!(tip(&w, &cb), cb_before);
    assert_eq!(
        bf::events::read_head(&b).unwrap().commit_of(&repo.name),
        Some(m1.clone())
    );
    // After the second intent takes the main branch in, the merge joins cleanly.
    let wt = b.work_dir().join("K-1");
    git(&wt, &["merge", "-q", "--no-edit", "main"]);
    assert!(files_on(&w, &cb).contains("alpha.txt"));
    let done = merge(&b).unwrap();
    assert_eq!(done.len(), 1);
    let files = files_on(&w, "main");
    assert!(files.contains("alpha.txt") && files.contains("beta.txt"));
}

#[test]
fn branches_intents_two_merges_started_together_run_one_after_the_other() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start_and_commit(&a, "alpha.txt");
    start_and_commit(&b, "beta.txt");
    let results: Vec<Result<usize, String>> = std::thread::scope(|s| {
        let ha = s.spawn(|| merge(&a).map(|d| d.len()).map_err(|e| e.to_string()));
        let hb = s.spawn(|| merge(&b).map(|d| d.len()).map_err(|e| e.to_string()));
        vec![ha.join().unwrap(), hb.join().unwrap()]
    });
    let ok = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(ok, 1, "exactly one merge goes first: {results:?}");
    let refused = results.iter().find_map(|r| r.as_ref().err()).unwrap();
    assert!(refused.contains("bf checkpoint sync K-1"), "{refused}");
    let files = files_on(&w, "main");
    assert_eq!(
        files.contains("alpha.txt") as u8 + files.contains("beta.txt") as u8,
        1,
        "the second one saw the result of the first and left the main branch alone"
    );
}

#[test]
fn branches_intents_a_checkpoint_branch_moved_by_hand_is_not_merged() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    start_and_commit(&a, "alpha.txt");
    let cpb = a.checkpoint_branch("K-1");
    let orphan = git(&w.root, &["commit-tree", "main^{tree}", "-m", "by hand"]);
    git(&w.root, &["update-ref", &format!("refs/heads/{cpb}"), &orphan]);
    let main = tip(&w, "main");
    let e = merge(&a).unwrap_err().to_string();
    assert!(e.contains(&cpb), "{e}");
    assert_eq!(tip(&w, "main"), main);
}

#[test]
fn branches_intents_a_checkpoint_that_moved_after_its_close_has_no_receipt() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    start_and_commit(&a, "alpha.txt");
    let repo = repo_of(&a);
    let cpb = a.checkpoint_branch("K-1");
    // The close recorded another commit than the one the branch stands at now.
    let closed: std::collections::BTreeMap<String, String> = [(
        repo.name.clone(),
        git(&w.root, &["rev-parse", "main"]),
    )]
    .into();
    let main = tip(&w, "main");
    let e = bf::run::merge_onto_main(&a, "K-1", "both", &[repo], Some(&closed))
        .map(|_| ())
        .unwrap_err()
        .to_string();
    assert!(e.contains(&cpb) && e.contains("no receipt"), "{e}");
    assert_eq!(tip(&w, "main"), main);
}

#[test]
fn branches_intents_closing_a_checkpoint_with_units_not_landed_is_refused_and_moves_nothing_of_either_intent() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start_and_commit(&a, "alpha.txt");
    start_and_commit(&b, "beta.txt");
    let main = tip(&w, "main");
    let (ca, cb) = (tip(&w, &a.checkpoint_branch("K-1")), tip(&w, &b.checkpoint_branch("K-1")));
    let note = fs::read(a.main_note_path()).ok();
    // The checkpoint's units have not landed, so the refusal comes first from the close's own rules;
    // the simulated-approval refusal itself sits after them and is held by tests of its own
    // (`behaviour`, `e2e`). Here the refusal is named and nothing of either intent moves.
    let e = bf::run::checkpoint_close(&a, "K-1", true)
        .unwrap_err()
        .to_string();
    assert!(e.contains("close K-1") && e.contains("units not landed"), "{e}");
    assert_eq!(tip(&w, "main"), main);
    assert_eq!(tip(&w, &a.checkpoint_branch("K-1")), ca);
    assert_eq!(tip(&w, &b.checkpoint_branch("K-1")), cb);
    assert_eq!(fs::read(a.main_note_path()).ok(), note);
}

#[test]
fn branches_intents_the_note_never_goes_back_to_an_older_main_commit() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let repo = repo_of(&a);
    let older = tip(&w, "main");
    git(&w.root, &["commit", "-q", "--allow-empty", "-m", "merged work"]);
    let newer = tip(&w, "main");
    bf::events::set_commits(&a, &[(repo.name.clone(), newer.clone())]).unwrap();
    // Another intent read the main branch before the first one merged and writes late.
    bf::events::set_commits(&b, &[(repo.name.clone(), older)]).unwrap();
    let h = bf::events::read_head(&b).unwrap();
    assert_eq!(h.commit_of(&repo.name), Some(newer));
    assert_eq!(h.repos[&repo.name].by.as_deref(), Some("default/alpha"));
}

#[test]
fn branches_intents_two_intents_writing_the_note_for_different_repositories_lose_nothing() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let entry = |c: &str| bf::events::RepoHead {
        branch: Some("main".into()),
        commit: Some(c.into()),
        by: None,
    };
    let write = |p: &bf::store::Project, repo: &str| {
        for i in 0..25 {
            let mut before = std::collections::BTreeMap::new();
            before.insert(repo.to_string(), entry("0"));
            let mut after = std::collections::BTreeMap::new();
            after.insert(repo.to_string(), entry(&format!("c{i}")));
            bf::events::write_note(p, &before, &after, Some(p.intent().to_string())).unwrap();
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| write(&a, "one"));
        s.spawn(|| write(&b, "two"));
    });
    let note = bf::events::read_note(&a);
    assert_eq!(note["one"].commit.as_deref(), Some("c24"));
    assert_eq!(note["two"].commit.as_deref(), Some("c24"));
}

#[test]
fn branches_intents_a_branch_that_the_intent_did_not_make_is_never_taken_over() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    // A branch of the name of beta's checkpoint, made by hand.
    let cpb = b.checkpoint_branch("K-1");
    git(&w.root, &["branch", &cpb, "main"]);
    let e = bf::run::unit_start(&b, "U-1").unwrap_err().to_string();
    assert!(e.contains(&cpb), "{e}");
    // The other intent builds on, with names of its own.
    bf::run::unit_start(&a, "U-1").unwrap();
}

#[test]
fn branches_intents_the_intent_that_lacks_the_work_of_a_merged_one_is_told_with_the_command() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start_and_commit(&a, "alpha.txt");
    bf::run::unit_start(&b, "U-1").unwrap();
    let st = bf::events::replay(&b).unwrap();
    let pl = bf::plan::load(&b).unwrap();
    assert!(bf::run::main_ahead(&b, &st, &pl).is_empty());
    merge(&a).unwrap();
    let ahead = bf::run::main_ahead(&b, &st, &pl);
    assert_eq!(ahead.len(), 1, "{ahead:?}");
    assert_eq!(ahead[0]["checkpoint"], "K-1");
    assert!(ahead[0]["command"]
        .as_str()
        .unwrap()
        .starts_with("bf checkpoint sync K-1"));
    assert_eq!(
        ahead[0]["base"].as_str(),
        st.base.values().next().map(|s| s.as_str())
    );
}
