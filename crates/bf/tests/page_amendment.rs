//! U-27, C-10, R-8, R-32, S-6: the amendment page part draws why the amendment exists, then each changed record field by
//! field with its old and new value and the changed words marked by the shared text part, then the unchanged records.
//! The page is drawn in a headless Chrome at both sizes and in both colour schemes.

mod common;
use common::browser::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn sample(name: &str) -> PathBuf {
    views().join("samples").join(name)
}

fn data(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(sample(name)).unwrap()).unwrap()
}

fn run_path(path: &Path, size: Size, scheme: Scheme, script: &str) -> PageRun {
    let r = run_sample(path, size, scheme, script);
    assert!(r.errors.is_empty(), "{}: {:?}", path.display(), r.errors);
    assert!(!r.scrolls_sideways(), "{}: {}", path.display(), r.scroll);
    r
}

fn run_in(name: &str, size: Size, scheme: Scheme, script: &str) -> PageRun {
    run_path(&sample(name), size, scheme, script)
}

fn run(name: &str, size: Size, script: &str) -> PageRun {
    run_in(name, size, Scheme::Light, script)
}

const BOTH: [Size; 2] = [Size::Desktop, Size::Phone];
const SCHEMES: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

const HELP: &str = "
    const raf = () => new Promise(r => requestAnimationFrame(() => r()));
    const until = (cond, ms, what) => new Promise((res, rej) => {
      const t0 = performance.now();
      const step = () => {
        let v = false; try { v = cond(); } catch (e) { v = false; }
        if (v) res(v);
        else if (performance.now() - t0 > ms) rej(new Error('gave up after ' + ms + ' ms waiting for: ' + (what || String(cond))));
        else requestAnimationFrame(step);
      };
      step();
    });
    const bar = () => document.getElementById('bar').getBoundingClientRect().height;
    const recs = () => [...document.querySelectorAll('.am-rec, .am-urow')];
    const rec = (id) => document.querySelector('[data-record=\"' + id + '\"]');
    const toggle = (id) => rec(id).querySelector('[data-read-toggle]');
    const filter = () => document.querySelector('#bar .rd-filter');
    const sec = (id) => document.getElementById('am-sec-' + id);
    const store = () => JSON.parse(localStorage.getItem('bf:purpose:amendment-A-1') || 'null');
    const shown = (n) => !n.hidden && n.getBoundingClientRect().height > 0;
    const row = (id, field) => rec(id).querySelector('tr[data-field=\"' + field + '\"]');
    const words = (nodes) => [...nodes].map(n => n.firstChild.textContent);
";

fn script(body: &str) -> String {
    format!("{HELP}\n{body}")
}

fn bar_h(size: Size) -> f64 {
    match size {
        Size::Desktop => 56.0,
        Size::Phone => 104.0,
    }
}

#[test]
fn the_title_names_the_amendment_and_the_why_card_comes_first_with_the_reason_and_the_counts() {
    let d = data("amendment-filled.json");
    let s = script(
        "const why = document.getElementById('am-why');
         return { h1: document.querySelector('h1').textContent, doc: document.title, h2: why.querySelector('h2').textContent,
                  reason: why.querySelector('.tx').textContent, counts: [...why.querySelectorAll('.am-counts li')].map(l => l.textContent),
                  lede: !!document.querySelector('.lede'), facts: document.querySelectorAll('.facts').length,
                  before: !!(why.compareDocumentPosition(sec('changed')) & Node.DOCUMENT_POSITION_FOLLOWING) };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["h1"], d["page"]["title"], "{r}");
        assert_eq!(r["h1"], "The report must keep one file for each month, so U-6 changes, U-16 is new and U-9 goes", "{r}");
        assert_eq!(
            r["doc"], "The report must keep one file for each month, so U-6 changes, U-16 is new and U-9 goes \u{b7} Black Factory",
            "{r}"
        );
        assert_eq!(r["h2"], "Why this amendment exists", "{r}");
        assert_eq!(r["reason"], d["amendment"]["reason"], "{r}");
        assert_eq!(
            r["counts"],
            serde_json::json!(["1 changed", "1 new", "1 removed", "3 unchanged"]),
            "{r}"
        );
        assert_eq!(
            (
                r["lede"].as_bool(),
                r["facts"].as_u64(),
                r["before"].as_bool()
            ),
            (Some(false), Some(0), Some(true)),
            "{r}"
        );
    }
}

#[test]
fn changed_and_new_records_come_first_then_the_unchanged_ones_each_a_folding_section_with_read_toggles(
) {
    let s = script(
        "const order = recs().map(r => r.dataset.record);
         const c = sec('changed'), u = sec('unchanged');
         return { order, secOrder: !!(c.compareDocumentPosition(u) & Node.DOCUMENT_POSITION_FOLLOWING),
                  cNames: c.querySelector('.sx-fold .sx-name').textContent, uNames: u.querySelector('.sx-fold .sx-name').textContent,
                  cCount: c.querySelector('.sx-counts').textContent, uCount: u.querySelector('.sx-counts').textContent,
                  toggles: recs().map(r => r.querySelector('[data-read-toggle]').getAttribute('aria-label')),
                  pressed: recs().map(r => r.querySelector('[data-read-toggle]').getAttribute('aria-pressed')),
                  marks: recs().map(r => r.querySelector('.rd-mark').textContent),
                  tags: [...c.querySelectorAll('.am-tag')].map(t => t.textContent),
                  headings: [...c.querySelectorAll('.am-rec h3')].map(h => h.textContent),
                  expanded: [c, u].map(x => x.querySelector('.sx-fold').getAttribute('aria-expanded')),
                  uRows: [...u.querySelectorAll('.am-urow')].map(r => r.firstChild.textContent) };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(
            r["order"],
            serde_json::json!(["U-6", "U-9", "U-16", "U-1", "U-2", "U-3"]),
            "{r}"
        );
        assert_eq!(r["secOrder"], true, "{r}");
        assert_eq!(
            (r["cNames"].as_str(), r["uNames"].as_str()),
            (Some("Changed and new"), Some("Unchanged")),
            "{r}"
        );
        assert_eq!(r["cCount"], "3 records3 unread", "{r}");
        assert_eq!(r["uCount"], "3 records3 unread", "{r}");
        let names: Vec<String> = ["U-6", "U-9", "U-16", "U-1", "U-2", "U-3"]
            .iter()
            .map(|i| format!("Read {i}"))
            .collect();
        assert_eq!(r["toggles"], serde_json::json!(names), "{r}");
        assert_eq!(r["pressed"], rep("false", 6), "{r}");
        assert_eq!(
            r["marks"],
            rep("Unread", 6),
            "a new record starts unread: {r}"
        );
        assert_eq!(
            r["tags"],
            serde_json::json!(["Changed", "Removed", "New"]),
            "{r}"
        );
        assert_eq!(
            r["headings"],
            serde_json::json!([
                "Export the report",
                "Print the report",
                "Send the files by e-mail"
            ]),
            "{r}"
        );
        assert_eq!(r["expanded"], serde_json::json!(["true", "true"]), "{r}");
        assert_eq!(r["uRows"][0], "UnreadU-1Read the sales tableRead", "{r}");
    }
}

