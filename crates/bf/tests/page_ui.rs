//! U-25, C-8, R-24, R-25, R-27, R-28, R-30, S-4: the ui gate part draws each screen as a card of its state tiles, each tile with
//! its artboard link, its plan, its read toggle, its gap and its pinned findings, under a canvas card that shows the snapshot,
//! the stale mark and the canvas-not-read state. The page is drawn in a headless Chrome at both sizes and in both schemes.

mod common;
use common::browser::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

const CANVAS: &str = "https://claude.ai/design/example/canvas";

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn sample(name: &str) -> PathBuf {
    views().join("samples").join(name)
}

fn data(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(sample(name)).unwrap()).unwrap()
}

fn strings() -> Value {
    serde_json::from_str(&std::fs::read_to_string(views().join("contract/strings.json")).unwrap()).unwrap()
}

fn run_in(name: &str, size: Size, scheme: Scheme, script: &str) -> PageRun {
    let r = run_sample(&sample(name), size, scheme, script);
    assert!(r.errors.is_empty(), "{name}: {:?}", r.errors);
    assert!(!r.scrolls_sideways(), "{name}: {}", r.scroll);
    r
}

fn run(name: &str, size: Size, script: &str) -> PageRun {
    run_in(name, size, Scheme::Light, script)
}

const BOTH: [Size; 2] = [Size::Desktop, Size::Phone];
const SCHEMES: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

const HELP: &str = "
    const raf = () => new Promise(r => requestAnimationFrame(() => r()));
    const until = (cond, ms, what) => new Promise((res, rej) => {
      const t0 = performance.now();
      const step = () => {
        let v = false; try { v = cond(); } catch (e) { v = false; }
        if (v) res(v);
        else if (performance.now() - t0 > ms) rej(new Error('gave up after ' + ms + ' ms waiting for: ' + (what || String(cond))));
        else requestAnimationFrame(step);
      };
      step();
    });
    const bar = () => document.getElementById('bar').getBoundingClientRect().height;
    const tiles = () => [...document.querySelectorAll('.ui-tile')];
    const tile = (s, n) => document.querySelector('.ui-tile[data-screen=\"' + s + '\"][data-state=\"' + n + '\"]');
    const toggle = (s, n) => tile(s, n).querySelector('[data-read-toggle]');
    const filter = () => document.querySelector('#bar .rd-filter');
    const card = (s) => [...document.querySelectorAll('.ui-screen')].find(c => c.querySelector('.sx-fold .sx-name').textContent.startsWith(s + ' '));
    const store = () => JSON.parse(localStorage.getItem('bf:purpose:ui') || 'null');
    const shown = (n) => !n.hidden && n.getBoundingClientRect().height > 0;
";

fn script(body: &str) -> String {
    format!("{HELP}\n{body}")
}

#[test]
fn every_state_and_pin_links_the_canvas_then_artboard_then_its_path() {
    for name in ["ui-filled.json", "ui-held-gap.json", "ui-stale.json", "ui-canvas-not-read.json", "ui-settled-by-human.json"] {
        let d = data(name);
        assert_eq!(d["ui"]["canvas"]["link"], CANVAS, "{name}");
        for sc in d["ui"]["screens"].as_array().unwrap() {
            for st in sc["states"].as_array().unwrap() {
                match st["artboard"].as_str() {
                    Some(a) => assert_eq!(st["link"], format!("{CANVAS}#artboard-{a}"), "{name}"),
                    None => assert!(st["link"].is_null(), "{name}"),
                }
            }
        }
        for p in d["ui"]["pins"].as_array().unwrap().iter().filter(|p| p["kind"] == "mockup") {
            let sc = d["ui"]["screens"].as_array().unwrap().iter().find(|s| s["id"] == p["screen"]).unwrap();
            let st = sc["states"].as_array().unwrap().iter().find(|s| s["name"] == p["state"]).unwrap();
            assert_eq!(p["link"], format!("{CANVAS}#artboard-{}", st["artboard"].as_str().unwrap()), "{name}");
        }
    }
    // the drawn links are the data's links, on the thumbnail and on the path, and a pin links the same artboard
    let s = script(
        "return tiles().map(t => ({ screen: t.dataset.screen, state: t.dataset.state,
           thumb: t.querySelector('a.ui-thumb') && t.querySelector('a.ui-thumb').href, path: t.querySelector('a.ui-path') && t.querySelector('a.ui-path').href,
           pin: [...t.querySelectorAll('.ui-pins a.ui-pinel')].map(a => a.href),
           finding: [...t.querySelectorAll('.ui-pins li > a:first-child')].map(a => a.getAttribute('href')) }));",
    );
    let d = data("ui-filled.json");
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        let want: Vec<(String, String, String)> = d["ui"]["screens"]
            .as_array().unwrap().iter()
            .flat_map(|sc| sc["states"].as_array().unwrap().iter().map(move |st| (sc["id"].as_str().unwrap().to_string(), st["name"].as_str().unwrap().to_string(), st["link"].as_str().unwrap().to_string())))
            .collect();
        let got = r.as_array().unwrap();
        assert_eq!(got.len(), 6, "{r}");
        for (g, (sid, name, link)) in got.iter().zip(want) {
            assert_eq!((g["screen"].as_str().unwrap(), g["state"].as_str().unwrap()), (sid.as_str(), name.as_str()));
            assert_eq!(g["thumb"], link, "{g}");
            assert_eq!(g["path"], link, "{g}");
            if sid == "S-2" && name == "loaded" {
                assert_eq!(g["pin"], serde_json::json!([link]), "{g}");
                assert_eq!(g["finding"], serde_json::json!(["#F-903"]), "{g}");
            } else {
                assert_eq!(g["pin"], serde_json::json!([]), "{g}");
            }
        }
    }
}

