//! U-29, C-12, R-11, D-3: the index page part draws one link row per page with its round tag, its handled tag, its label
//! and its meta text, the record details through the shared text part, with the layout as before. The tests load only
//! `views/samples/index.json` (D-69) and draw it at 1280 by 800 and 390 by 844, light and dark.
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
fn rows_draw_the_title_the_detail_and_the_tags_of_each_page() {
    everywhere(
        "index",
        r####"
const rows = $$('.lrow');
eq(rows.length, 8, 'rows');
const r0 = rows[0];
eq(r0.tagName, 'A', 'a page row is a link');
eq(r0.getAttribute('href'), 'gate.html', 'link');
eq(txt($('.lt b', r0)), 'Approve the design of Example app', 'title');
eq(txt($('.lt small', r0)), 'Design gate \u00b7 answer in chat', 'detail');
eq(txt($('.end .tag', r0)), 'changed', 'round tag');
ok($('.end .tag', r0).classList.contains('rt-changed'), 'round tag class');
eq(txt($('.end .handled', r0)), 'Round 2', 'handled tag');
eq(txt($('.end > span:last-child', r0)), '15 Jan 10:00', 'meta');
eq(rows.map(r => r.getAttribute('href')), ['gate.html', 'questions.html', 'gate-plan.html', 'run.html', 'plan.html', 'ledger.html', 'coverage.html', 'checkpoint.html'], 'links in order');
eq($$('.lrow .end .tag').length, 1, 'only the changed row has a round tag');
rows.forEach((r, i) => { const b = r.getBoundingClientRect(); ok(b.left >= 0 && b.right <= innerWidth + 0.5, 'row ' + i + ' stays inside the view'); });
"####,
    );
}

#[test]
fn details_are_drawn_by_the_shared_text_part_and_a_row_takes_focus_by_keyboard() {
    everywhere(
        "index",
        r####"
const f = await frame(data => {
  const r = data.sections[0].rows[0];
  r.title = 'Approve **the design** of `app`';
  r.body = [{ type: 'text', text: 'Answer **in chat** at [the page](https://example.com/p)' }];
});
const row = $('.lrow', f.d);
eq(txt($('.lt b strong', row)), 'the design', 'bold in the title');
eq(txt($('.lt b code', row)), 'app', 'code in the title');
eq(txt($('.lt b', row)), 'Approve the design of app', 'title text');
eq(txt($('.lt small strong', row)), 'in chat', 'bold in the detail');
eq($('.lt small a', row), null, 'a row is a link, so its detail holds no link');
eq(txt($('.lt small', row)), 'Answer in chat at the page', 'detail text');
f.close();
const first = $('.lrow');
first.focus();
eq(document.activeElement === first, true, 'a row takes focus');
eq(first.tabIndex, 0, 'a row is in the tab order');
"####,
    );
}

#[test]
fn tab_moves_from_one_row_to_the_next() {
    everywhere(
        "index",
        r####"
const rows = $$('.lrow');
rows[0].focus();
await window.bfKey('Tab');
eq(document.activeElement === rows[1], true, 'Tab reaches the next row');
await window.bfKey('Tab');
eq(document.activeElement === rows[2], true, 'and the one after');
"####,
    );
}