#[test]
fn each_changed_field_shows_its_old_and_new_value_in_three_columns() {
    let s = script(
        "const cell = (id, f, c) => rec(id).querySelector('tr[data-field=\"' + f + '\"] td.' + c);
         const val = (id, f, c) => cell(id, f, c).querySelector(':scope > :not(.am-lab)').textContent;
         const li = (id, f, c) => [...cell(id, f, c).querySelectorAll('li')].map(l => l.textContent);
         return { head: [...rec('U-6').querySelectorAll('thead th')].map(h => h.textContent),
                  fields: [...rec('U-6').querySelectorAll('tbody tr')].map(t => t.dataset.field),
                  textOld: val('U-6', 'text', 'am-old'), acOld: li('U-6', 'acceptance', 'am-old'), acNew: li('U-6', 'acceptance', 'am-new'),
                  provesOld: li('U-6', 'proves', 'am-old'), provesNew: li('U-6', 'proves', 'am-new'),
                  same: rec('U-6').querySelector('.am-same summary').textContent, sameKeys: [...rec('U-6').querySelectorAll('.am-same dt')].map(d => d.textContent),
                  newFields: [...rec('U-16').querySelectorAll('tbody tr')].map(t => t.dataset.field),
                  newOld: [...rec('U-16').querySelectorAll('td.am-old')].map(t => t.querySelector(':scope > :not(.am-lab)').textContent),
                  newVal: val('U-16', 'title', 'am-new'),
                  goneFields: [...rec('U-9').querySelectorAll('tbody tr')].map(t => t.dataset.field),
                  goneOld: val('U-9', 'title', 'am-old'), goneNew: val('U-9', 'title', 'am-new') };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(
            r["head"],
            serde_json::json!(["Field", "Approved", "This amendment"]),
            "{r}"
        );
        assert_eq!(
            r["fields"],
            serde_json::json!(["acceptance", "proves", "text"]),
            "{r}"
        );
        assert_eq!(
            r["textOld"], "Writes the report to a single file and keeps every column",
            "{r}"
        );
        assert_eq!(
            r["acOld"],
            serde_json::json!(["The file opens in a spreadsheet."]),
            "{r}"
        );
        assert_eq!(
            r["acNew"],
            serde_json::json!([
                "The file opens in a spreadsheet.",
                "The header row names every column2."
            ]),
            "{r}"
        );
        assert_eq!(r["provesOld"], serde_json::json!(["R-4"]), "{r}");
        assert_eq!(r["provesNew"], serde_json::json!(["R-4", "R-9"]), "{r}");
        assert_eq!(r["same"], "2 fields did not change", "{r}");
        assert_eq!(r["sameKeys"], serde_json::json!(["title", "unit"]), "{r}");
        assert_eq!(
            r["newFields"],
            serde_json::json!(["proves", "text", "title"]),
            "{r}"
        );
        assert_eq!(
            r["newOld"],
            serde_json::json!(["None", "None", "None"]),
            "{r}"
        );
        assert_eq!(r["newVal"], "Send the files by e-mail", "{r}");
        assert_eq!(r["goneFields"], serde_json::json!(["text", "title"]), "{r}");
        assert_eq!(
            (r["goneOld"].as_str(), r["goneNew"].as_str()),
            (Some("Print the report"), Some("None")),
            "{r}"
        );
    }
}