#[test]
fn the_canvas_card_shows_the_link_the_snapshot_and_what_zero_gaps_prove() {
    let s = script(
        "const c = document.getElementById('ui-canvas');
         return { text: c.textContent, open: [...c.querySelectorAll('a')].map(a => a.href), banner: !!document.getElementById('ui-banner'),
                  inSection: !!c.closest('.sx-head'), folds: c.querySelectorAll('.sx-fold').length };",
    );
    let st = strings();
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        let t = r["text"].as_str().unwrap();
        assert!(r["open"].as_array().unwrap().iter().any(|h| h == CANVAS), "{r}");
        assert!(t.contains("a1b2c3d4e5f6") && t.contains("6 artboards") && t.contains("2026-01-14 09:30"), "{t}");
        assert!(t.contains("0 gaps") && t.contains("rc-00042"), "{t}");
        for k in ["check.proves", "check.proves_not", "check.rests_on_look"] {
            assert!(t.contains(st[k].as_str().unwrap()), "{k}: {t}");
        }
        assert_eq!(r["banner"], false);
        assert_eq!(r["folds"], 0, "the canvas card does not fold");
    }
}

#[test]
fn a_state_with_no_artboard_shows_no_link_and_its_gap_and_a_held_gate_shows_the_banner() {
    let s = script(
        "const t = tile('S-1', 'empty'), u = tile('S-2', 'loaded');
         const gapTiles = tiles().filter(x => x.classList.contains('gap')).map(x => x.dataset.screen + ' ' + x.dataset.state);
         const lines = [...document.querySelectorAll('#ui-banner li')].map(x => x.textContent);
         return { gapTiles, noLink: t.querySelectorAll('a.ui-thumb, a.ui-path').length, line: t.querySelector('.ui-gapline').textContent,
                  other: u.querySelector('.ui-gapline').textContent, edge: getComputedStyle(t).borderTopColor, plain: getComputedStyle(tile('S-1','filled')).borderTopColor,
                  head: document.querySelector('#ui-banner p').textContent, kinds: document.querySelector('#ui-banner .kinds').textContent, lines,
                  cards: document.querySelectorAll('.ui-screen').length, noStates: card('S-3').textContent,
                  plan: t.querySelectorAll('.ui-plan li').length, toggle: !!toggle('S-1', 'empty'),
                  badge: card('S-1').querySelector('.rc-badge') && card('S-1').querySelector('.rc-badge').textContent,
                  count: document.getElementById('ui-canvas').textContent };",
    );
    let st = strings();
    for size in BOTH {
        let r = run("ui-held-gap.json", size, &s).result;
        assert_eq!(r["gapTiles"], serde_json::json!(["S-1 empty", "S-2 loaded"]), "{r}");
        assert_eq!(r["noLink"], 0, "{r}");
        assert_eq!(r["line"], st["gap.no_artboard"], "{r}");
        assert_eq!(r["other"], "The artboard mockups/s-2-loaded.html is not in the snapshot.", "{r}");
        assert_ne!(r["edge"], r["plain"], "the red top edge: {r}");
        assert_eq!(r["head"], "The gate is held by the mockup check: 3 gaps.", "{r}");
        assert_eq!(r["kinds"], st["gap.kinds"], "{r}");
        assert_eq!(r["lines"].as_array().unwrap().len(), 3, "{r}");
        assert_eq!(r["lines"][0], "S-1, state empty: This state names no artboard.", "{r}");
        assert_eq!(r["lines"][2], "S-3: This screen has no states.", "{r}");
        assert_eq!(r["cards"], 3, "{r}");
        assert!(r["noStates"].as_str().unwrap().contains("This screen has no states."), "{r}");
        assert_eq!(r["plan"], 2, "the tile keeps its default plan: {r}");
        assert_eq!(r["toggle"], true);
        assert!(r["badge"].as_str().unwrap().contains("Gap 1"), "{r}");
        assert!(r["count"].as_str().unwrap().contains("3 gaps"), "{r}");
    }
}

