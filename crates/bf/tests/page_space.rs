//! U-30, C-12, R-11, D-3: the space part draws the intents and rules of one space with their details through the shared text part. The tests load only `views/samples/space.json` (D-69) at 1280 by 800 and
//! 390 by 844, light and dark.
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
const eq = (a, b, m) => { if (JSON.stringify(a) !== JSON.stringify(b)) F.push(m + ': got ' + JSON.stringify(a) + ', want ' + JSON.stringify(b)); };
const $ = (s, r) => (r || document).querySelector(s);
const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
const txt = e => e.textContent.trim();
const rowOf = id => $$('.row').filter(r => txt($('.rid', r)) === id)[0];
const openByKey = async id => { const r = rowOf(id); const b = $('.rtitle', r); b.focus(); await window.bfKey('Enter'); eq(document.activeElement === b, true, 'focus stays on the title of ' + id); return r; };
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
fn the_context_the_sections_and_the_rows_are_drawn() {
    everywhere(
        "space",
        r####"
eq($$('.ctx li').map(txt), ['SpaceBilling'], 'context');
eq($('.ctx').getAttribute('aria-label'), 'Where this page sits', 'context label');
eq($$('main > section h2').map(txt).slice(0, 2), ['Intents', 'Rules'], 'sections');
eq($$('.row').map(r => txt($('.rid', r))), ['in-1', 'in-2', 'r-1'], 'rows');
eq($$('.rtags .tag', rowOf('in-1')).map(txt), ['Needs you', '✓ Read', 'Running', 'Waits for you'], 'tags');
"####,
    );
}

#[test]
fn a_row_opened_by_the_keyboard_draws_its_details_through_the_shared_text_part() {
    everywhere(
        "space",
        r####"
const r = await openByKey('in-1');
eq($('.rowbody', r).hidden, false, 'opens on Enter');
eq($$('.rowbody .tx p', r).map(txt), ['Open its gate page to answer.'], 'text');
const q = await openByKey('r-1');
eq($$('.rowbody .tx p', q).map(txt), ['Found in the rules page of this space.'], 'rule text');
const b = $('.rowbody', q).getBoundingClientRect();
eq(b.left >= 0 && b.right <= innerWidth + 0.5, true, 'the body stays inside the view');
"####,
    );
}

#[test]
fn under_the_unread_filter_a_read_row_leaves_show_brings_it_back_and_an_old_mark_still_counts() {
    everywhere(
        "space",
        r####"
const raf = () => new Promise(r => requestAnimationFrame(() => r()));
const gone = r => !!r.closest('[hidden]') || r.getAttribute('data-show') === '0';
eq($('.rd-filter').getAttribute('aria-pressed'), 'true', 'the unread filter is on when the page opens');
eq($$('.pill').length, 0, 'the four filter chips are gone');
eq(txt($('#bar-count')), S['bar.read_of'].replace('{n}', '0').replace('{total}', '3'), 'the meter counts the read rows');
$('.dot', rowOf('r-1')).click(); await raf(); await raf();
eq(gone(rowOf('r-1')), true, 'a row marked read leaves the list');
eq(txt($('#bar-count')), S['bar.read_of'].replace('{n}', '1').replace('{total}', '3'), 'the meter counts it');
eq($('#bar-hidden').hidden, false, 'the bar shows the hidden count');
$('#bar-show').click(); await raf(); await raf();
eq(gone(rowOf('r-1')), false, 'Show brings the read row back');
eq($('.rd-filter').getAttribute('aria-pressed'), 'false', 'and turns the filter off');
const store = JSON.parse(localStorage.getItem('bf:purpose:space-billing'));
const hash = store.marks['rules~r-1'].h;
/* a mark kept by the page before it used the shared read part, under the page's own key, counts once on the next visit */
localStorage.removeItem('bf:purpose:space-billing');
localStorage.setItem('bf:space-billing:marks', JSON.stringify({ 'rules~r-1': hash }));
const c = document.documentElement.cloneNode(true);
c.querySelector('#app').textContent = '';
const f = document.createElement('iframe');
f.style.cssText = 'position:fixed;left:0;top:0;width:' + innerWidth + 'px;height:' + innerHeight + 'px;border:0';
f.srcdoc = '<!doctype html>' + c.outerHTML;
document.body.appendChild(f);
await new Promise(r => f.addEventListener('load', r));
await raf(); await raf();
const d = f.contentDocument, row = Array.from(d.querySelectorAll('.row')).filter(r => r.querySelector('.rid').textContent.trim() === 'r-1')[0];
eq(row.classList.contains('read'), true, 'the old mark shows the row read');
eq(gone(row), true, 'and the filter hides it');
f.parentNode.removeChild(f);
"####,
    );
}