#[test]
fn the_changed_words_are_marked_with_the_revision_number_removed_words_struck_and_the_rest_stays_plain(
) {
    let s = script(
        "const tx = (id, f) => rec(id).querySelector('tr[data-field=\"' + f + '\"] td.am-new .tx');
         const t = tx('U-6', 'text'), a = tx('U-6', 'acceptance'), p = tx('U-6', 'proves');
         const info = (n) => ({ added: words(n.querySelectorAll('mark.tx-w')), removed: words(n.querySelectorAll('del.tx-rm')),
           nums: [...n.querySelectorAll('sup.tx-n')].map(x => x.textContent), cls: [...n.querySelectorAll('mark.tx-w, del.tx-rm')].map(x => x.className),
           revs: [...n.querySelectorAll('[data-rev]')].map(x => x.dataset.rev), marks: n.querySelectorAll('mark, del').length,
           struck: [...n.querySelectorAll('del.tx-rm')].map(x => getComputedStyle(x).textDecorationLine),
           under: [...n.querySelectorAll('mark.tx-w')].map(x => getComputedStyle(x).textDecorationLine) });
         const plain = (n) => { const c = n.cloneNode(true); c.querySelectorAll('mark, del, sup').forEach(x => x.remove()); return c.textContent.replace(/\\s+/g, ' ').trim(); };
         const old = rec('U-6').querySelector('tr[data-field=\"text\"] td.am-old');
         return { text: info(t), textPlain: plain(t), ac: info(a), acItems: [...a.querySelectorAll('li')].map(l => l.querySelectorAll('mark').length),
                  proves: { only: [...p.querySelectorAll('.tx-only')].map(x => x.textContent), cls: [...p.querySelectorAll('.tx-only')].map(x => x.className), marks: p.querySelectorAll('mark, del').length },
                  oldMarks: old.querySelectorAll('mark, del, sup').length, nonText: [...document.querySelectorAll('.am-new mark')].length };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("amendment-filled.json", size, scheme, &s).result;
            assert_eq!(
                r["text"]["added"],
                serde_json::json!(["one", "per month"]),
                "{r}"
            );
            assert_eq!(
                r["text"]["removed"],
                serde_json::json!(["a single"]),
                "{r}"
            );
            assert_eq!(r["text"]["nums"], rep("2", 3), "{r}");
            assert_eq!(r["text"]["revs"], rep("2", 3), "{r}");
            assert_eq!(r["text"]["marks"], 3, "one mark and one number per run of changed words, not per word");
            for c in r["text"]["cls"].as_array().unwrap() {
                assert!(c.as_str().unwrap().contains("tx-r2"), "{r}");
            }
            assert_eq!(r["text"]["struck"], rep("line-through", 1), "{r}");
            assert_eq!(r["text"]["under"], rep("underline", 2), "{r}");
            assert_eq!(
                r["textPlain"], "Writes the report to file and keeps every column",
                "{r}"
            );
            assert_eq!(
                r["ac"]["added"],
                serde_json::json!(["The header row names every column"]),
                "{r}"
            );
            assert_eq!(r["ac"]["removed"], serde_json::json!([]), "{r}");
            assert_eq!(r["acItems"], serde_json::json!([0, 1]), "{r}");
            assert_eq!(
                r["proves"]["only"],
                serde_json::json!(["Changed in revision 2"]),
                "{r}"
            );
            assert!(
                r["proves"]["cls"][0].as_str().unwrap().contains("tx-r2"),
                "{r}"
            );
            assert_eq!(r["proves"]["marks"], 0, "{r}");
            assert_eq!(r["oldMarks"], 0, "{r}");
        }
    }
}

#[test]
fn the_revision_colour_shows_in_both_schemes_and_the_changed_and_new_tags_have_their_own_colours() {
    let s = script(
        "const m = document.querySelector('mark.tx-w'), d = document.querySelector('del.tx-rm');
         const tag = (h) => getComputedStyle(document.querySelector('.am-tag.how-' + h));
         const probe = (bg, fg) => { const x = document.createElement('span'); x.style.cssText = 'background:var(--' + bg + ');color:var(--' + fg + ')'; document.body.appendChild(x); const c = getComputedStyle(x); const o = [c.backgroundColor, c.color]; x.remove(); return o; };
         return { ok: probe('ok-bg', 'ok-fg'), crit: probe('crit-bg', 'crit-fg'), addedCol: [getComputedStyle(m).backgroundColor, getComputedStyle(m).color], removedCol: [getComputedStyle(d).backgroundColor, getComputedStyle(d).color],
                  mark: getComputedStyle(m).backgroundColor, markFg: getComputedStyle(m).color, del: getComputedStyle(d).backgroundColor,
                  changed: [tag('changed').backgroundColor, tag('changed').color], new: [tag('new').backgroundColor, tag('new').color],
                  removed: [tag('removed').backgroundColor, tag('removed').color],
                  plain: getComputedStyle(document.querySelector('td.am-new .tx')).backgroundColor };",
    );
    let mut seen = Vec::new();
    for scheme in SCHEMES {
        let r = run_in("amendment-filled.json", Size::Desktop, scheme, &s).result;
        assert_eq!(r["addedCol"], r["ok"], "added words are green: {r}");
        assert_eq!(r["removedCol"], r["crit"], "removed words are red: {r}");
        assert_ne!(r["ok"], r["crit"], "{r}");
        assert_ne!(r["mark"], "rgba(0, 0, 0, 0)", "{r}");
        assert_ne!(r["mark"], r["plain"], "{r}");
        assert_ne!(r["mark"], r["markFg"], "{r}");
        assert_ne!(r["changed"], r["new"], "{r}");
        assert_ne!(r["new"], r["removed"], "{r}");
        seen.push(r["mark"].clone());
    }
    assert_ne!(seen[0], seen[1], "the mark takes the colour of each scheme");
}

#[test]
fn below_700_px_the_rows_stack_and_each_value_carries_its_column_label_as_text() {
    let s = script(
        "const r = row('U-6', 'text'), o = r.querySelector('td.am-old'), n = r.querySelector('td.am-new');
         const vis = (x) => getComputedStyle(x).display !== 'none';
         const a = o.getBoundingClientRect(), b = n.getBoundingClientRect(), th = r.querySelector('th').getBoundingClientRect();
         return { labels: [...r.querySelectorAll('.am-lab')].map(l => l.textContent), shown: [...r.querySelectorAll('.am-lab')].map(vis),
                  headShown: vis(rec('U-6').querySelector('thead')), stacked: b.top >= a.bottom - 0.5 && Math.abs(a.left - b.left) < 1, nameFirst: a.top >= th.bottom - 0.5,
                  sideBySide: Math.abs(a.top - b.top) < 1 && b.left > a.left, lab: window.getComputedStyle(r.querySelector('.am-lab'), '::before').content };",
    );
    let d = run("amendment-filled.json", Size::Desktop, &s).result;
    assert_eq!(
        d["labels"],
        serde_json::json!(["Approved", "This amendment"]),
        "{d}"
    );
    assert_eq!(d["shown"], serde_json::json!([false, false]), "{d}");
    assert_eq!(
        (
            d["headShown"].as_bool(),
            d["sideBySide"].as_bool(),
            d["stacked"].as_bool()
        ),
        (Some(true), Some(true), Some(false)),
        "{d}"
    );
    for scheme in SCHEMES {
        let p = run_in("amendment-filled.json", Size::Phone, scheme, &s).result;
        assert_eq!(
            p["labels"],
            serde_json::json!(["Approved", "This amendment"]),
            "{p}"
        );
        assert_eq!(p["shown"], serde_json::json!([true, true]), "{p}");
        assert_eq!(
            (
                p["headShown"].as_bool(),
                p["stacked"].as_bool(),
                p["nameFirst"].as_bool()
            ),
            (Some(false), Some(true), Some(true)),
            "{p}"
        );
        assert!(
            p["lab"] == "none" || p["lab"] == "normal",
            "the label is text, not CSS content: {p}"
        );
    }
}

