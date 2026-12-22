//! U-26, C-9, R-12, S-5, D-20, D-27, D-28, D-35, TH-4: the question page part draws one stage's or one unit's
//! questions, each answered or unanswered, with Other last, an optional note, Clear answer and Restore. Every page
//! is drawn in a headless Chrome at 1280 by 800 and 390 by 844, with a sample store in place of the artifact database.

mod common;
use common::browser::*;
use common::Fx;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

fn sample(name: &str) -> PathBuf {
    views().join("samples").join(name)
}

fn strings() -> Value {
    serde_json::from_str(&fs::read_to_string(views().join("contract/strings.json")).unwrap())
        .unwrap()
}

fn word(key: &str) -> String {
    strings()[key]
        .as_str()
        .unwrap_or_else(|| panic!("no string {key}"))
        .to_string()
}

/// A sample store: the page's own `window.claude` with an in-memory `db` and a `user`, readable as `window.__store`.
const STORE: &str = r#"
(function () {
  var store = window.__seed ? JSON.parse(JSON.stringify(window.__seed)) : {}, subs = [];
  function clone(x) { return JSON.parse(JSON.stringify(x)); }
  function snap(p) { var d = store[p]; return { id: p.split('/').pop(), exists: !!d, data: function () { return d ? clone(d) : undefined; }, metadata: { fromCache: false, hasPendingWrites: false } }; }
  function notify(p) { setTimeout(function () { subs.slice().forEach(function (s) { if (s.m(p)) s.f(); }); }, 0); }
  function doc(p) {
    return {
      id: p.split('/').pop(), path: p,
      set: function (d) { store[p] = clone(d); notify(p); return Promise.resolve(); },
      onSnapshot: function (f) { var s = { m: function (x) { return x === p; }, f: function () { f(snap(p)); } }; subs.push(s); setTimeout(s.f, 0); return function () { }; }
    };
  }
  function coll(p) {
    function q() { var docs = Object.keys(store).filter(function (k) { return k.indexOf(p + '/') === 0 && k.split('/').length === p.split('/').length + 1; }).map(snap); return { docs: docs, size: docs.length, metadata: { fromCache: false, hasPendingWrites: false } }; }
    return { doc: function (i) { return doc(p + '/' + i); }, onSnapshot: function (f) { var s = { m: function (x) { return x.indexOf(p + '/') === 0; }, f: function () { f(q()); } }; subs.push(s); setTimeout(s.f, 0); return function () { }; } };
  }
  var db = { doc: doc, collection: coll }, user = { id: function () { return Promise.resolve('u1'); } };
  window.__store = { dump: function () { return clone(store); } };
  window.claude = { use: function (n) { return Promise.resolve(n === 'db' ? db : n === 'user' ? user : null); } };
})();
"#;

/// Helpers every script uses: the question by ID, its mark, the count, the page's own storage and the copied answers.
const HELP: &str = r#"
const raf = () => new Promise(r => requestAnimationFrame(() => r()));
const Qs = id => document.getElementById('q-' + id);
const word = id => Qs(id).querySelector('.aword').textContent.trim();
const sent = id => { const t = Qs(id).querySelector('.notsent'); return !!t && !t.hidden; };
const cnt = () => document.getElementById('bar-count').textContent;
const inp = (id, v) => Qs(id).querySelector('input[value="' + v + '"]');
const act = el => { el.focus({ preventScroll: true }); el.click(); };
const type = (ta, v) => { ta.focus(); ta.value = v; ta.dispatchEvent(new Event('input', { bubbles: true })); };
const own = id => Qs(id).querySelector('.own');
const vis = el => !!el && el.getClientRects().length > 0;
const stored = () => { const k = Object.keys(localStorage).find(k => /:answers$/.test(k)); return k ? JSON.parse(localStorage.getItem(k)) : {}; };
const copy = () => { const t = document.getElementById('q-dock').getAttribute('data-copy'); return t ? JSON.parse(t) : {}; };
const flt = () => document.getElementById('q-flt');
const toast = () => document.getElementById('toast');
const toastOn = () => !toast().hidden;
const outOf = id => { flt().focus(); Qs(id).dispatchEvent(new Event('mouseleave')); };
const into = id => Qs(id).dispatchEvent(new Event('mouseenter'));
const doc = id => window.__store.dump()['answers/' + id];
const gone = id => Qs(id).hidden;
const hid = () => document.querySelector('#bar-hidden > span').textContent;
const noteBox = id => Qs(id).querySelector('.q-note');
const addNote = id => Qs(id).querySelector('.addnote');
const clearBtn = id => Qs(id).querySelector('.clearbtn');
const top = id => Qs(id).getBoundingClientRect().top;
const barH = () => document.getElementById('bar').getBoundingClientRect().height;
const until = (cond, ms, what) => new Promise((res, rej) => {
  const t0 = performance.now();
  const step = () => {
    let v; try { v = cond(); } catch (e) { rej(e); return; }
    if (v) res(true);
    else if (performance.now() - t0 > ms) rej(new Error('gave up after ' + ms + ' ms waiting for: ' + (what || String(cond))));
    else requestAnimationFrame(step);
  };
  step();
});
const holds = (inv, ms, what) => { const t0 = performance.now(); return until(() => { if (!inv()) throw new Error('did not hold for ' + ms + ' ms: ' + what); return performance.now() - t0 >= ms; }, ms + 10000, what); };
const OPENED_ON = flt() ? flt().getAttribute('aria-pressed') : null;
const OPENED = { pressed: OPENED_ON, shown: [...document.querySelectorAll('.q')].filter(q => !q.hidden).map(q => q.id),
                 done: !!document.getElementById('q-done') && !document.getElementById('q-done').hidden };
// The page opens with the filter on (the_page_opens_with_unanswered_only_on). Every other test starts from every question
// shown and turns the filter on itself, so the filter goes off here first.
if (OPENED_ON === 'true') flt().click();
"#;

fn script(body: &str) -> String {
    format!(
        "const STR = {};\nconst L = (k, v) => (STR[k] || '').replace(/\\{{(\\w+)\\}}/g, (m, n) => v[n]);\n{HELP}\n{body}",
        strings()
    )
}

fn run_at(path: &Path, size: Size, scheme: Scheme, init: &str, body: &str) -> PageRun {
    let init = format!("{STORE}\n{init}");
    let r = run_sample_init(path, size, scheme, "", false, &init, &script(body));
    assert!(r.errors.is_empty(), "{}: {:?}", path.display(), r.errors);
    assert!(
        r.blocked
            .iter()
            .all(|u| u.starts_with("https://fonts.googleapis.com/")),
        "{:?}",
        r.blocked
    );
    assert!(!r.scrolls_sideways(), "{}: {}", path.display(), r.scroll);
    r
}

fn run(name: &str, size: Size, body: &str) -> PageRun {
    run_at(&sample(name), size, Scheme::Light, "", body)
}

macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[test]
            fn desktop() {
                super::$name(Size::Desktop)
            }
            #[test]
            fn phone() {
                super::$name(Size::Phone)
            }
        }
    };
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}

// ---------------------------------------------------------------------------------------------- what the page draws

