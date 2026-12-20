//! U-212 (C-49, R-113 acceptance 9): the output of the functions of a command is the same byte for byte
//! with the cache current, extended by a tail of written events and changed files, deleted, and deleted
//! between every two commands. The functions take a context made by `Cx::cold_from_files` and one made by
//! the cache, through the one set of asks, and each output is also compared with the one the raw loaders
//! give (`events::replay`, `plan::load`, `evidence::load_receipts`, `scan_records`, `Registry::load` and
//! `intents::turns_of`), which share no code with the context. The proof runs on the tiny fixture, on one
//! with a fix waiting for an audit and turns of the workspace log, and on the fixture of R-111.

#[path = "support/large_fixture.rs"]
mod support;

mod common;
use bf::events::{self, Place};
use bf::statecache::{Asks, Cx};
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn canon(mut v: Value) -> Value {
    for key in [
        "ck_human_filed",
        "ck_human_seqs",
        "ck_abort_ignored",
        "ck_unconfirming",
        "ck_round_source",
        "ck_levels",
    ] {
        if let Some(list) = v.get_mut(key).and_then(|l| l.as_array_mut()) {
            list.sort_by_key(|e| e.to_string());
        }
    }
    v
}

type PlanParts = (Vec<Value>, Vec<Value>, Vec<Value>, Vec<String>, Vec<(String, u32)>, Vec<(String, String)>, Vec<String>);

/// The five outputs, from the pieces each is made of: the state, the plan, the records (of two kinds and
/// all), the receipts with the registry and the turns of the place.
struct Pieces {
    state: events::State,
    plan: PlanParts,
    units: Vec<Value>,
    reqs: Vec<Value>,
    scanned: (Vec<Value>, Vec<(String, String)>),
    receipts: Vec<Value>,
    registry: String,
    turns: (String, events::State),
}

impl Pieces {
    fn status(&self) -> String {
        canon(serde_json::to_value(&self.state).unwrap()).to_string()
    }
    fn next(&self) -> String {
        let (units, checkpoints, checks, problems, waves, bad, new_units) = &self.plan;
        json!({"units": units, "checkpoints": checkpoints, "checks": checks,
            "problems": problems, "waves": waves, "bad": bad, "new_units": new_units})
        .to_string()
    }
    fn brief(&self) -> String {
        json!({"units": self.units, "requirements": self.reqs}).to_string()
    }
    fn list(&self) -> String {
        json!({"records": self.scanned.0, "bad": self.scanned.1}).to_string()
    }
    fn progress(&self) -> String {
        json!({"receipts": self.receipts, "registry": self.registry, "place": self.turns.0,
            "turns": serde_json::to_value(&self.turns.1.turns).unwrap(),
        "marked_first": serde_json::to_value(&self.turns.1.marked_first).unwrap()})
        .to_string()
    }
    fn all(&self) -> Vec<String> {
        vec![
            self.status(),
            self.next(),
            self.brief(),
            self.list(),
            self.progress(),
        ]
    }
}

fn plan_parts(pl: &bf::plan::Plan) -> PlanParts {
    let mut waves: Vec<(String, u32)> = pl.wave.iter().map(|(k, v)| (k.clone(), *v)).collect();
    waves.sort();
    let mut new_units: Vec<String> = pl.new_units.iter().cloned().collect();
    new_units.sort();
    (
        pl.units.clone(),
        pl.checkpoints.clone(),
        pl.checks.clone(),
        pl.problems.clone(),
        waves,
        pl.bad.clone(),
        new_units,
    )
}

fn receipt_values(rs: &[bf::evidence::Receipt]) -> Vec<Value> {
    rs.iter()
        .map(|r| json!([r.v, r.seal_ok, r.stale, r.how]))
        .collect()
}

fn kind(name: &str) -> Option<&'static bf::schema::Kind> {
    bf::schema::kind_by_name(name)
}

/// The pieces from a context's asks.
fn from_asks<C: Asks>(c: &mut C) -> Pieces {
    let state = c.ask_state().unwrap();
    let plan = plan_parts(c.ask_plan().unwrap());
    let units = c.ask_records(kind("unit")).unwrap();
    let reqs = c.ask_records(kind("requirement")).unwrap();
    let scanned = c.ask_scanned(None).unwrap();
    let receipts = receipt_values(c.ask_receipts().unwrap());
    let reg = c.ask_registry().unwrap();
    let turns = c.ask_turns().unwrap();
    Pieces {
        state,
        plan,
        units,
        reqs,
        scanned,
        receipts,
        registry: format!("{:?}", reg),
        turns,
    }
}

