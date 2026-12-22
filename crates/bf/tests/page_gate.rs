//! C-6, R-5 to R-10, R-13, R-14, R-30, R-31, R-36, D-4, D-19, D-26, D-30, D-38, D-40, D-44, D-47, D-48, D-64, D-65, T-3,
//! TH-1, TH-3, TH-14: the gate page part draws a stage's records by section, problems first, and on the plan gate the
//! open findings before the units. It is the one page that uses every shared part, so these tests prove the shared
//! text, cards, read and sections parts of U-21 and U-22 on it, each at 1280 by 800 and 390 by 844, light and dark.
//! The render tests load only `views/samples/gate-*.json` (D-69).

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
const $ = (s, r) => (r || document).querySelector(s);
const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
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
const rec = (id, d) => (d || document).getElementById(id);
const tog = (id, d) => $('[data-read-toggle]', rec(id, d));
const filterBtn = d => $('.rd-filter', d || document);
const barH = d => (d || document).getElementById('bar').getBoundingClientRect().height;
const open = (id, d) => { const b = $('.gr-open', rec(id, d)); if (b.getAttribute('aria-expanded') !== 'true') b.click(); };
const top = e => e.getBoundingClientRect().top;
const shown = d => $$('.gr-rec', d).filter(e => !e.hidden && e.getClientRects().length > 0);
const markOf = (id, d) => $('.rd-mark', rec(id, d)).textContent.trim();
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
const mk = (id, n, strip) => data => {
  data.id = id; data.page.round.n = n;
  if (strip) data.sections.forEach(s => (s.rows || []).forEach(r => { r.changes = []; }));
};
const scrollTo = async (e, y) => { window.scrollBy(0, top(e) - y); await raf(); };
const cnt = (k, n) => S[k + (n === 1 ? '_one' : '_other')].replace('{n}', n);
/* A key press on a button as a browser makes it: Enter and Space press the button unless the page stopped the key. */
const press = (e, k) => {
  e.focus();
  const go = e.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  e.dispatchEvent(new KeyboardEvent('keyup', { key: k, bubbles: true, cancelable: true }));
  if (go) e.click();
};
const firstInView = () => $$('.sx-head, .gr-rec').filter(e => e.getClientRects().length && top(e) >= barH() - 0.5).sort((a, b) => top(a) - top(b))[0];
"####;

