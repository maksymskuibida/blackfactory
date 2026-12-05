//! U-27, C-10, R-8, R-32, S-6: the amendment page says what you decide and why the amendment exists, then what changes
//! (one sentence for each changed record, its old and new words behind a fold) and what is not affected (one group).
//! Every item has one read mark and one note. The page is drawn in a headless Chrome at both sizes and in both colour schemes.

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
    const cards = () => [...document.querySelectorAll('.am-card[data-record][data-how]')];
    const rec = (id) => document.querySelector('[data-record=\"' + id + '\"]');
    const toggle = (id) => rec(id).querySelector('[data-read-toggle]');
    const fold = (id) => rec(id).querySelector('.am-link[aria-controls]');
    const detail = (id) => document.getElementById(fold(id).getAttribute('aria-controls'));
    const store = () => JSON.parse(localStorage.getItem('bf:purpose:amendment-A-1') || 'null');
    const shown = (n) => !n.hidden && n.getBoundingClientRect().height > 0;
    const count = () => document.querySelector('#bar-count').textContent;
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

fn rep(s: &str, n: usize) -> Value {
    Value::Array(vec![Value::String(s.to_string()); n])
}

const TITLE: &str =
    "The report must keep one file for each month, so U-6 changes, U-16 is new and U-9 goes";

#[test]
fn the_head_gives_the_title_the_status_in_plain_words_and_one_sentence_that_counts_the_change() {
    let d = data("amendment-filled.json");
    let s = script(
        "return { h1: document.querySelector('h1').textContent, doc: document.title, lede: document.querySelector('.lede').textContent,
                  status: document.querySelector('.status').textContent, facts: document.querySelectorAll('.facts').length,
                  order: ['am-decide', 'am-why', 'am-sec-changed', 'am-sec-unchanged'].map(id => document.getElementById(id)).map((n, i, all) =>
                    !!n && (i === 0 || !!(all[i - 1].compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING))) };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["h1"], d["page"]["title"], "{r}");
        assert_eq!(r["h1"], TITLE, "{r}");
        assert_eq!(r["doc"], format!("{TITLE} \u{b7} Black Factory"), "{r}");
        assert_eq!(
            r["lede"],
            "This change touches 3 approved records: 1 changed, 1 new, 1 removed. 3 more records are in the set and stay as they are.",
            "{r}"
        );
        assert_eq!(r["status"], "Waiting for you", "{r}");
        assert_eq!(r["facts"], 0, "{r}");
        assert_eq!(r["order"], serde_json::json!([true, true, true, true]), "{r}");
    }
}

#[test]
fn the_page_says_what_you_decide_where_the_decision_is_given_and_counts_the_read_items() {
    let s = script(
        "const d = document.getElementById('am-decide'), b = document.getElementById('bar');
         return { h2: d.querySelector('h2').textContent, sents: [...d.querySelectorAll('.am-sent')].map(p => p.textContent),
                  meter: d.querySelector('.am-meter b').textContent, bar: count(), add: d.querySelector('.rc-addnote').getAttribute('aria-label'),
                  id: b.querySelector('.am-bid').textContent, state: b.querySelector('.am-bstate').textContent, title: b.querySelector('.am-btitle').textContent,
                  h: b.getBoundingClientRect().height, sticky: getComputedStyle(b).position, role: b.getAttribute('role'),
                  filter: !!document.querySelector('.rd-filter'), key: !!document.getElementById('bar-key') };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["h2"], "What you decide", "{r}");
        assert_eq!(
            r["sents"],
            serde_json::json!([
                "Approve this change to the approved records, or tell the chat what to fix.",
                "Read the 5 items below. Your marks and notes are saved. You give the decision itself in the chat."
            ]),
            "{r}"
        );
        assert_eq!((r["meter"].as_str(), r["bar"].as_str()), (Some("0 of 5 read"), Some("0 of 5 read")), "{r}");
        assert_eq!(r["add"], "Add a note on What you decide", "{r}");
        assert_eq!(
            (r["id"].as_str(), r["state"].as_str(), r["title"].as_str()),
            (Some("A-1"), Some("Waiting for you"), Some(TITLE)),
            "{r}"
        );
        assert!((r["h"].as_f64().unwrap() - bar_h(size)).abs() < 1.0, "{r}");
        assert_eq!((r["sticky"].as_str(), r["role"].as_str()), (Some("sticky"), Some("region")), "{r}");
        assert_eq!((r["filter"].as_bool(), r["key"].as_bool()), (Some(false), Some(false)), "{r}");
    }
}