/// A stage or unit page drawn from the engine's own page data holds only its questions.
fn engine_pages_hold_only_their_own_questions(size: Size) {
    let fx = Fx::tiny_project();
    let f = fx.root.join(".bf").join("q.json");
    fs::create_dir_all(fx.root.join(".bf")).unwrap();
    let opts = json!([{"key": "A", "text": "Yes"}, {"key": "B", "text": "No"}]);
    fs::write(
        &f,
        json!([
            {"title": "Arch one", "kind": "single", "stage": "architecture", "options": opts},
            {"title": "UI one", "kind": "multi", "stage": "ui", "options": opts},
            {"title": "Arch two", "kind": "text", "stage": "architecture"}
        ])
        .to_string(),
    )
    .unwrap();
    fx.must(&["ask", "--file", f.to_str().unwrap()]);
    fx.must(&["ask", "--unit", "U-1", "--title", "Mine"]);
    fx.must(&["ask", "--unit", "U-2", "--title", "Not mine"]);
    for (arg, titles) in [
        ("architecture", vec!["Arch one", "Arch two"]),
        ("U-1", vec!["Mine"]),
    ] {
        let v = fx.must(&["view", "questions", arg, "--json"]).json();
        let p = fx.root.join(".bf").join(format!("page-{arg}.json"));
        fs::write(&p, v.to_string()).unwrap();
        let r = run_at(
            &p,
            size,
            Scheme::Light,
            "",
            "return [...document.querySelectorAll('.q .q-title')].map(n => n.textContent);",
        );
        let got: Vec<String> = r
            .result
            .as_array()
            .unwrap()
            .iter()
            .map(|x| s(x).to_string())
            .collect();
        assert_eq!(got, titles, "{arg}");
    }
}
both!(engine_pages_hold_only_their_own_questions);

/// Each question draws its context through the markdown component, and the unit sample holds its questions only.
fn context_is_markdown_and_a_unit_sample_holds_its_unit(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "return { ids: [...document.querySelectorAll('.q')].map(n => n.id), bold: !!document.querySelector('.q-ctx .tx strong'), label: document.getElementById('bar-label').textContent };",
    );
    let ids: Vec<&str> = r.result["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(s)
        .collect();
    assert_eq!(ids, ["q-Q-21", "q-Q-22", "q-Q-23"]);
    assert_eq!(r.result["bold"], true);
    assert_eq!(
        s(&r.result["label"]),
        word("questions.unit").replace("{name}", "U-3")
    );
}
both!(context_is_markdown_and_a_unit_sample_holds_its_unit);

/// The head of every question card, answered or not, is drawn inside the card, and the questions rule for the
/// Other separator does not reach a crumb separator.
fn the_head_of_every_card_is_inside_it_and_a_crumb_separator_stays_inline(size: Size) {
    let r = run(
        "questions.json",
        size,
        "const out = { cards: [], rec: 0, open: 0 };
         for (const q of document.querySelectorAll('.q-list > .q')) {
           const c = q.getBoundingClientRect(), h = q.querySelector('.q-head').getBoundingClientRect();
           const rec = q.classList.contains('rec');
           const lab = (q.getAttribute('aria-labelledby') || '').split(' ').filter(Boolean).map(i => document.getElementById(i));
           const hidden = !!q.querySelector('.q-head').closest('[aria-hidden=true]');
           const reads = q.querySelector('.q-head').textContent.includes(q.querySelector('.aword').textContent);
           out.access = (out.access || []).concat([{ id: q.id, rec, hidden, reads, named: rec || (lab.length === 2 && lab.every(Boolean) && lab[0].textContent === q.querySelector('.q-id').textContent && lab[1] === q.querySelector('.q-title')) }]);
           if (rec) out.rec++; else out.open++;
           out.cards.push({ id: q.id, rec, inside: h.top >= c.top && h.bottom <= c.bottom && h.left >= c.left && h.right <= c.right && h.height > 0 });
         }
         const cr = document.createElement('div'); cr.className = 'crumbs'; document.body.appendChild(cr);
         const sp = document.createElement('span'); sp.className = 'sep'; sp.textContent = '>'; cr.appendChild(sp);
         const sb = sp.getBoundingClientRect(); out.sepW = sb.width; out.sepBorder = getComputedStyle(sp).borderTopWidth;
         cr.remove();
         return out;",
    );
    assert!(r.result["rec"].as_u64().unwrap() > 0, "{}", r.result);
    assert!(r.result["open"].as_u64().unwrap() > 0, "{}", r.result);
    for c in r.result["cards"].as_array().unwrap() {
        assert_eq!(c["inside"], true, "head outside its card: {c}");
    }
    for a in r.result["access"].as_array().unwrap() {
        assert_eq!(a["hidden"], false, "head hidden from assistive tech: {a}");
        assert_eq!(a["reads"], true, "answer word not in the head: {a}");
        assert_eq!(
            a["named"], true,
            "card not named by its Q-id and title: {a}"
        );
    }
    assert!(r.result["sepW"].as_f64().unwrap() < 40.0, "{}", r.result);
    assert_eq!(r.result["sepBorder"], "0px", "{}", r.result);
}
both!(the_head_of_every_card_is_inside_it_and_a_crumb_separator_stays_inline);

/// Other is the last option of every choice question, as a radio or a checkbox, with its word from the strings file.
fn other_is_last_on_every_choice_question(size: Size) {
    for name in [
        "questions.json",
        "questions-unit.json",
        "questions-eight.json",
    ] {
        let r = run(
            name,
            size,
            "return [...document.querySelectorAll('fieldset.q')].map(q => {
               const rows = [...q.querySelectorAll('label.opt')];
               const last = rows[rows.length - 1];
               const i = last && last.querySelector('input');
               return { id: q.id, n: rows.length, kind: i ? i.type : null, value: i ? i.value : null, word: last ? last.querySelector('.ot b').textContent : null,
                        keys: rows.slice(0, -1).map(r => r.querySelector('.okey').textContent) };
             });",
        );
        for q in r.result.as_array().unwrap() {
            if q["n"] == 0 {
                continue;
            }
            assert_eq!(q["value"], "other", "{name}: {q}");
            assert_eq!(s(&q["word"]), word("option.other"), "{name}: {q}");
            let multi = q["id"] == "q-Q-2" || q["id"] == "q-Q-22";
            assert_eq!(
                q["kind"],
                if multi { "checkbox" } else { "radio" },
                "{name}: {q}"
            );
            assert!(
                !q["keys"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|k| k == "other" || k == "✎"),
                "{name}: {q}"
            );
        }
    }
}
both!(other_is_last_on_every_choice_question);

/// Whether Other can be selected follows `other` of the page data, with the line from `option.other_off` when it cannot.
fn other_follows_the_page_data(size: Size) {
    let r = run(
        "questions.json",
        size,
        "const info = id => { const o = Qs(id).querySelector('label.oth'); return { disabled: o.querySelector('input').disabled, line: !!o.querySelector('small') && o.querySelector('small').textContent }; };
         const a = info('Q-1'), b = info('Q-4');
         Qs('Q-4').querySelector('label.oth input').click();
         return { a, b, picked: Qs('Q-4').querySelector('label.oth input').checked, word: word('Q-4') };",
    );
    assert_eq!(r.result["a"]["disabled"], false);
    assert_eq!(r.result["a"]["line"], false);
    assert_eq!(r.result["b"]["disabled"], true);
    assert_eq!(s(&r.result["b"]["line"]), word("option.other_off"));
    assert_eq!(r.result["picked"], false);
    assert_eq!(s(&r.result["word"]), word("answer.unanswered"));
}
both!(other_follows_the_page_data);

/// A text question shows no options and no Other, and its one field is labelled from `answer.your_answer`.
fn a_text_question_has_one_field(size: Size) {
    let r = run(
        "questions.json",
        size,
        "const q = Qs('Q-3'); const t = q.querySelector('textarea');
         return { opts: q.querySelectorAll('label.opt, input').length, label: document.querySelector('label[for=\"' + t.id + '\"]').textContent, fields: q.querySelectorAll('textarea').length };",
    );
    assert_eq!(r.result["opts"], 0);
    assert_eq!(r.result["fields"], 1);
    assert_eq!(s(&r.result["label"]), word("answer.your_answer"));
}
both!(a_text_question_has_one_field);

