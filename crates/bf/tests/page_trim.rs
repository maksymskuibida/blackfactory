//! A published page holds only the parts its page kind uses. `bf render` reads the page plan the build step writes into the
//! template (`views/templates/page-parts.json`), keeps the parts the page's kind uses and leaves the rest out. These tests
//! pin that a page holds no part of another kind, that it stays under a size for its kind, that it draws exactly what the
//! whole template draws, and that a plan or a part that is broken is refused.

mod common;
use common::browser::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every sample page: its file name and its data.
fn samples() -> Vec<(String, Value)> {
    let mut v: Vec<(String, Value)> = fs::read_dir(root().join("views/samples"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .map(|p| {
            let data = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
            (p.file_name().unwrap().to_string_lossy().to_string(), data)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn sample(name: &str) -> (PathBuf, Value) {
    let p = root().join("views/samples").join(name);
    let data = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    (p, data)
}

/// The kind of page a sample is: the gates of the architecture and the screens are pages of their own.
fn page_name(data: &Value) -> String {
    let kind = data["kind"].as_str().unwrap().to_string();
    if kind == "gate" && !data["architecture"].is_null() {
        "gate-architecture".into()
    } else if kind == "gate" && !data["ui"].is_null() {
        "gate-ui".into()
    } else {
        kind
    }
}

fn rendered(data: &Value) -> String {
    bf::view::render(data, &joined_page()).unwrap_or_else(|e| panic!("did not render: {e:?}"))
}

fn whole(data: &Value) -> String {
    bf::view::render_whole(data, &joined_page()).unwrap_or_else(|e| panic!("did not render: {e:?}"))
}

/// The parts that belong to one page kind, each registered with `BF.part('<name>'`.
const KIND_PARTS: &[&str] = &[
    "amendment",
    "checkpoint",
    "coverage",
    "gate",
    "gate-architecture",
    "gate-ui",
    "index",
    "ledger",
    "map",
    "plan",
    "questions",
    "report",
    "rules",
    "run",
    "space",
    "workspace",
];

/// The kind parts a page of this name draws with. A gate page carries the coverage and plan parts for the blocks that
/// belong to them, and a checkpoint page the gate part for its criteria.
fn uses(name: &str) -> Vec<&str> {
    match name {
        "gate" => vec!["gate", "coverage", "plan"],
        "gate-architecture" => vec!["gate", "coverage", "plan", "gate-architecture"],
        "gate-ui" => vec!["gate", "coverage", "plan", "gate-ui"],
        "checkpoint" => vec!["checkpoint", "gate"],
        other => vec![KIND_PARTS.iter().find(|k| **k == other).unwrap_or_else(|| panic!("no part for {other}"))],
    }
}

fn holds(html: &str, part: &str) -> bool {
    html.contains(&format!("window.BF.part('{part}'"))
}

#[test]
fn a_page_holds_the_parts_of_its_own_kind_and_none_of_another_kind() {
    for (file, data) in samples() {
        let html = rendered(&data);
        let name = page_name(&data);
        let mut wanted = uses(&name);
        // the questions part comes with a page that has questions, whatever its kind
        if data["questions"].as_array().is_some_and(|q| !q.is_empty()) {
            wanted.push("questions");
        }
        // and a section block comes with the part that draws it
        for block in data["sections"].as_array().into_iter().flatten().flat_map(|s| s["blocks"].as_array().into_iter().flatten()) {
            wanted.extend(match block["type"].as_str() {
                Some("criteria" | "layers") => vec!["gate"],
                Some("coverage") => vec!["coverage"],
                Some("waves") => vec!["plan"],
                Some("meter" | "steps") => vec!["run"],
                _ => vec![],
            });
        }
        for part in KIND_PARTS {
            assert_eq!(holds(&html, part), wanted.contains(part), "{file}: the part `{part}` of a {name} page");
        }
        assert!(!html.contains("<!--bf:") && !html.contains("<!--/bf:"), "{file}: the plan or a part comment is still in the page");
    }
}

#[test]
fn a_page_of_a_kind_the_plan_does_not_know_holds_every_part() {
    let (_, mut data) = sample("ledger.json");
    data["kind"] = json!("a-kind-nobody-planned");
    let html = rendered(&data);
    for part in KIND_PARTS {
        assert!(holds(&html, part), "the part `{part}` is missing from a page the plan does not know");
    }
    assert_eq!(html.len(), whole(&data).len());
}

#[test]
fn a_page_is_never_larger_than_the_size_pinned_for_its_kind() {
    // The most a page of each kind may weigh, in bytes. A part added to a kind that does not draw with it, or a part that
    // grows past its room, fails here: raise a number only when the page really needs the bytes, and say so in the change.
    let caps: &[(&str, usize)] = &[
        // 223_000: the held checkpoint changes (marks on the changed records, the note, seven strings) need about 2.5 KB.
        ("amendment", 223_000),
        ("checkpoint", 200_000),
        ("coverage", 175_000),
        ("gate", 245_000),
        // 313_000: the review findings section on the architecture gate needs about 1.5 KB.
        ("gate-architecture", 313_000),
        ("gate-ui", 255_000),
        ("index", 160_000),
        ("ledger", 170_000),
        ("map", 205_000),
        ("plan", 175_000),
        ("questions", 215_000),
        ("report", 170_000),
        ("rules", 170_000),
        ("run", 175_000),
        ("space", 170_000),
        ("workspace", 170_000),
    ];
    let mut kinds = std::collections::BTreeSet::new();
    for (file, data) in samples() {
        let name = page_name(&data);
        let cap = caps.iter().find(|c| c.0 == name).unwrap_or_else(|| panic!("{file}: no size is pinned for a {name} page")).1;
        let (size, all) = (rendered(&data).len(), whole(&data).len());
        println!("{file:36} {name:18} {size:>7} of {all:>7} bytes, {}% of the whole template", size * 100 / all);
        assert!(size <= cap, "{file}: a {name} page is {size} bytes, over the {cap} pinned for it");
        assert!(size < all, "{file}: a {name} page is no smaller than the whole template ({size} of {all})");
        kinds.insert(name);
    }
    assert_eq!(kinds.len(), caps.len(), "a size is pinned for a kind no sample draws: {kinds:?}");
}

#[test]
fn the_unit_map_and_a_gate_page_are_well_under_the_whole_template() {
    for (file, most) in [("map-filled.json", 55), ("gate-requirements.json", 65), ("architecture-graph.json", 80)] {
        let (_, data) = sample(file);
        let (size, all) = (rendered(&data).len(), whole(&data).len());
        assert!(size * 100 <= all * most, "{file}: {size} of {all} bytes is over {most} percent");
    }
}

#[test]
fn the_plan_names_every_part_of_the_template_and_no_part_the_template_lacks() {
    let page = fs::read_to_string(joined_page()).unwrap();
    let in_template: std::collections::BTreeSet<String> = page
        .split("<!--bf:part ")
        .skip(1)
        .map(|s| s[..s.find("-->").unwrap()].to_string())
        .collect();
    let plan: Value = serde_json::from_str(&fs::read_to_string(root().join("views/templates/page-parts.json")).unwrap()).unwrap();
    let mut planned = std::collections::BTreeSet::new();
    let mut take = |v: &Value| v.as_array().unwrap().iter().for_each(|n| { planned.insert(n.as_str().unwrap().to_string()); });
    for entry in plan["kinds"].as_object().unwrap().values() {
        take(&entry["parts"]);
        entry["when"].as_object().into_iter().flatten().for_each(|(_, v)| take(v));
    }
    plan["when"].as_object().into_iter().flatten().for_each(|(_, v)| take(v));
    plan["blocks"].as_object().into_iter().flatten().for_each(|(_, v)| take(v));
    assert_eq!(planned, in_template);
    // and every kind a sample draws has a plan of its own
    for (file, data) in samples() {
        let kind = data["kind"].as_str().unwrap();
        assert!(plan["kinds"].get(kind).is_some(), "{file}: the plan has no `{kind}` kind");
    }
}

/// A small template with the build step's comments around two parts and the plan in front of them.
fn small(plan: &str) -> String {
    format!(
        "<html>\n<!--bf:pages {plan}-->\n<!--bf:part a-->\n<script>/*a*/</script>\n<!--/bf:part-->\n<!--bf:part b-->\n<script>/*b*/</script>\n<!--/bf:part-->\n<div>/*BF_DATA*/</div>\n</html>\n"
    )
}

#[test]
fn trim_keeps_the_parts_of_the_kind_and_those_a_field_of_the_data_calls_for() {
    let plan = r#"{"kinds":{"one":{"parts":["a"],"when":{"extra":["b"]}},"two":{"parts":["a"]}},"when":{"more":["b"]},"blocks":{"gauge":["b"]}}"#;
    let t = small(plan);
    let has = |data: Value, p: &str| bf::view::trim::trim(&t, &data).unwrap().contains(&format!("/*{p}*/"));
    assert!(has(json!({"kind": "one"}), "a") && !has(json!({"kind": "one"}), "b"));
    assert!(has(json!({"kind": "one", "extra": [1]}), "b"), "a field of the kind's `when` calls for its part");
    assert!(!has(json!({"kind": "one", "extra": []}), "b") && !has(json!({"kind": "one", "extra": null}), "b") && !has(json!({"kind": "one", "extra": false}), "b"));
    assert!(!has(json!({"kind": "two", "extra": [1]}), "b"), "the `when` of one kind does not reach another");
    assert!(has(json!({"kind": "two", "more": {"x": 1}}), "b"), "the `when` of the plan reaches every kind");
    assert!(has(json!({"kind": "two", "more": {}}), "b"), "an object with no key is there to draw, as it is in the page's own script");
    // a section block of a type the plan names calls for its part on a page of any kind
    let with = |t: &str| json!({"kind": "two", "sections": [{"id": "s", "blocks": [{"type": "text", "text": "x"}, {"type": t}]}]});
    assert!(has(with("gauge"), "b"), "a block of a type of the plan's `blocks` calls for its part");
    assert!(!has(with("other"), "b") && !has(json!({"kind": "two", "sections": [{"id": "s"}]}), "b"));
    // a kind the plan does not list keeps every part, and the comments go in every case
    let all = bf::view::trim::trim(&t, &json!({"kind": "three"})).unwrap();
    assert!(all.contains("/*a*/") && all.contains("/*b*/") && !all.contains("<!--"), "{all}");
    assert!(all.contains("/*BF_DATA*/"), "the data marker stays for the renderer");
}

#[test]
fn a_template_with_no_plan_comes_out_as_it_went_in() {
    let t = "<html>\n<div>/*BF_DATA*/</div>\n</html>\n";
    assert_eq!(bf::view::trim::trim(t, &json!({"kind": "ledger"})).unwrap(), t);
    assert_eq!(bf::view::trim::whole(t).unwrap(), t);
}

#[test]
fn a_plan_that_names_a_missing_part_or_a_part_never_closed_is_refused_with_the_way_out() {
    let plan = |p: &str| small(&format!(r#"{{"kinds":{{"one":{{"parts":{p}}}}}}}"#));
    let data = json!({"kind": "one"});
    for (what, t, why) in [
        ("a part the template lacks", plan(r#"["a","zzz"]"#), "zzz"),
        ("a part never closed", plan(r#"["a"]"#).replacen("<!--/bf:part-->\n", "", 1), "never closed"),
        ("a plan that is not JSON", small("{not json"), "not JSON"),
        ("a plan comment never closed", "<!--bf:pages {}".to_string(), "not closed"),
    ] {
        let e = bf::view::trim::trim(&t, &data).expect_err(what);
        let text = format!("{e:?}");
        assert!(text.contains(why), "{what}: {text}");
        assert!(text.contains("build.py"), "{what}: the refusal does not say how to build the template again: {text}");
    }
}

/// The page, drawn with every row and section open and settled: what is on it, and how each thing looks. A rule of a part that
/// was left out would show as a different size or colour on something the page draws.
const DRAWN: &str = "
    /* a transition caught half way would look different from one run to the next */
    const still = document.createElement('style');
    still.textContent = '*, *::before, *::after { transition: none !important; animation: none !important; }';
    document.head.appendChild(still);
    document.querySelectorAll('details').forEach(d => { d.open = true; });
    document.querySelectorAll('button[aria-expanded=\"false\"]').forEach(b => { try { b.click(); } catch (e) { } });
    const raf = () => new Promise(r => requestAnimationFrame(() => r()));
    await document.fonts.ready; await raf(); await raf(); await raf();
    const app = document.getElementById('app');
    const props = ['color', 'backgroundColor', 'fontSize', 'fontWeight', 'fontFamily', 'lineHeight', 'display', 'position', 'marginTop', 'marginRight',
                   'marginBottom', 'marginLeft', 'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'borderTopWidth', 'borderTopStyle',
                   'borderTopColor', 'borderRadius', 'opacity', 'textDecorationLine', 'textTransform', 'letterSpacing', 'boxShadow', 'overflowX', 'zIndex'];
    const look = [...app.querySelectorAll('*')].map(e => {
        const c = getComputedStyle(e), r = e.getBoundingClientRect();
        const glyphs = ['::before', '::after'].map(q => getComputedStyle(e, q).content).join(' ');
        return e.tagName + '.' + String(e.getAttribute('class')) + ' ' + [r.width, r.height].map(x => Math.round(x * 10) / 10).join('x') + ' ' + props.map(p => c[p]).join('|') + ' ' + glyphs;
    });
    /* a read mark or toggle is drawn in one state; the glyph of each of its other states is a rule of the page too */
    app.querySelectorAll('.rd-mark, .rd-toggle').forEach(e => {
        const was = [e.getAttribute('aria-pressed'), e.getAttribute('class')];
        const content = () => getComputedStyle(e, '::before').content;
        const states = e.classList.contains('rd-toggle')
            ? ['false', 'true'].map(v => { e.setAttribute('aria-pressed', v); return content(); })
            : ['read', 'unread', 'changed'].map(v => { e.setAttribute('class', 'rd-mark ' + v); return content(); });
        if (was[0] === null) e.removeAttribute('aria-pressed'); else e.setAttribute('aria-pressed', was[0]);
        e.setAttribute('class', was[1]);
        look.push('states ' + was[1] + ' ' + states.join('|'));
    });
    return { app: app.innerHTML, title: document.title, look };";

const SIZES_AND_SCHEMES: [(Size, Scheme); 4] = [
    (Size::Desktop, Scheme::Light),
    (Size::Phone, Scheme::Light),
    (Size::Desktop, Scheme::Dark),
    (Size::Phone, Scheme::Dark),
];

/// The page at `path` drawn from the cut template and from the whole one: the same markup, and the same look for every thing on it.
fn assert_drawn_the_same(what: &str, path: &Path, size: Size, scheme: Scheme) {
    let cut = run_sample(path, size, scheme, DRAWN);
    let all = run_sample_whole(path, size, scheme, DRAWN);
    assert!(cut.errors.is_empty(), "{what}: the cut page has script errors: {:?}", cut.errors);
    assert!(all.errors.is_empty(), "{what}: the whole page has script errors: {:?}", all.errors);
    assert_eq!(cut.result["title"], all.result["title"], "{what}");
    assert!(cut.result["app"] == all.result["app"], "{what}: the page drew differently without the parts of other kinds");
    let (a, b) = (cut.result["look"].as_array().unwrap(), all.result["look"].as_array().unwrap());
    assert_eq!(a.len(), b.len(), "{what}: the cut page draws a different number of things");
    if let Some(i) = (0..a.len()).find(|i| a[*i] != b[*i]) {
        panic!("{what}: the {}th thing looks different without the parts of other kinds:\n  cut:   {}\n  whole: {}", i + 1, a[i], b[i]);
    }
}

/// Every sample of a page name draws the same cut down to its parts as from the whole template, at both sizes and in both colour schemes.
fn draws_the_same(name: &str) {
    let mut seen = 0;
    for (file, data) in samples() {
        if page_name(&data) != name {
            continue;
        }
        let path = root().join("views/samples").join(&file);
        for (size, scheme) in SIZES_AND_SCHEMES {
            assert_drawn_the_same(&file, &path, size, scheme);
            seen += 1;
        }
    }
    assert!(seen > 0, "no sample draws a {name} page");
}

/// A section block of the contract, as a sample page carries it.
fn block_of(kind: &str) -> Value {
    let sections = samples().into_iter().flat_map(|(_, d)| d["sections"].as_array().cloned().unwrap_or_default());
    let blocks = sections.flat_map(|s| s["blocks"].as_array().cloned().unwrap_or_default());
    blocks.into_iter().find(|b| b["type"] == kind).unwrap_or_else(|| panic!("no sample page carries a `{kind}` block"))
}

/// The contract lets any page carry any section block, so a page of every kind with this block in a section of its own draws it
/// the same cut down as from the whole template, whichever part the block is drawn by.
fn draws_the_block_the_same(block_type: &str) {
    let block = block_of(block_type);
    let dir = tempfile::tempdir().unwrap();
    let mut kinds = std::collections::BTreeSet::new();
    for (file, mut data) in samples() {
        let name = page_name(&data);
        if !kinds.insert(name.clone()) {
            continue;
        }
        let section = json!({"id": "extra-block", "title": "A section with one block", "open": true, "blocks": [block.clone()], "rows": []});
        match data["sections"].as_array_mut() {
            Some(list) => list.push(section),
            None => data["sections"] = json!([section]),
        }
        let path = dir.path().join(&file);
        fs::write(&path, data.to_string()).unwrap();
        for (size, scheme) in [(Size::Desktop, Scheme::Light), (Size::Phone, Scheme::Light)] {
            assert_drawn_the_same(&format!("{file} with a {block_type} block"), &path, size, scheme);
        }
    }
    assert!(kinds.len() >= 16, "the blocks were tried on {kinds:?} only");
}

macro_rules! drawn_the_same {
    ($($test:ident: $name:literal,)*) => { $(
        #[test]
        fn $test() { draws_the_same($name); }
    )* };
}

drawn_the_same! {
    an_amendment_page_draws_the_same_cut_down_as_whole: "amendment",
    a_checkpoint_page_draws_the_same_cut_down_as_whole: "checkpoint",
    a_coverage_page_draws_the_same_cut_down_as_whole: "coverage",
    a_gate_page_draws_the_same_cut_down_as_whole: "gate",
    an_architecture_gate_page_draws_the_same_cut_down_as_whole: "gate-architecture",
    a_ui_gate_page_draws_the_same_cut_down_as_whole: "gate-ui",
    an_index_page_draws_the_same_cut_down_as_whole: "index",
    a_ledger_page_draws_the_same_cut_down_as_whole: "ledger",
    a_unit_map_page_draws_the_same_cut_down_as_whole: "map",
    a_plan_page_draws_the_same_cut_down_as_whole: "plan",
    a_questions_page_draws_the_same_cut_down_as_whole: "questions",
    a_report_page_draws_the_same_cut_down_as_whole: "report",
    a_rules_page_draws_the_same_cut_down_as_whole: "rules",
    a_run_page_draws_the_same_cut_down_as_whole: "run",
    a_space_page_draws_the_same_cut_down_as_whole: "space",
    a_workspace_page_draws_the_same_cut_down_as_whole: "workspace",
}

macro_rules! block_drawn_the_same {
    ($($test:ident: $block:literal,)*) => { $(
        #[test]
        fn $test() { draws_the_block_the_same($block); }
    )* };
}

block_drawn_the_same! {
    a_criteria_block_draws_the_same_on_every_kind_cut_down_as_whole: "criteria",
    a_layers_block_draws_the_same_on_every_kind_cut_down_as_whole: "layers",
    a_steps_block_draws_the_same_on_every_kind_cut_down_as_whole: "steps",
    a_waves_block_draws_the_same_on_every_kind_cut_down_as_whole: "waves",
    a_coverage_block_draws_the_same_on_every_kind_cut_down_as_whole: "coverage",
    a_meter_block_draws_the_same_on_every_kind_cut_down_as_whole: "meter",
}
