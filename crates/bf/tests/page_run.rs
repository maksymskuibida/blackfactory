//! U-29, C-12, R-11, D-3: the run page part draws the steps and the meters of the run and the rows' details through the
//! shared text part. The tests load only `views/samples/run.json` and `views/samples/run-cost.json` (D-69) at 1280 by
//! 800 and 390 by 844, light and dark.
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
fn steps_and_meters_draw_their_words_from_the_strings_and_the_data() {
    everywhere(
        "run",
        r####"
const steps = $$('.steps .step');
eq(steps.map(s => txt($('b', s))), ['Ready', 'Build', 'Checks', 'Cold review', 'Land', 'Your step'], 'steps');
eq(txt($('span', steps[0])), 'Dependencies landed.', 'step text');
eq(steps.map(s => s.classList.contains('human')), [false, false, false, false, false, true], 'the human step');
const m = $$('.meterb');
eq(m.map(x => txt($('.mh b', x))), ['Budget', 'Attempts on U-5'], 'meter labels');
eq(m.map(x => txt($('.mh span', x))), ['12 of 40 USD', '3 of 3 of 3'], 'meter values');
eq(m.map(x => $('.mt', x).getAttribute('aria-label')), ['30 percent', '100 percent'], 'meter labels for a reader');
eq(m.map(x => $('.mt i', x).style.width), ['30%', '100%'], 'bar widths');
eq(m.map(x => x.className), ['meterb', 'meterb hot'], 'tone');
steps.forEach((s, i) => { const b = s.getBoundingClientRect(); ok(b.left >= 0 && b.right <= innerWidth + 0.5, 'step ' + i + ' stays inside the view'); });
"####,
    );
}

#[test]
fn rows_open_with_details_drawn_by_the_shared_text_part_and_their_evidence() {
    everywhere(
        "run",
        r####"
eq($$('.row').map(r => txt($('.rid', r))), ['U-3', 'U-5', 'E-41', 'E-40', 'E-39'], 'rows');
const r = openRow('U-5');
eq(txt($('.rowbody .tx p', r)), 'The third attempt failed the queue-size check. The unit will be parked at the next report unless you say otherwise.', 'text');
eq(txt($('.evid b.mono', r)), 'X-7', 'evidence check');
eq($$('.rowbody pre.code', r).map(txt), ["thread 'queue_full' panicked at src/queue.rs:88\nassertion failed: refused.is_some()"], 'output');
ok($('#sec-log .secbody').hidden, 'the log starts folded');
$('#sec-log .sx-head .sx-fold').click();
ok(!$('#sec-log .secbody').hidden, 'the log opens');
const btn = $('.rtitle', rowOf('E-41'));
btn.focus();
eq(document.activeElement === btn, true, 'a title takes focus');
const e = openRow('E-41');
eq(txt($('.rowbody .tx p', e)), '10:00 UTC', 'event text');
"####,
    );
}

#[test]
fn the_cost_sample_draws_its_meter_in_tokens() {
    everywhere(
        "run-cost",
        r####"
const m = $('.meterb');
eq(txt($('.mh b', m)), 'Spent against the cap', 'label');
eq(txt($('.mh span', m)), '620000 of 1000000 tokens', 'value');
eq($('.mt', m).getAttribute('aria-label'), '62 percent', 'percent');
eq($('.mt i', m).style.width, '62%', 'width');
eq(m.className, 'meterb', 'tone');
"####,
    );
}

#[test]
fn keys_open_rows_and_mark_them_read_through_the_shared_toggle() {
    everywhere(
        "run",
        r####"
/* the keys are checked with every row shown: the unread filter, on when the page opens, would take a read row away */
$('.rd-filter').click(); await raf(); await raf();
const r = rowOf('U-3');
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
fn the_log_section_opens_by_key() {
    everywhere(
        "run",
        r####"
const tw = $('#sec-log .sx-head .sx-fold');
tw.focus();
eq($('#sec-log .secbody').hidden, true, 'folded');
await window.bfKey('Enter'); await raf(); await raf();
eq($('#sec-log .secbody').hidden, false, 'Enter opens it');
await window.bfKey(' '); await raf(); await raf();
eq($('#sec-log .secbody').hidden, true, 'Space closes it');
eq(document.activeElement === tw, true, 'focus stays on the fold');
"####,
    );
}
