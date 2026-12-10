//! U-28, C-11, R-33, S-7: the map page part draws only what the page data holds: each checkpoint's wave lines and its
//! checkpoint line stacked top to bottom, wave lines that scroll sideways inside the map's frame, folded landed
//! checkpoints, and the opening at the current checkpoint. The page is drawn in a headless Chrome at both sizes.

mod common;
use common::browser::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn sample(name: &str) -> PathBuf {
    views().join("samples").join(name)
}

fn run(name: &str, size: Size, script: &str) -> PageRun {
    let r = run_sample(&sample(name), size, Scheme::Light, script);
    assert!(r.errors.is_empty(), "{name}: {:?}", r.errors);
    assert!(!r.scrolls_sideways(), "{name}: {}", r.scroll);
    r
}

const BOTH: [Size; 2] = [Size::Desktop, Size::Phone];

/// Common helpers of the scripts: the bar's height and a card, line or block by ID.
const HELP: &str = "
    const bar = () => document.getElementById('bar').getBoundingClientRect().height;
    const top = (n) => n.getBoundingClientRect().top;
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
    const still = () => { let last = -1, n = 0; return until(() => { const y = window.scrollY; if (y === last) n++; else { n = 0; last = y; } return n >= 5; }, 10000, 'the scroll comes to rest'); };
    const block = (k) => document.getElementById(k);
    const line = (k) => document.getElementById('line-' + k);
    const fold = (k) => line(k).querySelector('.sx-fold');
";

fn script(body: &str) -> String {
    format!("{HELP}\n{body}")
}

#[test]
fn lines_stack_top_to_bottom_each_unit_once_and_wave_lines_hold_their_units_side_by_side() {
    let s = script(
        "document.querySelectorAll('.sx-fold[aria-expanded=false]').forEach(b => b.click());
         await raf(); await raf();
         const order = [...document.querySelectorAll('.mp-wave, .mp-ck')].map(n => n.classList.contains('mp-ck') ? n.id : n.getAttribute('aria-label'));
         const ids = [...document.querySelectorAll('.mp-card')].map(c => c.id);
         const waves = [...document.querySelectorAll('.mp-wave')].map(w => {
           const cs = [...w.querySelectorAll('.mp-card')];
           const tops = new Set(cs.map(c => Math.round(c.getBoundingClientRect().top)));
           const xs = cs.map(c => c.getBoundingClientRect().left);
           return { n: cs.length, one_row: tops.size <= 1, ordered: xs.every((x, i) => i === 0 || x > xs[i - 1]), ids: cs.map(c => c.id) };
         });
         return { order, ids, waves };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        let order: Vec<&str> = r["order"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        let at = |p: &str| order.iter().position(|x| x.starts_with(p)).unwrap();
        assert!(at("K-1 wave 1") < at("K-1 wave 2") && at("K-1 wave 2") < at("K-1 wave 3"), "{order:?}");
        assert!(at("K-1 wave 3") < at("line-K-1") && at("line-K-1") < at("K-2 wave 1"), "{order:?}");
        assert!(at("K-2 wave 3") < at("line-K-2") && at("line-K-2") < at("K-3 wave 1"), "{order:?}");
        assert!(order.contains(&"K-1 wave 2, 6 units"), "{order:?}");
        let mut ids: Vec<&str> = r["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(ids.len(), 29);
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 29, "every unit once");
        for w in r["waves"].as_array().unwrap() {
            assert!(w["one_row"] == true && w["ordered"] == true, "{w}");
            let mut ids: Vec<(i64, String)> = w["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| {
                    let s = x.as_str().unwrap();
                    (s[2..].parse().unwrap(), s.to_string())
                })
                .collect();
            let before = ids.clone();
            ids.sort();
            assert_eq!(before, ids, "ID order");
        }
    }
}

#[test]
fn the_page_never_scrolls_sideways_the_wave_frame_does_and_labels_and_checkpoint_lines_stay_pinned() {
    let s = script(
        "document.querySelectorAll('.sx-fold[aria-expanded=false]').forEach(b => b.click());
         await raf(); await raf();
         const f = document.querySelector('.mp-frame');
         const before = { w: f.scrollWidth > f.clientWidth + 1, wrapped: [...document.querySelectorAll('.mp-ck')].some(l => l.scrollWidth > l.clientWidth + 1 || l.querySelector('.mp-row').getBoundingClientRect().height > 80) };
         const lab = document.querySelector('.mp-wl'), ck = document.querySelector('.mp-ck');
         const l0 = lab.getBoundingClientRect().left, c0 = ck.getBoundingClientRect().left;
         f.scrollLeft = 300; await raf(); await raf();
         const moved = f.scrollLeft;
         return { before, moved, labShift: Math.abs(lab.getBoundingClientRect().left - l0), ckShift: Math.abs(ck.getBoundingClientRect().left - c0),
                  docW: document.documentElement.scrollWidth, winW: window.innerWidth };",
    );
    for size in BOTH {
        let r = run("map-wide.json", size, &s).result;
        assert_eq!(r["before"]["wrapped"], false, "a checkpoint line's controls never wrap or overflow: {r}");
        assert!(r["docW"].as_f64().unwrap() <= r["winW"].as_f64().unwrap(), "{r}");
        if size == Size::Phone {
            assert_eq!(r["before"]["w"], true, "six cards are wider than the frame: {r}");
            assert!(r["moved"].as_f64().unwrap() > 100.0, "{r}");
            assert!(r["labShift"].as_f64().unwrap() < 1.0 && r["ckShift"].as_f64().unwrap() < 1.0, "{r}");
        }
    }
}