/// The marks are words, the count is in the bar, the proposed option is marked and the multi hint is drawn.
fn marks_counts_proposals_and_the_multi_hint(size: Size) {
    let r = run(
        "questions.json",
        size,
        "return { words: ['Q-1','Q-2','Q-3','Q-4'].map(word), count: cnt(), proposed: [...document.querySelectorAll('.prop')].map(n => n.textContent), hint: [...document.querySelectorAll('.q-hint')].map(n => n.textContent), why: [...document.querySelectorAll('.ot small .wk')].map(n => n.textContent), readMarks: document.querySelectorAll('.dot, .rdy, #markall, .sx-mark, .twist').length };",
    );
    let words: Vec<&str> = r.result["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(s)
        .collect();
    let (a, u) = (word("answer.answered"), word("answer.unanswered"));
    assert_eq!(words, [u.as_str(), a.as_str(), u.as_str(), u.as_str()]);
    assert_eq!(
        s(&r.result["count"]),
        word("questions.answered_of")
            .replace("{n}", "1")
            .replace("{total}", "4")
    );
    assert_eq!(
        r.result["proposed"].as_array().unwrap().len(),
        1,
        "the proposed option of the open question"
    );
    assert_eq!(s(&r.result["proposed"][0]), word("option.proposed"));
    assert_eq!(
        r.result["hint"].as_array().unwrap().len(),
        0,
        "the multi question is recorded and has no hint line"
    );
    assert!(s(&r.result["why"][0]).starts_with(&word("option.why")));
    assert_eq!(
        r.result["readMarks"], 0,
        "no read mark, no read toggle and no section head"
    );
}
both!(marks_counts_proposals_and_the_multi_hint);

/// A multi sample question shows one checkbox per option and the line from `question.multi_hint`.
fn a_multi_question_ticks_several(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "const q = Qs('Q-22');
         const boxes = [...q.querySelectorAll('input')].map(i => i.type);
         const hint = q.querySelector('.q-hint').textContent;
         act(inp('Q-22', 'A')); act(inp('Q-22', 'C'));
         const ticked = [...q.querySelectorAll('input:checked')].map(i => i.value);
         return { boxes, hint, ticked, word: word('Q-22'), copy: copy(), note: vis(addNote('Q-22')), sent: sent('Q-22') };",
    );
    assert_eq!(
        r.result["boxes"],
        json!(["checkbox", "checkbox", "checkbox", "checkbox", "checkbox"])
    );
    assert_eq!(s(&r.result["hint"]), word("question.multi_hint"));
    assert_eq!(r.result["ticked"], json!(["A", "C"]));
    assert_eq!(s(&r.result["word"]), word("answer.answered"));
    assert_eq!(r.result["copy"], json!({"Q-22": {"choices": ["A", "C"]}}));
    assert_eq!(r.result["note"], true);
    assert_eq!(r.result["sent"], true);
}
both!(a_multi_question_ticks_several);

// ---------------------------------------------------------------------------------------------- Other and the note

fn other_on_a_single_question_is_the_answer(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'other'));
         const a = { own: vis(own('Q-1')), field: document.querySelector('label[for=\"' + own('Q-1').querySelector('textarea').id + '\"]').textContent,
                     hint: own('Q-1').querySelector('.hint').textContent, note: vis(noteBox('Q-1')), add: vis(addNote('Q-1')),
                     miss: own('Q-1').querySelector('.miss').textContent, missShown: vis(own('Q-1').querySelector('.miss')), word: word('Q-1'), count: cnt() };
         type(own('Q-1').querySelector('textarea'), 'My own words');
         const b = { word: word('Q-1'), sent: sent('Q-1'), count: cnt(), stored: stored()['Q-1'], copy: copy(), missShown: vis(own('Q-1').querySelector('.miss')), note: vis(noteBox('Q-1')) };
         return { a, b };",
    );
    let (a, b) = (&r.result["a"], &r.result["b"]);
    assert_eq!(a["own"], true);
    assert_eq!(s(&a["field"]), word("answer.own_answer"));
    assert_eq!(s(&a["hint"]), word("answer.own_answer_hint"));
    assert_eq!(a["note"], false);
    assert_eq!(a["add"], false);
    assert_eq!(s(&a["miss"]), word("answer.own_answer_missing"));
    assert_eq!(a["missShown"], true);
    assert_eq!(s(&a["word"]), word("answer.unanswered"));
    assert_eq!(s(&b["word"]), word("answer.answered"));
    assert_eq!(b["sent"], true);
    assert_eq!(b["stored"]["other"], "My own words");
    assert_eq!(b["stored"]["choices"], json!(["other"]));
    assert_eq!(
        b["copy"],
        json!({"Q-1": {"choice": "other", "other": "My own words"}})
    );
    assert_eq!(b["missShown"], false);
    assert_eq!(b["note"], false);
    assert_eq!(
        s(&b["count"]),
        word("questions.answered_of")
            .replace("{n}", "2")
            .replace("{total}", "4")
    );
}
both!(other_on_a_single_question_is_the_answer);

fn a_pick_may_carry_a_note_that_is_not_an_answer(size: Size) {
    let r = run(
        "questions.json",
        size,
        "const none = { add: vis(addNote('Q-1')), note: vis(noteBox('Q-1')), own: vis(own('Q-1')) };
         act(inp('Q-1', 'A'));
         const a = { add: vis(addNote('Q-1')), own: vis(own('Q-1')), note: vis(noteBox('Q-1')), count: cnt(), word: word('Q-1'), btn: addNote('Q-1').textContent };
         act(addNote('Q-1'));
         const open = vis(noteBox('Q-1')), label = noteBox('Q-1').querySelector('label').textContent;
         type(noteBox('Q-1').querySelector('textarea'), 'a note');
         return { none, a, open, label, b: { count: cnt(), word: word('Q-1'), stored: stored()['Q-1'], copy: copy() } };",
    );
    assert_eq!(
        r.result["none"],
        json!({"add": false, "note": false, "own": false})
    );
    let a = &r.result["a"];
    assert_eq!(a["add"], true);
    assert_eq!(a["own"], false);
    assert_eq!(a["note"], false);
    assert!(s(&a["btn"]).contains(&word("findings.note_add")));
    assert_eq!(r.result["open"], true);
    assert_eq!(s(&r.result["label"]), word("answer.note"));
    assert_eq!(
        r.result["b"]["count"], a["count"],
        "a note changes no count"
    );
    assert_eq!(r.result["b"]["word"], a["word"]);
    assert_eq!(r.result["b"]["stored"]["note"], "a note");
    assert_eq!(
        r.result["b"]["copy"],
        json!({"Q-1": {"choice": "A", "note": "a note"}})
    );
}
both!(a_pick_may_carry_a_note_that_is_not_an_answer);