/// Run `body` over `sample` at both sizes in both schemes; every failure it finds, and every script error of the
/// page, fails the test with its place.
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
            match r.result.as_array() {
                Some(list) => {
                    for f in list {
                        bad.push(format!("{at}: {f}"));
                    }
                }
                None => bad.push(format!("{at}: the script returned {}", r.result)),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn markdown_renders_headings_lists_tables_code_and_links() {
    everywhere(
        "gate-requirements",
        r####"
open('idea');
const d = $('#idea .gr-detail');
ok($('h3', d) && $('h4', d), 'headings of two levels');
ok($$('ul li', d).length >= 2, 'a bulleted list');
ok($$('ol li', d).length >= 2, 'a numbered list');
ok($('strong', d), 'bold');
ok($('code', d), 'inline code');
ok($('pre code', d) && $('pre code', d).textContent.includes('GET /places'), 'a code block');
ok($('table th', d) && $$('td', d).length === 4, 'a table');
const links = $$('a', d);
ok(links.some(a => a.getAttribute('href') === 'https://example.invalid/guide'), 'an https link is a link');
ok(!links.some(a => /^javascript:/i.test(a.getAttribute('href'))), 'a javascript link is not a link');
ok(!links.some(a => a.getAttribute('href') === '/x/y'), 'a relative address is plain text');
ok(d.textContent.includes('bad') && d.textContent.includes('rel'), 'the text of a refused link stays');
const p = $$('p', d).map(x => x.textContent).join(' ');
ok(!/\*\*|\| Case|```/.test(p), 'no markdown marker is left as text');
"####,
    );
}

#[test]
fn hostile_html_script_and_link_never_run_or_become_elements() {
    everywhere(
        "gate-requirements",
        r####"
open('H-1'); open('D-9');
for (const id of ['H-1', 'D-9']) {
  const r = rec(id);
  ok($$('.tx', r).every(t => !$('script, img, iframe, b, i, style', t)), id + ': an element was made from the text');
  ok(!$$('a', r).some(a => /javascript:/i.test(a.getAttribute('href') || '')), id + ': a hostile link');
  const t = $('.gr-detail', r).textContent;
  ok(t.includes('<script>') && t.includes('<img src=x onerror='), id + ': the markup is drawn as visible text');
  ok(t.includes('<!--'), id + ': the comment opener is text');
}
ok(!$('#app script'), 'no script in the page body');
ok(window.__pwned === undefined, 'nothing ran');
const f = await frame();
ok(f.w.__pwned === undefined, 'nothing ran in a second draw');
f.close();
"####,
    );
}

#[test]
fn pins_and_changed_words_mark_text_only_and_never_inject_markup() {
    everywhere(
        "gate-requirements",
        r####"
open('R-10');
const pin = $('#R-10 .tx-pin');
ok(pin && pin.textContent === 'responds within two seconds', 'the pinned phrase is marked');
ok(pin && pin.tagName === 'A' && pin.getAttribute('href') === '#F-901', 'the mark links back to the finding');
ok($('#R-10 .rc-badge'), 'the pinned record shows the problem badge');
const hostile = '<img src=x onerror=window.__pwned=1>';
const f = await frame(data => {
  const r = data.sections.find(s => s.id === 'requirements').rows.find(x => x.id === 'R-10');
  r.fields.acceptance[0] = 'See ' + hostile + ' now.';
  r.problems[1].phrase = hostile;
  const w = r.fields.acceptance[0].split(/\s+/);
  r.changes = [{ field: 'acceptance', kind: 'added', revision: 1, index: 1, word: w[1] }];
});
open('R-10', f.d);
const e = $('#R-10', f.d);
ok(!$('img', e), 'the pinned text made no element');
const p2 = $$('.tx-pin', e).map(x => x.textContent).join('');
ok(p2 === hostile, 'the hostile phrase is marked as text');
ok(f.w.__pwned === undefined, 'nothing ran');
ok($$('mark.tx-w', e).every(m => !$('img, script', m)), 'a changed word holds text and its number only');
f.close();
"####,
    );
    everywhere(
        "gate-revision",
        r####"
open('R-1');
ok($$('#R-1 mark.tx-w').length === 2, 'two changed words are marked');
ok($$('#R-1 .tx-w img, #R-1 .tx-w script').length === 0, 'no markup in a mark');
"####,
    );
}

#[test]
fn changed_words_show_in_the_revision_colour_and_number() {
    everywhere(
        "gate-revision",
        r####"
open('R-1'); open('R-4');
const ms = $$('#R-1 mark.tx-w');
ok(ms.length === 2, 'exactly the two changed words are marked');
ok(ms[0].textContent.startsWith('newest') && ms[0].classList.contains('tx-r2') && $('sup', ms[0]).textContent === '2', 'revision 2: word, colour and number');
ok(ms[1].textContent.startsWith('two') && ms[1].classList.contains('tx-r3') && $('sup', ms[1]).textContent === '3', 'revision 3: word, colour and number');
ok(ms[1].textContent === 'two seconds3' && $$('sup', ms[1]).length === 1, 'two changed words side by side in one revision are one mark with one number');
ok(getComputedStyle(ms[0]).backgroundColor !== getComputedStyle(ms[1]).backgroundColor, 'the two revisions differ in colour');
ok(getComputedStyle(ms[0]).backgroundColor !== 'rgba(0, 0, 0, 0)', 'a changed word has a colour');
ok($('#R-1 .tx:not(.tx-line)').textContent.replace(/\d/g, '').includes('It shows the newest report first.'), 'the other words stay as written');
const only = $('#R-4 .tx-only');
ok(only && only.getAttribute('data-rev') === '3' && only.textContent === S['text.changed_only'].replace('{n}', '3'), 'a field that is not text shows as changed with its number');
const f = await frame(data => {
  const r = data.sections[0].rows[0];
  r.changes.push({ field: 'acceptance', kind: 'removed', revision: 3, index: 2, word: 'old' });
});
open('R-1', f.d);
ok($$('#R-1 del.tx-rm', f.d).length === 1 && $('#R-1 del.tx-rm', f.d).textContent.startsWith('old'), 'a removed word shows struck through');
f.close();
"####,
    );
}

#[test]
fn title_row_shows_title_state_and_badge_from_page_data_only() {
    everywhere(
        "gate-requirements",
        r####"
const t = rec('R-3');
const head = $('.gr-title', t);
ok($('.rd-mark', head), 'the state mark');
ok($('h3 button', head) && $('h3 button', head).textContent.startsWith('R-3'), 'the id opens the detail');
ok($('.rc-name', head).textContent === 'Requirement 3 states one testable thing', 'the title as written');
ok($('.rc-badge', head), 'the badge of an engine problem shows although the title does not say it');
ok(tog('R-3').getAttribute('aria-label') === S['read.name'].replace('{id}', 'R-3'), 'the read toggle');
ok(!$('.gr-title .rc-badge', rec('R-20')), 'a record with no problem has no badge');
ok($('.rc-badge a', t).getAttribute('href') === '#R-3', 'the badge links to the place that shows the problem');
const f = await frame(data => {
  const rows = data.sections.find(s => s.id === 'requirements').rows;
  rows.find(r => r.id === 'R-3').title = 'Nothing is wrong here';
  rows.find(r => r.id === 'R-20').title = 'PROBLEM: blocked and unsafe';
});
ok($('.rc-badge', rec('R-3', f.d)), 'a title cannot hide the badge');
ok(!$('.gr-title .rc-badge', rec('R-20', f.d)), 'a title cannot fake the badge');
ok($('.rc-name', rec('R-20', f.d)).textContent === 'PROBLEM: blocked and unsafe', 'the title is shown as written');
f.close();
"####,
    );
}

#[test]
fn decision_card_lists_chosen_and_rejected_with_maker_and_stage() {
    everywhere(
        "gate-requirements",
        r####"
open('D-1'); open('D-2');
const heads = id => $$('.rc-field h4', rec(id)).map(h => h.textContent);
ok(heads('D-1').join() === [S['records.chosen'], S['records.rejected']].join(), 'chosen and rejected each under their own heading');
ok($$('.rc-field li', rec('D-1')).length === 2, 'each list item is its own item');
const meta = $('.rc-meta', rec('D-1')).textContent;
ok(meta.includes(S['records.maker'].replace('{maker}', 'agent')) && meta.includes(S['records.stage'].replace('{stage}', 'requirements')), 'maker and stage beside the title');
ok(heads('D-2').join() === S['records.chosen'], 'no rejected list and no empty heading when none was rejected');
"####,
    );
}

#[test]
fn requirement_card_numbers_acceptance_and_links_decisions() {
    everywhere(
        "gate-requirements",
        r####"
open('R-5'); open('R-4');
const r = rec('R-5');
ok($$('ol li', r).length === 2, 'acceptance is a numbered list with one item per statement');
const a = $('.rc-links a', r);
ok(a && a.getAttribute('href') === '#D-1' && a.textContent.startsWith('D-1'), 'a link to a decision on the page shows its id and title');
const miss = $('.rc-links .rc-miss', r);
ok(miss && miss.textContent.includes('D-99') && $('.rc-badge', miss), 'a link to a missing record shows with the problem badge');
ok($$('.rc-links a', rec('R-4')).length === 1 && !$('.rc-miss', rec('R-4')), 'a record with only good links shows no missing link');
"####,
    );
}

#[test]
fn read_toggle_is_an_aria_toggle_that_marks_unread_again() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const recs = $$('.gr-rec');
ok(recs.length > 55, 'the records are drawn');
ok(recs.every(r => { const b = $('[data-read-toggle]', r); return b && b.getAttribute('aria-pressed') === 'false' && b.getAttribute('aria-label').startsWith(S['read.name'].replace('{id}', '').trim()) && b.textContent === S['read.read']; }), 'every record has the toggle named Read plus its id, not pressed, with the visible word Read');
ok(filterBtn().getAttribute('aria-pressed') === 'true', 'the filter is on');
filterBtn().click(); await raf();
const b = tog('R-20');
b.click(); await raf();
ok(b.getAttribute('aria-pressed') === 'true' && b.getAttribute('aria-label') === 'Read R-20' && b.textContent === S['read.read'], 'pressed, same name, same word');
ok(markOf('R-20') === S['read.state_read'], 'the mark says read');
ok(JSON.stringify(JSON.parse(localStorage.getItem('bf:purpose:requirements')).marks).includes('requirements~R-20'), 'the mark is stored under the purpose key');
b.click(); await raf();
ok(b.getAttribute('aria-pressed') === 'false' && b.getAttribute('aria-label') === 'Read R-20', 'pressed again, unread, same name');
ok(markOf('R-20') === S['read.state_unread'], 'the mark says unread');
ok(!JSON.stringify(JSON.parse(localStorage.getItem('bf:purpose:requirements')).marks).includes('R-20'), 'the mark is gone from the store');
ok(!b.closest('[hidden]'), 'the record stays in its place with the filter off');
"####,
    );
}

#[test]
fn a_note_and_a_read_mark_on_a_gate_reach_the_saved_data_service() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const fake = '<script>window.claude = { use: function (n) {' +
  ' if (n === "user") return Promise.resolve({ id: function () { return Promise.resolve("u1"); } });' +
  ' if (n === "db") { var sets = []; window.__sets = sets;' +
  '   return Promise.resolve({ collection: function () { return { onSnapshot: function () { } }; },' +
  '     doc: function (path) { return { set: function (v) { sets.push([path, JSON.parse(JSON.stringify(v))]); return Promise.resolve(); }, onSnapshot: function () { } }; } }); }' +
  ' return Promise.resolve(null); } };<\/script>';
const data = document.getElementById('bf-data').textContent;
const c = document.documentElement.cloneNode(true);
c.querySelector('#app').textContent = '';
c.querySelector('head').insertAdjacentHTML('afterbegin', fake);
const f = document.createElement('iframe');
f.style.cssText = 'position:fixed;left:0;top:0;width:' + innerWidth + 'px;height:' + innerHeight + 'px;border:0;z-index:999;background:#fff';
f.srcdoc = '<!doctype html>' + c.outerHTML;
document.body.appendChild(f);
await new Promise(r => f.addEventListener('load', r));
await raf(); await raf();
const d = f.contentDocument, w = f.contentWindow;
await until(() => w.__sets, 20000, 'the page opens the saved-data service');
open('R-20', d);
const ta = $('.gr-ta', rec('R-20', d));
ta.value = 'Ask about the export size'; ta.dispatchEvent(new w.Event('input', { bubbles: true }));
await until(() => w.__sets.some(x => x[0] === 'data/users/u1/notes-requirements-r1'), 20000, 'the note is written');
const nd = w.__sets.filter(x => x[0] === 'data/users/u1/notes-requirements-r1').pop()[1];
ok(Object.values(nd.notes).includes('Ask about the export size'), 'the notes document holds the note: ' + JSON.stringify(nd));
ok(!w.__sets.some(x => x[0] === 'data/users/u1/reads-requirements-r1'), 'a note alone writes no marks');
tog('R-20', d).click();
const reads = () => w.__sets.filter(x => x[0] === 'data/users/u1/reads-requirements-r1').map(x => x[1]);
try { await until(() => reads().some(m => Object.keys(m.marks).some(k => k.endsWith('~R-20'))), 20000, 'the mark is written'); }
catch (e) { ok(false, 'the marks document holds the mark: ' + JSON.stringify(reads())); }
f.parentNode.removeChild(f);
"####,
    );
}

#[test]
fn three_read_rules_after_a_revision() {
    everywhere(
        "gate-revision",
        r####"
localStorage.clear();
const a = await frame(mk('requirements-r2', 2, true));
filterBtn(a.d).click(); await raf();
tog('R-1', a.d).click(); tog('R-2', a.d).click(); await raf();
a.close();
const b = await frame(mk('requirements-r3', 3, false));
ok(markOf('R-1', b.d) === S['read.state_changed'], 'a changed read record shows changed');
ok(markOf('R-2', b.d) === S['read.state_read'], 'an unchanged read record stays read');
ok(markOf('R-3', b.d) === S['read.state_unread'], 'an unread record stays unread');
ok(!rec('R-1', b.d).hidden && rec('R-2', b.d).hidden && !rec('R-3', b.d).hidden, 'the unread filter keeps the changed and the unread record and leaves out the read one');
ok(tog('R-1', b.d).getAttribute('aria-pressed') === 'false', 'a changed record is not pressed');
b.close();
const c = await frame(mk('requirements-r4', 4, true));
ok(markOf('R-1', c.d) === S['read.state_unread'], 'a record changed before and not marked read since is unread after a later revision');
ok(markOf('R-2', c.d) === S['read.state_read'], 'the read record is still read');
ok(markOf('R-3', c.d) === S['read.state_unread'], 'the unread record is still unread');
filterBtn(c.d).click(); await raf();
tog('R-2', c.d).click(); await raf();
c.close();
const d = await frame(mk('requirements-r5', 5, true));
ok(markOf('R-2', d.d) === S['read.state_unread'], 'a record marked unread stays unread after a revision that leaves it alone');
filterBtn(d.d).click(); await raf();
tog('R-1', d.d).click(); await raf();
d.close();
const e = await frame(mk('requirements-r6', 6, true));
e.close();
const g = await frame(data => { mk('requirements-r7', 7, false)(data); data.sections[0].rows[0].changes.forEach(c => { c.revision = 7; }); });
ok(markOf('R-1', g.d) === S['read.state_changed'], 'a read record that a revision changes shows changed');
filterBtn(g.d).click(); await raf();
tog('R-1', g.d).click(); await raf();
ok(markOf('R-1', g.d) === S['read.state_read'], 'a changed record marked read shows read');
tog('R-1', g.d).click(); await raf();
ok(markOf('R-1', g.d) === S['read.state_unread'], 'marked unread it shows unread, not changed');
open('R-1', g.d);
ok($('mark.tx-w', rec('R-1', g.d)) !== null, 'its revision highlight stays');
g.close();
"####,
    );
}

#[test]
fn marks_and_notes_carry_to_the_next_round_and_old_keys_copy_once() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const note = (d, id, text) => { const ta = $('.gr-ta', rec(id, d)); ta.value = text; ta.dispatchEvent(new Event('input', { bubbles: true })); };
const a = await frame(mk('requirements-r1', 1, true));
filterBtn(a.d).click(); await raf();
tog('R-20', a.d).click(); note(a.d, 'R-20', 'my note'); await raf();
a.close();
const b = await frame(mk('requirements-r2', 2, true));
ok(markOf('R-20', b.d) === S['read.state_read'], 'the mark carries to the next round');
ok($('.gr-ta', rec('R-20', b.d)).value === 'my note' && $('.gr-carried', rec('R-20', b.d)), 'the note carries to the next round');
b.close();
ok(!localStorage.getItem('bf:ui:marks'), 'nothing is written under a per-round key');
const other = await frame(data => { mk('ui-r1', 1, true)(data); });
ok(markOf('R-20', other.d) === S['read.state_unread'], 'the marks of one gate never show on another gate');
other.close();
localStorage.clear();
const h0 = await frame(mk('requirements-r1', 1, true));
filterBtn(h0.d).click(); await raf();
tog('H-1', h0.d).click(); await raf();
const hash = JSON.parse(localStorage.getItem('bf:purpose:requirements')).marks['idea~H-1'].h;
h0.close();
localStorage.clear();
localStorage.setItem('bf:requirements-r1:marks', JSON.stringify({ 'idea~H-1': hash }));
localStorage.setItem('bf:requirements-r1:notes', JSON.stringify({ 'requirements~R-20': 'old note' }));
const c = await frame(mk('requirements-r3', 3, true));
const pk = JSON.parse(localStorage.getItem('bf:purpose:requirements'));
ok(pk && pk.marks['idea~H-1'] && pk.notes['requirements~R-20'] === 'old note', 'round 1 marks and notes are copied under the purpose key for round 3');
ok(localStorage.getItem('bf:requirements-r1:marks') && localStorage.getItem('bf:requirements-r1:notes'), 'the old keys stay');
ok($('.gr-ta', rec('R-20', c.d)).value === 'old note', 'the copied note shows');
ok(markOf('H-1', c.d) === S['read.state_read'], 'the copied mark shows');
c.close();
localStorage.setItem('bf:requirements-r1:notes', JSON.stringify({ 'requirements~R-21': 'later' }));
localStorage.setItem('bf:purpose:requirements', JSON.stringify({ marks: {}, notes: {}, folds: {} }));
const d = await frame(mk('requirements-r3', 3, true));
ok(JSON.stringify(JSON.parse(localStorage.getItem('bf:purpose:requirements')).notes) === '{}', 'a purpose key that exists is never copied into again, even when empty');
d.close();
"####,
    );
}

#[test]
fn unread_filter_is_on_at_open_and_removes_a_read_record_at_once() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
ok(filterBtn().getAttribute('aria-pressed') === 'true', 'the filter is pressed when the page opens');
const sec = $('#gr-sec-requirements');
const hidden = () => { const b = $('.sx-hidden', sec); return b ? b.textContent : ''; };
ok(hidden() === '', 'nothing is hidden at first');
tog('R-20').click();
await new Promise(r => requestAnimationFrame(r));
ok(rec('R-20').hidden, 'the record is gone in the next frame');
ok(hidden().includes('1'), 'the section counts the hidden record');
const toast = document.getElementById('toast');
ok(!toast.hidden && toast.textContent.includes('R-20') && $('button', toast).textContent === S['read.mark_unread'], 'the status line names it and offers Mark unread');
$('button', toast).click(); await raf();
ok(!rec('R-20').hidden && tog('R-20').getAttribute('aria-pressed') === 'false' && markOf('R-20') === S['read.state_unread'], 'Mark unread brings it back unread');
tog('R-21').click(); await raf();
tog('R-22').dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 })); await raf();
ok(!rec('R-22').hidden && markOf('R-22') === S['read.state_unread'], 'the second click of a double click is ignored');
$('.sx-hidden', sec).click(); await raf();
ok(!rec('R-21').hidden && tog('R-21').getAttribute('aria-pressed') === 'true', 'the hidden count shows the read record with its toggle pressed');
tog('R-21').click(); await raf();
filterBtn().click(); await raf(); filterBtn().click(); await raf();
ok(!rec('R-21').hidden && !$('.sx-hidden', sec), 'a record marked unread stays in the list when the filter applies again');
filterBtn().click(); await raf();
const f = await frame();
ok(filterBtn(f.d).getAttribute('aria-pressed') === 'true', 'the filter is on again after the page opens again');
f.close();
"####,
    );
}

#[test]
fn status_line_stays_6_seconds_and_waits_while_focus_or_pointer_is_in_it() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const real = { st: window.setTimeout, ct: window.clearTimeout, dn: Date.now };
try {
let now = 0, next = 1; const q = new Map(); const base = Date.now();
window.setTimeout = (f, ms) => { const i = next++; q.set(i, { at: now + (ms || 0), f }); return i; };
window.clearTimeout = i => { q.delete(i); };
Date.now = () => base + now;
const advance = ms => {
  const end = now + ms;
  for (;;) {
    let pick = null; q.forEach((v, k) => { if (v.at <= end && (pick === null || v.at < q.get(pick).at)) pick = k; });
    if (pick === null) break;
    const t = q.get(pick); q.delete(pick); now = t.at; t.f();
  }
  now = end;
};
const toast = document.getElementById('toast');
tog('R-20').click(); await raf();
ok(!toast.hidden, 'the status line shows');
advance(5900); ok(!toast.hidden, 'it is still there before 6 seconds');
advance(1100); ok(toast.hidden, 'it is gone after 7 seconds');
ok(rec('R-20').hidden && $('.sx-hidden', $('#gr-sec-requirements')), 'the record stays reachable through the hidden count');
tog('R-21').click(); await raf();
const b = $('button', toast); b.focus(); toast.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
advance(10000); ok(!toast.hidden, 'it is still there after 10 seconds while focus is in it');
b.blur(); toast.dispatchEvent(new FocusEvent('focusout', { bubbles: true })); advance(0);
advance(5900); ok(!toast.hidden, 'it waits the rest of its time once focus leaves');
advance(1100); ok(toast.hidden, 'it goes after its 6 seconds');
tog('R-22').click(); await raf();
toast.dispatchEvent(new MouseEvent('mouseenter')); advance(9000); ok(!toast.hidden, 'it waits while the pointer is in it');
toast.dispatchEvent(new MouseEvent('mouseleave')); advance(0); advance(7000); ok(toast.hidden, 'it goes after the pointer leaves');
} finally { window.setTimeout = real.st; window.clearTimeout = real.ct; Date.now = real.dn; }
"####,
    );
}

/// R-36: a section folded on one round stays folded while no record of it changes, and opens again when one does.
fn folds_open_again_when_a_revision_changes_them() {
    everywhere(
        "gate-revision",
        r####"
localStorage.clear();
const x = await frame(mk('requirements-r2', 2, true));
$('.sx-fold', $('#gr-sec-requirements', x.d)).click(); await raf();
x.close();
const y = await frame(mk('requirements-r3', 3, true));
ok($('.sx-fold', $('#gr-sec-requirements', y.d)).getAttribute('aria-expanded') === 'false', 'a section no record of which changed stays folded');
y.close();
const z = await frame(data => { mk('requirements-r3', 3, false)(data); });
ok($('.sx-fold', $('#gr-sec-requirements', z.d)).getAttribute('aria-expanded') === 'true', 'a section that a revision changed opens again');
z.close();
"####,
    );
}

#[test]
fn section_folds_keep_their_head_height_and_mark_all_read_undoes() {
    folds_open_again_when_a_revision_changes_them();
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const data = JSON.parse(document.getElementById('bf-data').textContent);
const secs = $$('.gr-sec');
ok(secs.length === 3, 'one section per record kind');
for (const s of secs) {
  const sd = data.sections.find(x => 'gr-sec-' + x.id === s.id);
  const n = sd.rows.length, pc = sd.rows.filter(r => (r.problems || []).length).length;
  const fold = $('.sx-fold', s), body = document.getElementById(fold.getAttribute('aria-controls'));
  ok(fold.getAttribute('aria-expanded') === 'true' && body && !body.hidden, 'a section starts expanded with its body named');
  const h = $('.sx-head', s).getBoundingClientRect().height;
  press(fold, 'Enter'); await raf();
  ok(fold.getAttribute('aria-expanded') === 'false' && body.hidden && document.activeElement === fold, s.id + ': folded by Enter, body hidden, focus kept');
  ok(Math.abs($('.sx-head', s).getBoundingClientRect().height - h) < 1, s.id + ': the head keeps its height');
  const head = $('.sx-head', s).textContent;
  ok(head.includes(sd.title), s.id + ': the folded head shows the name');
  ok(head.includes(cnt('sections.records', n)), s.id + ': and the record count');
  ok(head.includes(cnt('sections.unread', n)), s.id + ': and the unread count');
  ok(pc === 0 || head.includes(cnt('sections.problems', pc)), s.id + ': and the problem count');
  ok($$('button, a, textarea', body).every(c => c.closest('[inert]')), 'no control of a folded body is reachable');
  press(fold, ' '); await raf();
  ok(fold.getAttribute('aria-expanded') === 'true' && !body.hidden, s.id + ': Space opens it again');
}
const sec = $('#gr-sec-requirements');
const mark = $('.sx-mark', sec), head = $('.sx-head', sec);
ok(mark.textContent === S['sections.mark_all'] && mark.getAttribute('aria-label') === S['sections.mark_all_named'].replace('{name}', 'Requirements'), 'Mark all read is named with its section');
ok(filterBtn().getAttribute('aria-pressed') === 'true', 'the unread filter is on');
await scrollTo(head, barH() + 300);
const hy = top(head);
mark.focus(); mark.click(); await raf();
ok($$('.gr-rec', sec).every(r => r.hidden), 'filter on: the records leave together in the next frame');
ok($('.sx-hidden', sec) && $('.sx-hidden', sec).textContent.includes(cnt('sections.hidden', 50)), 'filter on: the hidden count rose by their number');
ok(Math.abs(top(head) - hy) <= 1, 'filter on: the head stays in its place: ' + (top(head) - hy));
ok(document.activeElement === mark && mark.getAttribute('aria-disabled') === 'true', 'filter on: focus stays on the dimmed Mark all read');
window.scrollBy(0, top(head) - barH() + head.getBoundingClientRect().height + 20); await raf();
const fv = firstInView(), fy = top(fv);
ok(top(head) < barH(), 'the head is above the view');
$('#toast button').click(); await raf();
ok($$('.gr-rec', sec).every(r => !r.hidden), 'Undo brings the records back');
ok(Math.abs(top(fv) - fy) <= 1, 'after Undo the first element in view stays: ' + (top(fv) - fy));
filterBtn().click(); await raf();
$('.sx-fold', sec).click(); await raf();
mark.click(); await raf();
ok($('.sx-fold', sec).getAttribute('aria-expanded') === 'false', 'Mark all read leaves a folded section folded');
$('.sx-fold', sec).click(); await raf();
ok($$('.gr-rec', sec).every(r => $('[data-read-toggle]', r).getAttribute('aria-pressed') === 'true'), 'every record of the section is read');
const toast = document.getElementById('toast');
ok(toast.textContent.includes('50') && $('button', toast).textContent === S['sections.undo'], 'the status line says how many and offers Undo');
ok(mark.getAttribute('aria-disabled') === 'true', 'Mark all read is dimmed when nothing is left');
$('button', toast).click(); await raf();
ok($$('.gr-rec', sec).every(r => $('[data-read-toggle]', r).getAttribute('aria-pressed') === 'false') && mark.getAttribute('aria-disabled') === 'false', 'Undo puts every mark back');
mark.click(); await raf();
tog('R-5').click(); await raf();
ok(tog('R-5').getAttribute('aria-pressed') === 'false' && tog('R-6').getAttribute('aria-pressed') === 'true', 'pressing one toggle again marks only that record unread');
if (innerWidth < 500) {
  const f = $('.sx-fold', sec).getBoundingClientRect(), m = mark.getBoundingClientRect(), c = $('.sx-counts', sec).getBoundingClientRect();
  ok(f.height >= 43.5 && m.height >= 43.5 && m.width >= 43.5, 'both buttons keep 44 px targets');
  ok(c.top >= f.bottom - 1 && c.top >= m.bottom - 1, 'the counts sit on a second line');
  ok(document.documentElement.scrollWidth <= innerWidth, 'no sideways scroll');
}
"####,
    );
}

#[test]
fn no_list_jumps_over_1_px_when_an_item_leaves_returns_or_folds() {
    everywhere(
        "gate-requirements",
        r####"
localStorage.clear();
const sec = $('#gr-sec-requirements');
const follower = r => { const l = shown(document); return l[l.indexOf(r) + 1]; };
for (const how of ['pointer', 'keyboard']) {
  const id = how === 'pointer' ? 'R-25' : 'R-30';
  const r = rec(id);
  await scrollTo(r, barH() + 300);
  const y = top(r), nx = follower(r), sy = scrollY;
  if (how === 'keyboard') tog(id).focus();
  tog(id).click(); await raf();
  ok(Math.abs(top(nx) - y) <= 1, how + ': the next record takes the place of the pressed one: ' + (top(nx) - y));
  ok(scrollY !== 0, how + ': the page did not go to its top');
  if (how === 'keyboard') ok(document.activeElement === tog(nx.id) || document.activeElement.closest('.gr-rec') === nx, 'focus moves to the next record');
  const bk = $('#toast button'); bk.click(); await raf();
  ok(Math.abs(top(r) - y) <= 1, how + ': Mark unread puts it back in its place');
}
const head = $('.sx-head', sec);
await scrollTo(head, barH() + 300);
const hy = top(head);
$('.sx-fold', sec).click(); await raf();
ok(Math.abs(top(head) - hy) <= 1, 'folding keeps the head in place');
$('.sx-fold', sec).click(); await raf();
ok(Math.abs(top(head) - hy) <= 1, 'unfolding keeps the head in place');
const end = $('.endspace');
ok(end && end.getAttribute('aria-hidden') === 'true' && Math.abs(end.getBoundingClientRect().height - (innerHeight - barH())) <= 1, 'the page ends in the fixed empty space');
/* the hidden count of a head wraps it onto one more line: the next section head still takes the pressed record's place */
const idea = $('#gr-sec-idea');
const ir = shown(document).filter(e => e.closest('#gr-sec-idea')), lr = ir[ir.length - 1];
await scrollTo(lr, barH() + 300);
/* the counts line is held narrow, so that the hidden count has to wrap onto a line of its own at 390 px */
$('.sx-counts', idea).style.maxWidth = '240px';
const y3 = top(lr), h0 = $('.sx-head', idea).getBoundingClientRect().height, nxh = $('.sx-head', $('#gr-sec-decisions'));
tog(lr.id).click(); await raf();
const h1 = $('.sx-head', idea).getBoundingClientRect().height;
ok(Math.abs(top(nxh) - y3) <= 1, 'the next section head takes the place of the last record (head ' + h0 + ' to ' + h1 + '): ' + (top(nxh) - y3));
if (innerWidth < 500) ok(h1 > h0 + 1, 'at 390 px the hidden count wraps the head onto one more line: ' + h0 + ' to ' + h1);
$('#toast button').click(); await raf();
/* the page's last records: the third last, the second last, then the last */
const last = () => shown(document).filter(e => e.closest('#gr-sec-requirements'));
let l = last();
window.scrollBy(0, l[l.length - 1].getBoundingClientRect().bottom - innerHeight); await raf();
const names = l.slice(-3).map(e => e.id);
/* the first press adds a hidden count to the section head, which may wrap it onto one more line above the view
   (at 390 px with a classic scrollbar), so the page keeps its place by a record in view, not by scrollY */
const still = l[l.length - 4], st0 = top(still);
for (const [i, k] of [3, 2, 1].entries()) {
  l = last();
  const target = l[l.length - k], nx = l[l.length - k + 1];
  ok(target.id === names[i], 'the record pressed is the ' + ['third last', 'second last', 'last'][i] + ': ' + target.id);
  const above = l.slice(Math.max(0, l.length - k - 4), l.length - k).map(e => [e, top(e)]);
  const y2 = top(target), sy = scrollY;
  tog(target.id).click(); await raf();
  above.forEach(([e, t]) => ok(Math.abs(top(e) - t) <= 1, 'a record above the pressed one stays: ' + e.id));
  if (nx) ok(Math.abs(top(nx) - y2) <= 1, 'the record that followed takes the place: ' + nx.id);
  else ok(Math.abs(scrollY - sy) <= 1 && Math.abs(top(still) - st0) <= 1, 'the page does not move when the last record leaves: ' + (scrollY - sy) + ', ' + (top(still) - st0));
}
const before = last().pop();
await scrollTo(before, barH() + 100);
const by2 = top(before);
$('#toast button').click(); await raf();
ok(Math.abs(top(before) - by2) <= 1, 'Mark unread keeps the record before in its place: ' + (top(before) - by2));
const back = rec(names[2]);
ok(!back.hidden && top(back) > by2, 'the returned record sits under it');
const f = await frame();
ok(true, 'the page can be drawn again');
f.close();
"####,
    );
}

#[test]
fn problem_records_come_first_and_open_findings_show_on_the_plan_gate() {
    everywhere(
        "gate-requirements",
        r####"
const ids = s => $$('.gr-rec', $('#gr-sec-' + s)).map(r => r.id);
const data = JSON.parse(document.getElementById('bf-data').textContent);
for (const s of data.sections) ok(ids(s.id).join() === s.rows.map(r => r.id).join(), s.id + ': the rows are drawn in the order the data gives');
const withBadge = s => $$('.gr-rec', $('#gr-sec-' + s)).map(r => !!$('.gr-title .rc-badge', r));
ok(withBadge('requirements').slice(0, 7).every(Boolean) && !withBadge('requirements').slice(7).some(Boolean), 'the records with a problem lead the section of 50');
ok(withBadge('decisions').slice(0, 2).every(Boolean) && !withBadge('decisions').slice(2).some(Boolean), 'two records with a problem lead six');
ok(ids('decisions').slice(0, 3).join() === 'D-4,D-6,D-1', 'in record order');
ok(!$('#gr-sec-open_findings'), 'no findings section on a page without open findings');
"####,
    );
    everywhere(
        "gate-plan-findings",
        r####"
const first = $('.gr-sec');
ok(first.id === 'gr-sec-open_findings' && $('.sx-fold', first).textContent.trim() === S['gate.open_findings'], 'the open findings come first');
ok($$('.gr-rec', first).length === 3, 'one card per open finding');
for (const id of ['F-904', 'F-905', 'F-906']) open(id);
const f4 = rec('F-904');
ok($('.rc-name', f4).textContent === 'The sync unit has no check', 'the finding title');
ok($('.rc-meta', f4).textContent.includes(S['findings.level_high']), 'its level');
ok($('.gr-quote', f4).textContent.includes('the check comes in the next plan'), 'the words of the human');
ok($('.sx-counts', first).textContent.includes(S['findings.level_count'].replace('{level}', S['findings.level_high']).replace('{n}', '1')), 'a count per level');
ok($('.sx-mark', first).getAttribute('aria-label') === S['sections.mark_all_named'].replace('{name}', S['gate.open_findings']), 'Mark all read names the section');
ok($('.rc-badge', rec('U-2')) && $('.rc-badge', rec('U-3')) && !$('.rc-badge', rec('U-1')), 'a finding raises the badge on the records it names');
ok($$('.gr-rec', $('#gr-sec-units'))[0].id === 'U-2', 'the units follow, problems first');
const f = await frame(data => { delete data.open_findings; });
ok(!$('#gr-sec-open_findings', f.d) && $('.gr-sec', f.d).id === 'gr-sec-units', 'no findings section when none is open');
f.close();
"####,
    );
}

#[test]
fn review_findings_show_on_every_gate_open_first_even_when_the_review_is_not_parked() {
    everywhere(
        "gate-requirements",
        r####"
ok(!$('#gr-sec-review_findings'), 'no review findings section on a page without findings');
const f = await frame(data => {
  data.review = { parked: false, round: 1, max_rounds: 3, findings: {
    holding: [{ id: 'F-31', severity: 'medium', title: 'Covered by a later check', outcome: 'fixed', asks: '', words: '', action: 'Add the check to the plan' }],
    low: [{ id: 'F-12', severity: 'low', title: 'A label reads loosely', outcome: 'open', asks: '', words: '', action: 'Reword the label in the record' },
          { id: 'F-13', severity: 'low', title: 'A date is missing', outcome: 'open', asks: '', words: '', action: 'Add the date' }] } };
  localStorage.setItem('bf:' + data.id + ':picknotes', JSON.stringify({ 'r:F-13': 'saved reason' }));
});
const fb = $('.rd-filter', f.d);
if (fb.getAttribute('aria-pressed') === 'true') { fb.click(); await raf(); }
const sec = $('#gr-sec-review_findings', f.d);
ok(sec && $('.sx-fold', sec).textContent.trim() === S['findings.review'], 'the review findings section shows');
ok(!f.d.getElementById('gr-parked'), 'the review is not parked');
const ids = $$('.gr-rec', sec).map(r => r.id);
ok(ids.join() === 'F-12,F-13,F-31', 'the open findings are listed before the fixed one: ' + ids.join());
const low = f.d.getElementById('F-12'), low2 = f.d.getElementById('F-13'), fixed = f.d.getElementById('F-31');
ok($('.rc-meta', low).textContent.includes(S['findings.level_low']) && $('.rc-meta', low).textContent.includes(S['findings.outcome_open']), 'its level and outcome');
ok(!$('.gr-open', low) && !$('.gr-detail', low), 'the card has no fold: it is open from the start');
ok(!low.querySelector('.rd-mark') && $('[data-read-toggle]', low).textContent.trim() === '', 'no Unread chip and no Read button, only the circle');
ok(low.textContent.includes('Reword the label in the record') && low.textContent.includes(S['findings.action']), 'its action shows under the label');
const lowCount = S['findings.level_count'].replace('{level}', S['findings.level_low']).replace('{n}', '2');
const medCount = S['findings.level_count'].replace('{level}', S['findings.level_medium']).replace('{n}', '1');
ok($('.sx-counts', sec).textContent.includes(lowCount) && !$('.sx-counts', sec).textContent.includes(medCount), 'the counts hold only the open findings');
const btns = r => $$('.picks button', r).map(b => b.textContent.trim());
ok(btns(low).join() === [S['findings.pick_fix'], S['findings.pick_accept'], S['findings.pick_reject']].join(), 'an open finding has Fix, Accept and Reject: ' + btns(low).join());
ok($$('.picks button', low).every(b => b.getAttribute('aria-pressed') === 'false'), 'nothing is preselected');
ok($$('.picks', fixed).length === 0 && $$('textarea', fixed).length === 0, 'a fixed finding has no buttons and no note');
ok(fixed.classList.contains('settled') && !low.classList.contains('settled'), 'a fixed finding is drawn quieter');
/* the note, as on the questions page */
const shownNow = e => !e.hidden && e.getClientRects().length > 0;
const ta = $('textarea', low), add = $('.addnote', low);
ok(!shownNow(ta) && shownNow(add) && add.textContent.includes(S['findings.note_add']), 'no note: only the Add a note button');
add.click(); await raf();
ok(shownNow(ta) && !shownNow(add) && f.d.activeElement === ta, 'pressing it shows the input, with focus');
const ta2 = $('textarea', low2);
ok(shownNow(ta2) && ta2.value === 'saved reason' && !shownNow($('.addnote', low2)), 'a saved note shows its input and its text');
/* answered findings count as read, until the viewer says otherwise */
const dotF = $('[data-read-toggle]', fixed), dot = $('[data-read-toggle]', low);
ok(dotF.getAttribute('aria-pressed') === 'true' && fixed.getAttribute('data-state') === 'read', 'a fixed finding counts as read by default');
ok(dot.getAttribute('aria-pressed') === 'false' && dot.getAttribute('aria-label').includes('F-12'), 'an open finding is unread, and its circle is named');
ok($('#bar-count', f.d).textContent === S['bar.read_of'].replace('{n}', '1').replace('{total}', String($$('.gr-rec', f.d).length)), 'only the fixed one is counted read: ' + $('#bar-count', f.d).textContent);
dotF.click(); await raf();
ok(dotF.getAttribute('aria-pressed') === 'false' && fixed.getAttribute('data-state') === 'unread', 'marking a settled finding unread is kept');
dotF.click(); await raf();
ok(dotF.getAttribute('aria-pressed') === 'true', 'and it can be marked read again');
/* a pick marks the finding read; clearing it does not mark it unread */
const fix = $('.picks button', low);
fix.click(); await raf();
ok(fix.getAttribute('aria-pressed') === 'true' && dot.getAttribute('aria-pressed') === 'true' && low.getAttribute('data-state') === 'read', 'a pick marks the finding read');
fix.click(); await raf();
ok(fix.getAttribute('aria-pressed') === 'false' && dot.getAttribute('aria-pressed') === 'true', 'clearing the pick leaves it read');
fix.click(); await raf();
ta.value = 'The label is wrong in two places'; ta.dispatchEvent(new Event('input', { bubbles: true }));
ok(fix.getAttribute('aria-pressed') === 'true', 'the pressed pick shows');
const done0 = $('#bar-count', f.d).textContent;
dot.click(); await raf();
ok(dot.getAttribute('aria-pressed') === 'false' && low.getAttribute('data-state') === 'unread', 'the circle marks it unread again');
ok($('#bar-count', f.d).textContent !== done0, 'the page count follows');
const id = JSON.parse(f.d.getElementById('bf-data').textContent).id;
const saved = () => {
  const stub = f.w.__bfstub ? f.w.__bfstub.dump() : null;
  const doc = stub ? stub['picks/' + id + '.F-12'] : null;
  const lsPick = JSON.parse(f.w.localStorage.getItem('bf:' + id + ':picks') || '{}')['r:F-12'];
  const lsNote = JSON.parse(f.w.localStorage.getItem('bf:' + id + ':picknotes') || '{}')['r:F-12'];
  return { doc, lsPick, lsNote };
};
await until(() => { const v = saved(); return v.doc ? v.doc.note === 'The label is wrong in two places' : v.lsNote === 'The label is wrong in two places'; }, 20000, 'the note is saved with the pick');
const { doc, lsPick, lsNote } = saved();
ok(doc ? doc.pick === 'fix' && doc.note === 'The label is wrong in two places' && doc.row === 'F-12' && doc.page === id : lsPick === 'fix' && lsNote === 'The label is wrong in two places', 'one pick document carries the pick and the note: ' + JSON.stringify([doc, lsPick, lsNote]));
f.close();
"####,
    );
}

#[test]
fn the_gate_page_still_shows_the_answer_prompt_the_record_files_and_your_answer() {
    everywhere(
        "gate-requirements",
        r####"
const strip = document.getElementById('strip');
ok(strip && strip.textContent.includes('Approve in chat in your own words'), 'the answer prompt shows');
ok(document.getElementById('sec-answer'), 'the Your answer section shows');
const recs = document.getElementById('sec-records');
ok(recs && recs.textContent.includes('idea.md'), 'the record files show');
ok($('#main').contains(recs) && $('#main').contains(document.getElementById('sec-answer')), 'they close the main part of the page');
ok($('.endspace') && $('.foot'), 'the foot and the empty end space still follow');
"####,
    );
}

#[test]
fn the_parked_review_banner_shows_rounds_the_open_finding_and_both_ways_on() {
    everywhere(
        "gate-plan-parked",
        r####"
const b = document.getElementById('gr-parked');
ok(b && b.textContent.includes(S['review.parked']), 'the banner shows');
const marks = $$('.gr-rmark', b);
ok(marks.length === 3 && marks.every((m, i) => $('.gr-rn', m).textContent === String(i + 1)), 'three numbered marks');
ok(marks.every(m => m.textContent.includes(S['review.round_used'].replace('{n}', $('.gr-rn', m).textContent))), 'each mark is named in words');
ok(b.textContent.includes('F-904') && b.textContent.includes('The sync unit has no check'), 'the finding still open');
ok(b.textContent.includes(S['review.accept_in_words']) && b.textContent.includes(S['review.ask_fix']), 'the two ways on');
const f = await frame(data => { data.review.parked = false; });
ok(!f.d.getElementById('gr-parked'), 'no banner when the review is not parked');
f.close();
"####,
    );
}

#[test]
fn rows_with_body_blocks_only_draw_cards_words_and_pins_as_the_engine_sends_them() {
    everywhere(
        "gate-requirements",
        r####"
const f = await frame(data => {
  for (const s of data.sections) for (const r of s.rows) { delete r.fields; delete r.kind; }
  const rows = data.sections.find(s => s.id === 'decisions').rows;
  const d = rows.find(r => r.id === 'D-1');
  d.body = [{ type: 'text', text: 'Chosen: Plain records; Keep notes' }, { type: 'text', text: 'Rejected: Free text' }];
  d.changes = [{ field: 'chosen', kind: 'added', revision: 2, index: 1, word: 'records' }];
  d.problems = [{ kind: 'finding', id: 'F-910', field: 'rejected', phrase: 'Free text' }];
  const q = data.sections.find(s => s.id === 'requirements').rows.find(r => r.id === 'R-5');
  q.body = [{ type: 'list', items: ['First statement', 'Second statement'] }];
  q.changes = [{ field: 'acceptance', kind: 'added', revision: 2, index: 0, word: 'First' }];
});
open('D-1', f.d); open('R-5', f.d);
const e = $('#D-1', f.d);
ok($$('mark.tx-w', e).length === 1 && $('mark.tx-w', e).textContent.startsWith('records'), 'a changed word in a labelled line is marked, not shown as changed only');
ok(!$('.tx-only', e), 'no changed-only note for a field the page drew');
const heads = $$('.rc-field h4', e).map(h => h.textContent);
ok(heads.join() === [S['records.chosen'], S['records.rejected']].join(), 'chosen and rejected each under their own heading, from body blocks only');
ok($$('.rc-field li', e).length === 3, 'each chosen and rejected item is its own list item: ' + $$('.rc-field li', e).length);
ok($$('#R-5 .rc-field h4', f.d).map(h => h.textContent).join() === S['records.acceptance'], 'the acceptance list sits under its own heading');
ok($('.tx-pin', e) && $('.tx-pin', e).textContent === 'Free text', 'a pin into the rejected line marks its phrase');
ok($$('ol li', $('#R-5', f.d)).length === 2, 'a list of a design row is the numbered acceptance');
ok($('#R-5 mark.tx-w', f.d) && $('#R-5 mark.tx-w', f.d).textContent.startsWith('First'), 'a changed word in the acceptance is marked');
f.close();
"####,
    );
    everywhere(
        "gate-plan-findings",
        r####"
const f = await frame(data => {
  const u = data.sections.find(s => s.id === 'units').rows.find(r => r.id === 'U-1');
  u.body = [{ type: 'text', text: 'Delivers R-1. Checkpoint K-1.' }];
  u.changes = [{ field: 'text', kind: 'removed', revision: 2, index: 0, word: 'gone' }];
});
open('U-1', f.d);
const e = $('#U-1', f.d);
ok(!$('.tx-rm', e), 'the line that starts with Delivers is not the record text, so no struck word lands in it');
ok($('.tx-only', e), 'the change shows as changed with its number');
f.close();
"####,
    );
}

/// A row whose only change in a round is its title shows that change in the title itself: the removed words struck
/// through and the added words marked, each with its revision. A change to a field the page does not draw gets a note
/// that names the field, so no row is marked changed with nothing to see.
#[test]
fn a_row_whose_only_change_is_its_title_shows_the_title_change_in_its_head() {
    everywhere(
        "gate-revision",
        r####"
const t = [
  { field: 'title', kind: 'removed', revision: 3, index: 0, word: 'A' },
  { field: 'title', kind: 'removed', revision: 3, index: 0, word: 'long' },
  { field: 'title', kind: 'removed', revision: 3, index: 0, word: 'old' },
  { field: 'title', kind: 'added', revision: 3, index: 0, word: 'Short' },
  { field: 'title', kind: 'added', revision: 3, index: 1, word: 'new' }
];
const f = await frame(data => {
  const rows = data.sections.find(s => s.id === 'requirements').rows;
  const a = rows.find(r => r.id === 'R-2');
  a.title = 'Short new title'; a.changes = t.slice(); a.round = 'changed';
  const b = rows.find(r => r.id === 'R-3');
  b.title = 'Short new title'; b.fields = undefined; b.kind = undefined;
  b.body = [{ type: 'text', text: 'Body words stay.' }, { type: 'was', text: 'A long old title' }];
  b.changes = t.slice().concat([{ field: 'links', kind: 'changed', revision: 2 }]);
});
for (const id of ['R-2', 'R-3']) {
  const head = $('.gr-open', rec(id, f.d));
  const del = $('del.tx-rm', head), mk = $('mark.tx-w', head);
  ok(del && del.textContent === 'A long old3' && del.getAttribute('data-rev') === '3' && del.classList.contains('tx-r3'), id + ': the removed title words are struck through in the head with their revision');
  ok(mk && mk.textContent === 'Short new3' && mk.getAttribute('data-rev') === '3', id + ': the added title words are marked in the head with their revision');
  ok(head.textContent.replace(/\d/g, '').includes('title'), id + ': the words the round kept stay as written');
  open(id, f.d);
  ok(!$$('.tx-only', rec(id, f.d)).some(n => n.getAttribute('data-field') === 'title'), id + ': no changed-only note for a title that shows its words');
}
ok(!$('.was', rec('R-3', f.d)), 'the line with the earlier title is left out once the title shows its own change');
const links = $$('.tx-only', rec('R-3', f.d)).find(n => n.getAttribute('data-field') === 'links');
ok(links && links.textContent === S['text.field_changed_only'].replace('{field}', S['text.field_links']).replace('{n}', '2'), 'a change to a field the page does not draw shows as a note that names it');
f.close();
"####,
    );
}

/// Each row carries one label per revision that changed it, its number in that revision's colour, and the words each
/// revision changed take the same colour. A row several revisions changed shows a label for each of them.
#[test]
fn each_row_carries_one_label_per_revision_in_the_colour_of_its_marks() {
    everywhere(
        "gate-revision",
        r####"
const tag = n => S['rev.tag'].replace('{n}', n);
open('R-1');
const tags = $$('#R-1 .gr-title .rv-tag');
ok(tags.map(t => t.textContent).join() === [tag(2), tag(3)].join(), 'R-1 shows r2 and r3, oldest first: ' + tags.map(t => t.textContent));
ok(tags[0].classList.contains('tx-r2') && tags[1].classList.contains('tx-r3'), 'each label takes its revision class');
const m2 = $('#R-1 mark.tx-w[data-rev="2"]'), m3 = $('#R-1 mark.tx-w[data-rev="3"]');
ok(getComputedStyle(tags[0]).color === getComputedStyle(m2).color, 'the r2 label and the words of revision 2 share a colour');
ok(getComputedStyle(tags[1]).color === getComputedStyle(m3).color, 'the r3 label and the words of revision 3 share a colour');
ok(getComputedStyle(tags[0]).backgroundColor !== getComputedStyle(tags[1]).backgroundColor, 'two revisions, two colours');
ok(!$('#R-2 .rv-tag'), 'a row no revision changed carries no label');
ok($$('#R-4 .rv-tag').map(t => t.dataset.rev).join() === '3', 'a row one revision changed carries its one label');
const f = await frame(data => {
  const r = data.sections[0].rows.find(x => x.id === 'R-1');
  r.changes.push({ field: 'acceptance', kind: 'removed', revision: 5, index: 0, word: 'gone' });
  r.changes.push({ field: 'links', kind: 'changed', revision: 10 });
});
open('R-1', f.d);
const ft = $$('#R-1 .gr-title .rv-tag', f.d);
ok(ft.map(t => t.dataset.rev).join() === '2,3,5,10', 'four revisions, four labels: ' + ft.map(t => t.dataset.rev));
const del5 = $('#R-1 del.tx-rm[data-rev="5"]', f.d);
ok(del5 && getComputedStyle(del5).color === getComputedStyle(ft[2]).color, 'a removed word takes the colour of the revision that removed it');
ok(ft[2].classList.contains('tx-r5') && ft[3].classList.contains('tx-r2'), 'past nine revisions the colours start again');
f.close();
"####,
    );
}

/// The page header lists each revision of the document: its number in its own colour, how many items it changed and
/// the note it answers. Pressing one quiets the items it did not change; pressing it again shows all.
#[test]
fn the_header_lists_each_revision_with_its_colour_count_and_note() {
    everywhere(
        "gate-revision",
        r####"
const list = $('#bar-revisions');
ok(list && $('.rv-h', list).textContent === S['rev.list_title'], 'the header lists the revisions under its own heading');
const items = $$('#bar-revisions .rv-item');
ok(items.map(i => i.dataset.rev).join() === '1,2,3', 'one item per revision, oldest first: ' + items.map(i => i.dataset.rev));
ok(items[0].textContent.includes(S['rev.first']) && !$('button', items[0]), 'the first version is listed and cannot be pressed');
ok(items[1].textContent.includes(S['rev.items_one'].replace('{n}', '1')), 'revision 2 changed one item: ' + items[1].textContent);
ok(items[2].textContent.includes(S['rev.items_other'].replace('{n}', '2')), 'revision 3 changed two items: ' + items[2].textContent);
ok($('.rv-note', items[1]).textContent === S['rev.note'].replace('{note}', 'Show the newest report first.'), 'a revision shows the note it answers');
const t2 = $('.rv-tag', items[1]), row2 = $('#R-1 .rv-tag[data-rev="2"]');
ok(t2.textContent === S['rev.tag'].replace('{n}', '2') && getComputedStyle(t2).backgroundColor === getComputedStyle(row2).backgroundColor, 'the list and the labels share a colour');
const pick = $('button.rv-pick', items[1]);
pick.click(); await raf();
ok(pick.getAttribute('aria-pressed') === 'true', 'the pressed revision says so');
ok(!rec('R-1').classList.contains('rv-dim') && rec('R-4').classList.contains('rv-dim') && rec('R-2').classList.contains('rv-dim'), 'the items revision 2 did not change go quiet');
pick.click(); await raf();
ok(pick.getAttribute('aria-pressed') === 'false' && !$$('.rv-dim').length, 'pressing it again shows every item');
const f = await frame(data => { data.page.revisions = [{ n: 1 }]; });
ok(!$('#bar-revisions', f.d), 'a document with one revision lists none');
f.close();
"####,
    );
}
