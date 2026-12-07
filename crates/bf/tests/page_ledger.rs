//! U-29, C-12, R-11, D-3: the ledger page part draws each part's details through the shared text part and keeps the
//! rows, their tags and their evidence as before. The tests load only `views/samples/ledger.json` (D-69) and draw it at
//! 1280 by 800 and 390 by 844, light and dark.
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
const until = (cond, ms, what) => new Promise((res, rej) => {
  const t0 = performance.now();
  const step = () => {
    let v = false; try { v = cond(); } catch (e) { rej(e); return; }
    if (v) res(v);
    else if (performance.now() - t0 > ms) rej(new Error('gave up after ' + ms + ' ms waiting for: ' + (what || String(cond))));
    else requestAnimationFrame(step);
  };
  step();
});
const holds = (inv, ms, what) => { const t0 = performance.now(); return until(() => { if (!inv()) throw new Error('did not hold for ' + ms + ' ms: ' + what); return performance.now() - t0 >= ms; }, ms + 10000, what); };
const idle = d => !d.querySelector('#savestat').classList.contains('busy');
const rowOf = id => $$('.row').filter(r => txt($('.rid', r)) === id)[0];
const openRow = id => { const r = rowOf(id); $('.rtitle', r).click(); return r; };
const frame = async (mut, head) => {
  const data = JSON.parse(document.getElementById('bf-data').textContent);
  if (mut) mut(data);
  const c = document.documentElement.cloneNode(true);
  if (head) c.querySelector('head').insertAdjacentHTML('afterbegin', head);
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
fn rows_open_with_their_details_drawn_by_the_shared_text_part() {
    everywhere(
        "ledger",
        r####"
eq($$('.row').map(r => txt($('.rid', r))), ['D-4', 'TH-2', 'S-3', 'D-1', 'D-2', 'D-3'], 'rows');
const r = rowOf('D-4');
ok($('.rowbody', r).hidden, 'a row starts closed');
const title = $('.rtitle', r);
title.focus();
eq(document.activeElement === title, true, 'the title takes focus');
title.click();
ok(!$('.rowbody', r).hidden, 'the row opens');
eq($('.twist', r).getAttribute('aria-expanded'), 'true', 'twist');
const tx = $$('.rowbody .tx', r);
eq(tx.length, 1, 'one text block drawn by the text part');
eq(txt(tx[0]), 'Unit U-5 builds the queue. Check X-7 tests it. Run the check through the engine to store a receipt.', 'detail text');
eq(tx[0].children[0].tagName, 'P', 'a paragraph');
eq(txt($('.rowbody pre.code', r)), 'bf evidence run X-7 --unit U-5 -- cargo test queue', 'code block');
eq(txt($('.tag.need', r)), S['shell.tag_need'], 'needs-you tag');
eq(txt($('.rtags .handled:not(.tag)', r)), 'No evidence', 'handled');
title.click();
ok($('.rowbody', r).hidden, 'the row closes');
"####,
    );
}

#[test]
fn evidence_rows_keep_their_evidence_and_the_read_mark_works() {
    everywhere(
        "ledger",
        r####"
const r = openRow('D-1');
eq(txt($('.evid b.mono', r)), 'X-1', 'check');
eq(txt($('.evid code', r)), 'cargo test records', 'command');
eq(txt($('.evid pre.code', r)), 'test result: ok. 12 passed', 'output');
const dot = $('.dot', r);
eq(dot.getAttribute('aria-pressed'), 'false', 'unread');
dot.click();
eq(dot.getAttribute('aria-pressed'), 'true', 'read');
const f = await frame(data => { data.sections[0].rows[0].body = [{ type: 'text', text: 'Run **it** at `once`.' }, { type: 'list', items: ['one', 'two **b**'] }]; });
$('.rtitle', f.d.querySelector('.row')).click();
const b = f.d.querySelector('.rowbody');
eq(txt($('.tx p', b)), 'Run it at once.', 'text');
eq(txt($('.tx p strong', b)), 'it', 'bold');
eq($$('.tx ul li', b).map(txt), ['one', 'two b'], 'list');
eq($$('ul.list', b).length, 0, 'no list drawn by the shell');
f.close();
"####,
    );
}

#[test]
fn keys_open_rows_and_mark_them_read_through_the_shared_toggle() {
    everywhere(
        "ledger",
        r####"
/* the keys are checked with every row shown: the unread filter, on when the page opens, would take a read row away */
$('.rd-filter').click(); await raf(); await raf();
const r = rowOf('TH-2');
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
fn the_read_toggle_is_the_shared_one_and_marks_are_kept_under_the_purpose_key() {
    everywhere(
        "ledger",
        r####"
const r = openRow('D-1');
const tg = $$('[data-read-toggle]', r);
eq(tg.length, 1, 'one shared toggle');
eq(tg[0].className, 'rd-toggle', 'the shared toggle class');
eq(tg[0].getAttribute('aria-label'), 'Read D-1', 'name');
eq(txt(tg[0]), 'Read', 'text');
eq($$('.rowfoot .btn', r).map(txt), [S['shell.add_note']], 'the old Mark read button is gone');
tg[0].click();
const store = JSON.parse(localStorage.getItem('bf:purpose:ledger'));
eq(store.marks['linked~D-1'].s, 'read', 'stored mark');
eq($('.row.read .rid', document) && txt($('.row.read .rid', document)), 'D-1', 'row painted read');
const all = $('#markall');
all.click();
eq($$('.row.read').length, 6, 'Mark all read marks every row');
eq(Object.keys(JSON.parse(localStorage.getItem('bf:purpose:ledger')).marks).length, 6, 'six stored marks');
"####,
    );
}

#[test]
fn marks_reach_the_saved_data_writer_and_incoming_marks_show_in_the_rows() {
    everywhere(
        "ledger",
        r####"
const fake = '<script>window.claude = { use: function (n) {' +
  ' if (n === "user") return Promise.resolve({ id: function () { return Promise.resolve("u1"); } });' +
  ' if (n === "db") { var subs = {}, sets = []; window.__sets = sets; window.__subs = subs;' +
  '   return Promise.resolve({ collection: function () { return { onSnapshot: function () { } }; },' +
  '     doc: function (path) { return { set: function (v) { sets.push([path, JSON.parse(JSON.stringify(v))]); return Promise.resolve(); }, onSnapshot: function (cb) { subs[path] = cb; } }; } }); }' +
  ' return Promise.resolve(null); } };<\/script>';
const f = await frame(null, fake);
const d = f.d, w = f.w;
await until(() => w.__subs && w.__subs['data/users/u1/reads-ledger'], 10000, 'the page listens to the reads document');
const path = 'data/users/u1/reads-ledger';
ok(!!(w.__subs && w.__subs[path]), 'the page listens to the reads document');
const row = id => Array.from(d.querySelectorAll('.row')).filter(r => r.querySelector('.rid').textContent.trim() === id)[0];
const dot = id => row(id).querySelector('.dot');
row('TH-2').querySelector('.rtitle').click();
row('TH-2').querySelector('[data-read-toggle]').click();
await until(() => w.__sets.length >= 1 && idle(d), 10000, 'the write of the marks is sent and the page is idle');
const sets = w.__sets.filter(x => x[0] === path);
eq(sets.length, 1, 'one write of the marks');
eq(Object.keys(sets[0][1].marks), ['gaps~TH-2'], 'the written mark');
const hash = sets[0][1].marks['gaps~TH-2'];
eq(typeof hash, 'string', 'the written mark holds a hash');
eq(dot('TH-2').getAttribute('aria-pressed'), 'true', 'read here');
w.__subs[path]({ exists: true, data: () => ({ marks: {} }) });
await raf();
eq(dot('TH-2').getAttribute('aria-pressed'), 'false', 'an incoming snapshot without it marks it unread');
w.__subs[path]({ exists: true, data: () => ({ marks: { 'gaps~TH-2': hash, 'gaps~S-3': 'x' } }) });
await raf();
eq(dot('TH-2').getAttribute('aria-pressed'), 'true', 'an incoming mark shows in the row');
eq(dot('S-3').getAttribute('aria-pressed'), 'false', 'a mark with another hash does not count');
await holds(() => w.__sets.filter(x => x[0] === path).length === 1, 1500, 'an incoming snapshot is not written back');
eq(w.__sets.filter(x => x[0] === path).length, 1, 'an incoming snapshot is not written back');
f.close();
const all = $('#markall');
all.click();
eq($('#toast').textContent.startsWith(S['shell.all_marked']), true, 'Mark all read says all rows are marked');
all.click();
eq($('#toast').textContent.startsWith(S['shell.all_marked']), true, 'and says so again when every row is read');
"####,
    );
}

#[test]
fn a_page_on_a_fresh_device_writes_nothing_and_takes_the_marks_of_the_service() {
    everywhere(
        "ledger",
        r####"
const path = 'data/users/u1/reads-ledger';
/* the page of this frame has a storage of its own that starts empty, and a saved-data service that may hold marks */
const fake = init => '<script>' +
  'Object.defineProperty(window, "localStorage", { value: (function () { var m = {}; return { getItem: function (k) { return k in m ? m[k] : null; }, setItem: function (k, v) { m[k] = String(v); }, removeItem: function (k) { delete m[k]; } }; })() });' +
  'var INIT = ' + JSON.stringify(init) + ';' +
  'window.claude = { use: function (n) {' +
  ' if (n === "user") return Promise.resolve({ id: function () { return Promise.resolve("u1"); } });' +
  ' if (n === "db") { var subs = {}, sets = []; window.__sets = sets; window.__subs = subs;' +
  '   return Promise.resolve({ collection: function () { return { onSnapshot: function () { } }; },' +
  '     doc: function (path) { return { set: function (v) { sets.push([path, JSON.parse(JSON.stringify(v))]); return Promise.resolve(); },' +
  '       onSnapshot: function (cb) { subs[path] = cb; if (INIT && path === "' + path + '") cb({ exists: true, data: function () { return { marks: INIT }; } }); } }; } }); }' +
  ' return Promise.resolve(null); } };<\/script>';
const a = await frame(null, fake(null));
await until(() => a.w.__subs && a.w.__subs[path], 10000, 'the page listens to the reads document');
const rowIn = (d, id) => Array.from(d.querySelectorAll('.row')).filter(r => r.querySelector('.rid').textContent.trim() === id)[0];
rowIn(a.d, 'TH-2').querySelector('.rtitle').click();
rowIn(a.d, 'TH-2').querySelector('[data-read-toggle]').click();
await until(() => a.w.__sets.length >= 1 && idle(a.d), 10000, 'the write of the marks is sent and the page is idle');
const mine = a.w.__sets.filter(x => x[0] === path);
eq(mine.length, 1, 'a change by the user is written once');
const hash = mine[0][1].marks['gaps~TH-2'];
eq(typeof hash, 'string', 'with its hash');
a.close();
const b = await frame(null, fake({ 'gaps~TH-2': hash }));
await until(() => b.w.__subs && b.w.__subs[path], 10000, 'the page listens to the reads document');
await until(() => rowIn(b.d, 'TH-2').querySelector('.dot').getAttribute('aria-pressed') === 'true', 10000, 'the mark of the service shows as read');
await holds(() => b.w.__sets.length === 0, 1500, 'the page writes nothing after it loaded');
eq(b.w.__sets.length, 0, 'nothing is written at load');
eq(rowIn(b.d, 'TH-2').querySelector('.dot').getAttribute('aria-pressed'), 'true', 'the mark of the service shows as read');
ok(rowIn(b.d, 'TH-2').classList.contains('read'), 'the row is drawn read');
eq(rowIn(b.d, 'D-4').querySelector('.dot').getAttribute('aria-pressed'), 'false', 'another row stays unread');
b.close();
"####,
    );
}
