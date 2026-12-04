//! U-29, C-12, R-11, D-3: the checkpoint page part draws the criteria and each row's details through the shared text
//! part and keeps the evidence, the picks and the notes as before. The tests load only `views/samples/checkpoint.json`
//! and `views/samples/checkpoint-fix.json` (D-69) at 1280 by 800 and 390 by 844, light and dark.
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
fn rows_open_with_lists_and_text_drawn_by_the_shared_text_part() {
    everywhere(
        "checkpoint",
        r####"
eq($$('.row').map(r => txt($('.rid', r))), ['X-9', 'X-1', 'X-2', 'X-3', 'X-4', 'X-6'], 'rows');
ok($('#sec-criteria'), 'the criteria section is drawn');
const r = openRow('X-9');
eq($$('.rowbody .tx ul li', r).map(txt), ['Open the app on a phone.', 'File a report for any place with the condition "wet".', 'Open the place page and check that the report is there.'], 'steps');
eq($$('.rowbody ul.list', r).length, 0, 'no list drawn by the shell');
eq(txt($('.rowbody .tx p', r)), 'Tell Claude in chat whether it worked.', 'text');
eq($$('.rowbody [data-pick]', r).map(txt), ['It worked', 'It failed'], 'picks');
const pick = $('.rowbody [data-pick="worked"]', r);
pick.focus();
eq(document.activeElement === pick, true, 'a pick takes focus');
pick.click();
eq(pick.getAttribute('aria-pressed'), 'true', 'a pick is pressed');
"####,
    );
}

#[test]
fn evidence_rows_keep_their_outcome_and_the_unread_mark_toggles() {
    everywhere(
        "checkpoint",
        r####"
const x4 = openRow('X-4');
ok($('.evid', x4).classList.contains('ev-failed'), 'failed outcome');
eq(txt($('.evid b.mono', x4)), 'X-4', 'check');
const x6 = openRow('X-6');
ok($('.evid', x6).classList.contains('ev-unreachable'), 'unreachable outcome');
const dot = $('.dot', x4);
eq(dot.getAttribute('aria-pressed'), 'false', 'unread');
dot.click();
eq(dot.getAttribute('aria-pressed'), 'true', 'read');
dot.click();
eq(dot.getAttribute('aria-pressed'), 'false', 'unread again');
"####,
    );
}

#[test]
fn the_fix_sample_keeps_its_note_and_table_and_draws_its_text_through_the_text_part() {
    everywhere(
        "checkpoint-fix",
        r####"
eq($$('.sx-head .sx-name').map(txt).slice(0, 2), ['Fix design', 'Recovery review'], 'sections');
const r = openRow('fx-1');
eq(txt($('.rowbody .noteb b', r)), 'Why the findings are held', 'note label');
eq($$('.rowbody table th', r).map(txt), ['Item', 'Change'], 'table head');
const c = openRow('rc-1');
eq(txt($('.rowbody .tx p', c)), 'The reviewer asked for a clearer name.', 'text');
"####,
    );
}

#[test]
fn keys_open_rows_and_mark_them_read_through_the_shared_toggle() {
    everywhere(
        "checkpoint",
        r####"
/* the keys are checked with every row shown: the unread filter, on when the page opens, would take a read row away */
$('.rd-filter').click(); await raf(); await raf();
const r = rowOf('X-1');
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
fn keys_press_a_pick_and_notes_and_table_cells_use_the_shared_text_part() {
    everywhere(
        "checkpoint",
        r####"
const r = openRow('X-9');
const pick = $('[data-pick="worked"]', r);
pick.focus();
await window.bfKey('Enter'); await raf(); await raf();
eq(pick.getAttribute('aria-pressed'), 'true', 'Enter presses a pick');
await window.bfKey(' '); await raf(); await raf();
eq(pick.getAttribute('aria-pressed'), 'false', 'Space releases a pick');
eq(document.activeElement === pick, true, 'focus stays on the pick');
"####,
    );
}

#[test]
fn notes_and_table_cells_are_drawn_by_the_shared_text_part() {
    everywhere(
        "checkpoint-fix",
        r####"
const f = await frame(data => {
  data.sections[0].rows[0].body = [
    { type: 'note', label: 'Held', text: 'Two **open** findings' },
    { type: 'was', text: 'was `old`' },
    { type: 'table', head: ['Item **x**', 'Change'], rows: [['a `b`', 'c **d**']] }
  ];
});
$('.rtitle', f.d.querySelector('.row')).click();
const b = f.d.querySelector('.rowbody');
eq(b.querySelector('.noteb strong').textContent, 'open', 'bold in a note');
eq(b.querySelector('p.was code').textContent, 'old', 'code in a was line');
eq(b.querySelector('th strong').textContent, 'x', 'bold in a table head');
eq(b.querySelector('td code').textContent, 'b', 'code in a table cell');
eq(b.querySelector('td strong').textContent, 'd', 'bold in a table cell');
eq(b.querySelectorAll('b.ic, code.ic').length, 0, 'nothing drawn by the shell inline');
f.close();
"####,
    );
}