#[test]
fn a_stale_result_shows_both_hashes_the_next_step_and_no_gap_mark_while_every_tile_keeps_its_parts() {
    let s = script(
        "const c = document.getElementById('ui-canvas');
         return { alert: c.classList.contains('alert'), text: c.textContent, struck: [...c.querySelectorAll('s')].map(x => x.textContent),
                  gaps: document.querySelectorAll('.ui-gapline, .ui-banner, .ui-tile.gap').length, count: !!c.querySelector('.ui-count'),
                  tiles: tiles().map(t => ({ link: !!t.querySelector('a.ui-path'), plan: t.querySelectorAll('.ui-plan li').length, toggle: !!t.querySelector('[data-read-toggle]') })),
                  gapCounts: [...document.querySelectorAll('.ui-gapn')].length };",
    );
    let st = strings();
    for size in BOTH {
        let r = run("ui-stale.json", size, &s).result;
        assert_eq!(r["alert"], true, "{r}");
        let t = r["text"].as_str().unwrap();
        assert!(t.contains(st["check.stale"].as_str().unwrap()), "{t}");
        assert!(t.contains("9f8e7d6c5b4a") && t.contains("2026-01-15 08:00") && t.contains("2026-01-14 09:30"), "{t}");
        assert!(t.contains(st["check.run_again"].as_str().unwrap()), "{t}");
        assert_eq!(r["struck"], serde_json::json!(["a1b2c3d4e5f6"]), "{r}");
        assert_eq!(r["gaps"], 0, "{r}");
        assert_eq!(r["count"], false, "no gap count while stale: {r}");
        assert_eq!(r["gapCounts"], 0);
        let tiles = r["tiles"].as_array().unwrap();
        assert_eq!(tiles.len(), 6);
        assert!(tiles.iter().all(|t| t["link"] == true && t["toggle"] == true && t["plan"].as_u64().unwrap() >= 1), "{r}");
    }
}

#[test]
fn the_canvas_not_read_state_shows_two_ways_on_never_zero_gaps_and_every_screen_with_its_tiles() {
    let s = script(
        "const c = document.getElementById('ui-canvas');
         return { text: c.textContent, count: !!c.querySelector('.ui-count'), tiles: tiles().length, cards: document.querySelectorAll('.ui-screen').length,
                  links: tiles().filter(t => t.querySelector('a.ui-path')).length, toggles: tiles().filter(t => t.querySelector('[data-read-toggle]')).length,
                  counts: card('S-1').querySelector('.sx-counts').textContent };",
    );
    let st = strings();
    for name in ["ui-canvas-not-read.json", "ui-settled-by-human.json"] {
        for size in BOTH {
            let r = run(name, size, &s).result;
            let t = r["text"].as_str().unwrap();
            for k in ["check.not_read", "check.not_read_next", "check.not_read_way"] {
                assert!(t.contains(st[k].as_str().unwrap()), "{name} {k}: {t}");
            }
            assert!(!t.contains("0 gaps"), "{t}");
            assert_eq!(r["count"], false, "{r}");
            assert_eq!((r["tiles"].as_u64(), r["cards"].as_u64(), r["links"].as_u64(), r["toggles"].as_u64()), (Some(6), Some(2), Some(6), Some(6)), "{r}");
            assert!(!r["counts"].as_str().unwrap().contains("gap"), "{r}");
            let words = "The canvas cannot be opened here, go on without it.";
            if name == "ui-settled-by-human.json" {
                assert!(t.contains(words) && t.contains("2026-01-15 09:00"), "{t}");
            } else {
                assert!(!t.contains(words), "{t}");
            }
        }
    }
}