#[test]
fn the_bar_names_the_amendment_its_state_and_title_counts_the_read_records_and_a_key_names_the_three_marks(
) {
    let s = script(
        "const b = document.getElementById('bar'), k = document.getElementById('bar-key');
         const theme = document.getElementById('themebtn'); const before = document.documentElement.getAttribute('data-theme'); theme.click();
         return { id: b.querySelector('.am-bid').textContent, state: b.querySelector('.am-bstate').textContent, title: b.querySelector('.am-btitle').textContent,
                  prog: b.querySelector('#bar-count').textContent, filter: filter().textContent, pressed: filter().getAttribute('aria-pressed'),
                  h: b.getBoundingClientRect().height, sticky: getComputedStyle(b).position, after: document.documentElement.getAttribute('data-theme'), before,
                  key: [...k.querySelectorAll('li')].map(i => i.textContent), keyTitle: k.getAttribute('aria-label'),
                  keyBelow: k.getBoundingClientRect().top >= b.getBoundingClientRect().bottom - 0.5, role: b.getAttribute('role') };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(
            (r["id"].as_str(), r["state"].as_str(), r["title"].as_str()),
            (Some("A-1"), Some("Narrowed"), Some("The report must keep one file for each month, so U-6 changes, U-16 is new and U-9 goes")),
            "{r}"
        );
        assert_eq!(r["prog"], "0 of 6 read", "{r}");
        assert_eq!(
            (r["filter"].as_str(), r["pressed"].as_str()),
            (Some("Unread only"), Some("true")),
            "{r}"
        );
        assert!((r["h"].as_f64().unwrap() - bar_h(size)).abs() < 1.0, "{r}");
        assert_eq!(r["sticky"], "sticky", "{r}");
        assert_ne!(r["before"], r["after"], "{r}");
        assert_eq!(
            r["key"],
            serde_json::json!([
                "UnreadNot read yet",
                "ReadRead, and not changed since",
                "Changed in this revisionRead before, changed since"
            ]),
            "{r}"
        );
        assert_eq!(
            (
                r["keyTitle"].as_str(),
                r["keyBelow"].as_bool(),
                r["role"].as_str()
            ),
            (Some("Key to the marks"), Some(true), Some("region")),
            "{r}"
        );
    }
}

#[test]
fn pressing_read_hides_the_record_at_once_the_next_takes_its_place_the_status_offers_mark_unread_and_it_comes_back_unread(
) {
    let s = script(
        "const t = rec('U-16');
         window.scrollTo(0, 0); await raf(); await raf();
         window.scrollBy(0, t.getBoundingClientRect().top - (bar() + 200)); await raf(); await raf();
         const topBefore = t.getBoundingClientRect().top, y0 = window.scrollY;
         const next = rec('U-1').querySelector('.am-title');
         const nextHead = sec('unchanged').querySelector('.sx-head'); const nextBefore = nextHead.getBoundingClientRect().top;
         const b = toggle('U-16'); b.click(); await new Promise(r => requestAnimationFrame(() => r()));
         const toast = document.getElementById('toast');
         const after = { gone: !shown(t), nextTop: nextHead.getBoundingClientRect().top, y: window.scrollY, toast: toast.textContent, shown: !toast.hidden,
                         btn: toast.querySelector('button').textContent, prog: document.querySelector('#bar-count').textContent,
                         head: sec('changed').querySelector('.sx-counts').textContent, stored: store().marks['changed~U-16'].s,
                         pressed: b.getAttribute('aria-pressed'), name: b.getAttribute('aria-label') };
         toast.querySelector('button').click(); await raf(); await raf();
         const back = { shown: shown(t), pressed: toggle('U-16').getAttribute('aria-pressed'), name: toggle('U-16').getAttribute('aria-label'), mark: t.querySelector('.rd-mark').textContent,
                        stored: Object.keys(store().marks), prog: document.querySelector('#bar-count').textContent };
         // the filter off: a read record stays and a second press marks it unread
         filter().click(); await raf(); await raf();
         toggle('U-2').click(); await raf(); await raf();
         const kept = { shown: shown(rec('U-2')), pressed: toggle('U-2').getAttribute('aria-pressed'), mark: rec('U-2').querySelector('.rd-mark').textContent, name: toggle('U-2').getAttribute('aria-label') };
         toggle('U-2').click(); await raf(); await raf();
         const undone = { pressed: toggle('U-2').getAttribute('aria-pressed'), mark: rec('U-2').querySelector('.rd-mark').textContent, stored: Object.keys(store().marks) };
         return { topBefore, nextBefore, y0, after, back, kept, undone };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        let a = &r["after"];
        assert!(
            (r["topBefore"].as_f64().unwrap() - (bar_h(size) + 200.0)).abs() <= 1.0,
            "{r}"
        );
        assert_eq!(a["gone"], true, "{r}");
        assert!(
            (a["nextTop"].as_f64().unwrap() - r["topBefore"].as_f64().unwrap()).abs() <= 1.0,
            "the next record takes its top: {r}"
        );
        assert_eq!(a["toast"], "U-16 marked readMark unread", "{r}");
        assert_eq!(
            (a["shown"].as_bool(), a["btn"].as_str()),
            (Some(true), Some("Mark unread")),
            "{r}"
        );
        assert_eq!(a["prog"], "1 of 6 read", "{r}");
        assert_eq!(a["head"], "3 records2 unread1 hidden", "{r}");
        assert_eq!(a["stored"], "read", "{r}");
        assert_eq!(
            (a["pressed"].as_str(), a["name"].as_str()),
            (Some("true"), Some("Read U-16")),
            "{r}"
        );
        let b = &r["back"];
        assert_eq!(
            (
                b["shown"].as_bool(),
                b["pressed"].as_str(),
                b["name"].as_str(),
                b["mark"].as_str()
            ),
            (Some(true), Some("false"), Some("Read U-16"), Some("Unread")),
            "{r}"
        );
        assert_eq!(
            (b["stored"].clone(), b["prog"].as_str()),
            (serde_json::json!([]), Some("0 of 6 read")),
            "{r}"
        );
        let k = &r["kept"];
        assert_eq!(
            (
                k["shown"].as_bool(),
                k["pressed"].as_str(),
                k["mark"].as_str(),
                k["name"].as_str()
            ),
            (Some(true), Some("true"), Some("Read"), Some("Read U-2")),
            "{r}"
        );
        assert_eq!(
            r["undone"],
            serde_json::json!({"pressed": "false", "mark": "Unread", "stored": []}),
            "{r}"
        );
    }
}