#[test]
fn at_390_the_checkpoint_controls_stay_on_one_line_and_the_full_title_wraps_on_its_own_row_below() {
    let s = script(
        "const l = line('K-1'); const row = l.querySelector('.mp-row'); const vis = (sel) => { const n = l.querySelector(sel); return !!n && n.getBoundingClientRect().width > 0; };
         return { rh: row.getBoundingClientRect().height, over: row.scrollWidth > row.clientWidth + 1, id: vis('.mp-id'), st: vis('.mp-st'),
                  bar: l.querySelector('.mp-sbar').getBoundingClientRect().width, cnt: vis('.mp-cnt'), stop: vis('.mp-stop'), next: vis('.mp-next'), fold: vis('.sx-fold'), dia: vis('.mp-dia'),
                  foldBox: [l.querySelector('.sx-fold').getBoundingClientRect().width, l.querySelector('.sx-fold').getBoundingClientRect().height] };",
    );
    let r = run("map-wide.json", Size::Phone, &s).result;
    assert_eq!(r["over"], false, "{r}");
    for k in ["id", "st", "cnt", "stop", "next", "fold", "dia"] {
        assert_eq!(r[k], true, "{k}: {r}");
    }
    assert_eq!(r["bar"], 48.0, "{r}");
    assert!(r["rh"].as_f64().unwrap() < 80.0, "the controls stay on one line: {r}");
    assert!(r["foldBox"][0].as_f64().unwrap() >= 44.0 && r["foldBox"][1].as_f64().unwrap() >= 44.0, "{r}");
}

#[test]
fn the_full_checkpoint_title_is_visible_under_its_line_and_in_the_panel_list_at_both_sizes() {
    let s = script(
        "await raf(); await raf();
         const out = {};
         for (const k of ['K-1', 'K-2']) {
           const l = line(k), row = l.querySelector('.mp-row'), t = l.querySelector('.mp-ttl');
           const tr = t.getBoundingClientRect(), rr = row.getBoundingClientRect(), lr = l.getBoundingClientRect();
           const cs = getComputedStyle(t);
           out[k] = { text: t.textContent, below: tr.top >= rr.bottom - 1, inside: tr.left >= lr.left - 1 && tr.right <= lr.right + 1 && tr.bottom <= lr.bottom + 1,
                      shown: tr.width > 0 && tr.height > 0 && cs.visibility === 'visible' && cs.display !== 'none',
                      clipped: t.scrollWidth > t.clientWidth + 1 || t.scrollHeight > t.clientHeight + 1, ellipsis: cs.textOverflow === 'ellipsis',
                      lines: Math.round((tr.height - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom)) / parseFloat(cs.lineHeight)) };
         }
         const items = [...document.querySelectorAll('.mp-panel li')].map(li => { const p = li.querySelector('.mp-pt'); return p ? { text: p.textContent, w: p.getBoundingClientRect().width, h: p.getBoundingClientRect().height, below: p.getBoundingClientRect().top >= li.querySelector('.mp-lnk').getBoundingClientRect().bottom - 1 } : null; }).filter(Boolean);
         return { out, items };",
    );
    let long = "A checkpoint with a very long title that does not fit on one line at any phone width and so wraps onto its own lines under the checkpoint line";
    for size in BOTH {
        let r = run("map-wide.json", size, &s).result;
        let k1 = &r["out"]["K-1"];
        assert_eq!(k1["text"], long, "{r}");
        for k in ["K-1", "K-2"] {
            let t = &r["out"][k];
            assert_eq!(t["shown"], true, "{k} {size:?}: {r}");
            assert_eq!(t["below"], true, "{k} {size:?}: the title sits under the controls: {r}");
            assert_eq!(t["inside"], true, "{k} {size:?}: {r}");
            assert_eq!(t["clipped"], false, "{k} {size:?}: the title is not cut: {r}");
            assert_eq!(t["ellipsis"], false, "{k} {size:?}: {r}");
        }
        if size == Size::Phone {
            assert!(k1["lines"].as_f64().unwrap() >= 2.0, "the long title wraps at a phone width: {r}");
        }
        let items = r["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{r}");
        assert_eq!(items[0]["text"], long, "{r}");
        assert_eq!(items[1]["text"], "Next", "{r}");
        assert!(items.iter().all(|i| i["w"].as_f64().unwrap() > 0.0 && i["h"].as_f64().unwrap() > 0.0 && i["below"] == true), "{r}");
    }
}