/// TH-4: a note hidden under Other never reaches the copied answers or the saved document, and comes back with the pick.
fn a_note_hidden_under_other_is_left_out_everywhere(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'A')); act(addNote('Q-1')); type(noteBox('Q-1').querySelector('textarea'), 'kept note');
         act(inp('Q-1', 'other')); type(own('Q-1').querySelector('textarea'), 'other words');
         const hidden = { note: vis(noteBox('Q-1')), add: vis(addNote('Q-1')), copy: copy(), stored: stored()['Q-1'] };
         await until(() => doc('Q-1') && doc('Q-1').choice === 'other', 20000, 'the saved document holds the pick Other');
         const docOther = doc('Q-1');
         act(inp('Q-1', 'A'));
         const back = { note: vis(noteBox('Q-1')), value: noteBox('Q-1').querySelector('textarea').value, copy: copy() };
         await until(() => doc('Q-1') && doc('Q-1').choice === 'A', 20000, 'the saved document holds the pick A again');
         return { hidden, docOther, back, docA: doc('Q-1') };",
    );
    let h = &r.result["hidden"];
    assert_eq!(h["note"], false);
    assert_eq!(h["add"], false);
    assert_eq!(
        h["copy"],
        json!({"Q-1": {"choice": "other", "other": "other words"}})
    );
    assert_eq!(
        h["stored"]["note"], "kept note",
        "the page keeps the note it hides"
    );
    let d = &r.result["docOther"];
    assert_eq!(d["choice"], "other");
    assert_eq!(d["other"], "other words");
    assert!(d.get("note").is_none(), "{d}");
    let b = &r.result["back"];
    assert_eq!(b["note"], true);
    assert_eq!(b["value"], "kept note");
    assert_eq!(
        b["copy"],
        json!({"Q-1": {"choice": "A", "note": "kept note"}})
    );
    let d = &r.result["docA"];
    assert_eq!(d["choice"], "A");
    assert_eq!(d["note"], "kept note");
    assert!(d.get("other").is_none(), "{d}");
}
both!(a_note_hidden_under_other_is_left_out_everywhere);

fn other_on_a_multi_question_needs_its_words(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "act(inp('Q-22', 'A')); act(inp('Q-22', 'other'));
         const a = { word: word('Q-22'), miss: vis(own('Q-22').querySelector('.miss')), line: own('Q-22').querySelector('.miss').textContent, copy: copy(), note: vis(noteBox('Q-22')), add: vis(addNote('Q-22')) };
         type(own('Q-22').querySelector('textarea'), 'more words');
         return { a, b: { word: word('Q-22'), copy: copy(), note: vis(noteBox('Q-22')), add: vis(addNote('Q-22')) } };",
    );
    let (a, b) = (&r.result["a"], &r.result["b"]);
    assert_eq!(s(&a["word"]), word("answer.unanswered"));
    assert_eq!(a["miss"], true);
    assert_eq!(s(&a["line"]), word("answer.own_answer_missing"));
    assert_eq!(a["copy"], json!({}));
    assert_eq!(a["note"], false);
    assert_eq!(s(&b["word"]), word("answer.answered"));
    assert_eq!(
        b["copy"],
        json!({"Q-22": {"choices": ["A", "other"], "other": "more words"}})
    );
    assert_eq!(b["note"], false);
    assert_eq!(b["add"], false);
}
both!(other_on_a_multi_question_needs_its_words);

/// Every answer the page copies is accepted by `bf answer`, with Other words in `other` and never in `note`.
fn every_copied_answer_is_accepted_by_bf_answer(size: Size) {
    let fx = Fx::tiny_project();
    let f = fx.root.join(".bf").join("q.json");
    fs::create_dir_all(fx.root.join(".bf")).unwrap();
    let opts = json!([{"key": "A", "text": "One"}, {"key": "B", "text": "Two"}, {"key": "C", "text": "Three"}]);
    fs::write(
        &f,
        json!([
            {"title": "Pick", "kind": "single", "stage": "ui", "options": opts},
            {"title": "Own", "kind": "single", "stage": "ui", "options": opts},
            {"title": "Many", "kind": "multi", "stage": "ui", "options": opts},
            {"title": "Many own", "kind": "multi", "stage": "ui", "options": opts},
            {"title": "Say", "kind": "text", "stage": "ui"}
        ])
        .to_string(),
    )
    .unwrap();
    let ids = fx
        .must(&["ask", "--file", f.to_str().unwrap(), "--json"])
        .json();
    let v = fx.must(&["view", "questions", "ui", "--json"]).json();
    let qs: Vec<String> = v["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| s(&q["id"]).to_string())
        .collect();
    assert_eq!(qs.len(), 5, "{ids}");
    let p = fx.root.join(".bf").join("page-ui.json");
    fs::write(&p, v.to_string()).unwrap();
    let body = format!(
        "const ids = {};
         act(inp(ids[0], 'B')); act(addNote(ids[0])); type(noteBox(ids[0]).querySelector('textarea'), 'with a note');
         act(inp(ids[1], 'other')); type(own(ids[1]).querySelector('textarea'), 'my words');
         act(inp(ids[2], 'A')); act(inp(ids[2], 'C'));
         act(inp(ids[3], 'A')); act(inp(ids[3], 'other')); type(own(ids[3]).querySelector('textarea'), 'and more');
         type(Qs(ids[4]).querySelector('textarea'), 'free words');
         return copy();",
        serde_json::to_string(&qs).unwrap()
    );
    let r = run_at(&p, size, Scheme::Light, "", &body);
    let copied = r.result.as_object().unwrap();
    assert_eq!(copied.len(), 5, "{}", r.result);
    assert_eq!(
        copied[&qs[1]],
        json!({"choice": "other", "other": "my words"})
    );
    assert!(copied[&qs[3]].get("note").is_none() && copied[&qs[1]].get("note").is_none());
    fx.human("I filled in the form.");
    for (id, a) in copied {
        let file = fx.root.join(".bf").join(format!("a-{id}.json"));
        fs::write(&file, a.to_string()).unwrap();
        fx.must(&["answer", id, "--file", file.to_str().unwrap()]);
    }
    let after = fx.must(&["view", "questions", "ui", "--json"]).json();
    for q in after["questions"].as_array().unwrap() {
        assert!(!q["answer"].is_null(), "{q}");
    }
    assert_eq!(after["questions"][1]["answer"]["other"], "my words");
    assert_eq!(after["questions"][3]["answer"]["other"], "and more");
}
both!(every_copied_answer_is_accepted_by_bf_answer);

// ---------------------------------------------------------------------------------------------- recorded answers

fn recorded_answers_show_their_time_and_cannot_be_cleared(size: Size) {
    let r = run(
        "questions-recorded.json",
        size,
        "const note = Qs('Q-9').querySelector('.blk.noteq'), ownq = Qs('Q-11').querySelector('.blk.ownq');
         return { words: ['Q-9','Q-10','Q-11'].map(word), count: cnt(),
                  noteLabel: note.querySelector('.k').textContent, noteText: note.querySelector('p').textContent,
                  ownLabel: ownq.querySelector('.k').textContent, ownText: ownq.querySelector('p').textContent,
                  own11: Qs('Q-11').querySelectorAll('.q-ans').length,
                  meta: Qs('Q-9').querySelector('.q-meta').textContent,
                  clear: [...document.querySelectorAll('.clearbtn')].map(b => b.closest('.q').id),
                  inputs9: Qs('Q-9').querySelectorAll('input, textarea, button').length,
                  sent: ['Q-9','Q-11'].map(sent) };",
    );
    let (a, u) = (word("answer.answered"), word("answer.unanswered"));
    assert_eq!(r.result["words"], json!([a, u, a]));
    assert_eq!(
        s(&r.result["count"]),
        word("questions.answered_of")
            .replace("{n}", "2")
            .replace("{total}", "3")
    );
    assert_eq!(s(&r.result["noteLabel"]), word("answer.note"));
    assert!(s(&r.result["noteText"]).starts_with("but we have A"));
    assert_eq!(s(&r.result["ownLabel"]), word("answer.own_answer"));
    assert!(s(&r.result["ownText"]).starts_with("Keep entities in records"));
    assert_eq!(r.result["own11"], 0, "an Other answer names no option row");
    let meta = s(&r.result["meta"]);
    assert!(
        meta.contains(&word("answer.recorded_at").replace("{at}", "2026-01-12 18:05 UTC")),
        "{meta}"
    );
    assert!(
        meta.contains(&word("answer.recorded_change_hint")),
        "{meta}"
    );
    assert_eq!(
        r.result["clear"],
        json!(["q-Q-10"]),
        "only the open question has Clear answer"
    );
    assert_eq!(r.result["inputs9"], 0);
    assert_eq!(r.result["sent"], json!([false, false]));
}
both!(recorded_answers_show_their_time_and_cannot_be_cleared);

fn a_pick_marks_the_question_answered_not_sent_and_the_filter_keeps_the_unanswered(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'B'));
         const a = { word: word('Q-1'), sent: sent('Q-1'), count: cnt(), stored: stored()['Q-1'], dock: document.querySelector('.entry .pk').textContent };
         act(flt());
         const listed = [...document.querySelectorAll('.q')].filter(q => !q.hidden).map(q => q.id);
         return { a, listed, hid: hid(), pressed: flt().getAttribute('aria-pressed') };",
    );
    assert_eq!(s(&r.result["a"]["word"]), word("answer.answered"));
    assert_eq!(r.result["a"]["sent"], true);
    assert_eq!(
        s(&r.result["a"]["count"]),
        word("questions.answered_of")
            .replace("{n}", "2")
            .replace("{total}", "4")
    );
    assert_eq!(r.result["a"]["stored"]["choices"], json!(["B"]));
    assert_eq!(
        r.result["a"]["dock"], "Q-1",
        "the dock lists the answer that waits"
    );
    assert_eq!(r.result["listed"], json!(["q-Q-3", "q-Q-4"]));
    assert_eq!(
        s(&r.result["hid"]),
        word("filter.hidden_answered").replace("{n}", "2")
    );
    assert_eq!(r.result["pressed"], "true");
}
both!(a_pick_marks_the_question_answered_not_sent_and_the_filter_keeps_the_unanswered);