#[test]
fn each_changed_record_is_one_card_with_one_sentence_a_tag_and_one_read_mark() {
    let s = script(
        "return { order: cards().map(c => c.dataset.record), how: cards().map(c => c.dataset.how),
                  tags: cards().map(c => c.querySelector('.am-tag').textContent),
                  sents: cards().map(c => c.querySelector('.am-sent').textContent),
                  fields: cards().map(c => [...c.querySelectorAll('.am-fields code')].map(x => x.textContent)),
                  toggles: [...document.querySelectorAll('[data-read-toggle]')].map(b => b.getAttribute('aria-label')),
                  pressed: [...document.querySelectorAll('[data-read-toggle]')].map(b => b.getAttribute('aria-pressed')),
                  words: [...document.querySelectorAll('[data-read-toggle]')].map(b => b.textContent.trim()),
                  heads: [...document.querySelectorAll('.am-sechead h2')].map(h => h.textContent),
                  counts: [...document.querySelectorAll('.am-sechead span')].map(h => h.textContent),
                  group: document.querySelector('#am-unchanged h3').textContent, groupSent: document.querySelector('#am-unchanged .am-sent').textContent };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["order"], serde_json::json!(["U-6", "U-9", "U-16"]), "{r}");
        assert_eq!(r["how"], serde_json::json!(["changed", "removed", "new"]), "{r}");
        assert_eq!(r["tags"], serde_json::json!(["Changed", "Removed", "New"]), "{r}");
        assert_eq!(
            r["sents"],
            serde_json::json!([
                "Now reads: Writes the report to one file per month and keeps every column",
                "Removed. It read: Prints the report on one page",
                "Added. It reads: Sends the monthly files to the address the person gave"
            ]),
            "{r}"
        );
        assert_eq!(r["fields"], serde_json::json!([["acceptance", "proves", "text"], [], []]), "{r}");
        assert_eq!(
            r["toggles"],
            serde_json::json!(["Read Why", "Read U-6", "Read U-9", "Read U-16", "Read What is not affected"]),
            "{r}"
        );
        assert_eq!(r["pressed"], rep("false", 5), "{r}");
        assert_eq!(r["words"], rep("Mark read", 5), "{r}");
        assert_eq!(r["heads"], serde_json::json!(["What changes", "What is not affected"]), "{r}");
        assert_eq!(r["counts"], serde_json::json!(["3 records", "3 records"]), "{r}");
        assert_eq!(r["group"], "3 records stay as approved", "{r}");
        assert_eq!(r["groupSent"], "U-1, U-2, U-3 are in the same set, and nothing in them changes.", "{r}");
    }
}