#[test]
fn landed_checkpoints_start_folded_with_the_waves_summary_and_a_visit_stores_no_fold() {
    let s = script(
        "const st = (k) => ({ expanded: fold(k).getAttribute('aria-expanded'), hidden: document.getElementById('waves-' + k).hidden, after: line(k).querySelector('.mp-after').textContent,
           name: fold(k).textContent, controls: fold(k).getAttribute('aria-controls') });
         return { k1: st('K-1'), k2: st('K-2'), k3: st('K-3'), next: !!line('K-1').querySelector('.mp-next'), last: line('K-3').querySelector('.mp-last').textContent,
                  stop: !!line('K-1').querySelector('.mp-stop') };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        assert_eq!(r["k1"]["expanded"], "false");
        assert_eq!(r["k1"]["hidden"], true);
        assert_eq!(r["k1"]["after"], "3 waves, 16 units");
        assert_eq!(r["k1"]["name"], "Waves of K-1");
        assert_eq!(r["k1"]["controls"], "waves-K-1");
        assert_eq!(r["k2"]["expanded"], "true");
        assert_eq!(r["k3"]["expanded"], "true");
        assert_eq!(r["k2"]["after"], "after all 9 units");
        assert_eq!(r["next"], true);
        assert_eq!(r["stop"], true);
        assert_eq!(r["last"], "Last checkpoint");
        // a visit: unfold K-1 and fold K-2, then open the page again (a fresh open) and find nothing stored
        let visit = script(
            "fold('K-1').click(); fold('K-2').click(); await raf(); await raf();
             return { k1: fold('K-1').getAttribute('aria-expanded'), k2: fold('K-2').getAttribute('aria-expanded') };",
        );
        let v = run("map-filled.json", size, &visit).result;
        assert_eq!((v["k1"].as_str().unwrap(), v["k2"].as_str().unwrap()), ("true", "false"), "{v}");
        let again = run("map-filled.json", size, &s).result;
        assert_eq!(again["k1"]["expanded"], "false", "K-1 folded again: {again}");
        assert_eq!(again["k2"]["expanded"], "true", "K-2 unfolded again: {again}");
    }
}

#[test]
fn the_fold_button_hides_the_wave_lines_out_of_the_tab_order_and_keeps_focus() {
    let s = script(
        "const b = fold('K-2'); b.focus();
         const w = document.getElementById('waves-K-2');
         const cards = [...w.querySelectorAll('.mp-card')];
         await window.bfKey('Enter'); await raf(); await raf();
         const off = { expanded: b.getAttribute('aria-expanded'), hidden: w.hidden, inert: w.hasAttribute('inert'), focus: document.activeElement === b,
                       reachable: cards.filter(c => c.getClientRects().length > 0 && !c.closest('[inert]')).length };
         await window.bfKey('Tab'); await raf(); await raf();
         off.tab_into_cards = w.contains(document.activeElement);
         b.focus();
         await window.bfKey(' '); await raf(); await raf();
         return { off, on: { expanded: b.getAttribute('aria-expanded'), hidden: w.hidden, focus: document.activeElement === b } };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        assert_eq!(
            r["off"],
            serde_json::json!({"expanded": "false", "hidden": true, "inert": true, "focus": true, "reachable": 0, "tab_into_cards": false}),
            "{r}"
        );
        assert_eq!(r["on"], serde_json::json!({"expanded": "true", "hidden": false, "focus": true}), "{r}");
    }
}

#[test]
fn the_page_opens_with_the_current_checkpoint_16_px_below_the_bar_and_an_address_names_another_target() {
    let s = script(
        "await raf(); await raf(); await still();
         const w = document.getElementById('waves-K-2').querySelector('.mp-wave');
         const d = top(w) - (bar() + 16);
         const focus = document.activeElement === document.body;
         location.hash = 'U-26'; await raf(); await raf(); await still();
         return { d, y: window.scrollY, focus, card: top(document.getElementById('U-26')) - (bar() + 16) };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        assert!(r["d"].as_f64().unwrap().abs() <= 1.0, "{r}");
        assert_eq!(r["focus"], true, "focus not moved: {r}");
        assert!(r["card"].as_f64().unwrap().abs() <= 1.0, "{r}");
    }
}

#[test]
fn the_current_checkpoint_button_unfolds_scrolls_and_focuses_and_the_empty_map_has_none() {
    let s = script(
        "await raf(); await raf(); await still();
         const btn = document.querySelector('.mp-go');
         const name = btn.getAttribute('aria-label'), words = btn.textContent;
         const box = btn.getBoundingClientRect();
         fold('K-2').click(); await raf(); await raf();
         window.scrollTo(0, document.documentElement.scrollHeight); await raf(); await raf(); await still();
         btn.click(); await raf(); await raf(); await still();
         const b = block('K-2');
         return { name, words, w: box.width, h: box.height, expanded: fold('K-2').getAttribute('aria-expanded'), d: top(b) - (bar() + 16), focus: document.activeElement === b, group: b.getAttribute('aria-label') };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        assert_eq!(r["name"], "Current checkpoint, K-2");
        assert_eq!(r["words"], "Current checkpoint");
        assert!(r["w"].as_f64().unwrap() >= 44.0 && r["h"].as_f64().unwrap() >= 44.0, "{r}");
        assert_eq!(r["expanded"], "true");
        assert!(r["d"].as_f64().unwrap().abs() <= 1.0, "{r}");
        assert_eq!(r["focus"], true, "{r}");
        assert_eq!(r["group"], "K-2, building, 4 of 9 landed");
    }
    let e = run("map-empty.json", Size::Desktop, "return { go: !!document.querySelector('.mp-go'), msg: document.querySelector('.msg') ? document.querySelector('.msg').textContent : '' };").result;
    assert_eq!(e["go"], false);
    assert!(e["msg"].as_str().unwrap().contains("no plan yet"), "{e}");
}