/// The page opens with Unanswered only on, as every page opens with its unread filter on: answered questions start
/// hidden, and a page whose questions are all answered opens on its all-answered card.
fn the_page_opens_with_unanswered_only_on(size: Size) {
    let r = run("questions-all-answered.json", size, "return OPENED;");
    assert_eq!(r.result["pressed"], "true", "{}", r.result);
    assert_eq!(r.result["shown"], json!([]), "answered questions start hidden: {}", r.result);
    assert_eq!(r.result["done"], true, "{}", r.result);
    let r = run("questions.json", size, "return { opened: OPENED, all: [...document.querySelectorAll('.q')].length };");
    assert_eq!(r.result["opened"]["pressed"], "true", "{}", r.result);
    let shown = r.result["opened"]["shown"].as_array().unwrap().len();
    assert!(shown > 0 && (shown as u64) < r.result["all"].as_u64().unwrap(), "only the unanswered questions show: {}", r.result);
}
both!(the_page_opens_with_unanswered_only_on);

fn the_bar_keeps_its_theme_switch_in_view_while_answered_questions_are_hidden(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(flt());
         const b = document.querySelector('.sb-b'), th = document.querySelector('.sb-theme').getBoundingClientRect(), bar = document.getElementById('bar').getBoundingClientRect();
         const hb = document.getElementById('bar-hidden');
         return { on: flt().getAttribute('aria-pressed'), shown: !hb.hidden, fits: b.scrollWidth <= b.clientWidth, inside: th.right <= bar.right + 0.5,
                  words: hb.querySelector('span').textContent, longW: hb.querySelector('span').getBoundingClientRect().width,
                  short: hb.querySelector('.sb-hshort').offsetWidth > 0 ? hb.querySelector('.sb-hshort').textContent : null };",
    );
    let v = &r.result;
    assert_eq!(v["on"], "true", "{v}");
    assert_eq!(v["shown"], true, "{v}");
    assert_eq!(v["fits"], true, "the second row does not scroll: {v}");
    assert_eq!(v["inside"], true, "the theme switch is inside the bar: {v}");
    assert_eq!(v["words"], word("filter.hidden_answered").replace("{n}", "1"), "{v}");
    match size {
        Size::Phone => {
            assert!(v["longW"].as_f64().unwrap() <= 1.0, "the long words are only for screen readers on a phone: {v}");
            assert_eq!(v["short"], word("bar.hidden").replace("{n}", "1"), "a phone shows the short count: {v}");
        }
        Size::Desktop => {
            assert!(v["longW"].as_f64().unwrap() > 20.0, "{v}");
            assert_eq!(v["short"], Value::Null, "{v}");
        }
    }
}
both!(the_bar_keeps_its_theme_switch_in_view_while_answered_questions_are_hidden);

fn an_empty_page_and_an_all_answered_page_say_so(size: Size) {
    let r = run(
        "questions-empty.json",
        size,
        "return { text: document.getElementById('q-list').textContent, copy: document.getElementById('q-copy').disabled };",
    );
    assert!(s(&r.result["text"]).contains(&word("questions.none")));
    assert_eq!(r.result["copy"], true);
    let r = run(
        "questions-all-answered.json",
        size,
        "const before = document.getElementById('q-done').hidden; act(flt());
         const d = document.getElementById('q-done');
         const shown = !d.hidden && vis(d), text = d.textContent;
         d.querySelector('button').click();
         return { before, shown, text, back: [...document.querySelectorAll('.q')].filter(q => !q.hidden).length, pressed: flt().getAttribute('aria-pressed') };",
    );
    assert_eq!(r.result["before"], true);
    assert_eq!(r.result["shown"], true);
    assert!(s(&r.result["text"]).contains(&word("questions.all_answered")));
    assert_eq!(r.result["back"], 2);
    assert_eq!(r.result["pressed"], "false");
}
both!(an_empty_page_and_an_all_answered_page_say_so);

// ---------------------------------------------------------------------------------------------- the filter and its status line

/// Common ending of the filter tests: focus and the pointer go out, the status line names the question and offers Clear.
const LEAVE: &str = "
  const statusOf = id => ({ on: toastOn(), text: toast().textContent, button: toast().querySelector('button') && toast().querySelector('button').textContent });
";

fn the_filter_waits_for_focus_and_the_pointer_on_a_single_question(size: Size) {
    let r = run(
        "questions.json",
        size,
        &format!(
            "{LEAVE}
         act(flt());
         const hidden0 = hid();
         const q = Qs('Q-1'); into('Q-1');
         act(inp('Q-1', 'B')); act(addNote('Q-1')); type(noteBox('Q-1').querySelector('textarea'), 'typing');
         await holds(() => !gone('Q-1') && !toastOn(), 10000, 'Q-1 stays listed with no status line while focus and the pointer are on it');
         const inside = {{ listed: !gone('Q-1'), word: word('Q-1'), toast: toastOn() }};
         outOf('Q-1');
         await until(() => toastOn(), 20000, 'the status line for Q-1 shows');
         const status = statusOf('Q-1');
         await until(() => gone('Q-1') && !toastOn(), 20000, 'Q-1 leaves the list and the status line ends');
         return {{ hidden0, inside, status, after: {{ gone: gone('Q-1'), hid: hid(), toast: toastOn() }} }};"
        ),
    );
    assert_eq!(
        r.result["inside"],
        json!({"listed": true, "word": word("answer.answered"), "toast": false})
    );
    assert!(
        s(&r.result["status"]["text"]).contains("Q-1"),
        "{}",
        r.result["status"]
    );
    assert_eq!(
        s(&r.result["status"]["button"]),
        word("answer.clear_action")
    );
    assert_eq!(r.result["after"]["gone"], true);
    assert_eq!(r.result["after"]["toast"], false);
    let before: i64 = s(&r.result["hidden0"])
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        s(&r.result["after"]["hid"]),
        word("filter.hidden_answered").replace("{n}", &(before + 1).to_string())
    );
}
both!(the_filter_waits_for_focus_and_the_pointer_on_a_single_question);