#[test]
fn six_toggles_named_read_screen_state_press_store_and_go_back_to_unread() {
    let s = script(
        "filter().click(); await raf(); await raf();
         const names = tiles().map(t => t.querySelector('[data-read-toggle]').getAttribute('aria-label'));
         const pressed0 = tiles().map(t => t.querySelector('[data-read-toggle]').getAttribute('aria-pressed'));
         const b = toggle('S-1', 'filled'); b.click(); await raf(); await raf();
         const tick = getComputedStyle(b, '::before').content;
         const after = { pressed: b.getAttribute('aria-pressed'), name: b.getAttribute('aria-label'), others: tiles().filter(t => t.querySelector('[data-read-toggle]').getAttribute('aria-pressed') === 'true').length,
                         stored: store() && store().marks['S-1~filled'] && store().marks['S-1~filled'].s, mark: tile('S-1','filled').querySelector('.rd-mark').textContent,
                         progress: document.querySelector('#bar-count').textContent };
         b.click(); await raf(); await raf();
         const back = { pressed: b.getAttribute('aria-pressed'), stored: Object.keys((store() || {marks: {}}).marks), mark: tile('S-1','filled').querySelector('.rd-mark').textContent,
                        progress: document.querySelector('#bar-count').textContent };
         return { names, pressed0, after, back, plans: tiles().map(t => t.querySelectorAll('.ui-plan li').length), text: tile('S-1','filled').querySelector('.ui-plan ol').textContent,
                  defaults: tile('S-1','empty').querySelector('.ui-plan ol').textContent, tick };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        assert_eq!(r["names"][0], "Read S-1 state filled", "{r}");
        assert_eq!(r["names"].as_array().unwrap().len(), 6);
        assert!(r["pressed0"].as_array().unwrap().iter().all(|p| p == "false"), "{r}");
        assert_eq!(r["after"]["pressed"], "true", "{r}");
        assert_eq!(r["after"]["name"], "Read S-1 state filled", "{r}");
        assert_eq!(r["after"]["others"], 1, "{r}");
        assert_eq!(r["after"]["stored"], "read", "{r}");
        assert_eq!(r["after"]["mark"], "Read", "{r}");
        assert_eq!(r["after"]["progress"], "1 of 6 states read", "{r}");
        assert_eq!(r["back"]["pressed"], "false", "{r}");
        assert_eq!(r["back"]["stored"], serde_json::json!([]), "{r}");
        assert_eq!(r["back"]["mark"], "Unread", "{r}");
        assert_eq!(r["back"]["progress"], "0 of 6 states read", "{r}");
        assert_eq!(r["plans"][0], 3);
        assert_eq!(r["defaults"], "Look at the artboard.Mark this state as read when it shows what its name says.", "{r}");
        assert!(r["text"].as_str().unwrap().starts_with("Open the artboard from its state."), "{r}");
        assert!(r["tick"].as_str().unwrap().contains('\u{2713}') || r["tick"] == "\"\u{2713}\u{a0}\"", "{r}");
    }
}

#[test]
fn the_read_toggle_works_from_the_keyboard_with_enter_and_space_and_shows_in_both_colour_schemes() {
    let s = script(
        "filter().click(); await raf(); await raf();
         const b = toggle('S-2', 'offline'); b.focus();
         await window.bfKey('Enter'); await raf(); await raf(); const one = b.getAttribute('aria-pressed');
         await window.bfKey('Enter'); await raf(); await raf(); const two = b.getAttribute('aria-pressed');
         await window.bfKey(' '); await raf(); await raf(); const three = b.getAttribute('aria-pressed');
         await window.bfKey(' '); await raf(); await raf(); const four = b.getAttribute('aria-pressed');
         b.click(); await raf(); await raf();
         const on = getComputedStyle(b).backgroundColor, off = getComputedStyle(toggle('S-2', 'loaded')).backgroundColor;
         return { one, two, three, four, on, off, dark: window.matchMedia('(prefers-color-scheme: dark)').matches };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("ui-filled.json", size, scheme, &s).result;
            assert_eq!(
                (r["one"].as_str(), r["two"].as_str(), r["three"].as_str(), r["four"].as_str()),
                (Some("true"), Some("false"), Some("true"), Some("false")),
                "{r}"
            );
            assert_ne!(r["on"], r["off"], "a pressed toggle looks different: {r}");
            assert_eq!(r["dark"], scheme == Scheme::Dark);
        }
    }
}