#[test]
fn folding_and_unfolding_keeps_the_checkpoint_line_where_it_was() {
    let s = script(
        "await raf(); await raf(); await still();
         const l = line('K-3'); const b = fold('K-3');
         window.scrollTo(0, document.documentElement.scrollHeight); await raf(); await raf(); await still();
         window.scrollBy(0, top(l) - (bar() + 300)); await raf(); await raf(); await still();
         const t0 = top(l), y0 = window.scrollY, h3 = document.getElementById('waves-K-3').getBoundingClientRect().height;
         b.click(); await raf(); await raf(); await still(); const t1 = top(l);
         b.click(); await raf(); await raf(); await still(); const t2 = top(l);
         return { t0, t1, t2, y0, h3 };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        let t0 = r["t0"].as_f64().unwrap();
        assert!(r["y0"].as_f64().unwrap() > r["h3"].as_f64().unwrap(), "scroll beyond K-3's wave lines: {r}");
        for k in ["t1", "t2"] {
            assert!((r[k].as_f64().unwrap() - t0).abs() <= 1.0, "{k}: {r}");
        }
    }
}

#[test]
fn pressing_a_unit_card_selects_it_and_a_needs_link_unfolds_the_checkpoint_and_moves_focus() {
    let s = script(
        "await raf(); await raf(); await still();
         const c = document.getElementById('U-19'); c.click(); await raf(); await raf();
         const panel = document.querySelector('.mp-panel').textContent;
         const on = document.querySelectorAll('.mp-e.on').length;
         const link = [...document.querySelectorAll('.mp-panel .mp-lnk')].find(b => b.textContent === 'U-1');
         const was = fold('K-1').getAttribute('aria-expanded');
         link.click(); await raf(); await raf(); await still();
         const r = { pressed: c.getAttribute('aria-pressed'), panel, on, was, now: fold('K-1').getAttribute('aria-expanded'), focus: document.activeElement.id,
                     mark: c.querySelector('.mp-miss').textContent, name: c.getAttribute('aria-label') };
         document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); await raf(); await raf();
         r.cleared = c.getAttribute('aria-pressed');
         return r;",
    );
    let r = run("map-filled.json", Size::Desktop, &s).result;
    assert_eq!(r["pressed"], "true");
    assert!(r["panel"].as_str().unwrap().contains("Show the latest report"), "{r}");
    assert!(r["panel"].as_str().unwrap().contains("src/part19.rs"), "{r}");
    assert!(r["on"].as_i64().unwrap() >= 2, "edges in and out are highlighted: {r}");
    assert_eq!((r["was"].as_str().unwrap(), r["now"].as_str().unwrap()), ("false", "true"));
    assert_eq!(r["focus"], "U-1");
    assert_eq!(r["mark"], "Does not list K-1");
    assert!(r["name"].as_str().unwrap().contains("Missing link"), "{r}");
    assert_eq!(r["cleared"], "false");
}

#[test]
fn folding_near_the_top_of_the_page_moves_the_line_only_by_what_the_page_cannot_scroll() {
    let s = script(
        "await raf(); await raf(); await still();
         const b = fold('K-1'); if (b.getAttribute('aria-expanded') === 'false') { b.click(); await raf(); await raf(); await still(); }
         const hbox = document.getElementById('waves-K-1').getBoundingClientRect().height;
         window.scrollTo(0, 0); await raf(); await raf(); await still();
         const tOpen = top(line('K-1')); b.click(); await raf(); await raf(); await still(); const tFold = top(line('K-1')); b.click(); await raf(); await raf(); await still();
         const h = tOpen - tFold;
         window.scrollTo(0, 40); await raf(); await raf(); await still();
         const y0 = window.scrollY, t0 = top(line('K-1'));
         b.click(); await raf(); await raf(); await still();
         return { h, hbox, y0, y1: window.scrollY, moved: t0 - top(line('K-1')), expected: h - 40 };",
    );
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        assert!(r["hbox"].as_f64().unwrap() > 40.0, "K-1's wave lines are taller than 40 px: {r}");
        assert!((r["y0"].as_f64().unwrap() - 40.0).abs() <= 1.0, "{r}");
        assert_eq!(r["y1"].as_f64().unwrap(), 0.0, "the page is at its top: {r}");
        assert!((r["moved"].as_f64().unwrap() - r["expected"].as_f64().unwrap()).abs() <= 1.0, "{r}");
    }
}

#[test]
fn the_current_checkpoint_button_scrolls_at_once_with_reduced_motion_and_smoothly_without() {
    let s = script(
        "await raf(); await raf(); await still();
         const btn = document.querySelector('.mp-go');
         window.scrollTo(0, document.documentElement.scrollHeight); await raf(); await raf(); await still();
         btn.click();
         await new Promise(r => requestAnimationFrame(() => r()));
         const first = top(block('K-2')) - (bar() + 16);
         await raf(); await raf(); await still();
         return { first, end: top(block('K-2')) - (bar() + 16) };",
    );
    for size in BOTH {
        let p = sample("map-filled.json");
        let reduced = run_sample_motion(&p, size, Scheme::Light, true, &s);
        assert!(reduced.errors.is_empty(), "{:?}", reduced.errors);
        let r = reduced.result;
        assert!(r["first"].as_f64().unwrap().abs() <= 1.0, "reduced motion reaches the end in the first frame: {r}");
        let smooth = run("map-filled.json", size, &s).result;
        assert!(smooth["first"].as_f64().unwrap().abs() > 20.0, "a smooth scroll is not at its end in the first frame: {smooth}");
        assert!(smooth["end"].as_f64().unwrap().abs() <= 1.0, "{smooth}");
    }
}