#[test]
fn the_read_toggle_works_from_the_keyboard_and_focus_moves_to_the_next_toggle_when_a_record_leaves()
{
    let s = script(
        "toggle('U-16').focus();
         await window.bfKey('Enter'); await raf(); await raf();
         const one = { gone: !shown(rec('U-16')), focus: document.activeElement.getAttribute('aria-label') };
         filter().click(); await raf(); await raf();
         const b = toggle('U-3'); b.focus();
         await window.bfKey(' '); await raf(); await raf(); const two = b.getAttribute('aria-pressed');
         await window.bfKey(' '); await raf(); await raf(); const three = b.getAttribute('aria-pressed');
         await window.bfKey('Enter'); await raf(); await raf(); const four = b.getAttribute('aria-pressed');
         const on = getComputedStyle(b).backgroundColor, off = getComputedStyle(toggle('U-2')).backgroundColor;
         return { one, two, three, four, on, off, dark: window.matchMedia('(prefers-color-scheme: dark)').matches };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("amendment-filled.json", size, scheme, &s);
            let v = &r.result;
            assert_eq!(
                v["one"],
                serde_json::json!({"gone": true, "focus": "Read U-1"}),
                "{v}"
            );
            assert_eq!(
                (v["two"].as_str(), v["three"].as_str(), v["four"].as_str()),
                (Some("true"), Some("false"), Some("true")),
                "{v}"
            );
            assert_ne!(v["on"], v["off"], "a pressed toggle looks different: {v}");
            assert_eq!(v["dark"], scheme == Scheme::Dark);
            assert_eq!(r.focused["label"], "Read U-3", "{:?}", r.focused);
        }
    }
}

#[test]
fn mark_all_read_in_the_changed_section_is_named_by_the_section_hides_every_card_and_undo_brings_them_back(
) {
    let s = script(
        "const c = sec('changed'), mk = c.querySelector('.sx-mark'), u = sec('unchanged');
         const label = mk.getAttribute('aria-label'), said = mk.textContent;
         const headTop = c.querySelector('.sx-head').getBoundingClientRect().top, firstTop = rec('U-6').getBoundingClientRect().top, y0 = window.scrollY;
         mk.click(); await raf(); await raf();
         const toast = document.getElementById('toast');
         const after = { cards: [...c.querySelectorAll('.am-rec')].filter(shown).length, toast: toast.textContent, hidden: c.querySelector('.sx-counts').textContent,
                         head: c.querySelector('.sx-head').getBoundingClientRect().top - headTop, firstTop, y0, y: window.scrollY, nextTop: u.querySelector('.sx-head').getBoundingClientRect().top, disabled: mk.getAttribute('aria-disabled'),
                         unchanged: [...u.querySelectorAll('.am-urow')].filter(shown).length, prog: document.querySelector('#bar-count').textContent };
         toast.querySelector('button').click(); await raf(); await raf();
         const undone = { cards: [...c.querySelectorAll('.am-rec')].filter(shown).length, disabled: mk.getAttribute('aria-disabled'), prog: document.querySelector('#bar-count').textContent,
                          stored: Object.keys(store().marks) };
         return { label, said, after, undone, other: u.querySelector('.sx-mark').getAttribute('aria-label') };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["label"], "Mark all read, Changed and new", "{r}");
        assert_eq!(r["said"], "Mark all read", "{r}");
        assert_eq!(r["other"], "Mark all read, Unchanged", "{r}");
        let a = &r["after"];
        assert_eq!(a["cards"], 0, "{r}");
        assert_eq!(
            a["toast"], "3 records marked read in Changed and newUndo",
            "{r}"
        );
        assert_eq!(a["hidden"], "3 records3 hidden", "{r}");
        assert!(
            (a["nextTop"].as_f64().unwrap() - a["firstTop"].as_f64().unwrap()).abs() < 1.0,
            "the next section head takes the first card's top: {r}"
        );
        assert_eq!(a["disabled"], "true", "{r}");
        assert_eq!(a["unchanged"], 3, "{r}");
        assert_eq!(a["prog"], "3 of 6 read", "{r}");
        assert_eq!(
            r["undone"],
            serde_json::json!({"cards": 3, "disabled": "false", "prog": "0 of 6 read", "stored": []}),
            "{r}"
        );
    }
}