#[test]
fn under_the_unread_filter_a_read_state_leaves_its_card_the_count_rises_and_a_state_marked_unread_there_stays() {
    let s = script(
        "const f0 = filter().getAttribute('aria-pressed');
         toggle('S-1', 'filled').click();
         await until(() => !shown(tile('S-1', 'filled')), 20000, 'the read tile S-1 filled leaves the unread filter');
         const gone = !shown(tile('S-1', 'filled'));
         const toast = document.getElementById('toast');
         const status = { shown: !toast.hidden, text: toast.textContent };
         const hb = () => card('S-1').querySelector('.sx-hidden');
         const count1 = hb() && hb().textContent;
         toggle('S-1', 'empty').click();
         await until(() => !shown(tile('S-1', 'empty')), 20000, 'the read tile S-1 empty leaves the unread filter');
         const count2 = hb().textContent;
         hb().click(); await raf(); await raf();
         const back = shown(tile('S-1', 'filled')) && toggle('S-1', 'filled').getAttribute('aria-pressed');
         const noneHidden = !hb();
         toggle('S-1', 'filled').click();
         await until(() => toggle('S-1', 'filled').getAttribute('aria-pressed') === 'false', 20000, 'S-1 filled is marked unread');
         await raf(); await raf();
         const stays = shown(tile('S-1', 'filled')) && toggle('S-1', 'filled').getAttribute('aria-pressed');
         filter().click(); await raf(); await raf(); filter().click();
         await until(() => hb() && !shown(tile('S-1', 'empty')), 20000, 'the unread filter hides the read tile S-1 empty again');
         return { f0, gone, status, count1, count2, back, noneHidden, stays, count3: hb() && hb().textContent, other: !!card('S-2').querySelector('.sx-hidden'),
                  progress: document.querySelector('#bar-count').textContent };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        assert_eq!(r["f0"], "true", "the filter is on when the page opens: {r}");
        assert_eq!(r["gone"], true, "{r}");
        assert_eq!(r["status"]["shown"], true, "{r}");
        assert_eq!(r["status"]["text"], "S-1 state filled marked readMark unread", "{r}");
        assert_eq!(r["count1"], "1 read hidden", "{r}");
        assert_eq!(r["count2"], "2 read hidden", "{r}");
        assert_eq!(r["back"], "true", "{r}");
        assert_eq!(r["noneHidden"], true, "{r}");
        assert_eq!(r["stays"], "false", "{r}");
        assert_eq!(r["count3"], "1 read hidden", "the count drops by one: {r}");
        assert_eq!(r["other"], false, "{r}");
        assert_eq!(r["progress"], "1 of 6 states read", "{r}");
    }
}

#[test]
fn mark_all_read_on_a_card_is_named_by_the_screen_hides_its_tiles_keeps_its_head_and_undo_brings_them_back() {
    let s = script(
        "const c = card('S-2'); const mk = c.querySelector('.sx-mark');
         const label = mk.getAttribute('aria-label'), words = mk.textContent;
         const headTop = c.querySelector('.sx-head').getBoundingClientRect().top;
         mk.click();
         await until(() => !tiles().some(x => x.dataset.screen === 'S-2' && shown(x)), 20000, 'the tiles of S-2 are hidden');
         const after = { shown: tiles().filter(x => x.dataset.screen === 'S-2' && shown(x)).length, hidden: c.querySelector('.sx-hidden').textContent,
                         head: c.querySelector('.sx-head').getBoundingClientRect().top - headTop, toast: document.getElementById('toast').textContent,
                         disabled: mk.getAttribute('aria-disabled'), fold: c.querySelector('.sx-fold').getAttribute('aria-expanded') };
         document.querySelector('#toast button').click();
         await until(() => tiles().some(x => x.dataset.screen === 'S-2' && shown(x)), 20000, 'the tiles of S-2 are back');
         await raf(); await raf();
         const undone = tiles().filter(x => x.dataset.screen === 'S-2' && shown(x)).length;
         const fb = c.querySelector('.sx-fold'); fb.click(); await raf(); await raf();
         const folded = { expanded: fb.getAttribute('aria-expanded'), tiles: tiles().filter(x => x.dataset.screen === 'S-2' && shown(x)).length, counts: c.querySelector('.sx-counts').textContent,
                          stored: JSON.stringify(store().folds) };
         return { label, words, after, undone, folded };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        assert_eq!(r["label"], "Mark all read, S-2 Place view", "{r}");
        assert_eq!(r["words"], "Mark all read", "{r}");
        assert_eq!(r["after"]["shown"], 0, "{r}");
        assert_eq!(r["after"]["hidden"], "3 read hidden", "{r}");
        assert!(r["after"]["head"].as_f64().unwrap().abs() < 1.0, "{r}");
        assert!(r["after"]["toast"].as_str().unwrap().contains("Undo"), "{r}");
        assert_eq!(r["after"]["disabled"], "true", "{r}");
        assert_eq!(r["undone"], 3, "{r}");
        assert_eq!(r["folded"]["expanded"], "false", "{r}");
        assert_eq!(r["folded"]["tiles"], 0, "{r}");
        let counts = r["folded"]["counts"].as_str().unwrap();
        assert!(counts.contains("3 states") && counts.contains("3 unread"), "{r}");
        assert!(r["folded"]["stored"].as_str().unwrap().contains("S-2"), "{r}");
    }
}