#[test]
fn edges_run_from_checkpoint_lines_past_them_with_a_gap_and_from_a_folded_line() {
    let s = script(
        r#"await raf(); await raf(); await still();
         const sv = () => document.querySelector('.mp-edges svg');
         const rc = (n) => { const so = sv().getBoundingClientRect(); const r = n.getBoundingClientRect(); return { l: r.left - so.left, r: r.right - so.left, top: r.top - so.top, bottom: r.bottom - so.top, x: r.left - so.left + r.width / 2 }; };
         const pts = (id) => { const p = sv().querySelector('[data-edge="' + id + '"]'); if (!p) return null; const n = p.getAttribute('d').match(/-?[\d.]+/g).map(Number); return { sx: n[0], sy: n[1], ex: n[n.length - 2], ey: n[n.length - 1] }; };
         const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
         const gapsOf = () => [...sv().querySelectorAll('.mp-gap')].map(g => { const c = sv().querySelector(g.getAttribute('clip-path').slice(4, -1) + ' rect'); return { y: +c.getAttribute('y'), h: +c.getAttribute('height') }; });
         const k1 = () => rc(line('K-1'));
         // K-1 starts folded: the edge into U-19 starts at the bottom of K-1's line, and is clipped to K-1's line by a gap
         const folded = { past: pts('U-1>U-19'), line: k1(), u19: rc(block('K-2').querySelector('#U-19')), gaps: gapsOf(), into: sv().querySelectorAll('[data-edge$=">K-1"]').length };
         const e17 = pts('K-1>U-17'), e18 = pts('K-1>U-18');
         const fromLine = { e17, e18, u17: rc(document.getElementById('U-17')), u18: rc(document.getElementById('U-18')) };
         fold('K-1').click(); await raf(); await raf(); await still();
         const svg2 = sv();
         const open = { past: pts('U-1>U-19'), u1: rc(document.getElementById('U-1')), line: k1(), gaps: gapsOf(),
                        into: [...svg2.querySelectorAll('[data-edge$=">K-1"]')].map(p => p.getAttribute('data-edge')).sort(),
                        k1in: pts('U-11>K-1'), u11: rc(document.getElementById('U-11')),
                        sourcesInto: [...svg2.querySelectorAll('[data-edge$=">K-2"]')].map(p => p.getAttribute('data-edge')).sort() };
         return { folded, fromLine, open };"#,
    );
    let r = run("map-filled.json", Size::Desktop, &s).result;
    let f = |v: &Value| v.as_f64().unwrap();
    let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() <= 1.5, "{what}: {a} vs {b}: {r}");
    // folded K-1: past edge starts at the bottom of K-1's line and ends at U-19's top
    let fo = &r["folded"];
    assert!(!fo["past"].is_null(), "{r}");
    near(f(&fo["past"]["sy"]), f(&fo["line"]["bottom"]), "past edge starts at the bottom of the folded line");
    near(f(&fo["past"]["ey"]), f(&fo["u19"]["top"]), "past edge ends at U-19's top");
    assert_eq!(fo["into"], 0, "no unit edge into a folded line: {r}");
    // the gap: one clip rectangle exactly over K-1's line
    assert_eq!(fo["gaps"].as_array().unwrap().len(), 1, "{r}");
    near(f(&fo["gaps"][0]["y"]), f(&fo["line"]["top"]), "gap clip top");
    near(f(&fo["gaps"][0]["h"]), f(&fo["line"]["bottom"]) - f(&fo["line"]["top"]), "gap clip height");
    // edges from K-1's line to U-17 and U-18 start at the bottom of the line, below each card's column
    let fl = &r["fromLine"];
    for (e, u) in [("e17", "u17"), ("e18", "u18")] {
        assert!(!fl[e].is_null(), "{e}: {r}");
        near(f(&fl[e]["sy"]), f(&fo["line"]["bottom"]), "starts at the bottom of K-1's line");
        near(f(&fl[e]["ey"]), f(&fl[u]["top"]), "ends at the card's top");
        near(f(&fl[e]["ex"]), f(&fl[u]["x"]), "ends in the card's column");
        let x = f(&fl[e]["sx"]);
        let (l, rt) = (f(&fo["line"]["l"]) + 24.0, f(&fo["line"]["r"]) - 24.0);
        near(x, f(&fl[u]["x"]).max(l).min(rt), "starts below the card's column");
    }
    // K-1 unfolded: the past edge starts at U-1's card, still with its gap over K-1's line; edges into K-1's line come
    // only from the units that nothing else in K-1 depends on
    let op = &r["open"];
    near(f(&op["past"]["sy"]), f(&op["u1"]["bottom"]), "past edge starts at U-1's card");
    near(f(&op["past"]["sx"]), f(&op["u1"]["x"]), "past edge starts in U-1's column");
    assert_eq!(op["gaps"].as_array().unwrap().len(), 1, "{r}");
    near(f(&op["gaps"][0]["y"]), f(&op["line"]["top"]), "gap clip top (unfolded)");
    let into: Vec<&str> = op["into"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let mut want: Vec<String> = (11..=16).map(|n| format!("U-{n}>K-1")).collect();
    want.sort();
    assert_eq!(into, want.iter().map(|x| x.as_str()).collect::<Vec<_>>(), "{r}");
    near(f(&op["k1in"]["sy"]), f(&op["u11"]["bottom"]), "edge into the line starts at the card's bottom");
    near(f(&op["k1in"]["ey"]), f(&op["line"]["top"]), "edge into the line ends at its top");
    let k2: Vec<&str> = op["sourcesInto"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(k2, ["U-20>K-2", "U-23>K-2", "U-24>K-2", "U-25>K-2"], "{r}");
}

#[test]
fn the_part_draws_in_the_small_dom_without_layout_calls() {
    let tpl = views().join("templates/page.html");
    for n in ["map-filled.json", "map-wide.json", "map-empty.json"] {
        let o = Command::new("node")
            .arg(views().join("dev/render_dom.js"))
            .arg(&tpl)
            .arg(sample(n))
            .output()
            .expect("node is needed");
        assert!(o.status.success(), "{n}: {}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["errors"], serde_json::json!([]), "{n}");
        let s = v.to_string();
        assert!(s.contains("mp-"), "{n}: the map is drawn");
    }
}

#[test]
fn stacking_keeps_connectors_behind_cards_and_cards_behind_the_sticky_labels_and_checkpoint_lines() {
    let s = script(
        r#"await raf(); await raf(); await still();
         const z = (n) => { const v = getComputedStyle(n).zIndex; return v === 'auto' ? 0 : +v; };
         const frame = document.querySelector('.mp-frame');
         frame.scrollLeft = 150; await raf(); await raf();
         const labels = [...document.querySelectorAll('.mp-wl')].filter(l => l.getClientRects().length > 0);
         const hit = labels.map(l => { const r = l.getBoundingClientRect(); const h = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return !!h && (h === l || l.contains(h)); });
         const ck = document.querySelector('.mp-ck');
         const ckr = ck.getBoundingClientRect();
         const ckHit = document.elementFromPoint(ckr.left + 40, ckr.top + ckr.height / 2);
         return { edges: z(document.querySelector('.mp-edges')), card: z(document.querySelector('.mp-card')), wl: z(labels[0]), ck: z(ck),
                  labels: labels.length, hit, ckHit: !!ckHit && ck.contains(ckHit) };"#,
    );
    let r = run("map-wide.json", Size::Desktop, &s).result;
    let n = |k: &str| r[k].as_f64().unwrap();
    assert!(n("edges") < n("card"), "connectors lie behind cards: {r}");
    assert!(n("card") < n("wl") && n("card") < n("ck"), "cards lie behind sticky labels and checkpoint lines: {r}");
    assert!(n("labels") >= 2.0, "{r}");
    assert!(r["hit"].as_array().unwrap().iter().all(|h| h == true), "a card covers a wave label: {r}");
    assert_eq!(r["ckHit"], true, "a card covers the checkpoint line: {r}");
}

/// Selecting a unit by the keyboard lights its direct dependencies (the units and the checkpoint it needs) and its
/// direct dependents in the two marks the component graph uses, a colour and a word, on the cards, the checkpoint lines
/// and the edges, and dims the rest; a checkpoint does the same with the units that feed its line and the units that
/// need it. The names say the mark, and Escape clears it.
#[test]
fn a_selected_unit_or_checkpoint_lights_its_direct_neighbours_in_two_marks_and_dims_the_rest() {
    let s = script(
        r#"await raf(); await raf(); await still();
         document.querySelectorAll('.sx-fold[aria-expanded=false]').forEach(b => b.click()); await raf(); await raf();
         const $$ = (q) => [...document.querySelectorAll(q)];
         const ids = (rel) => $$('.mp-card[data-rel="' + rel + '"]').map(c => c.id).concat($$('.mp-ck[data-rel="' + rel + '"]').map(l => l.id.slice(5))).sort();
         const snap = () => ({
           dep: ids('dep'), user: ids('user'), both: ids('both'),
           dimCards: $$('.mp-card.dim').length, cards: $$('.mp-card').length, dimLines: $$('.mp-ck.dim').map(l => l.id.slice(5)).sort(),
           chips: Object.fromEntries($$('[data-rel] .mp-rel').map(c => [c.closest('[data-rel]').id, [c.textContent, getComputedStyle(c).backgroundColor, c.getBoundingClientRect().width > 0]])),
           edges: $$('.mp-edges path.mp-e').map(p => ({ e: p.dataset.edge, rel: p.dataset.rel || '', dim: p.classList.contains('dim'), stroke: getComputedStyle(p).stroke, dash: getComputedStyle(p).strokeDasharray })),
         });
         const u = document.getElementById('U-21'); u.focus();
         await window.bfKey('Enter'); await raf(); await raf();
         const unit = snap();
         unit.names = { u17: document.getElementById('U-17').getAttribute('aria-label'), u23: document.getElementById('U-23').getAttribute('aria-label'),
                        k1: line('K-1').querySelector('.mp-id').getAttribute('aria-label'), self: u.getAttribute('aria-label'), u18: document.getElementById('U-18').getAttribute('aria-label') };
         document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); await raf(); await raf();
         const cleared = { rel: $$('[data-rel]').length, dim: $$('.dim').length, name: document.getElementById('U-17').getAttribute('aria-label') };
         line('K-2').querySelector('.mp-id').click(); await raf(); await raf();
         const ck = snap();
         const legend = $$('.mp-lg li[data-key]').map(l => [l.dataset.key, l.textContent, getComputedStyle(l.querySelector('path')).stroke]);
         return { unit, cleared, ck, legend };"#,
    );
    let read = |p: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(views().join(p)).unwrap()).unwrap() };
    let (rel_words, map_words) = (read("contract/strings/common-rel.json"), read("contract/strings/map.json"));
    let w = |k: &str| rel_words[k].as_str().unwrap().to_string();
    for size in BOTH {
        let r = run("map-filled.json", size, &s).result;
        let u = &r["unit"];
        assert_eq!(u["dep"], serde_json::json!(["K-1", "U-17"]), "{size:?}: {u}");
        assert_eq!(u["user"], serde_json::json!(["U-23"]), "{size:?}: {u}");
        assert_eq!(u["both"], serde_json::json!([]), "{u}");
        assert_eq!(u["dimCards"].as_i64().unwrap(), u["cards"].as_i64().unwrap() - 3, "every other card dims: {u}");
        assert_eq!(u["dimLines"], serde_json::json!(["K-2", "K-3"]), "{u}");
        assert_eq!(u["chips"]["U-17"][0], w("rel.dep"), "{u}");
        assert_eq!(u["chips"]["U-23"][0], w("rel.user"), "{u}");
        assert_eq!(u["chips"]["line-K-1"][0], w("rel.dep"), "{u}");
        assert!(u["chips"]["U-17"][2] == true && u["chips"]["U-23"][2] == true, "the word shows: {u}");
        assert_ne!(u["chips"]["U-17"][1], u["chips"]["U-23"][1], "the two marks differ in colour: {u}");
        let edges = u["edges"].as_array().unwrap();
        for e in edges {
            let want = match e["e"].as_str().unwrap() {
                "K-1>U-21" | "U-17>U-21" => "dep",
                "U-21>U-23" => "user",
                _ => "",
            };
            assert_eq!(e["rel"], want, "{e}");
            assert_eq!(e["dim"], want.is_empty(), "{e}");
        }
        let edge = |k: &str| edges.iter().find(|e| e["e"] == k).unwrap().clone();
        assert_eq!(edge("U-17>U-21")["stroke"], u["chips"]["U-17"][1], "a dependency's edge has its colour: {u}");
        assert_eq!(edge("U-21>U-23")["stroke"], u["chips"]["U-23"][1], "a dependent's edge has its colour: {u}");
        assert_ne!(edge("U-21>U-23")["dash"], "none", "a dependent's edge is dashed: {u}");
        assert_eq!(edge("U-17>U-21")["dash"], "none", "{u}");
        let names = &u["names"];
        for (k, word) in [("u17", "rel.dep"), ("u23", "rel.user"), ("k1", "rel.dep")] {
            assert!(names[k].as_str().unwrap().ends_with(&format!(", {}", w(word))), "{k}: {names}");
        }
        for k in ["self", "u18"] {
            let n = names[k].as_str().unwrap();
            assert!(!n.contains(&w("rel.dep")) && !n.contains(&w("rel.user")), "{k}: {names}");
        }
        assert_eq!(r["cleared"]["rel"], 0, "{r}");
        assert_eq!(r["cleared"]["dim"], 0, "{r}");
        assert!(!r["cleared"]["name"].as_str().unwrap().contains(&w("rel.dep")), "{r}");
        let c = &r["ck"];
        assert_eq!(c["dep"], serde_json::json!(["U-20", "U-23", "U-24", "U-25"]), "the units that feed K-2's line: {c}");
        assert_eq!(c["user"], serde_json::json!(["U-26", "U-27", "U-28"]), "the units that need K-2: {c}");
        assert_eq!(c["dimLines"], serde_json::json!(["K-1", "K-3"]), "{c}");
        for e in c["edges"].as_array().unwrap() {
            let name = e["e"].as_str().unwrap();
            let want = if name.ends_with(">K-2") {
                "dep"
            } else if name.starts_with("K-2>") {
                "user"
            } else {
                ""
            };
            assert_eq!(e["rel"], want, "{e}");
        }
        let legend = r["legend"].as_array().unwrap();
        assert_eq!(legend.len(), 2, "{r}");
        assert_eq!(legend[0][0], "dep");
        assert_eq!(legend[0][1], map_words["map.key_dep"]);
        assert_eq!(legend[1][1], map_words["map.key_user"]);
        assert_eq!(legend[0][2], u["chips"]["U-17"][1], "the key's colours are the marks' colours: {r}");
        assert_eq!(legend[1][2], u["chips"]["U-23"][1], "{r}");
    }
}