#[test]
fn folding_the_unchanged_section_keeps_its_head_its_counts_and_its_place_and_the_fold_is_kept() {
    let s = script(
        "const u = sec('unchanged'), fb = u.querySelector('.sx-fold');
         window.scrollTo(0, 0); await raf(); await raf();
         window.scrollBy(0, u.getBoundingClientRect().top - (bar() + 100)); await raf(); await raf();
         const topBefore = u.querySelector('.sx-head').getBoundingClientRect().top, panelTop = u.getBoundingClientRect().top;
         fb.focus(); fb.click(); await raf(); await raf();
         const folded = { expanded: fb.getAttribute('aria-expanded'), rows: [...u.querySelectorAll('.am-urow')].filter(shown).length,
                          counts: u.querySelector('.sx-counts').textContent, top: u.querySelector('.sx-head').getBoundingClientRect().top - topBefore,
                          stored: JSON.stringify(store().folds), body: u.querySelector('.am-sbody').hidden, mark: !!u.querySelector('.sx-mark') };
         fb.click(); await raf(); await raf();
         return { topBefore, panelTop, folded, open: { expanded: fb.getAttribute('aria-expanded'), rows: [...u.querySelectorAll('.am-urow')].filter(shown).length,
                  stored: store().folds, top: u.querySelector('.sx-head').getBoundingClientRect().top - topBefore } };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s);
        let v = &r.result;
        assert!(
            (v["panelTop"].as_f64().unwrap() - (bar_h(size) + 100.0)).abs() <= 1.0,
            "{v}"
        );
        let f = &v["folded"];
        assert_eq!(
            (
                f["expanded"].as_str(),
                f["rows"].as_u64(),
                f["body"].as_bool(),
                f["mark"].as_bool()
            ),
            (Some("false"), Some(0), Some(true), Some(true)),
            "{v}"
        );
        assert_eq!(f["counts"], "3 records3 unread", "{v}");
        assert!(f["top"].as_f64().unwrap().abs() < 1.0, "{v}");
        assert!(f["stored"].as_str().unwrap().contains("unchanged"), "{v}");
        assert_eq!(v["open"]["expanded"], "true", "{v}");
        assert_eq!(v["open"]["rows"], 3, "{v}");
        assert_eq!(v["open"]["stored"], serde_json::json!({}), "{v}");
        assert!(v["open"]["top"].as_f64().unwrap().abs() < 1.0, "{v}");
        assert_eq!(
            r.focused["class"].as_str().unwrap_or(""),
            "sx-fold",
            "{:?}",
            r.focused
        );
    }
}

#[test]
fn the_page_ends_in_the_fixed_empty_space_and_changes_at_the_end_move_nothing_in_view() {
    let s = script(
        "const end = document.querySelector('.endspace');
         const endH = end.getBoundingClientRect().height, expected = window.innerHeight - bar();
         const u = sec('unchanged'); window.scrollBy(0, u.getBoundingClientRect().bottom - window.innerHeight); await raf(); await raf();
         const seen = () => [...document.querySelectorAll('[data-place]')].filter(n => { const r = n.getBoundingClientRect(); return r.height > 0 && r.bottom > bar() && r.top < window.innerHeight; }).map(n => ({ n, top: n.getBoundingClientRect().top }));
         const check = async (act) => {
           const y = window.scrollY, before = seen(); act(); await new Promise(r => requestAnimationFrame(() => r())); await raf(); await raf();
           const moved = before.filter(x => shown(x.n) && x.n.isConnected && Math.abs(x.n.getBoundingClientRect().top - x.top) > 1.01 && !x.n.hidden).length;
           return { moved, y: window.scrollY - y };
         };
         const steps = [];
         steps.push(await check(() => toggle('U-3').click()));
         steps.push(await check(() => toggle('U-2').click()));
         steps.push(await check(() => u.querySelector('.sx-fold').click()));
         return { endH, expected, steps, aria: end.getAttribute('aria-hidden'), focusable: end.querySelectorAll('a, button, input').length };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert!(
            (r["endH"].as_f64().unwrap() - r["expected"].as_f64().unwrap()).abs() < 1.0,
            "{r}"
        );
        assert_eq!(
            (r["aria"].as_str(), r["focusable"].as_u64()),
            (Some("true"), Some(0))
        );
        for st in r["steps"].as_array().unwrap() {
            assert_eq!(st["moved"], 0, "an element in view moved: {r}");
            assert!(
                st["y"].as_f64().unwrap().abs() < 0.5,
                "the scroll position changed: {r}"
            );
        }
    }
}