#[test]
fn a_pinned_finding_shows_beside_its_state_and_a_pinned_phrase_is_highlighted_with_a_link_back() {
    let s = script(
        "const t = tile('S-2', 'loaded');
         const pin = t.querySelector('.ui-pins li');
         const tx = card('S-1').querySelector('.tx');
         const mark = tx && tx.querySelector('mark, .tx-pin, [data-finding]');
         return { pin: pin.textContent, back: tx ? [...card('S-1').querySelectorAll('a')].filter(a => a.getAttribute('href') === '#F-904').length : 0,
                  badge: card('S-2').querySelector('.rc-badge').textContent, marked: mark ? mark.textContent : null, s1: card('S-1').querySelector('.tx').innerHTML };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        let pin = r["pin"].as_str().unwrap();
        assert!(pin.contains("Finding F-903") && pin.contains("on retry button"), "{r}");
        assert!(r["badge"].as_str().unwrap().contains("Open finding 1"), "{r}");
        assert!(r["back"].as_u64().unwrap() >= 1, "the phrase links back to its finding: {r}");
        assert_eq!(r["marked"], "condition of a place", "{r}");
    }
}

#[test]
fn a_press_under_the_filter_keeps_the_place_and_the_next_element_takes_the_pressed_tiles_top() {
    // a tile in the middle of a card, the last tile of the first card (the next card's head follows) and the last tile of the page
    for (screen, state, hidden) in [("S-1", "empty", "1 read hidden"), ("S-1", "error", "1 read hidden"), ("S-2", "offline", "1 read hidden")] {
        let s = script(&format!(
            "const t = tile('{screen}', '{state}');
             window.scrollTo(0, 0); await raf(); await raf();
             window.scrollBy(0, t.getBoundingClientRect().top - (bar() + 300)); await raf(); await raf();
             const topBefore = t.getBoundingClientRect().top;
             const all = [...document.querySelectorAll('.ui-tile, .sx-head:not(.sh-head)')].filter(shown);
             const nextEl = all[all.indexOf(t) + 1];
             toggle('{screen}', '{state}').click(); await new Promise(r => requestAnimationFrame(() => r()));
             return {{ topBefore, gone: !shown(t), hidden: card('{screen}').querySelector('.sx-hidden').textContent, toast: document.getElementById('toast').textContent,
                      nextTop: nextEl ? nextEl.getBoundingClientRect().top : null, hasNext: !!nextEl, next: nextEl ? nextEl.className : '' }};"
        ));
        for size in BOTH {
            let r = run("ui-filled.json", size, &s).result;
            assert_eq!(r["gone"], true, "{screen} {state}: {r}");
            assert_eq!(r["hidden"], hidden, "{r}");
            assert_eq!(r["toast"], format!("{screen} state {state} marked readMark unread"), "{r}");
            assert!((r["topBefore"].as_f64().unwrap() - bar_plus_300(size)).abs() <= 1.0, "{r}");
            if r["hasNext"] == true {
                assert!((r["nextTop"].as_f64().unwrap() - r["topBefore"].as_f64().unwrap()).abs() <= 1.0, "{screen} {state}: {r}");
            } else {
                assert_eq!((screen, state), ("S-2", "offline"));
            }
        }
    }
}

fn bar_plus_300(size: Size) -> f64 {
    match size {
        Size::Desktop => 56.0 + 300.0,
        Size::Phone => 104.0 + 300.0,
    }
}

#[test]
fn the_last_card_changes_move_nothing_in_view_and_the_page_ends_in_the_fixed_empty_space() {
    let s = script(
        "const end = document.querySelector('.endspace');
         const endH = end.getBoundingClientRect().height, expected = window.innerHeight - bar();
         const c = card('S-2'); const bottom = () => c.getBoundingClientRect().bottom;
         window.scrollBy(0, bottom() - window.innerHeight); await raf(); await raf();
         const seen = () => [...document.querySelectorAll('[data-place]')].filter(n => { const r = n.getBoundingClientRect(); return r.height > 0 && r.bottom > bar() && r.top < window.innerHeight; }).map(n => ({ n, top: n.getBoundingClientRect().top }));
         const check = async (act) => {
           const y = window.scrollY, before = seen(); act(); await new Promise(r => requestAnimationFrame(() => r())); await raf(); await raf();
           const moved = before.filter(x => shown(x.n) && x.n.isConnected && Math.abs(x.n.getBoundingClientRect().top - x.top) > 1.01 && !x.n.hidden).length;
           return { moved, y: window.scrollY - y };
         };
         const steps = [];
         steps.push(await check(() => toggle('S-2', 'offline').click()));
         steps.push(await check(() => toggle('S-2', 'loading').click()));
         steps.push(await check(() => c.querySelector('.sx-fold').click()));
         return { endH, expected, steps, aria: end.getAttribute('aria-hidden'), focusable: end.querySelectorAll('a, button, input').length };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        assert!((r["endH"].as_f64().unwrap() - r["expected"].as_f64().unwrap()).abs() < 1.0, "{r}");
        assert_eq!(r["aria"], "true");
        assert_eq!(r["focusable"], 0);
        for st in r["steps"].as_array().unwrap() {
            assert_eq!(st["moved"], 0, "an element in view moved: {r}");
            assert!(st["y"].as_f64().unwrap().abs() < 0.5, "the scroll position changed: {r}");
        }
    }
}