fn the_filter_waits_while_boxes_are_ticked_on_a_multi_question(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        &format!(
            "{LEAVE}
         act(flt());
         act(inp('Q-22', 'A'));
         await holds(() => !gone('Q-22') && !toastOn(), 10000, 'Q-22 stays listed with no status line while a box is ticked');
         act(inp('Q-22', 'B'));
         const inside = !gone('Q-22') && !toastOn();
         outOf('Q-22');
         await until(() => toastOn(), 20000, 'the status line for Q-22 shows');
         const status = statusOf('Q-22');
         await until(() => gone('Q-22'), 20000, 'Q-22 leaves the list');
         return {{ inside, status, gone: gone('Q-22') }};"
        ),
    );
    assert_eq!(r.result["inside"], true);
    assert!(s(&r.result["status"]["text"]).contains("Q-22"));
    assert_eq!(r.result["gone"], true);
}
both!(the_filter_waits_while_boxes_are_ticked_on_a_multi_question);

fn other_words_stay_while_focus_is_in_the_field(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        &format!(
            "{LEAVE}
         act(flt());
         act(inp('Q-21', 'other')); type(own('Q-21').querySelector('textarea'), 'typing words');
         await holds(() => !gone('Q-21') && !toastOn(), 1500, 'Q-21 stays listed with no status line while focus is in the field');
         const inside = {{ listed: !gone('Q-21'), toast: toastOn(), focus: document.activeElement.tagName }};
         outOf('Q-21');
         await until(() => toastOn(), 20000, 'the status line for Q-21 shows');
         return {{ inside, status: statusOf('Q-21') }};"
        ),
    );
    assert_eq!(
        r.result["inside"],
        json!({"listed": true, "toast": false, "focus": "TEXTAREA"})
    );
    assert!(s(&r.result["status"]["text"]).contains("Q-21"));
    assert_eq!(
        s(&r.result["status"]["button"]),
        word("answer.clear_action")
    );
}
both!(other_words_stay_while_focus_is_in_the_field);

fn unticking_the_last_box_cancels_the_status_line(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "act(flt()); act(inp('Q-22', 'A')); outOf('Q-22');
         await until(() => toastOn(), 20000, 'the status line for Q-22 shows');
         const started = toastOn();
         await holds(() => !gone('Q-22'), 2000, 'Q-22 stays listed while the status line runs');
         inp('Q-22', 'A').click();
         await until(() => !toastOn(), 20000, 'unticking the last box ends the status line');
         const a = { toast: toastOn(), listed: !gone('Q-22'), word: word('Q-22') };
         await holds(() => !gone('Q-22') && !toastOn(), 7000, 'Q-22 stays listed with no status line');
         return { started, a, still: !gone('Q-22') };",
    );
    assert_eq!(r.result["started"], true);
    assert_eq!(
        r.result["a"],
        json!({"toast": false, "listed": true, "word": word("answer.unanswered")})
    );
    assert_eq!(r.result["still"], true);
}
both!(unticking_the_last_box_cancels_the_status_line);

fn clear_answer_in_the_status_line_keeps_the_question_and_offers_restore(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "act(flt()); act(inp('Q-21', 'B')); outOf('Q-21');
         await until(() => toastOn() && toast().querySelector('button'), 20000, 'the status line for Q-21 shows its button');
         const btn = toast().querySelector('button'); const named = btn.getAttribute('aria-label');
         btn.click();
         await until(() => toast().querySelector('button') && toast().querySelector('button').getAttribute('aria-label') !== named, 20000, 'the status line offers Restore');
         return { named, word: word('Q-21'), listed: !gone('Q-21'), toast: toastOn(), button: toast().querySelector('button').textContent, stored: stored()['Q-21'] || null, copy: copy() };",
    );
    assert_eq!(
        s(&r.result["named"]),
        word("answer.clear_named").replace("{id}", "Q-21")
    );
    assert_eq!(s(&r.result["word"]), word("answer.unanswered"));
    assert_eq!(r.result["listed"], true);
    assert_eq!(r.result["toast"], true);
    assert_eq!(s(&r.result["button"]), word("answer.restore"));
    assert!(r.result["stored"].is_null());
    assert_eq!(r.result["copy"], json!({}));
}
both!(clear_answer_in_the_status_line_keeps_the_question_and_offers_restore);

fn focus_goes_to_the_next_question_or_to_the_filter(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "const at = () => document.activeElement.closest('.q') ? document.activeElement.closest('.q').id : document.activeElement.id;
         act(inp('Q-21', 'A'));                     // focus is inside Q-21, which is answered
         flt().click();                             // the filter turns on without moving focus
         const first = { gone: gone('Q-21'), at: at() };
         flt().click();                             // off again: everything is back
         act(inp('Q-22', 'A')); const t = Qs('Q-23').querySelector('textarea'); type(t, 'text answer');
         flt().click();                             // all three answered and focus in the last one
         return { first, last: { gone: [gone('Q-21'), gone('Q-22'), gone('Q-23')], at: at() } };",
    );
    assert_eq!(r.result["first"], json!({"gone": true, "at": "q-Q-22"}));
    assert_eq!(
        r.result["last"],
        json!({"gone": [true, true, true], "at": "q-flt"})
    );
}
both!(focus_goes_to_the_next_question_or_to_the_filter);

// ---------------------------------------------------------------------------------------------- keeping the place (D-48, D-51)

fn a_leaving_question_leaves_the_one_that_holds_focus_in_place(size: Size) {
    let r = run(
        "questions-eight.json",
        size,
        "act(flt());
         const q5 = Qs('Q-35'), bar = barH();
         window.scrollBy(0, top('Q-35') - bar - 200);
         const h5 = q5.getBoundingClientRect().height, y = window.scrollY, at5 = top('Q-35') - bar;
         inp('Q-35', 'A').focus({ preventScroll: true }); inp('Q-35', 'A').click();
         inp('Q-36', 'A').focus();   // the browser brings the focused question into view, as it does for a person
         const t6 = top('Q-36');
         const left = await until(() => gone('Q-35'), 20000);
         return { y, h5, at5, left, d: top('Q-36') - t6 };",
    );
    assert!(
        (r.result["at5"].as_f64().unwrap() - 200.0).abs() <= 1.0,
        "{}",
        r.result
    );
    assert!(
        r.result["y"].as_f64().unwrap() > r.result["h5"].as_f64().unwrap(),
        "{}",
        r.result
    );
    assert_eq!(r.result["left"], true);
    assert!(r.result["d"].as_f64().unwrap().abs() <= 1.0, "{}", r.result);
}
both!(a_leaving_question_leaves_the_one_that_holds_focus_in_place);

fn near_the_top_the_next_question_moves_up_by_what_left(size: Size) {
    let r = run(
        "questions-eight.json",
        size,
        "act(flt());
         inp('Q-31', 'A').focus({ preventScroll: true }); inp('Q-31', 'A').click();
         inp('Q-32', 'A').focus({ preventScroll: true });
         const d = top('Q-32') - top('Q-31');
         const t2 = top('Q-32'), y0 = window.scrollY;
         const left = await until(() => gone('Q-31'), 20000);
         return { d, left, y0, y: window.scrollY, moved: t2 - top('Q-32') };",
    );
    assert_eq!(r.result["left"], true);
    assert_eq!(r.result["y0"].as_f64().unwrap(), 0.0, "{}", r.result);
    assert_eq!(r.result["y"].as_f64().unwrap(), 0.0, "{}", r.result);
    assert!(
        (r.result["moved"].as_f64().unwrap() - r.result["d"].as_f64().unwrap()).abs() <= 1.0,
        "{}",
        r.result
    );
}
both!(near_the_top_the_next_question_moves_up_by_what_left);