#[test]
fn the_old_and_new_words_sit_behind_a_fold_and_only_the_first_changed_record_starts_open() {
    let s = script(
        "const start = ['U-6', 'U-9', 'U-16'].map(id => [fold(id).getAttribute('aria-expanded'), fold(id).textContent, detail(id).hidden]);
         const d6 = detail('U-6');
         const six = { fields: [...d6.querySelectorAll('.am-fld')].map(f => f.dataset.field), dels: [...d6.querySelectorAll('del.tx-rm')].map(x => x.textContent.replace(/[0-9]+$/, '')),
                       marks: [...d6.querySelectorAll('mark.tx-w')].map(x => x.textContent.replace(/[0-9]+$/, '')),
                       legend: d6.querySelector('.am-legend').textContent, titleRow: !!d6.querySelector('[data-field=\"title\"]') };
         fold('U-9').click(); await until(() => !detail('U-9').hidden, 2000, 'the removed record opens');
         fold('U-16').click(); await until(() => !detail('U-16').hidden, 2000, 'the new record opens');
         const gone = [...detail('U-9').querySelectorAll('.am-fld')].map(f => [f.dataset.field, !!f.querySelector('.am-gone'), f.textContent.slice(f.dataset.field.length)]);
         const added = [...detail('U-16').querySelectorAll('.am-fld')].map(f => [f.dataset.field, !!f.querySelector('.am-added')]);
         const labels = ['U-9', 'U-16'].map(id => fold(id).textContent);
         fold('U-6').click(); await until(() => detail('U-6').hidden, 2000, 'the changed record folds');
         const folded = [fold('U-6').getAttribute('aria-expanded'), fold('U-6').textContent, detail('U-6').getBoundingClientRect().height];
         return { start, six, gone, added, labels, folded, kept: store().folds['changed~U-6'], keptOpen: store().folds['changed~U-9'] };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(
            r["start"],
            serde_json::json!([
                ["true", "Hide the detail", false],
                ["false", "Show what goes", true],
                ["false", "Show what is added", true]
            ]),
            "{r}"
        );
        assert_eq!(r["six"]["fields"], serde_json::json!(["acceptance", "proves", "text"]), "{r}");
        assert_eq!(r["six"]["dels"], serde_json::json!(["a single"]), "{r}");
        assert!(r["six"]["marks"].as_array().unwrap().iter().any(|m| m == "one"), "{r}");
        assert_eq!(
            r["six"]["legend"],
            "Struck words are removed. Marked words are new. 2 fields did not change.",
            "{r}"
        );
        assert_eq!(r["six"]["titleRow"], false, "a field that did not change is not listed: {r}");
        assert_eq!(
            r["gone"],
            serde_json::json!([["text", true, "Prints the report on one page"], ["title", true, "Print the report"]]),
            "{r}"
        );
        assert_eq!(
            r["added"],
            serde_json::json!([["proves", true], ["text", true], ["title", true]]),
            "{r}"
        );
        assert_eq!(r["labels"], serde_json::json!(["Hide the detail", "Hide the detail"]), "{r}");
        assert_eq!(r["folded"], serde_json::json!(["false", "Show old and new", 0]), "{r}");
        assert_eq!(r["kept"], serde_json::json!({"o": 0}), "{r}");
        assert_eq!(r["keptOpen"], serde_json::json!({"o": 1}), "{r}");
    }
}

#[test]
fn pressing_read_marks_the_item_read_in_place_counts_it_and_keeps_it_for_the_viewer() {
    let s = script(
        "const before = [count(), shown(rec('U-6'))];
         toggle('U-6').click(); await until(() => toggle('U-6').getAttribute('aria-pressed') === 'true', 3000, 'U-6 is read');
         const one = { word: toggle('U-6').textContent.trim(), bar: count(), meter: document.querySelector('#am-decide .am-meter b').textContent,
                       shown: shown(rec('U-6')), stored: store().marks['changed~U-6'].s, others: toggle('U-9').getAttribute('aria-pressed') };
         toggle('U-9').focus(); await window.bfKey('Enter'); await until(() => toggle('U-9').getAttribute('aria-pressed') === 'true', 3000, 'Enter reads U-9');
         toggle('U-16').focus(); await window.bfKey(' '); await until(() => toggle('U-16').getAttribute('aria-pressed') === 'true', 3000, 'Space reads U-16');
         const three = count();
         toggle('U-6').click(); await until(() => toggle('U-6').getAttribute('aria-pressed') === 'false', 3000, 'U-6 is unread again');
         const back = { word: toggle('U-6').textContent.trim(), bar: count(), stored: store().marks['changed~U-6'] === undefined };
         const on = getComputedStyle(toggle('U-9')).backgroundColor, off = getComputedStyle(toggle('U-6')).backgroundColor;
         return { before, one, three, back, on, off, focus: document.activeElement.getAttribute('aria-label') };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("amendment-filled.json", size, scheme, &s).result;
            assert_eq!(r["before"], serde_json::json!(["0 of 5 read", true]), "{r}");
            assert_eq!(
                r["one"],
                serde_json::json!({"word": "Read", "bar": "1 of 5 read", "meter": "1 of 5 read", "shown": true, "stored": "read", "others": "false"}),
                "{r}"
            );
            assert_eq!(r["three"], "3 of 5 read", "{r}");
            assert_eq!(r["back"], serde_json::json!({"word": "Mark read", "bar": "2 of 5 read", "stored": true}), "{r}");
            assert_ne!(r["on"], r["off"], "a read item looks different: {r}");
        }
    }
}

