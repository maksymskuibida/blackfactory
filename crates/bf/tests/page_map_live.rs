//! The live map page: it reads the data rows a push wrote into its own database first, redraws in place, and keeps the
//! data baked in at the last publish when there is nothing usable in the database. The page is drawn in a headless
//! Chrome with the preview stub of the database.

mod common;
use common::browser::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn baked() -> Value {
    serde_json::from_str(&fs::read_to_string(views().join("samples/map-filled.json")).unwrap()).unwrap()
}

const BAKED_TITLE: &str = "Build part 1 of the first checkpoint";
const LIVE_TITLE: &str = "Pushed title from the database";

/// The map data with the first unit renamed and a later build time, as `bf map data` would write it.
fn pushed() -> Value {
    let mut v = baked();
    v["units"][0]["title"] = json!(LIVE_TITLE);
    v["built_at"] = json!("2026-01-16T10:00:00Z");
    v
}

const HELP: &str = "
    const sleep = async (ms) => { const t0 = performance.now(); while (performance.now() - t0 < ms) await new Promise(r => requestAnimationFrame(r)); };
    const until = async (cond, ms, what) => {
      const t0 = performance.now();
      while (performance.now() - t0 < ms) { let v = false; try { v = cond(); } catch (e) { v = false; } if (v) return true; await sleep(50); }
      throw new Error('gave up waiting for: ' + what);
    };
    const shows = (t) => document.body.textContent.includes(t) || [...document.querySelectorAll('[title],[aria-label]')].some(n => (n.getAttribute('title') || n.getAttribute('aria-label') || '').includes(t));
    const put = async (rows) => { const db = await window.claude.use('db'); for (const [p, d] of rows) await db.doc(p).set(d); };
";

fn rows(v: &Value, head: Value) -> String {
    let p0 = json!(["map-data/p0", {"rev": "r1", "i": 0, "text": serde_json::to_string(v).unwrap()}]);
    let head = json!(["map-data/head", head]);
    format!("[{p0}, {head}]")
}

/// An in-memory database that answers like the real one for what the page uses: collections and documents, a snapshot at
/// subscribe time and after every write. The user service is absent.
const DB: &str = "(function () {
  var store = {}, subs = [];
  function snapOf(c) { var docs = Object.keys(store).filter(function (p) { return p.indexOf(c + '/') === 0 && p.split('/').length === c.split('/').length + 1; }).sort().map(function (p) { var d = store[p]; return { id: p.split('/').pop(), exists: true, data: function () { return d; }, metadata: { fromCache: false, hasPendingWrites: false } }; }); return { docs: docs, size: docs.length, empty: !docs.length, docChanges: function () { return []; }, metadata: { fromCache: false, hasPendingWrites: false } }; }
  function fire() { subs.slice().forEach(function (s) { s.next(snapOf(s.c)); }); }
  var db = {
    collection: function (c) { return { path: c, onSnapshot: function (next) { var s = { c: c, next: next }; subs.push(s); Promise.resolve().then(function () { next(snapOf(c)); }); return function () { subs = subs.filter(function (x) { return x !== s; }); }; }, doc: function (id) { return db.doc(c + '/' + id); } }; },
    doc: function (p) { return { id: p.split('/').pop(), path: p, set: function (d) { store[p] = JSON.parse(JSON.stringify(d)); Promise.resolve().then(fire); return Promise.resolve(); }, onSnapshot: function (next) { Promise.resolve().then(function () { next({ id: p.split('/').pop(), exists: p in store, data: function () { return store[p]; }, metadata: { fromCache: false, hasPendingWrites: false } }); }); return function () { }; } }; }
  };
  window.claude = { use: function (n) { return Promise.resolve(n === 'db' ? db : null); } };
})();";

fn run(body: &str) -> Value {
    let r = run_sample_init(
        &views().join("samples/map-filled.json"),
        Size::Desktop,
        Scheme::Light,
        "",
        false,
        DB,
        &format!("{HELP}\n{body}"),
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    r.result
}

#[test]
fn rows_pushed_into_the_database_redraw_the_map_in_place() {
    let r = run(&format!(
        "const before = shows({b}); await put({rows});
         await until(() => shows({l}), 20000, 'the pushed title');
         return {{ before, after: shows({l}) }};",
        b = json!(BAKED_TITLE),
        l = json!(LIVE_TITLE),
        rows = rows(&pushed(), json!({"rev": "r1", "live_rev": 2, "parts": 1, "covers": 9})),
    ));
    assert_eq!(r["before"], true, "the baked data shows first: {r}");
    assert_eq!(r["after"], true, "{r}");
}

#[test]
fn an_empty_database_or_unusable_rows_leave_the_baked_data_on_screen() {
    let stale = {
        let mut v = pushed();
        v["built_at"] = json!("2025-01-01T00:00:00Z");
        v
    };
    for (name, body) in [
        ("empty", "await sleep(800);".to_string()),
        (
            "another live revision",
            format!("await put({}); await sleep(800);", rows(&pushed(), json!({"rev": "r1", "live_rev": 99, "parts": 1, "covers": 9}))),
        ),
        (
            "a part missing",
            format!("await put({}); await sleep(800);", rows(&pushed(), json!({"rev": "r1", "live_rev": 2, "parts": 2, "covers": 9}))),
        ),
        (
            "a part of another rev",
            format!("await put({}); await sleep(800);", rows(&pushed(), json!({"rev": "other", "live_rev": 2, "parts": 1, "covers": 9}))),
        ),
        (
            "not newer than what is shown",
            format!("await put({}); await sleep(800);", rows(&stale, json!({"rev": "r1", "live_rev": 2, "parts": 1, "covers": 9}))),
        ),
    ] {
        let r = run(&format!(
            "{body} return {{ baked: shows({b}), live: shows({l}) }};",
            b = json!(BAKED_TITLE),
            l = json!(LIVE_TITLE)
        ));
        assert_eq!((r["baked"].clone(), r["live"].clone()), (json!(true), json!(false)), "{name}: {r}");
    }
}

#[test]
fn a_page_without_the_database_draws_the_baked_data() {
    let r = run_sample_init(
        &views().join("samples/map-filled.json"),
        Size::Desktop,
        Scheme::Light,
        "",
        false,
        "window.claude = { use: function () { return Promise.resolve(null); } };",
        &format!("const t0 = performance.now(); while (performance.now() - t0 < 800) await new Promise(r => requestAnimationFrame(r)); return document.body.textContent.includes({});", json!(BAKED_TITLE)),
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.result, json!(true));
}

#[test]
fn the_revision_the_page_checks_is_the_one_the_engine_records() {
    let part = fs::read_to_string(views().join("templates/parts/map.html")).unwrap();
    let want = format!("var MAP_LIVE_REV = {};", bf::events::MAP_LIVE_REV);
    assert!(part.contains(&want), "the map part must hold `{want}`");
    assert!(part.contains("db.collection('map-data').onSnapshot"), "the page subscribes to the map-data rows");
    assert!(!part.contains(".set(") && !part.contains(".update("), "the page only reads");
}