#[test]
fn a_record_read_before_its_amendment_version_changed_shows_changed_since_and_stays_in_view_under_the_filter(
) {
    // the page writes the mark itself: press Read on U-6 and U-1, change U-6 in the data, draw the page again
    let s = script(
        "toggle('U-6').click(); await raf(); await raf(); toggle('U-1').click(); await raf(); await raf();
         const written = store().marks;
         const el = document.getElementById('bf-data'), d = JSON.parse(el.textContent);
         d.amendment.changed[0].fields.find(f => f.field === 'proves').new = ['R-4', 'R-9', 'R-10'];
         el.textContent = JSON.stringify(d);
         const html = '<!DOCTYPE html>' + document.documentElement.outerHTML;
         document.open(); document.write(html); document.close();
         await until(() => recs().length > 0 && document.querySelector('#bar-count'), 10000, 'the page is drawn again');
         await raf(); await raf();
         const r = { written: [written['changed~U-6'].s, written['changed~U-6'].at, written['unchanged~U-1'].s],
                     marks: recs().map(x => x.dataset.record + ':' + x.querySelector('.rd-mark').textContent + ':' + shown(x)),
                     pressed: toggle('U-6').getAttribute('aria-pressed'), prog: document.querySelector('#bar-count').textContent,
                     head: sec('changed').querySelector('.sx-counts').textContent, uhead: sec('unchanged').querySelector('.sx-counts').textContent,
                     stored: store().marks['changed~U-6'], proves: [...rec('U-6').querySelectorAll('tr[data-field=\"proves\"] td.am-new li')].map(l => l.textContent) };
         toggle('U-6').click(); await raf(); await raf();
         r.after = { shown: shown(rec('U-6')), stored: store().marks['changed~U-6'].s, toast: document.getElementById('toast').textContent };
         document.querySelector('#toast button').click(); await raf(); await raf();
         r.undone = { shown: shown(rec('U-6')), mark: rec('U-6').querySelector('.rd-mark').textContent, stored: store().marks['changed~U-6'] };
         return r;",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(
            r["written"],
            serde_json::json!(["read", "amendment-A-1", "read"]),
            "{r}"
        );
        assert_eq!(
            r["marks"],
            serde_json::json!([
                "U-6:Changed in this revision:true",
                "U-9:Unread:true",
                "U-16:Unread:true",
                "U-1:Read:false",
                "U-2:Unread:true",
                "U-3:Unread:true"
            ]),
            "{r}"
        );
        assert_eq!(r["pressed"], "false", "{r}");
        assert_eq!(r["prog"], "1 of 6 read", "{r}");
        assert_eq!(r["head"], "3 records3 unread1 changed", "{r}");
        assert_eq!(r["uhead"], "3 records2 unread1 hidden", "{r}");
        assert_eq!(
            r["stored"],
            serde_json::json!({"s": "changed", "at": "amendment-A-1"}),
            "{r}"
        );
        assert_eq!(
            r["proves"],
            serde_json::json!(["R-4", "R-9", "R-10"]),
            "{r}"
        );
        assert_eq!(
            r["after"],
            serde_json::json!({"shown": false, "stored": "read", "toast": "U-6 marked readMark unread"}),
            "{r}"
        );
        assert_eq!(r["undone"]["mark"], "Changed in this revision", "{r}");
    }
}

#[test]
fn an_amendment_with_no_changed_record_says_so_in_one_line_above_the_unchanged_list() {
    let s = script(
        "const none = document.querySelector('.am-none'), list = document.querySelector('.am-list');
         return { none: none.textContent, count: document.querySelectorAll('.am-none').length, above: !!(none.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING),
                  changedSection: !!sec('changed'), order: recs().map(r => r.dataset.record), why: document.getElementById('am-why').querySelector('.tx').textContent,
                  counts: [...document.querySelectorAll('.am-counts li')].map(l => l.textContent), prog: document.querySelector('#bar-count').textContent,
                  h1: document.querySelector('h1').textContent, h: none.getBoundingClientRect().height };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("amendment-empty.json", size, scheme, &s).result;
            assert_eq!(r["none"], "No record changed in this amendment.", "{r}");
            assert_eq!(
                (
                    r["count"].as_u64(),
                    r["above"].as_bool(),
                    r["changedSection"].as_bool()
                ),
                (Some(1), Some(true), Some(false)),
                "{r}"
            );
            assert_eq!(r["order"], serde_json::json!(["U-1", "U-2", "U-3"]), "{r}");
            assert_eq!(r["counts"], serde_json::json!(["3 unchanged"]), "{r}");
            assert_eq!(r["prog"], "0 of 3 read", "{r}");
            assert_eq!(r["h1"], "The wording of the unit notes changed, and no record needed a new version", "{r}");
        }
    }
}

#[test]
fn data_that_breaks_the_contract_shows_the_render_command_and_says_the_marks_are_untouched() {
    let mut d = data("amendment-filled.json");
    d["amendment"]["changed"] = serde_json::json!("not a list");
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("amendment-broken.json");
    std::fs::write(&file, d.to_string()).unwrap();
    let s = script("const m = document.querySelector('.msg'); return { text: m.textContent, b: m.querySelector('b').textContent, recs: recs().length, bar: !!document.querySelector('.am-who') };");
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(
            r["b"], "The amendment data does not follow the page contract",
            "{r}"
        );
        assert_eq!(
            r["text"],
            "The amendment data does not follow the page contractRun bf render amendment A-1 to make the page again. No marks or notes are lost.",
            "{r}"
        );
        assert_eq!(
            (r["recs"].as_u64(), r["bar"].as_bool()),
            (Some(0), Some(false)),
            "{r}"
        );
    }
}

#[test]
fn both_amendment_samples_draw_in_both_schemes_at_both_sizes_without_scrolling_sideways() {
    for name in ["amendment-filled.json", "amendment-empty.json"] {
        for size in BOTH {
            for scheme in SCHEMES {
                let r = run_in(name, size, scheme, &script("return recs().length;"));
                assert!(r.result.as_u64().unwrap() >= 3, "{name}");
            }
        }
    }
}

fn rep(s: &str, n: usize) -> Value {
    Value::Array(vec![Value::String(s.to_string()); n])
}