#[test]
fn the_reason_and_the_group_of_unaffected_records_each_have_their_own_mark_and_the_group_opens_to_its_records() {
    let s = script(
        "toggle('why').click(); await until(() => toggle('why').getAttribute('aria-pressed') === 'true', 3000, 'why is read');
         toggle('unchanged').click(); await until(() => toggle('unchanged').getAttribute('aria-pressed') === 'true', 3000, 'the group is read');
         const g = rec('unchanged'), f = fold('unchanged'), d = detail('unchanged');
         const closed = [f.getAttribute('aria-expanded'), f.textContent, d.hidden];
         f.click(); await until(() => !d.hidden, 2000, 'the group opens');
         return { bar: count(), marks: Object.keys(store().marks).sort(), closed, rows: [...d.querySelectorAll('.am-fld')].map(x => x.textContent),
                  why: document.querySelector('#am-why .am-sent').textContent };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["bar"], "2 of 5 read", "{r}");
        assert_eq!(r["marks"], serde_json::json!(["unchanged~group", "why~A-1"]), "{r}");
        assert_eq!(r["closed"], serde_json::json!(["false", "Show the 3 records", true]), "{r}");
        assert_eq!(
            r["rows"],
            serde_json::json!([
                "U-1Read the sales tableReads the rows of the sales table.",
                "U-2Show the totalsShows the total of each month.",
                "U-3Draw the chartDraws one bar for each month."
            ]),
            "{r}"
        );
        assert_eq!(r["why"], data("amendment-filled.json")["amendment"]["reason"], "{r}");
    }
}

#[test]
fn every_item_offers_a_note_that_opens_with_focus_and_is_kept_with_the_read_marks() {
    let s = script(
        "const at = (id) => ({ add: rec(id).querySelector('.rc-addnote'), box: rec(id).querySelector('.gr-note') });
         const start = ['U-16', 'why', 'unchanged'].map(id => [!!at(id).add && shown(at(id).add), !!at(id).box && at(id).box.hidden]);
         at('U-16').add.click(); await raf();
         const ta = at('U-16').box.querySelector('.gr-ta');
         const open = [shown(at('U-16').box), document.activeElement === ta, at('U-16').add.hidden, ta.getAttribute('aria-label'), at('U-16').add.getAttribute('aria-label')];
         ta.value = 'check the limit'; ta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
         const kept = store().notes['changed~U-16'];
         ta.value = ''; ta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
         const dec = document.querySelector('#am-decide .rc-addnote'); dec.click(); await raf();
         const dta = document.querySelector('#am-decide .gr-ta'); dta.value = 'all of it'; dta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
         return { start, open, kept, cleared: store().notes['changed~U-16'] === undefined, whole: store().notes['decide~A-1'] };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["start"], serde_json::json!([[true, true], [true, true], [true, true]]), "{r}");
        assert_eq!(r["open"], serde_json::json!([true, true, true, "Your note on U-16", "Add a note on U-16"]), "{r}");
        assert_eq!(r["kept"], "check the limit", "{r}");
        assert_eq!(r["cleared"], true, "{r}");
        assert_eq!(r["whole"], "all of it", "{r}");
    }
}