#[test]
fn the_bar_shows_the_stage_and_round_the_states_read_the_unread_filter_and_the_theme_switch() {
    let s = script(
        "const b = document.getElementById('bar');
         const theme = document.getElementById('themebtn'); const before = document.documentElement.getAttribute('data-theme'); theme.click();
         const after = document.documentElement.getAttribute('data-theme');
         return { text: b.textContent, filter: !!filter(), theme: !!theme, before, after, sticky: getComputedStyle(b).position, answer: !!document.getElementById('strip'), recs: !!document.getElementById('sec-records'), ans: !!document.getElementById('sec-answer'),
                  journey: !!document.getElementById('sec-journey'), screensection: !!document.getElementById('sec-S-1') };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        let t = r["text"].as_str().unwrap();
        assert!(t.contains("Gate · ui · Round 2") && t.contains("0 of 6 states read") && t.contains("Unread only"), "{t}");
        assert_eq!((r["filter"].as_bool(), r["theme"].as_bool()), (Some(true), Some(true)));
        assert_ne!(r["before"], r["after"]);
        assert_eq!(r["sticky"], "sticky");
        // what the engine sends besides the screens is still drawn: the answer prompt, the record files, Your answer, the journeys
        assert_eq!((r["answer"].as_bool(), r["recs"].as_bool(), r["ans"].as_bool(), r["journey"].as_bool(), r["screensection"].as_bool()), (Some(true), Some(true), Some(true), Some(true), Some(true)), "{r}");
    }
}

#[test]
fn the_screen_records_text_and_acceptance_still_show_in_the_card() {
    let s = script("const c = card('S-1'); return { text: c.textContent, lis: c.querySelectorAll('.ui-sbody > ul:not(.ui-tiles) li, .ui-sbody ul.rc-points li, .ui-sbody .tx li').length };");
    let r = run("ui-filled.json", Size::Desktop, &s).result;
    let t = r["text"].as_str().unwrap();
    assert!(t.contains("The form where a person files the condition of a place.") && t.contains("A report needs a condition."), "{t}");
}

#[test]
fn every_ui_sample_draws_in_both_schemes_at_both_sizes_without_scrolling_sideways() {
    for name in ["ui-filled.json", "ui-held-gap.json", "ui-stale.json", "ui-canvas-not-read.json", "ui-settled-by-human.json"] {
        for size in BOTH {
            for scheme in SCHEMES {
                let r = run_in(name, size, scheme, &script("return tiles().length;"));
                assert!(r.result.as_u64().unwrap() >= 6, "{name}");
            }
        }
    }
}

/// The rows the shell draws after the screens (the journeys) follow the one unread filter of the bar: a read row leaves,
/// its section head counts it with a button that shows it again, and with the filter off every row shows.
#[test]
fn under_the_unread_filter_a_read_journey_row_leaves_and_the_section_head_shows_it_again() {
    let s = script(
        "const row = () => document.querySelector('#sec-journey .row');
         const hb = () => document.querySelector('#sec-journey .sx-hidden');
         const before = shown(row());
         row().querySelector('.dot').click();
         await until(() => !shown(row()), 20000, 'the read journey row leaves under the unread filter');
         const count = hb() && hb().textContent;
         const label = hb() && hb().getAttribute('aria-label');
         const empty = shown(document.querySelector('#sec-journey .empty'));
         const mark = store().marks['journey~J-1'];
         hb().click();
         await until(() => shown(row()), 20000, 'the button of the head shows the read row again');
         const back = !hb();
         filter().click(); await raf(); await raf(); filter().click();
         await until(() => !shown(row()), 20000, 'the filter on again hides the read row');
         filter().click();
         await until(() => shown(row()), 20000, 'the filter off shows every row');
         return { before, count, label, empty, mark: mark && mark.s, back, offShown: shown(row()), offButton: !!hb() };",
    );
    for size in BOTH {
        let r = run("ui-filled.json", size, &s).result;
        assert_eq!(r["before"], true, "an unread row shows: {r}");
        assert_eq!(r["count"], "1 hidden", "the shared head counts it: {r}");
        assert_eq!(r["label"], "Show the read rows of Journeys", "{r}");
        assert_eq!(r["empty"], false, "the head says it, not a no-match line: {r}");
        assert_eq!(r["mark"], "read", "the mark is kept in the shared read part: {r}");
        assert_eq!(r["back"], true, "{r}");
        assert_eq!(r["offShown"], true, "{r}");
        assert_eq!(r["offButton"], false, "{r}");
    }
}

