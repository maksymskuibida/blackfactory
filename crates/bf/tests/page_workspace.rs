//! U-30, C-12, R-11, D-3: the workspace part draws the waiting, proposal, space and intent rows with their details through the shared text part. The tests load only `views/samples/workspace.json` (D-69) at 1280 by 800 and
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
fn sections_and_rows_come_in_the_order_of_the_data() {
    everywhere(
        "workspace",
        r####"
eq($$('main > section h2').map(txt).slice(0, 4), ['Waiting for youOpen these first', 'Proposals', 'Spaces', 'Intents'], 'sections');
eq($$('.row').map(r => txt($('.rid', r))), ['ask-1', 'prop-1', 'sp-billing', 'in-1', 'in-2', 'in-3'], 'rows');
eq($$('.fact').map(txt), ['Waiting1', 'Spaces1', 'Intents3'], 'facts');
eq($$('.rtags .tag', rowOf('in-1')).map(txt), ['Running', 'Waits for you'], 'tags of in-1');
eq($$('.rtags .tag', rowOf('in-2')).map(txt), ['Merged', 'Settled'], 'tags of in-2');
"####,
    );
}

#[test]
fn a_row_opened_by_the_keyboard_draws_its_details_through_the_shared_text_part() {
    everywhere(
        "workspace",
        r####"
const r = await openByKey('ask-1');
eq($('.rowbody', r).hidden, false, 'opens on Enter');
eq(txt($('.noteb', r)), 'Why you are askedThe requirement names no currency, and two spaces use different ones.', 'note');
eq($$('.rowbody .tx p', r).map(txt), ['Answer in the chat.'], 'text');
const p = await openByKey('prop-1');
eq($$('.rowbody .tx p', p).map(txt), ['Lives in the rules of the billing space once you accept it.'], 'proposal text');
const e = await openByKey('in-3');
eq($$('.rowbody .tx', e).length, 0, 'a row without a body draws no text');
"####,
    );
}