#[test]
fn a_record_read_before_its_amendment_version_changed_shows_changed_since() {
    // the page writes the mark itself: press Read on U-6 and on the group, change U-6 in the data, draw the page again
    let s = script(
        "toggle('U-6').click(); await raf(); await raf(); toggle('unchanged').click(); await raf(); await raf();
         const written = store().marks;
         const el = document.getElementById('bf-data'), d = JSON.parse(el.textContent);
         d.amendment.changed[0].fields.find(f => f.field === 'proves').new = ['R-4', 'R-9', 'R-10'];
         el.textContent = JSON.stringify(d);
         const html = '<!DOCTYPE html>' + document.documentElement.outerHTML;
         document.open(); document.write(html); document.close();
         await until(() => cards().length > 0 && document.querySelector('#bar-count'), 10000, 'the page is drawn again');
         await raf(); await raf();
         return { written: [written['changed~U-6'].s, written['changed~U-6'].at, written['unchanged~group'].s],
                  chip: rec('U-6').querySelector('.rd-mark').textContent, others: ['U-9', 'U-16'].map(id => !!rec(id).querySelector('.rd-mark')),
                  pressed: [toggle('U-6').getAttribute('aria-pressed'), toggle('unchanged').getAttribute('aria-pressed')], bar: count(),
                  stored: store().marks['changed~U-6'], proves: [...detail('U-6').querySelectorAll('[data-field=\"proves\"] li')].map(l => l.textContent) };",
    );
    for size in BOTH {
        let r = run("amendment-filled.json", size, &s).result;
        assert_eq!(r["written"], serde_json::json!(["read", "amendment-A-1", "read"]), "{r}");
        assert_eq!(r["chip"], "Changed in this revision", "{r}");
        assert_eq!(r["others"], serde_json::json!([false, false]), "{r}");
        assert_eq!(r["pressed"], serde_json::json!(["false", "true"]), "{r}");
        assert_eq!(r["bar"], "1 of 5 read", "{r}");
        assert_eq!(r["stored"], serde_json::json!({"s": "changed", "at": "amendment-A-1"}), "{r}");
        assert_eq!(r["proves"], serde_json::json!(["R-4", "R-9", "R-10"]), "{r}");
    }
}

#[test]
fn an_amendment_with_no_changed_record_says_so_in_one_line_and_asks_for_two_reads() {
    let s = script(
        "const none = document.querySelector('.am-none');
         return { none: none.textContent, count: document.querySelectorAll('.am-none').length, cards: cards().length, lede: !!document.querySelector('.lede'),
                  toggles: [...document.querySelectorAll('[data-read-toggle]')].map(b => b.getAttribute('aria-label')), prog: count(),
                  group: document.querySelector('#am-unchanged h3').textContent, h1: document.querySelector('h1').textContent };",
    );
    for size in BOTH {
        for scheme in SCHEMES {
            let r = run_in("amendment-empty.json", size, scheme, &s).result;
            assert_eq!(r["none"], "No record changed in this amendment.", "{r}");
            assert_eq!((r["count"].as_u64(), r["cards"].as_u64(), r["lede"].as_bool()), (Some(1), Some(0), Some(false)), "{r}");
            assert_eq!(r["toggles"], serde_json::json!(["Read Why", "Read What is not affected"]), "{r}");
            assert_eq!(r["prog"], "0 of 2 read", "{r}");
            assert_eq!(r["group"], "3 records stay as approved", "{r}");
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
    let s = script("const m = document.querySelector('.msg'); return { text: m.textContent, b: m.querySelector('b').textContent, recs: cards().length, bar: !!document.querySelector('.am-who') };");
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(r["b"], "The amendment data does not follow the page contract", "{r}");
        assert_eq!(
            r["text"],
            "The amendment data does not follow the page contractRun bf render amendment A-1 to make the page again. No marks or notes are lost.",
            "{r}"
        );
        assert_eq!((r["recs"].as_u64(), r["bar"].as_bool()), (Some(0), Some(false)), "{r}");
    }
}

#[test]
fn both_amendment_samples_draw_in_both_schemes_at_both_sizes_without_scrolling_sideways() {
    for name in ["amendment-filled.json", "amendment-empty.json"] {
        for size in BOTH {
            for scheme in SCHEMES {
                let r = run_in(name, size, scheme, &script("return document.querySelectorAll('[data-read-toggle]').length;"));
                assert!(r.result.as_u64().unwrap() >= 2, "{name}");
            }
        }
    }
}

#[test]
fn the_review_findings_show_as_cards_before_the_changed_records_and_stay_on_the_page_when_read() {
    let mut d = data("amendment-filled.json");
    d["review"] = serde_json::json!({"parked": false, "round": 1, "max_rounds": 3, "findings": {
        "holding": [{"id": "F-31", "severity": "medium", "title": "Covered by a later check", "outcome": "fixed", "asks": "", "words": "", "action": "Add the check to the plan"}],
        "low": [{"id": "F-12", "severity": "low", "title": "A label reads loosely", "outcome": "open", "asks": "", "words": "", "action": "Reword the label in the record"}]}});
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("amendment-findings.json");
    std::fs::write(&file, d.to_string()).unwrap();
    let s = script(
        "await until(() => document.getElementById('F-12'), 5000, 'the cards are drawn');
         const f = document.getElementById('am-sec-review_findings'), low = document.getElementById('F-12'), done = document.getElementById('F-31');
         const ids = [...f.querySelectorAll('.gr-fcard')].map(c => c.id);
         const dot = low.querySelector('[data-read-toggle]');
         const before = [dot.getAttribute('aria-pressed'), count()];
         low.querySelector('[data-pick=fix]').click();
         await until(() => dot.getAttribute('aria-pressed') === 'true', 3000, 'a pick marks the finding read');
         const add = low.querySelector('.addnote');
         return { ids: ids, first: !!(f.compareDocumentPosition(document.getElementById('am-sec-changed')) & Node.DOCUMENT_POSITION_FOLLOWING),
                  buttons: [...low.querySelectorAll('.picks button')].length, fixedButtons: done.querySelectorAll('.picks button').length,
                  fixedRead: done.querySelector('[data-read-toggle]').getAttribute('aria-pressed'), before: before, after: count(), stays: shown(low),
                  addShown: !!add && shown(add), action: low.textContent.includes('Reword the label in the record') };",
    );
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(r["ids"], serde_json::json!(["F-12", "F-31"]), "{r}");
        assert_eq!(r["first"], true, "{r}");
        assert_eq!((r["buttons"].as_u64(), r["fixedButtons"].as_u64()), (Some(3), Some(0)), "{r}");
        assert_eq!(r["before"], serde_json::json!(["false", "1 of 7 read"]), "{r}");
        assert_eq!((r["after"].as_str(), r["fixedRead"].as_str(), r["stays"].as_bool()), (Some("2 of 7 read"), Some("true"), Some(true)), "{r}");
        assert_eq!((r["addShown"].as_bool(), r["action"].as_bool()), (Some(true), Some(true)), "{r}");
    }
}