/// The pieces from the raw loaders, which the context shares no code with.
fn from_raw(p: &Project) -> Pieces {
    let state = events::replay(p).unwrap();
    let plan = plan_parts(&bf::plan::load(p).unwrap());
    let units = p.list_records(kind("unit")).unwrap();
    let reqs = p.list_records(kind("requirement")).unwrap();
    let scanned = p.scan_records(None).unwrap();
    let receipts = receipt_values(&bf::evidence::load_receipts(p).unwrap());
    let reg = bf::intents::Registry::load(p).unwrap();
    let place = if p.intent().is_empty() {
        None
    } else {
        Some((p.space().to_string(), Some(p.intent().to_string())))
    };
    let turns = bf::intents::turns_of(p, &place, None).unwrap();
    Pieces {
        state,
        plan,
        units,
        reqs,
        scanned,
        receipts,
        registry: format!("{:?}", reg),
        turns,
    }
}

type Command = fn(&Pieces) -> String;

fn commands() -> Vec<Command> {
    vec![
        Pieces::status,
        Pieces::next,
        Pieces::brief,
        Pieces::list,
        Pieces::progress,
    ]
}

/// The outputs of every command, each with a context of its own made by the cache.
fn outputs(p: &Project, between: impl Fn(&Project)) -> Vec<String> {
    commands()
        .into_iter()
        .map(|f| {
            between(p);
            let mut cx = Cx::new(p);
            f(&from_asks(&mut cx))
        })
        .collect()
}

/// The outputs of the raw loaders.
fn raw(p: &Project) -> Vec<String> {
    from_raw(p).all()
}

/// The outputs of a context made from the files.
fn cold(p: &Project) -> Vec<String> {
    let mut c = Cx::cold_from_files(p).unwrap();
    from_asks(&mut c).all()
}

fn drop_cache(p: &Project) {
    let _ = fs::remove_dir_all(bf::statecache::cache_dir(p));
}

/// A fix waiting for an audit, so that the marks of the state need the plan, and messages of the human in
/// the workspace log, one of them taken by a decision.
fn audit_and_turns(p: &Project) {
    let first = vec![
        (
            "checkpoint.review.open".to_string(),
            json!({"checkpoint": "K-1", "round": 1, "source": "audit-sec"}),
        ),
        ("human.turn".to_string(), json!({"text": "yes, release it"})),
    ];
    events::append_many_at(p, Place::Intent, first).unwrap();
    let turn = events::load_log(p).unwrap().events.len() as u64;
    let rest = vec![
        (
            "checkpoint.fix.open".to_string(),
            json!({"checkpoint": "K-1", "source": "review", "findings": [], "finding_ids": [],
                "opened_by": "release", "confirm": true}),
        ),
        (
            "checkpoint.review.release".to_string(),
            json!({"checkpoint": "K-1", "after_round": 0, "turn": turn, "quote": "release it"}),
        ),
        (
            "checkpoint.fix.done".to_string(),
            json!({"checkpoint": "K-1", "files": [], "units": []}),
        ),
    ];
    events::append_many_at(p, Place::Intent, rest).unwrap();
    let ws = vec![
        ("human.turn".to_string(), json!({"text": "start the second intent", "intent": ""})),
        ("human.turn".to_string(), json!({"text": "and then the third", "intent": ""})),
    ];
    events::append_many_at(p, Place::Workspace, ws).unwrap();
    let first_turn = events::load_workspace_log(p).unwrap().events.len() as u64 - 1;
    let used = vec![(
        "intent.current.set".to_string(),
        json!({"log": "workspace", "message": first_turn, "space": "default", "intent": "tiny"}),
    )];
    events::append_many_at(p, Place::Workspace, used).unwrap();
}

fn write_things(p: &Project) {
    let items = (0..12)
        .map(|i| ("cost.recorded".to_string(), json!({"n": i})))
        .collect();
    events::append_many_at(p, Place::Intent, items).unwrap();
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Farewell, written later");
    p.write_record(&u).unwrap();
    bf::evidence::write_receipt(
        p,
        json!({"check": "X-1", "type": "command", "unit": "U-1", "exit": 0,
            "at": "2026-01-01T00:00:00Z", "content_hash": "abc"}),
    )
    .unwrap();
}

/// The five proofs of acceptance 9 on a project, each against the raw loaders and the context made from
/// the files.
fn prove(p: &Project) {
    let want = raw(p);
    assert_eq!(cold(p), want, "a context made from the files");
    let first = outputs(p, |_| {});
    let current = outputs(p, |_| {});
    assert_eq!(first, want, "the first command, parts written");
    assert_eq!(current, want, "the cache current");

    write_things(p);
    let want = raw(p);
    assert_eq!(outputs(p, |_| {}), want, "the cache extended by a tail and changed files");
    assert_eq!(cold(p), want);

    drop_cache(p);
    assert_eq!(outputs(p, |_| {}), want, "the cache deleted");

    write_things(p);
    let want = raw(p);
    assert_eq!(
        outputs(p, drop_cache),
        want,
        "the cache deleted between every two commands"
    );
}

