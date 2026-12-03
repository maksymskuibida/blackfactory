//! U-29, C-12, R-11, D-3: the plan page part draws the waves with their units, points, states and what each unit waits
//! for, and the checkpoint rows' details through the shared text part. The tests load only `views/samples/plan.json`
//! and `views/samples/plan-tests.json` (D-69) at 1280 by 800 and 390 by 844, light and dark.
mod common;
use common::browser::*;
use std::fs;
use std::path::{Path, PathBuf};

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn sample(name: &str) -> PathBuf {
    views().join("samples").join(format!("{name}.json"))
}

/// The helpers every page script uses. `F` collects the failures a script found; the script returns it.
const PRELUDE: &str = r####"
const F = [];
const ok = (c, m) => { if (!c) F.push(m); };
const eq = (a, b, m) => { if (JSON.stringify(a) !== JSON.stringify(b)) F.push(m + ': got ' + JSON.stringify(a) + ', want ' + JSON.stringify(b)); };
const $ = (s, r) => (r || document).querySelector(s);
const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
const txt = e => e.textContent.trim();
const raf = () => new Promise(r => requestAnimationFrame(() => r()));
const rowOf = id => $$('.row').filter(r => txt($('.rid', r)) === id)[0];
const openRow = id => { const r = rowOf(id); $('.rtitle', r).click(); return r; };
const frame = async mut => {
  const data = JSON.parse(document.getElementById('bf-data').textContent);
  if (mut) mut(data);
  const c = document.documentElement.cloneNode(true);
  c.querySelector('#bf-data').textContent = JSON.stringify(data).replace(/</g, '\\u003c');
  c.querySelector('#app').textContent = '';
  const f = document.createElement('iframe');
  f.style.cssText = 'position:fixed;left:0;top:0;width:' + innerWidth + 'px;height:' + innerHeight + 'px;border:0;z-index:999;background:#fff';
  f.srcdoc = '<!doctype html>' + c.outerHTML;
  document.body.appendChild(f);
  await new Promise(r => f.addEventListener('load', r));
  await raf(); await raf();
  return { d: f.contentDocument, w: f.contentWindow, f, close: () => f.remove() };
};
"####;