#[test]
fn the_review_findings_show_as_cards_before_the_changed_records_open_first() {
    let mut d = data("amendment-filled.json");
    d["review"] = serde_json::json!({"parked": false, "round": 1, "max_rounds": 3, "findings": {
        "holding": [{"id": "F-31", "severity": "medium", "title": "Covered by a later check", "outcome": "fixed", "asks": "", "words": "", "action": "Add the check to the plan"}],
        "low": [{"id": "F-12", "severity": "low", "title": "A label reads loosely", "outcome": "open", "asks": "", "words": "", "action": "Reword the label in the record"}]}});
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("amendment-findings.json");
    std::fs::write(&file, d.to_string()).unwrap();
    let s = script(
        "const fb = filter(); if (fb.getAttribute('aria-pressed') === 'true') fb.click();
         await until(() => document.getElementById('F-12'), 5000, 'the cards are drawn');
         const f = sec('review_findings'), low = document.getElementById('F-12'), done = document.getElementById('F-31');
         const ids = [...f.querySelectorAll('.gr-fcard')].map(c => c.id);
         const dot = low.querySelector('[data-read-toggle]');
         const before = dot.getAttribute('aria-pressed');
         low.querySelector('[data-pick=fix]').click();
         await until(() => dot.getAttribute('aria-pressed') === 'true', 3000, 'a pick marks the finding read');
         const add = low.querySelector('.addnote');
         return { ids: ids, first: !!(f.compareDocumentPosition(sec('changed')) & Node.DOCUMENT_POSITION_FOLLOWING),
                  buttons: [...low.querySelectorAll('.picks button')].length, fixedButtons: done.querySelectorAll('.picks button').length,
                  fixedRead: done.querySelector('[data-read-toggle]').getAttribute('aria-pressed'), before: before,
                  addShown: !!add && shown(add), action: low.textContent.includes('Reword the label in the record') };",
    );
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(r["ids"], serde_json::json!(["F-12", "F-31"]), "{r}");
        assert_eq!(r["first"], true, "{r}");
        assert_eq!((r["buttons"].as_u64(), r["fixedButtons"].as_u64()), (Some(3), Some(0)), "{r}");
        assert_eq!((r["before"].as_str(), r["fixedRead"].as_str()), (Some("false"), Some("true")), "{r}");
        assert_eq!((r["addShown"].as_bool(), r["action"].as_bool()), (Some(true), Some(true)), "{r}");
    }
}

#[test]
fn a_changed_record_folds_to_its_title_and_opens_again() {
    let s = script(
        "const card = document.querySelector('[data-record=\"U-6\"]'), b = card.querySelector('.gr-open'), d = document.getElementById(b.getAttribute('aria-controls'));
         const start = [b.getAttribute('aria-expanded'), d.hidden, !!d.querySelector('.am-diff')];
         b.click(); await until(() => d.hidden, 2000, 'the diff folds');
         const folded = [b.getAttribute('aria-expanded'), d.getBoundingClientRect().height];
         b.click(); await until(() => !d.hidden, 2000, 'the diff opens');
         return { start, folded, open: b.getAttribute('aria-expanded'), toggle: !!card.querySelector('[data-read-toggle]') };",
    );
    let v = run("amendment-filled.json", Size::Desktop, &s).result;
    assert_eq!(v["start"], serde_json::json!(["true", false, true]));
    assert_eq!(v["folded"], serde_json::json!(["false", 0]));
    assert_eq!(v["open"], "true");
    assert_eq!(v["toggle"], true);
}

#[test]
fn each_record_offers_a_note_that_opens_with_focus_and_is_kept_with_the_read_marks() {
    let s = script(
        "const at = (id) => ({ add: rec(id).querySelector('.rc-addnote'), box: rec(id).querySelector('.gr-note') });
         const start = ['U-16', 'U-2'].map(id => [!!at(id).add && shown(at(id).add), !!at(id).box && at(id).box.hidden]);
         at('U-16').add.click(); await raf();
         const ta = at('U-16').box.querySelector('.gr-ta');
         const open = [shown(at('U-16').box), document.activeElement === ta, at('U-16').add.hidden, ta.getAttribute('aria-label'), at('U-16').add.getAttribute('aria-label')];
         ta.value = 'check the limit'; ta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
         const kept = store().notes['changed~U-16'];
         ta.value = ''; ta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
         return { start, open, kept, cleared: store().notes['changed~U-16'] === undefined };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["start"], serde_json::json!([[true, true], [true, true]]), "{r}");
        assert_eq!(r["open"][0], true, "{r}");
        assert_eq!(r["open"][1], true, "{r}");
        assert_eq!(r["open"][2], true, "{r}");
        assert_eq!(r["open"][3], "Your note on U-16", "{r}");
        assert_eq!(r["open"][4], "Add a note on U-16", "{r}");
        assert_eq!(r["kept"], "check the limit", "{r}");
        assert_eq!(r["cleared"], true, "{r}");
    }
}

/// A record whose only change is its title shows the change in its head: the removed words struck through and the
/// added words marked with their revision, as the table shows them.
#[test]
fn a_record_whose_only_change_is_its_title_shows_the_title_change_in_its_head() {
    let mut d = data("amendment-filled.json");
    let e = &mut d["amendment"]["changed"][0];
    e["title"] = serde_json::json!("Export each month");
    e["fields"] = serde_json::json!([{"field": "title", "old": "Export the report", "new": "Export each month", "changed": true, "changes": [
        {"field": "title", "kind": "removed", "revision": 2, "index": 1, "word": "the"},
        {"field": "title", "kind": "removed", "revision": 2, "index": 1, "word": "report"},
        {"field": "title", "kind": "added", "revision": 2, "index": 1, "word": "each"},
        {"field": "title", "kind": "added", "revision": 2, "index": 2, "word": "month"}
    ]}]);
    let id = e["id"].as_str().unwrap().to_string();
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("amendment-title.json");
    std::fs::write(&file, d.to_string()).unwrap();
    let s = script(&format!(
        "const h = rec('{id}').querySelector('.am-name');
         return {{ dels: [...h.querySelectorAll('del.tx-rm')].map(x => [x.textContent, x.dataset.rev]), marks: [...h.querySelectorAll('mark.tx-w')].map(x => [x.textContent, x.dataset.rev]),
                   left: rec('{id}').querySelectorAll('[data-left-out]').length }};"
    ));
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(r["dels"], serde_json::json!([["the report2", "2"]]), "{r}");
        assert_eq!(r["marks"], serde_json::json!([["each month2", "2"]]), "{r}");
        assert_eq!(r["left"], 0, "the table shows the title too, so no note is needed: {r}");
    }
}
