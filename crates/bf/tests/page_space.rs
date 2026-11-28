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