/// A record whose only change is its title shows the change in its head: the removed words struck through and the
/// added words marked with their revision.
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
                   left: rec('{id}').querySelectorAll('[data-left-out]').length, sent: rec('{id}').querySelector('.am-sent').textContent }};"
    ));
    for size in BOTH {
        let r = run_path(&file, size, Scheme::Light, &s).result;
        assert_eq!(r["dels"], serde_json::json!([["the report2", "2"]]), "{r}");
        assert_eq!(r["marks"], serde_json::json!([["each month2", "2"]]), "{r}");
        assert_eq!(r["left"], 0, "the title shows the change, so no note is needed: {r}");
        assert_eq!(r["sent"], "Changed: title", "a record with no text field says which fields changed: {r}");
    }
}

/// The counts of the page (the head sentence, the meters, the section heads) each stand in a text of their own: read with
/// a separator between the texts, no two counts run together, as in "3 records3 records".
#[test]
fn no_two_counts_of_the_page_run_together_in_its_text() {
    let s = script(
        "const w = document.createTreeWalker(document.getElementById('app'), NodeFilter.SHOW_TEXT), parts = [];
         for (let n = w.nextNode(); n; n = w.nextNode()) { const t = n.textContent.trim(); if (t) parts.push(t); }
         const words = '(?:records?|read|changed|new|removed|more|fields? did not change)';
         const glued = parts.join(' | ').match(new RegExp('\\\\b\\\\d+ ' + words + '\\\\d', 'g')) || [];
         const counts = parts.filter(t => new RegExp('^\\\\d+ ' + words).test(t) || new RegExp('^\\\\d+ of \\\\d+ read').test(t));
         return { glued, counts: counts.length };",
    );
    for name in ["amendment-filled.json", "amendment-empty.json"] {
        for size in BOTH {
            let r = run(name, size, &s).result;
            assert_eq!(r["glued"], serde_json::json!([]), "{name}: {r}");
            assert!(r["counts"].as_u64().unwrap() >= 3, "{name}: the counts were not found: {r}");
        }
    }
}