/// On a touch phone a sideways swipe moves the wave lines whether it starts on a card, a wave label or a checkpoint
/// line, the page itself never moves sideways, and an upward swipe on a card still scrolls the page.
#[test]
fn a_touch_swipe_scrolls_the_map_sideways_from_a_card_a_label_or_a_checkpoint_line_and_the_page_still_scrolls_down() {
    let s = script(
        "await raf(); await raf(); await still();
         document.querySelectorAll('.sx-fold[aria-expanded=false]').forEach(b => b.click()); await raf(); await raf();
         const f = document.querySelector('.mp-frame');
         const settle = async () => { let last = -1, n = 0; await until(() => { const v = f.scrollLeft + ',' + window.scrollY; if (v === last) n++; else { n = 0; last = v; } return n >= 8; }, 10000, 'the swipe comes to rest'); };
         /* The upward swipe comes first, while nothing has moved the frame: Chrome may swallow the first touch gesture
            after a script sets the frame's scrollLeft, which a person swiping never does. */
         window.scrollTo(0, 0); await raf(); await still();
         const c = document.getElementById('U-1').getBoundingClientRect();
         const dx = c.left + 40, dy0 = c.top + Math.min(c.height / 2, 20), dhit = document.elementFromPoint(dx, dy0);
         const y1 = window.scrollY, room = document.documentElement.scrollHeight - innerHeight - y1, left1 = f.scrollLeft;
         await window.bfSwipe(dx, dy0, dx, dy0 - 300); await settle();
         const down = { on: !!dhit && document.getElementById('U-1').contains(dhit), room, left1, dy: window.scrollY - y1, left: f.scrollLeft, frameH: f.scrollHeight - f.clientHeight };
         const from = {};
         for (const [name, sel] of [['card', '#U-21'], ['label', '.mp-wl'], ['line', '#line-K-2 .mp-st']]) {
           f.scrollLeft = 0; window.scrollTo(0, 0); await raf();
           const n = document.querySelector(sel);
           window.scrollBy(0, top(n) - 300); await raf(); await still();
           const r = n.getBoundingClientRect(), y = r.top + Math.min(r.height / 2, 20), x = Math.max(r.left + 10, 12);
           const hit = document.elementFromPoint(x, y);
           const y0 = window.scrollY;
           await window.bfSwipe(Math.min(x + 250, innerWidth - 12), y, x, y); await settle();
           from[name] = { on: !!hit && n.contains(hit), left: f.scrollLeft, dy: Math.abs(window.scrollY - y0), pageX: window.scrollX, docW: document.documentElement.scrollWidth };
         }
         return { from, down, touch: navigator.maxTouchPoints, w: innerWidth };",
    );
    let r = run_sample_touch(&sample("map-filled.json"), &s);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let v = &r.result;
    assert!(v["touch"].as_i64().unwrap() > 0, "a touch phone: {v}");
    assert_eq!(v["w"], 390, "{v}");
    for k in ["card", "label", "line"] {
        let t = &v["from"][k];
        assert_eq!(t["on"], true, "{k}: the swipe starts on it: {v}");
        assert!(t["left"].as_f64().unwrap() > 100.0, "{k}: the wave lines move sideways: {v}");
        assert!(t["dy"].as_f64().unwrap() < 20.0, "{k}: a sideways swipe does not scroll the page: {v}");
        assert_eq!(t["pageX"], 0, "{k}: the page does not move sideways: {v}");
        assert!(t["docW"].as_f64().unwrap() <= 390.0, "{k}: {v}");
    }
    assert_eq!(v["down"]["frameH"], 0, "the map's frame scrolls only sideways, so an upward swipe is the page's: {v}");
    assert_eq!(v["down"]["on"], true, "the upward swipe starts on a card: {v}");
    assert!(v["down"]["room"].as_f64().unwrap() > 300.0, "the page has room to scroll down: {v}");
    assert!(v["down"]["dy"].as_f64().unwrap() > 100.0, "an upward swipe on a card scrolls the page: {v}");
    assert_eq!(v["down"]["left1"], 0, "the frame starts at its left edge: {v}");
    assert!(v["down"]["left"].as_f64().unwrap() < 20.0, "and does not move the wave lines sideways: {v}");
}