fn at_the_end_the_fixed_empty_space_holds_the_place(size: Size) {
    let r = run(
        "questions-eight.json",
        size,
        "act(flt());
         const last = Qs('Q-38');
         window.scrollBy(0, last.getBoundingClientRect().bottom - window.innerHeight);
         inp('Q-38', 'A').focus({ preventScroll: true }); inp('Q-38', 'A').click();
         inp('Q-37', 'A').focus({ preventScroll: true });
         const t7 = top('Q-37'), y0 = window.scrollY;
         const left = await until(() => gone('Q-38'), 20000);
         return { left, y0, y: window.scrollY, d: top('Q-37') - t7, end: !!document.querySelector('.endspace') };",
    );
    assert_eq!(r.result["left"], true);
    assert_eq!(r.result["end"], true);
    assert!(r.result["y0"].as_f64().unwrap() > 0.0, "{}", r.result);
    assert!(
        (r.result["y"].as_f64().unwrap() - r.result["y0"].as_f64().unwrap()).abs() <= 1.0,
        "{}",
        r.result
    );
    assert!(r.result["d"].as_f64().unwrap().abs() <= 1.0, "{}", r.result);
}
both!(at_the_end_the_fixed_empty_space_holds_the_place);

// ---------------------------------------------------------------------------------------------- Clear answer and Restore

fn clear_answer_takes_every_pick_and_word_back(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "act(inp('Q-22', 'A')); act(inp('Q-22', 'B'));
         act(inp('Q-22', 'other')); type(own('Q-22').querySelector('textarea'), 'words');
         act(inp('Q-22', 'other'));
         act(addNote('Q-22')); type(noteBox('Q-22').querySelector('textarea'), 'my note');
         act(inp('Q-22', 'other'));
         const before = { word: word('Q-22'), stored: stored()['Q-22'] };
         act(clearBtn('Q-22'));
         const q = Qs('Q-22');
         const a = { ticked: q.querySelectorAll('input:checked').length, other: q.querySelector('.own textarea').value, note: q.querySelector('.q-note textarea').value,
                     word: word('Q-22'), stored: stored()['Q-22'] || null, copy: copy(), count: cnt() };
         await until(() => { const d = doc('Q-22'); return !!d && !d.choice && !d.other && !d.note && (!d.choices || d.choices.length === 0); }, 20000, 'the saved document of Q-22 holds no pick, words or note');
         return { before, a, doc: doc('Q-22') };",
    );
    assert_eq!(r.result["a"]["ticked"], 0);
    assert_eq!(r.result["a"]["other"], "");
    assert_eq!(r.result["a"]["note"], "");
    assert_eq!(s(&r.result["a"]["word"]), word("answer.unanswered"));
    assert!(r.result["a"]["stored"].is_null());
    assert_eq!(r.result["a"]["copy"], json!({}));
    let d = &r.result["doc"];
    for k in ["choice", "other", "note"] {
        assert!(d.get(k).is_none(), "{k}: {d}");
    }
    assert!(
        d.get("choices")
            .is_none_or(|c| c.as_array().is_none_or(|c| c.is_empty())),
        "{d}"
    );
}
both!(clear_answer_takes_every_pick_and_word_back);

/// After a reload the question is still unanswered: the page is drawn again over what the first one left in the
/// browser storage and in the store, and an answer that was not cleared is still there.
fn a_cleared_answer_stays_cleared_after_a_reload(size: Size) {
    let first = run(
        "questions-unit.json",
        size,
        "act(inp('Q-21', 'A')); act(inp('Q-22', 'B')); act(clearBtn('Q-21'));
         await until(() => { const d = doc('Q-22'), c = doc('Q-21'); return !!d && d.choices && d.choices.includes('B') && (!c || (!c.choice && !(c.choices && c.choices.length))); }, 20000, 'the saved documents hold B on Q-22 and no pick on Q-21');
         const ls = {}; Object.keys(localStorage).forEach(k => { ls[k] = localStorage.getItem(k); });
         return { ls, store: window.__store.dump() };",
    );
    let seed = format!(
        "window.__seed = {}; Object.entries({}).forEach(([k, v]) => localStorage.setItem(k, v));",
        first.result["store"], first.result["ls"]
    );
    let r = run_at(
        &sample("questions-unit.json"),
        size,
        Scheme::Light,
        &seed,
        "await until(() => copy()['Q-22'], 20000, 'the page draws the answers the first run left');
         return { a: word('Q-21'), b: word('Q-22'), count: cnt(), copy: copy(), checked: inp('Q-21', 'A').checked, doc: doc('Q-21') };",
    );
    assert_eq!(s(&r.result["a"]), word("answer.unanswered"));
    assert_eq!(s(&r.result["b"]), word("answer.answered"));
    assert_eq!(
        s(&r.result["count"]),
        word("questions.answered_of")
            .replace("{n}", "1")
            .replace("{total}", "3")
    );
    assert_eq!(r.result["copy"], json!({"Q-22": {"choices": ["B"]}}));
    assert_eq!(r.result["checked"], false);
    assert!(
        r.result["doc"].get("choice").is_none(),
        "{}",
        r.result["doc"]
    );
}
both!(a_cleared_answer_stays_cleared_after_a_reload);

fn restore_puts_back_the_same_answer_in_both_stores(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'B')); act(addNote('Q-1')); type(noteBox('Q-1').querySelector('textarea'), 'keep me');
         await until(() => doc('Q-1') && doc('Q-1').choice === 'B' && doc('Q-1').note === 'keep me', 20000, 'the saved document holds B and the note');
         const docBefore = doc('Q-1'), storedBefore = stored()['Q-1'];
         act(clearBtn('Q-1'));
         await until(() => doc('Q-1') && !doc('Q-1').choice, 20000, 'the saved document of Q-1 holds no pick');
         const cleared = doc('Q-1');
         const btn = toast().querySelector('button');
         const label = btn.textContent;
         btn.click();
         await until(() => doc('Q-1') && doc('Q-1').choice === 'B' && doc('Q-1').note === 'keep me', 20000, 'the saved document holds B and the note again');
         return { docBefore, storedBefore, cleared, label, stored: stored()['Q-1'], doc: doc('Q-1'), note: noteBox('Q-1').querySelector('textarea').value, word: word('Q-1') };",
    );
    assert_eq!(s(&r.result["label"]), word("answer.restore"));
    assert_eq!(r.result["stored"], r.result["storedBefore"]);
    let (mut a, mut b) = (r.result["docBefore"].clone(), r.result["doc"].clone());
    for d in [&mut a, &mut b] {
        d.as_object_mut().unwrap().remove("at");
    }
    assert_eq!(a, b);
    assert_eq!(b["choice"], "B");
    assert_eq!(b["note"], "keep me");
    assert!(r.result["cleared"].get("choice").is_none());
    assert_eq!(r.result["note"], "keep me");
    assert_eq!(s(&r.result["word"]), word("answer.answered"));
}
both!(restore_puts_back_the_same_answer_in_both_stores);

fn the_restore_status_line_lasts_six_seconds_and_waits_for_focus(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'A')); act(clearBtn('Q-1'));
         await holds(() => toastOn(), 5000, 'the status line is still shown at 5 seconds');
         const at5 = toastOn();
         await until(() => !toastOn(), 20000, 'the status line goes');
         const at7 = toastOn();
         act(inp('Q-1', 'A')); act(clearBtn('Q-1'));
         toast().querySelector('button').focus();
         await holds(() => toastOn(), 10000, 'the status line waits while its button holds focus');
         const held = toastOn();
         return { at5, at7, held };",
    );
    assert_eq!(r.result, json!({"at5": true, "at7": false, "held": true}));
}
both!(the_restore_status_line_lasts_six_seconds_and_waits_for_focus);