#[test]
fn each_state_tile_offers_a_note_above_its_read_toggle_kept_with_the_read_marks() {
    let s = script(
        "const t = tiles()[0], add = t.querySelector('.rc-addnote');
         const before = add.compareDocumentPosition(t.querySelector('.ui-foot')) & Node.DOCUMENT_POSITION_FOLLOWING;
         add.click(); await new Promise(r => requestAnimationFrame(() => r()));
         const ta = t.querySelector('.gr-ta');
         ta.value = 'too dense'; ta.dispatchEvent(new Event('input', { bubbles: true }));
         return { all: tiles().every(x => x.querySelector('.rc-addnote')), before: !!before, focus: document.activeElement === ta,
                  kept: store().notes[t.dataset.screen + '~' + t.dataset.state] };",
    );
    let r = run("ui-filled.json", Size::Desktop, &s).result;
    assert_eq!(r["all"], true, "{r}");
    assert_eq!(r["before"], true, "{r}");
    assert_eq!(r["focus"], true, "{r}");
    assert_eq!(r["kept"], "too dense", "{r}");
}

#[test]
fn each_screens_counts_read_once_with_a_space_between_and_never_glued() {
    // The text of every screen's head is read as a whole and as separate pieces, before and after a state is marked read (which
    // brings the hidden count in under the default filter), in a sample with gaps and in one without.
    let s = script(&format!(
        "{COUNT_PIECES}
         const heads = () => [...document.querySelectorAll('.ui-screen .sx-counts')].map(h => ({{ text: h.textContent, pieces: countPieces(h) }}));
         const before = heads();
         tiles()[0].querySelector('[data-read-toggle]').click(); await raf(); await raf();
         return {{ before, after: heads() }};"
    ));
    for name in ["ui-filled.json", "ui-held-gap.json"] {
        for size in BOTH {
            let r = run(name, size, &s).result;
            for when in ["before", "after"] {
                let heads = r[when].as_array().unwrap();
                assert!(heads.len() >= 2, "{name} {when}: {r}");
                for h in heads {
                    let pieces: Vec<String> = h["pieces"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
                    assert_counts_not_glued(&format!("{name} {when}"), h["text"].as_str().unwrap(), &pieces);
                }
            }
            let texts: Vec<String> = r["after"].as_array().unwrap().iter().map(|h| h["text"].as_str().unwrap().to_string()).collect();
            assert!(texts.iter().any(|t| t.contains("hidden")), "{name}: marking a state read brings the hidden count in: {texts:?}");
        }
    }
}

#[test]
fn the_review_findings_show_on_the_ui_gate_open_before_settled() {
    let mut v = data("ui-filled.json");
    v["review"] = serde_json::json!({ "parked": false, "round": 1, "max_rounds": 3, "findings": {
        "holding": [{ "id": "F-902", "severity": "medium", "title": "Covered by a later check", "outcome": "fixed", "asks": "", "words": "", "action": "Add the check" }],
        "low": [{ "id": "F-901", "severity": "low", "title": "A label reads loosely", "outcome": "open", "asks": "", "words": "", "action": "Reword the label" }] } });
    let d = tempfile::TempDir::new().unwrap();
    let p = d.path().join("variant.json");
    std::fs::write(&p, serde_json::to_string(&v).unwrap()).unwrap();
    let title = strings()["findings.review"].as_str().unwrap().to_string();
    for size in BOTH {
        let r = run_sample(&p, size, Scheme::Light, &format!("{HELP}
            await raf(); await raf();
            const f = filter(); if (f && f.getAttribute('aria-pressed') === 'true') {{ f.click(); await raf(); }}
            const sec = document.getElementById('ui-card-review_findings');
            const open = document.getElementById('F-901'), fixed = document.getElementById('F-902');
            return {{ has: !!sec, title: sec && sec.querySelector('.sx-fold .sx-name').textContent.trim(),
                     ids: sec ? [...sec.querySelectorAll('.gr-fcard')].map(c => c.id) : [],
                     picks: open ? open.querySelectorAll('.picks button').length : -1,
                     fixedPicks: fixed ? fixed.querySelectorAll('.picks').length : -1, settled: !!fixed && fixed.classList.contains('settled') }};"));
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.result["has"], true, "{size:?}");
        assert_eq!(r.result["title"], title);
        assert_eq!(r.result["ids"], serde_json::json!(["F-901", "F-902"]));
        assert_eq!(r.result["picks"], 3);
        assert_eq!(r.result["fixedPicks"], 0);
        assert_eq!(r.result["settled"], true);
    }
}