#[test]
fn a_held_change_shows_a_banner_marks_on_the_moved_cards_and_the_changed_lines_at_both_sizes() {
    let s = script(
        "const vis = (n) => !!n && n.getBoundingClientRect().width > 0;
         const card = document.getElementById('U-26'), other = document.getElementById('U-17');
         return { banner: (document.querySelector('.mp-banner') || {}).innerText || '',
                  bannerFits: document.querySelector('.mp-banner').getBoundingClientRect().right <= window.innerWidth,
                  moved: card.querySelector('.mp-held') ? card.querySelector('.mp-held').innerText : '', movedDashed: card.classList.contains('is-held'),
                  plain: !other.querySelector('.mp-held'),
                  newLine: line('K-3').querySelector('.mp-hn').innerText, changedLine: line('K-2').querySelector('.mp-hn').innerText,
                  legend: [...document.querySelectorAll('.mp-lg .mp-held')].length, label: card.getAttribute('aria-label') };",
    );
    for size in BOTH {
        let r = run("map-held.json", size, &s).result;
        assert!(r["banner"].as_str().unwrap().starts_with("Not approved yet."), "{r}");
        assert_eq!(r["bannerFits"], true, "{r}");
        assert_eq!(r["moved"], "Moved here from K-2", "{r}");
        assert_eq!(r["movedDashed"], true, "{r}");
        assert_eq!(r["plain"], true, "{r}");
        assert!(r["newLine"].as_str().unwrap().contains("New checkpoint"), "{r}");
        assert!(r["changedLine"].as_str().unwrap().contains("Gives up U-26, U-27"), "{r}");
        assert_eq!(r["legend"], 1, "{r}");
        assert!(r["label"].as_str().unwrap().contains("Not approved yet"), "{r}");
    }
}

#[test]
fn a_map_without_a_held_change_draws_no_banner_and_no_marks() {
    let r = run(
        "map-filled.json",
        Size::Desktop,
        &script("return { banner: !!document.querySelector('.mp-banner'), marks: document.querySelectorAll('.mp-held').length };"),
    )
    .result;
    assert_eq!(r["banner"], false, "{r}");
    assert_eq!(r["marks"], 0, "{r}");
}