#[test]
fn on_the_tiny_fixture_the_outputs_are_those_of_the_raw_loaders() {
    let fx = Fx::tiny_project();
    prove(&fx.project());
}

#[test]
fn with_a_fix_waiting_for_an_audit_and_turns_of_the_workspace_the_outputs_are_those_of_the_raw_loaders() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    audit_and_turns(&p);
    let st = events::replay(&p).unwrap();
    assert!(
        events::marks_need_plan(&st),
        "the fixture holds a fix that waits for an audit"
    );
    assert!(
        !st.ck_unconfirming.is_empty(),
        "the second pass marked the audit that confirms nothing"
    );
    assert!(
        st.turns.iter().any(|t| !t.text.is_empty()),
        "the intent's log holds a message of the human"
    );
    prove(&p);
    // The marks the plan-dependent pass gave are the ones of the cache too.
    let mut cx = Cx::new(&p);
    let st = events::replay(&p).unwrap();
    assert_eq!(
        canon(serde_json::to_value(cx.state().unwrap()).unwrap()),
        canon(serde_json::to_value(&st).unwrap())
    );
}

#[test]
fn the_turns_of_the_workspace_place_are_those_of_turns_of() {
    let fx = Fx::tiny_project();
    let mut p = fx.project();
    audit_and_turns(&p);
    p.layout.intent = None;
    let place: Option<(String, Option<String>)> = None;
    let want = bf::intents::turns_of(&p, &place, None).unwrap();
    let mut cx = Cx::new(&p);
    let got = cx.turns().unwrap();
    assert_eq!(got.0, want.0);
    assert_eq!(got.0, "workspace");
    // The workspace's place asks the turns and the first-marked words; the rest of a log's state is not
    // the place's business.
    assert_eq!(
        serde_json::to_value(&got.1.turns).unwrap(),
        serde_json::to_value(&want.1.turns).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&got.1.marked_first).unwrap(),
        serde_json::to_value(&want.1.marked_first).unwrap()
    );
    assert!(!want.1.turns.is_empty(), "the workspace log holds messages");
    assert!(
        want.1.turns.iter().any(|t| t.used),
        "and one of them was taken by a decision"
    );
}

/// The fixture of R-111 (its first intent's content as the ordinary intent `large`: the moved form's
/// first intent is a reserved name the engine opens only through a flat layout), opened through its own
/// state folder.
fn large() -> (tempfile::TempDir, Project) {
    let (t, w) = support::temp(support::Form::Large);
    let o = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&w.root)
        .output()
        .unwrap();
    assert!(o.status.success());
    let mut p = Project::discover_in(&w.root, "default", "large").unwrap();
    p.state_base = Some(w.state_base.clone());
    (t, p)
}

#[test]
fn on_the_fixture_of_r111_the_outputs_are_those_of_the_raw_loaders() {
    let (_t, p) = large();
    let want = raw(&p);
    let first = outputs(&p, |_| {});
    assert_eq!(first, want, "the first command, parts written");
    assert_eq!(outputs(&p, |_| {}), want, "the cache current");
    // Other sessions append events, rewrite a record and seal a receipt.
    let items = (0..10)
        .map(|i| ("cost.recorded".to_string(), json!({"n": i})))
        .collect();
    events::append_many_at(&p, Place::Intent, items).unwrap();
    let name = fs::read_dir(p.records_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("U-"))
        .min()
        .unwrap();
    let id = name.trim_end_matches(".toml").to_string();
    let mut u = p.get_record(&id).unwrap().unwrap();
    u["title"] = json!("Rewritten by another session");
    p.write_record(&u).unwrap();
    bf::evidence::write_receipt(
        &p,
        json!({"check": "X-1", "type": "command", "unit": "U-1", "exit": 0,
            "at": "2026-01-01T00:00:00Z", "content_hash": "abc"}),
    )
    .unwrap();
    let want = raw(&p);
    assert_eq!(outputs(&p, |_| {}), want, "the cache extended");
    assert_eq!(cold(&p), want, "a context made from the files");
    drop_cache(&p);
    assert_eq!(outputs(&p, |_| {}), want, "the cache deleted");
    assert_eq!(
        outputs(&p, drop_cache),
        want,
        "the cache deleted between every two commands"
    );
}