/// Run `body` over `name` at both sizes in both schemes; every failure it finds, every script error of the page and
/// a page that scrolls sideways fail the test with the place.
fn everywhere(name: &str, body: &str) {
    let strings = fs::read_to_string(views().join("contract/strings.json")).unwrap();
    let script = format!("const S = {strings};\n{PRELUDE}\n{body}\nreturn F;");
    let mut bad = Vec::new();
    for size in [Size::Desktop, Size::Phone] {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let r = run_sample(&sample(name), size, scheme, &script);
            let at = format!("{name} at {:?} in {}", size.px(), scheme.name());
            for e in &r.errors {
                bad.push(format!("{at}: script error: {e}"));
            }
            if r.scrolls_sideways() {
                bad.push(format!("{at}: the page scrolls sideways: {}", r.scroll));
            }
            match r.result.as_array() {
                Some(list) => {
                    for f in list {
                        bad.push(format!("{at}: {}", f.as_str().unwrap_or("?")));
                    }
                }
                None => bad.push(format!("{at}: the script returned no list: {}", r.result)),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn waves_draw_their_units_with_points_state_and_what_they_wait_for() {
    everywhere(
        "plan",
        r####"
const waves = $$('.wave');
eq(waves.length, 3, 'waves');
eq(waves.map(w => [txt(w.querySelector('h3').firstChild), txt($('h3 span', w))]), [['Wave 1', '2 units'], ['Wave 2', '3 units'], ['Wave 3', '2 units']], 'wave heads');
const u = id => $$('.unit').filter(x => txt($('.uh b', x)) === id)[0];
eq($$('.unit').length, 7, 'units');
const u1 = u('U-1');
eq(txt($('.pts', u1)), '5 pt', 'points');
eq(txt($('.st', u1)), 'landed', 'state');
eq(txt($('.ut', u1)), 'Record store and schemas', 'title');
eq($('.after', u1), null, 'U-1 waits for nothing');
ok(u1.classList.contains('st-landed'), 'state class');
eq(txt($('.after', u('U-4'))), 'after U-1, U-2', 'two edges');
eq(txt($('.after', u('U-5'))), 'after U-3', 'one edge');
eq(txt($('.st', u('U-7'))), 'parked', 'parked');
waves.forEach((w, i) => { const b = w.getBoundingClientRect(); ok(b.left >= 0 && b.right <= innerWidth + 0.5, 'wave ' + i + ' stays inside the view'); });
const f = await frame(data => { data.sections[0].blocks[0].waves[2].units = [data.sections[0].blocks[0].waves[2].units[0]]; });
eq(txt($$('.wave h3 span', f.d)[2]), '1 unit', 'one unit is singular');
f.close();
"####,
    );
}

#[test]
fn checkpoint_rows_open_with_details_drawn_by_the_shared_text_part() {
    everywhere(
        "plan",
        r####"
const r = openRow('K-1');
const items = $$('.rowbody .tx ul li', r);
eq(items.map(txt), ['Proves D-1, D-2, D-3', 'Human step: file one report from a real phone'], 'list items');
eq($$('.rowbody ul.list', r).length, 0, 'no list drawn by the shell');
const t = openRow('U-7');
eq(txt($('.rowbody .tx p', t)), "The retention window was changed from 30 to 90 days while this unit was being built. The unit's brief still says 30.", 'text');
eq($$('.rowbody [data-pick]', t).map(txt), ['Rewrite the brief', 'Drop the unit'], 'picks');
const b = $('.rowbody [data-pick]', t);
b.focus();
eq(document.activeElement === b, true, 'a pick takes focus');
"####,
    );
}

#[test]
fn the_tests_sample_keeps_its_table_and_section() {
    everywhere(
        "plan-tests",
        r####"
eq(txt($('.sx-head .sx-name')), 'Tests and the heavy limit', 'section title');
const r = openRow('t-1');
eq($$('.rowbody table th', r).map(txt), ['Test', 'Weight'], 'head');
eq($$('.rowbody table tbody tr', r).map(x => $$('td', x).map(txt)), [['export::totals', 'light'], ['export::large_file', 'heavy']], 'rows');
"####,
    );
}

#[test]
fn keys_open_rows_and_mark_them_read_through_the_shared_toggle() {
    everywhere(
        "plan",
        r####"
/* the keys are checked with every row shown: the unread filter, on when the page opens, would take a read row away */
$('.rd-filter').click(); await raf(); await raf();
const r = rowOf('K-1');
const title = $('.rtitle', r);
title.focus();
await window.bfKey('Enter'); await raf(); await raf();
ok(!$('.rowbody', r).hidden, 'Enter opens the row');
eq(document.activeElement === title, true, 'focus stays on the title after Enter');
await window.bfKey(' '); await raf(); await raf();
ok($('.rowbody', r).hidden, 'Space closes the row');
await window.bfKey('Tab'); await raf(); await raf();
const dot = $('.dot', r);
eq(document.activeElement === dot, true, 'Tab from the title reaches the read dot');
eq(dot.getAttribute('aria-pressed'), 'false', 'unread');
await window.bfKey('Enter'); await raf(); await raf();
eq(dot.getAttribute('aria-pressed'), 'true', 'Enter on the dot marks the row read');
const tg = $('[data-read-toggle]', r);
eq(tg.getAttribute('aria-pressed'), 'true', 'the shared toggle follows');
eq(document.activeElement === dot, true, 'focus stays on the dot');
await window.bfKey(' '); await raf(); await raf();
eq(dot.getAttribute('aria-pressed'), 'false', 'Space on the dot marks it unread');
eq(tg.getAttribute('aria-pressed'), 'false', 'the shared toggle follows again');
title.click();
ok(!$('.rowbody', r).hidden, 'the row is open');
tg.focus();
eq(document.activeElement === tg, true, 'the toggle takes focus');
await window.bfKey('Enter'); await raf(); await raf();
eq(tg.getAttribute('aria-pressed'), 'true', 'Enter on the shared toggle marks read');
eq(dot.getAttribute('aria-pressed'), 'true', 'the dot follows');
await window.bfKey(' '); await raf(); await raf();
eq(tg.getAttribute('aria-pressed'), 'false', 'Space on the shared toggle marks unread');
eq(document.activeElement === tg, true, 'focus stays on the toggle');
"####,
    );
}

#[test]
fn a_pick_works_by_enter_and_space() {
    everywhere(
        "plan",
        r####"
const r = openRow('U-7');
const pick = $('[data-pick="drop"]', r);
pick.focus();
await window.bfKey('Enter'); await raf(); await raf();
eq(pick.getAttribute('aria-pressed'), 'true', 'Enter presses');
await window.bfKey(' '); await raf(); await raf();
eq(pick.getAttribute('aria-pressed'), 'false', 'Space releases');
"####,
    );
}
