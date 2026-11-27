//! U-30, C-12, R-11, D-3: the rules part draws each rule's whole text through the shared text part and never as markup. The tests load only `views/samples/rules.json` (D-69) at 1280 by 800 and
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
fn rules_come_in_order_with_their_tags() {
    everywhere(
        "rules",
        r####"
eq($$('.row').map(r => txt($('.rid', r))), ['r-1', 'r-2'], 'rows');
eq($$('.rtags .tag', rowOf('r-1')).map(txt), ['Needs you', '✓ Picked', 'Proposed', 'Waits for you'], 'tags of r-1');
eq($$('.rtags .tag', rowOf('r-2')).map(txt), ['In force'], 'tags of r-2');
eq(txt($('.rtitle', rowOf('r-2'))), 'A rule already in force <b>stays as text</b>', 'a title keeps its tags as text');
eq($$('.rtitle b').length, 0, 'no element is made from a title');
"####,
    );
}

#[test]
fn a_rule_opened_by_the_keyboard_keeps_markup_as_text_and_its_long_line_inside_the_view() {
    everywhere(
        "rules",
        r####"
const a = await openByKey('r-1');
eq(txt($('.noteb', a)), 'Why you are askedTwo exports last month left the currency out.', 'note');
const code = $('pre.code', a);
eq(txt(code).startsWith('Rule R-31: an export file starts with the line `currency: <code>`'), true, 'code text');
eq(txt(code).includes('<script>window.__pwn = 1</script>'), true, 'the script tag is text');
eq(window.__pwn === undefined, true, 'no script ran');
const cb = code.getBoundingClientRect();
eq(cb.left >= 0 && cb.right <= innerWidth + 0.5, true, 'the wrapped code stays inside the view');
const b = await openByKey('r-2');
eq(txt($('.rowbody .tx p', b)), 'It holds no markup either: <img src=x onerror=alert(1)>.', 'text keeps markup as text');
eq($$('img', b).length, 0, 'no image element');
"####,
    );
}
