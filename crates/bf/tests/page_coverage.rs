//! U-29, C-12, R-11, D-3: the coverage page part draws the tally, the header and one line per requirement with gaps
//! first, folds the lines past twelve, and draws the rows' details through the shared text part. The tests load only
//! `views/samples/coverage.json` (D-69) at 1280 by 800 and 390 by 844, light and dark.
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
fn lines_run_gaps_first_with_their_unit_checkpoint_checks_and_state() {
    everywhere(
        "coverage",
        r####"
eq($$('.legend').map(txt), ['1gap', '2planned', '3proven'], 'tally');
const lines = $$('.covrow:not(.hd)');
eq(lines.map(l => txt($('.m', l))), ['R-9', 'R-4', 'R-5', 'R-1', 'R-2', 'R-3'], 'order');
eq($$('span', lines[0]).map(txt), ['R-9', 'The app is usable with a screen reader', '\u2013', '\u2013', '0', 'gap'], 'gap line');
eq($$('span', lines[1]).map(txt), ['R-4', 'Reports filed offline are sent later', 'U-5', 'K-2', '4', 'planned'], 'planned line');
ok($('.tag', lines[3]).classList.contains('cs-proven'), 'state class');
const hd = $('.covrow.hd');
if (innerWidth > 767) eq($$('span', hd).map(txt), ['ID', 'Part', 'Unit', 'Checkpoint', 'Checks', 'State'], 'header');
else eq(getComputedStyle(hd).display, 'none', 'the header is hidden on a phone');
lines.forEach((l, i) => { const b = l.getBoundingClientRect(); ok(b.left >= 0 && b.right <= innerWidth + 0.5, 'line ' + i + ' stays inside the view'); });
eq($$('.cov > button').length, 0, 'six lines do not fold');
"####,
    );
}

#[test]
fn lines_past_twelve_fold_behind_a_button_the_keyboard_reaches() {
    everywhere(
        "coverage",
        r####"
const f = await frame(data => {
  const rows = data.sections[0].blocks[0].rows;
  for (let i = 10; i < 20; i++) rows.push({ id: 'R-' + i, title: 'Extra **requirement** ' + i, unit: 'U-1', checkpoint: 'K-1', checks: 1, state: 'proven' });
});
const d = f.d;
const lines = () => Array.from(d.querySelectorAll('.covrow:not(.hd)'));
eq(lines().filter(l => !l.hidden).length, 12, 'twelve lines show');
const btn = d.querySelector('.cov > button');
eq(btn.textContent, 'Show 4 more', 'fold button');
btn.focus();
eq(d.activeElement === btn, true, 'the button takes focus');
btn.click();
eq(lines().filter(l => !l.hidden).length, 16, 'all lines show');
eq(btn.textContent, 'Show fewer', 'open button');
eq(d.querySelector('.covrow:not(.hd) strong').textContent, 'requirement', 'bold in a title');
btn.click();
eq(btn.textContent, 'Show 4 more', 'folded again');
f.close();
"####,
    );
}

#[test]
fn the_gap_row_opens_with_its_details_drawn_by_the_shared_text_part() {
    everywhere(
        "coverage",
        r####"
const r = openRow('R-9');
eq(txt($('.rowbody .tx p', r)), 'Add a unit for labels and focus order, and a check that runs the form with a screen reader.', 'text');
eq(txt($('.rtags .handled:not(.tag)', r)), 'Gap', 'handled');
const t = $('.rtitle', r);
t.focus();
eq(document.activeElement === t, true, 'the title takes focus');
"####,
    );
}

#[test]
fn keys_open_rows_and_mark_them_read_through_the_shared_toggle() {
    everywhere(
        "coverage",
        r####"
/* the keys are checked with every row shown: the unread filter, on when the page opens, would take a read row away */
$('.rd-filter').click(); await raf(); await raf();
const r = rowOf('R-9');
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
