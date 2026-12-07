//! U-30, C-12, R-11, D-3: the report page part draws the rows' details through the shared text part and names the decisions left with its own string. The tests load only `views/samples/report.json` (D-69) at 1280 by 800 and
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
fn the_page_draws_its_head_sections_and_rows_in_order() {
    everywhere(
        "report",
        r####"
eq(txt($('h1')), 'What the run found', 'title');
eq($$('main > section h2').map(txt).slice(0, 2), ['Summary', 'Details'], 'sections');
eq($$('.row').map(r => txt($('.rid', r))), ['R-1', 'R-2', 'R-3'], 'rows');
eq($('#sec-details .secbody').hidden, true, 'details start folded');
eq(txt($('#rdy')), S['report.decisions'].replace('{n}', '1'), 'the bar names the decisions with the report string');
eq(txt($('#bar-count')), S['bar.read_of'].replace('{n}', '0').replace('{total}', '3'), 'the meter counts the read rows');
"####,
    );
}

#[test]
fn a_row_opened_by_the_keyboard_draws_text_lists_and_notes_through_the_shared_text_part() {
    everywhere(
        "report",
        r####"
const r = await openByKey('R-1');
eq($('.rowbody', r).hidden, false, 'the row opens on Enter');
eq($$('.rowbody .tx p', r).map(txt), ['The export takes 40 seconds for 5,000 records.', 'See the guide and bf export.'], 'paragraphs');
eq($('.tx p strong', r).textContent, '40 seconds', 'bold');
eq($('.tx a', r).getAttribute('href'), 'https://example.com/guide', 'link');
eq($('.tx a', r).textContent, 'the guide', 'link text');
eq($$('.tx p code', r).map(txt), ['bf export'], 'code');
eq($$('.rowbody .tx ul li', r).map(txt), ['Measure again after the index change', 'Compare with bf export --fast'], 'list');
eq(txt($('.noteb', r)), 'Why you are askedOnly you can say whether 40 seconds is too slow.', 'note');
await window.bfKey('Enter');
eq($('.rowbody', r).hidden, true, 'a second Enter folds it');
"####,
    );
}

#[test]
fn a_table_and_a_code_block_open_in_the_folded_section_and_stay_inside_the_view() {
    everywhere(
        "report",
        r####"
$('#sec-details .sx-head .sx-fold').click();
eq($('#sec-details .secbody').hidden, false, 'details open');
const r = await openByKey('R-3');
eq($$('.tbl th', r).map(txt), ['Records', 'Seconds'], 'head');
eq($$('.tbl td', r).map(txt), ['1,000', '8', '5,000', '40'], 'cells');
eq(txt($('pre.code', r)), 'bf export --project example-app', 'code');
const b = $('.rowbody', r).getBoundingClientRect();
eq(b.left >= 0 && b.right <= innerWidth + 0.5, true, 'the body stays inside the view');
"####,
    );
}