fn timing_the_restore_status_line_is_gone_by_seven_seconds(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'A')); act(clearBtn('Q-1'));
         await holds(() => toastOn(), 5000, 'the status line is still shown at 5 seconds');
         await until(() => !toastOn(), 2000, 'the status line is gone by 7 seconds');
         return { at7: toastOn() };",
    );
    assert_eq!(r.result, json!({"at7": false}));
}
both!(timing_the_restore_status_line_is_gone_by_seven_seconds);

// ---------------------------------------------------------------------------------------------- read marks, keyboard, colour schemes

fn read_marks_in_storage_are_neither_shown_nor_touched(size: Size) {
    let seed = "try { localStorage.setItem('bf:questions-requirements:marks', JSON.stringify({ 'questions~Q-1': 'abc' })); localStorage.setItem('bf:questions-requirements:read', JSON.stringify({ 'Q-1': true })); } catch (e) { }";
    let r = run_at(
        &sample("questions.json"),
        size,
        Scheme::Light,
        seed,
        "act(inp('Q-1', 'A')); await raf(); await raf();
         return { marks: localStorage.getItem('bf:questions-requirements:marks'), read: localStorage.getItem('bf:questions-requirements:read'),
                  shown: document.querySelectorAll('.dot, .rdy, .read, #markall, [data-f=unread]').length };",
    );
    assert_eq!(s(&r.result["marks"]), "{\"questions~Q-1\":\"abc\"}");
    assert_eq!(s(&r.result["read"]), "{\"Q-1\":true}");
    assert_eq!(r.result["shown"], 0);
}
both!(read_marks_in_storage_are_neither_shown_nor_touched);

fn clear_answer_is_named_by_its_question_and_works_from_the_keyboard(size: Size) {
    let r = run(
        "questions.json",
        size,
        "act(inp('Q-1', 'A'));
         const b = clearBtn('Q-1');
         const name = b.getAttribute('aria-label'), tag = b.tagName, text = b.textContent;
         b.focus();
         await window.bfKey('Enter');
         await raf(); await raf();
         const names = [...document.querySelectorAll('.clearbtn')].map(x => x.getAttribute('aria-label'));
         return { name, tag, text, word: word('Q-1'), names, toast: toast().textContent };",
    );
    assert_eq!(
        s(&r.result["name"]),
        word("answer.clear_named").replace("{id}", "Q-1")
    );
    assert_eq!(r.result["tag"], "BUTTON");
    assert_eq!(s(&r.result["text"]), word("answer.clear_action"));
    assert_eq!(
        s(&r.result["word"]),
        word("answer.unanswered"),
        "Enter pressed Clear answer"
    );
    assert!(s(&r.result["toast"]).contains("Q-1"));
}
both!(clear_answer_is_named_by_its_question_and_works_from_the_keyboard);

fn the_arrow_keys_and_space_pick_options(size: Size) {
    let r = run(
        "questions-unit.json",
        size,
        "const ring = i => getComputedStyle(i.closest('label')).outlineStyle;
         inp('Q-21', 'A').focus();
         await window.bfKey('ArrowDown');
         const radio = { value: document.activeElement.value, checked: inp('Q-21', 'B').checked, ring: ring(document.activeElement) };
         inp('Q-22', 'B').focus();
         await window.bfKey(' ');
         return { radio, ticked: [...Qs('Q-22').querySelectorAll('input:checked')].map(i => i.value), ring: ring(inp('Q-22', 'B')), focus: document.activeElement.value };",
    );
    assert_eq!(r.result["radio"]["value"], "B", "{}", r.result);
    assert_eq!(r.result["radio"]["checked"], true, "{}", r.result);
    assert_eq!(r.result["radio"]["ring"], "solid", "{}", r.result);
    assert_eq!(r.result["ticked"], json!(["B"]));
    assert_eq!(r.result["focus"], "B");
    assert_eq!(r.result["ring"], "solid", "{}", r.result);
}
both!(the_arrow_keys_and_space_pick_options);

/// Both colour schemes: the page draws without errors, the marks are visible and the text reads against its ground.
#[test]
fn both_colour_schemes_draw_the_page() {
    for scheme in [Scheme::Light, Scheme::Dark] {
        for size in [Size::Desktop, Size::Phone] {
            let r = run_at(
                &sample("questions-recorded.json"),
                size,
                scheme,
                "",
                "act(inp('Q-10', 'other'));
                 const bg = getComputedStyle(document.body).backgroundColor;
                 const m = Qs('Q-9').querySelector('.amark').getBoundingClientRect();
                 const col = n => getComputedStyle(n).color;
                 return { bg, mark: [m.width, m.height], word: col(Qs('Q-9').querySelector('.aword')), own: getComputedStyle(own('Q-10')).backgroundColor, dark: matchMedia('(prefers-color-scheme: dark)').matches };",
            );
            let dark = scheme == Scheme::Dark;
            assert_eq!(r.result["dark"], dark);
            let bg: Vec<u32> = s(&r.result["bg"])
                .trim_start_matches("rgb(")
                .trim_end_matches(')')
                .split(", ")
                .map(|x| x.parse().unwrap())
                .collect();
            assert_eq!(bg[0] < 128, dark, "{}", r.result);
            assert!(r.result["mark"][0].as_f64().unwrap() >= 20.0);
        }
    }
}

// ---------------------------------------------------------------------------------------------- the documents of A-3

#[test]
fn three_documents_say_the_note_and_the_cleared_answer_the_way_the_page_saves_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let ids = |t: &str| {
        ["D-", "R-", "C-", "S-", "TH-", "W-"].iter().any(|p| {
            t.split(|c: char| !c.is_alphanumeric() && c != '-')
                .any(|w| {
                    w.starts_with(p)
                        && w[p.len()..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit())
                })
        })
    };

    let engine = read("docs/engine.md");
    let para = engine
        .lines()
        .find(|l| l.contains("Every choice question takes an Other answer"))
        .expect("the Other paragraph");
    let example = &para[para
        .find("accepts `{\"choice\": \"other\"")
        .expect("the Other example")..];
    let example = &example[..example.find("for a `single` question").unwrap()];
    assert!(!example.contains("\"note\""), "{example}");
    assert!(
        para.contains("does not set")
            || para.contains("refuses a question that holds `\"other\": false`"),
        "{para}"
    );
    assert!(!ids(para), "{para}");

    let records = read("docs/records.md");
    let row = records
        .lines()
        .find(|l| l.starts_with("| `other` |"))
        .expect("the other row");
    assert!(
        row.contains("`bf ask` refuses") || row.contains("do not set"),
        "{row}"
    );
    assert!(!ids(row), "{row}");

    let asking = read("harness/claude/skills/factory/asking.md");
    let step = asking
        .lines()
        .find(|l| l.starts_with("3. "))
        .expect("step 3");
    let other = &step[step
        .find("When the human gave their own answer")
        .expect("the Other example")..];
    let other = &other[..other.find(" Other words are the answer").unwrap()];
    assert!(
        !other.contains("\"note\"") && !other.contains("<note>"),
        "{other}"
    );
    assert!(
        step.contains("cleared answer") && step.contains("skip"),
        "{step}"
    );
    assert!(
        step.contains("no `choice`")
            && step.contains("`choices` entry")
            && step.contains("`other`")
            && step.contains("`note`"),
        "{step}"
    );
    assert!(!ids(step), "{step}");
}
