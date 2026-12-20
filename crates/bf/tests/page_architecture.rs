//! C-7, R-16, R-17, R-18, R-19, R-21, S-2, D-31, D-36, D-42, D-68: the architecture gate part. Each test draws a sample
//! through the joined page in a headless Chrome and looks at what the part drew: the threats section first, the layered
//! graph with its toggle buttons and detail panel, the folded file trees, the entities and the problem signals.

mod common;
use common::browser::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn sample() -> PathBuf {
    root().join("views/samples/architecture-graph.json")
}
fn words() -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(root().join("views/contract/strings/gate-architecture.json")).unwrap(),
    )
    .unwrap()
}
/// A word of the shared marks of a selection's neighbours.
fn rel_word(k: &str) -> String {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(root().join("views/contract/strings/common-rel.json")).unwrap()).unwrap();
    v[k].as_str().unwrap_or_else(|| panic!("no string {k}")).to_string()
}
fn word(k: &str) -> String {
    words()[k].as_str().unwrap_or_else(|| panic!("no string {k}")).to_string()
}
/// A word of a shared strings file.
fn shared_word(file: &str, k: &str) -> String {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(root().join("views/contract/strings").join(file)).unwrap()).unwrap();
    v[k].as_str().unwrap_or_else(|| panic!("no string {k} in {file}")).to_string()
}

/// A variant of the sample, written to `dir`, after `edit` changed its page data.
fn variant(dir: &tempfile::TempDir, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(sample()).unwrap()).unwrap();
    edit(&mut v);
    let p = dir.path().join("variant.json");
    std::fs::write(&p, serde_json::to_string(&v).unwrap()).unwrap();
    p
}

const PRE: &str = "
const $ = s => document.querySelector(s), $$ = s => [...document.querySelectorAll(s)];
const node = id => $('[data-node=\"' + id + '\"]');
const raf = () => new Promise(r => requestAnimationFrame(() => r()));
const key = (e, k) => e.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
await raf(); await raf();
";

fn run(path: &Path, size: Size, body: &str) -> PageRun {
    let r = run_sample(path, size, Scheme::Light, &format!("{PRE}{body}"));
    assert!(r.errors.is_empty(), "script errors: {:?}", r.errors);
    r
}

#[test]
fn one_node_per_component_one_edge_per_dependency_each_node_a_button() {
    let r = run(&sample(), Size::Desktop, "
        return { nodes: $$('[data-node]').map(n => ({ tag: n.tagName, id: n.dataset.node, pressed: n.getAttribute('aria-pressed'), name: n.getAttribute('aria-label'), h: n.getBoundingClientRect().height })),
                 edges: $$('path.ar-edge').length, tab: $$('[data-node]').every(n => n.tabIndex >= 0) };");
    let nodes = r.result["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 5);
    assert_eq!(r.result["edges"], 5);
    assert_eq!(r.result["tab"], true);
    for n in nodes {
        assert_eq!(n["tag"], "BUTTON");
        assert_eq!(n["pressed"], "false");
        assert!(n["h"].as_f64().unwrap() >= 24.0);
    }
    let c2 = nodes.iter().find(|n| n["id"] == "C-2").unwrap()["name"].as_str().unwrap().to_string();
    assert!(c2.contains("C-2") && c2.contains("Reports") && c2.contains("application"), "{c2}");
}

#[test]
fn the_palette_has_eight_tokens_and_nodes_take_their_layer_colour_or_the_neutral_one() {
    let tokens: Value = serde_json::from_str(&std::fs::read_to_string(root().join("views/tokens/tokens.json")).unwrap()).unwrap();
    for theme in ["light", "dark"] {
        for i in 1..=8 {
            assert!(tokens[theme][format!("layer-{i}")].is_string(), "{theme} layer-{i}");
        }
        assert!(tokens[theme]["layer-neutral"].is_string());
    }
    let r = run(&sample(), Size::Desktop, "
        const col = n => getComputedStyle(n).borderLeftColor;
        const tok = name => { const p = document.createElement('i'); p.style.color = 'var(--' + name + ')'; document.body.appendChild(p); const c = getComputedStyle(p).color; p.remove(); return c; };
        return { c1: col(node('C-1')) === tok('layer-1'), c2: col(node('C-2')) === tok('layer-2'), c3: col(node('C-3')) === tok('layer-3'), c4: col(node('C-4')) === tok('layer-4'),
                 c5: col(node('C-5')) === tok('layer-neutral'), mark5: node('C-5').textContent, mark1: node('C-1').textContent };");
    for k in ["c1", "c2", "c3", "c4", "c5"] {
        assert_eq!(r.result[k], true, "{k}");
    }
    assert!(r.result["mark5"].as_str().unwrap().contains(&word("layer.unknown")));
    assert!(!r.result["mark1"].as_str().unwrap().contains(&word("layer.unknown")));
}

#[test]
fn a_layer_the_revised_list_leaves_out_turns_its_node_neutral_with_the_unknown_mark() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        v["architecture"]["layers"] = serde_json::json!({"list": ["interface", "application", "domain"], "source": "project", "decision": "D-9"});
        for n in v["architecture"]["nodes"].as_array_mut().unwrap() {
            if n["layer"] == "infrastructure" { n["known_layer"] = false.into(); }
        }
    });
    let r = run(&p, Size::Desktop, "
        const tok = name => { const p = document.createElement('i'); p.style.color = 'var(--' + name + ')'; document.body.appendChild(p); const c = getComputedStyle(p).color; p.remove(); return c; };
        return { neutral: getComputedStyle(node('C-4')).borderLeftColor === tok('layer-neutral'), text: node('C-4').textContent, name: node('C-4').getAttribute('aria-label'),
                 legend: $$('.ar-legend li').map(l => l.textContent), source: $('.ar-strip').textContent };");
    assert_eq!(r.result["neutral"], true);
    assert!(r.result["text"].as_str().unwrap().contains(&word("layer.unknown")));
    assert!(r.result["name"].as_str().unwrap().contains("C-4"));
    let legend: Vec<&str> = r.result["legend"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(&legend[..3], ["interface", "application", "domain"]);
    assert!(legend.iter().any(|l| l.contains(&word("layer.unknown"))));
}

#[test]
fn the_legend_lists_the_layers_in_order_and_says_whether_it_is_the_preset() {
    let r = run(&sample(), Size::Desktop, "
        return { legend: $$('.ar-legend li').map(l => l.textContent), words: $$('.ar-strip').map(s => s.textContent),
                 bands: $$('.ar-band').map(b => b.dataset.layer) };");
    let legend: Vec<&str> = r.result["legend"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(&legend[..4], ["interface", "application", "domain", "infrastructure"]);
    assert!(r.result["words"].as_array().unwrap().iter().any(|w| w == &Value::String(word("layers.preset"))));
    let bands: Vec<&str> = r.result["bands"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(&bands[..4], ["interface", "application", "domain", "infrastructure"]);
}

#[test]
fn pressing_a_node_selects_it_marks_its_direct_neighbours_dims_the_rest_and_fills_the_panel() {
    let r = run(&sample(), Size::Desktop, "
        const before = document.activeElement && document.activeElement.id;
        node('C-2').click(); await raf(); await raf();
        const edges = $$('path.ar-edge').map(e => ({ from: e.dataset.from, to: e.dataset.to, s: e.dataset.strength }));
        const panel = $('#ar-panel'), p = k => (panel.querySelector('[data-panel=\"' + k + '\"]') || {}).textContent || '';
        const line = l => { const ll = l.querySelector('.ar-ll'); return ll ? [...ll.children].map(c => c.textContent).join(' ') : l.textContent; };
        const links = k => [...panel.querySelectorAll('[data-panel=\"' + k + '\"] li')].map(l => ({ text: line(l), link: !!l.querySelector('a.ar-ll') }));
        return { pressed: $$('[data-node]').filter(n => n.getAttribute('aria-pressed') === 'true').map(n => n.dataset.node),
                 dimmed: $$('[data-node].dim').map(n => n.dataset.node), rel: Object.fromEntries($$('[data-node][data-rel]').map(n => [n.dataset.node, [n.dataset.rel, n.querySelector('.ar-rel').textContent]])), edges, head: panel.querySelector('h3').textContent, layer: p('layer'),
                 dep: links('depends_on'), depby: links('depended_by'), files: [...panel.querySelectorAll('[data-panel=\"files\"] .ft-fold')].map(b => [b.getAttribute('aria-expanded'), b.textContent]),
                 ents: [...panel.querySelectorAll('[data-panel=\"entities\"] > ul > li')].map(l => [l.dataset.entity, [...l.querySelectorAll('li')].map(x => x.textContent)]),
                 reqs: links('requirements'), decs: links('decisions'), thr: links('threats'), sigs: [...panel.querySelectorAll('[data-panel=\"signals\"] li')].map(l => l.textContent),
                 text: panel.textContent, live: $('#ar-live').textContent, focusMoved: (document.activeElement && document.activeElement.id) !== before };");
    let v = &r.result;
    assert_eq!(v["pressed"], serde_json::json!(["C-2"]));
    let mut dim: Vec<String> = v["dimmed"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    dim.sort();
    assert_eq!(dim, ["C-5"]);
    assert_eq!(v["rel"], serde_json::json!({ "C-1": ["user", rel_word("rel.user")], "C-3": ["dep", rel_word("rel.dep")], "C-4": ["both", rel_word("rel.both")] }));
    for e in v["edges"].as_array().unwrap() {
        let touches = e["from"] == "C-2" || e["to"] == "C-2";
        assert_eq!(e["s"], if touches { "full" } else { "dim" }, "{e}");
    }
    assert_eq!(v["head"], "C-2 Reports");
    assert!(v["layer"].as_str().unwrap().contains("application"));
    let texts = |k: &str| -> Vec<String> { v[k].as_array().unwrap().iter().map(|x| x["text"].as_str().unwrap().to_string()).collect() };
    assert_eq!(texts("dep"), ["C-3 Store", "C-4 Disk"]);
    assert_eq!(texts("depby"), ["C-1 Screen", "C-4 Disk"]);
    assert!(v["dep"].as_array().unwrap().iter().all(|x| x["link"] == true));
    // the reports folder holds 6 files and starts folded; the view folder holds 2 and is open
    let files = v["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f[0] == "false" && f[1].as_str().unwrap().contains("reports") && f[1].as_str().unwrap().contains('6')), "{files:?}");
    assert!(files.iter().any(|f| f[0] == "true" && f[1].as_str().unwrap().contains("view")), "{files:?}");
    assert_eq!(v["ents"], serde_json::json!([["Report", ["id", "place"]], ["Photo", ["path", "taken_at"]]]));
    assert_eq!(v["reqs"][0]["text"], "R-5 Report a place");
    assert_eq!(v["reqs"][0]["link"], false);
    assert_eq!(v["decs"][0]["link"], true);
    assert_eq!(v["thr"][0]["link"], true);
    assert!(v["sigs"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("depend on each other")));
    assert_eq!(v["live"], "C-2 Reports selected");
    assert_eq!(v["focusMoved"], false);
}

#[test]
fn the_panel_lists_what_the_page_data_holds_and_nothing_a_record_outside_it_says() {
    let r = run(&sample(), Size::Desktop, "
        node('C-2').click(); await raf(); await raf();
        const t = $('#ar-panel').textContent + ' ' + $$('#ar-panel .ar-ll').map(ll => [...ll.children].map(c => c.textContent).join(' ')).join(' | ');
        return { text: t, hasR905: t.includes('R-905'), hasF905: t.includes('F-905'), r5link: !!$$('#ar-panel a').find(a => a.textContent.includes('R-5')),
                 links: $$('#ar-panel [data-ar-go]').map(a => a.dataset.arGo) };");
    let v = &r.result;
    assert_eq!(v["hasR905"], false);
    assert_eq!(v["hasF905"], false);
    assert_eq!(v["r5link"], false);
    let t = v["text"].as_str().unwrap();
    assert!(t.contains("R-5 Report a place") && t.contains("D-905") && t.contains("TH-905"));
    let links: Vec<&str> = v["links"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert!(links.contains(&"D-905") && links.contains(&"TH-905") && links.contains(&"C-2"));
}

#[test]
fn enter_and_space_select_escape_clears_and_focus_stays() {
    let r = run(&sample(), Size::Desktop, "
        node('C-2').focus(); key(node('C-2'), 'Enter'); await raf(); await raf();
        const a = node('C-2').getAttribute('aria-pressed');
        node('C-3').focus(); key(node('C-3'), ' '); await raf(); await raf();
        const b = [node('C-2').getAttribute('aria-pressed'), node('C-3').getAttribute('aria-pressed')];
        key(document.activeElement, 'Escape'); await raf(); await raf();
        return { a, b, none: $$('[data-node][aria-pressed=\"true\"]').length, empty: $('#ar-panel [data-empty]').textContent, focus: document.activeElement.dataset.node,
                 counts: [...$$('#ar-panel li')].map(l => l.textContent.trim()), live: $('#ar-live').textContent };");
    let v = &r.result;
    assert_eq!(v["a"], "true");
    assert_eq!(v["b"], serde_json::json!(["false", "true"]));
    assert_eq!(v["none"], 0);
    assert_eq!(v["empty"], word("panel.empty"));
    assert_eq!(v["focus"], "C-3");
    assert_eq!(v["live"], "");
    assert!(v["counts"].as_array().unwrap().iter().any(|c| c == "application: 1"));
}

#[test]
fn a_panel_link_selects_that_component_and_open_goes_to_the_card() {
    let r = run(&sample(), Size::Desktop, "
        node('C-2').click(); await raf(); await raf();
        $$('#ar-panel [data-panel=\"depends_on\"] a').find(a => a.textContent.startsWith('C-4')).click(); await raf(); await raf();
        const sel = $$('[data-node][aria-pressed=\"true\"]').map(n => n.dataset.node);
        node('C-2').click(); await raf(); await raf();
        $('#ar-panel [data-open]').click(); await raf(); await raf();
        const card = $('[data-record=\"C-2\"]');
        return { sel, open: card.querySelector('.ar-cardbody').hidden === false, expanded: card.querySelector('.ar-fold').getAttribute('aria-expanded'),
                 focus: document.activeElement === card.querySelector('.rc-title'), sectionOpen: $('#sec-component .ar-body').hidden === false };");
    let v = &r.result;
    assert_eq!(v["sel"], serde_json::json!(["C-4"]));
    assert_eq!(v["open"], true);
    assert_eq!(v["expanded"], "true");
    assert_eq!(v["focus"], true);
    assert_eq!(v["sectionOpen"], true);
}

#[test]
fn at_390_the_panel_sits_under_the_graph_frame_and_only_the_frame_scrolls_sideways() {
    let r = run(&sample(), Size::Phone, "
        node('C-2').click(); await raf(); await raf();
        const f = $('[data-frame]').getBoundingClientRect(), p = $('#ar-panel').getBoundingClientRect(), h = $('#ar-panel h3').getBoundingClientRect();
        const list = $('.ar-edges').getBoundingClientRect();
        return { frameW: f.width, panelW: p.width, panelTop: p.top + window.scrollY, frameBottom: f.bottom + window.scrollY, hr: [h.top, h.bottom, window.innerHeight, window.scrollY], headInView: h.top >= 0 && h.bottom <= window.innerHeight,
                 listAfter: list.top + window.scrollY >= p.bottom + window.scrollY - 1, frameScrolls: $('[data-frame]').scrollWidth > $('[data-frame]').clientWidth,
                 docW: document.documentElement.scrollWidth, view: window.innerWidth };");
    let v = &r.result;
    assert!(v["panelTop"].as_f64().unwrap() >= v["frameBottom"].as_f64().unwrap() - 1.0);
    assert!((v["panelW"].as_f64().unwrap() - v["frameW"].as_f64().unwrap()).abs() < 2.0, "{v}");
    assert_eq!(v["headInView"], true, "{v}");
    assert_eq!(v["listAfter"], true);
    assert!(v["docW"].as_f64().unwrap() <= v["view"].as_f64().unwrap());
    assert!(!r.scrolls_sideways());
}

#[test]
fn the_threats_section_comes_first_and_each_threat_is_point_by_point_and_open() {
    let r = run(&sample(), Size::Desktop, "
        const secs = $$('main > section.card').map(s => s.id);
        const th = id => { const c = $('[data-record=\"' + id + '\"]'); return { open: !c.closest('[hidden]'), fields: ['attack','mitigation','rejected','not_covered'].map(f => { const b = c.querySelector('[data-field=\"' + f + '\"]'); return [f, b.querySelectorAll('li').length, b.textContent]; }), protects: (c.querySelector('[data-field=\"protects\"]') || {}).textContent }; };
        return { secs, t1: th('TH-1'), t3: th('TH-3'), t4: th('TH-4'), marks: $$('#sec-threats_security_legal .rd-mark').length, toggles: $$('#sec-threats_security_legal [data-read-toggle]').length,
                 expanded: $('#sec-threats_security_legal .sx-fold').getAttribute('aria-expanded'), head: $('#sec-threats_security_legal .sx-counts').textContent };");
    let v = &r.result;
    assert_eq!(v["secs"][0], "sec-threats_security_legal");
    assert_eq!(v["t1"]["open"], true);
    assert!(v["t1"]["protects"].as_str().unwrap().contains("the reports of C-1"));
    let count = |t: &str, f: usize| v[t]["fields"][f][1].as_u64().unwrap();
    assert_eq!((count("t1", 0), count("t1", 1), count("t1", 2), count("t1", 3)), (2, 2, 1, 1));
    // a string field is one point, never split
    assert_eq!((count("t3", 0), count("t3", 3)), (1, 0));
    assert!(v["t3"]["fields"][3][2].as_str().unwrap().contains(&word("threat.not_covered_none")));
    assert!(v["t4"]["fields"][2][2].as_str().unwrap().contains(&word("field.none")));
    assert!(v["t4"]["fields"][3][2].as_str().unwrap().contains(&word("threat.not_covered_none")));
    assert!(v["marks"].as_u64().unwrap() >= 6 && v["toggles"].as_u64().unwrap() >= 6);
    assert_eq!(v["expanded"], "true");
    let head = v["head"].as_str().unwrap();
    assert!(head.contains("4 threats") && head.contains("2 threats leave gaps open") && head.contains("unread"), "{head}");
}

#[test]
fn the_threats_section_folds_to_its_head_and_keeps_its_counts_and_a_record_can_be_marked_read() {
    let r = run(&sample(), Size::Desktop, "
        const sec = $('#sec-threats_security_legal');
        sec.querySelector('.sx-fold').click(); await raf(); await raf();
        const folded = [sec.querySelector('.ar-body').hidden, sec.querySelector('.sx-fold').getAttribute('aria-expanded'), sec.querySelector('.sx-counts').textContent];
        sec.querySelector('.sx-fold').click(); await raf(); await raf();
        const t = sec.querySelector('[data-record=\"TH-1\"] [data-read-toggle]');
        t.click(); await raf(); await raf();
        const after = [t.getAttribute('aria-pressed'), sec.querySelector('[data-record=\"TH-1\"] .rd-mark').textContent, sec.querySelector('.sx-counts').textContent];
        return { folded, after };");
    let v = &r.result;
    assert_eq!(v["folded"][0], true);
    assert_eq!(v["folded"][1], "false");
    let c = v["folded"][2].as_str().unwrap();
    assert!(c.contains("4 threats") && c.contains("unread") && c.contains("leave gaps open"), "{c}");
    assert_eq!(v["after"][0], "true");
    assert_eq!(v["after"][1], "Read");
}

#[test]
fn the_threats_head_reads_each_count_once_with_a_space_between_and_never_glued() {
    let r = run(&sample(), Size::Desktop, &format!("{COUNT_PIECES}
        const head = () => $('#sec-threats_security_legal .sx-counts');
        const read = () => ({{ text: head().textContent, pieces: countPieces(head()) }});
        const first = read();
        /* marking a threat read under the unread filter adds the hidden count to the head */
        $('[data-record=\"TH-3\"] [data-read-toggle]').click(); await raf(); await raf();
        return {{ first, after: read() }};"));
    let pieces = |v: &Value| -> Vec<String> { v["pieces"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
    let gaps = word("threat.gaps_other").replace("{n} ", "");
    let (first, after) = (&r.result["first"], &r.result["after"]);
    assert_counts_not_glued("the threats head", first["text"].as_str().unwrap(), &pieces(first));
    // the summary of the threats is drawn once, whatever else the head says
    assert_eq!(pieces(first).iter().filter(|p| p.ends_with(" threats")).count(), 1, "{first}");
    assert_eq!(pieces(first).iter().filter(|p| p.contains(&gaps)).count(), 1, "{first}");
    // and the head still reads in pieces once a read threat is hidden
    let hidden = shared_word("common-sections.json", "sections.hidden_other").replace("{n} ", "");
    assert!(pieces(after).iter().any(|p| p.ends_with(&hidden)), "the hidden count is not in the head: {after}");
    assert_counts_not_glued("the threats head after a threat is read", after["text"].as_str().unwrap(), &pieces(after));
    // and the section's strip says only the markets, not the counts again
    let strip = run(&sample(), Size::Desktop, "return $('#sec-threats_security_legal .ar-strip').textContent;").result;
    assert!(!strip.as_str().unwrap().contains("threat"), "{strip}");
}

#[test]
fn a_threat_shows_its_severity_beside_its_title_even_folded_and_an_old_record_shows_none() {
    let r = run(&sample(), Size::Desktop, "
        const sev = id => { const t = $('[data-record=\"' + id + '\"] [data-severity]'); return t ? { level: t.dataset.severity, text: t.textContent, bg: getComputedStyle(t).backgroundColor, seen: t.getBoundingClientRect().height > 0 } : null; };
        const tok = name => { const p = document.createElement('i'); p.style.color = 'var(--' + name + ')'; document.body.appendChild(p); const c = getComputedStyle(p).color; p.remove(); return c; };
        return { t1: sev('TH-1'), t3: sev('TH-3'), t4: sev('TH-4'), t905: sev('TH-905'), folded: $('[data-record=\"TH-1\"] .gr-open').getAttribute('aria-expanded'), crit: tok('crit-bg'), med: tok('med-bg') };");
    let v = &r.result;
    assert_eq!(v["folded"], "false", "the card is folded and still shows its severity");
    let level = |l: &str| shared_word("common-findings.json", &format!("findings.level_{l}"));
    let sev = |l: &str| word("threat.severity").replace("{level}", &level(l));
    assert_eq!((v["t1"]["level"].as_str(), v["t1"]["text"].as_str(), v["t1"]["seen"].as_bool()), (Some("critical"), Some(sev("critical").as_str()), Some(true)), "{v}");
    assert_eq!((v["t3"]["level"].as_str(), v["t3"]["text"].as_str()), (Some("medium"), Some(sev("medium").as_str())), "{v}");
    assert_eq!(v["t1"]["bg"], v["crit"], "critical takes the critical colour");
    assert_eq!(v["t3"]["bg"], v["med"], "medium takes the medium colour");
    assert!(v["t4"].is_null() && v["t905"].is_null(), "a threat with no severity shows none: {v}");
}

#[test]
fn a_threat_card_names_its_parts_in_plain_words_in_the_order_a_person_reads_them() {
    let r = run(&sample(), Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const head = f => { const h = c.querySelector('[data-field=\"' + f + '\"] h4'); return h ? h.textContent : null; };
        return { protects: head('protects'), attack: head('attack'), mitigation: head('mitigation'), not_covered: head('not_covered'), rejected: head('rejected'),
                 order: [...c.querySelectorAll('.ar-list')].map(x => x.dataset.field), text: c.textContent };");
    let v = &r.result;
    assert_eq!(v["protects"], word("threat.protects"));
    for (f, n) in [("attack", "2"), ("mitigation", "2"), ("not_covered", "1"), ("rejected", "1")] {
        let points = if n == "1" { "1 point" } else { "2 points" };
        assert_eq!(v[f], format!("{} {}", word(&format!("threat.{f}")), points), "{f}: {v}");
    }
    assert_eq!(v["order"], serde_json::json!(["attack", "mitigation", "not_covered", "rejected"]));
    let text = v["text"].as_str().unwrap();
    for old in ["Attack points", "Mitigation points", "Rejected points", "Not covered"] {
        assert!(!text.contains(old), "the old label {old:?} is gone: {text}");
    }
}

#[test]
fn a_threat_card_lists_the_records_it_links_to_and_the_ones_on_the_page_are_links() {
    let r = run(&sample(), Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const chips = [...c.querySelectorAll('.ar-links [data-link]')].map(a => [a.dataset.link, a.tagName, a.textContent, a.getAttribute('href')]);
        const none = !$('[data-record=\"TH-3\"] .ar-links');
        $('[data-record=\"TH-1\"] a[data-link=\"C-3\"]').click(); await raf(); await raf();
        const target = $('[data-record=\"C-3\"] .gr-open');
        return { chips, none, head: c.querySelector('.ar-links h4').textContent, opened: target && target.getAttribute('aria-expanded') };");
    let v = &r.result;
    assert_eq!(v["head"], word("threat.links"));
    assert_eq!(v["chips"], serde_json::json!([
        ["C-3", "A", "C-3 Store", "#C-3"], ["C-1", "A", "C-1 Screen", "#C-1"], ["R-4", "SPAN", "R-4 Reports stay private.", null]]), "{v}");
    assert_eq!(v["none"], true, "a threat that links to nothing shows no list");
    assert_eq!(v["opened"], "true", "pressing a linked record opens its card");
}

/// The mark a viewer gives a threat is kept against the threat's own words. The titles of the records it links to are looked up
/// when the page is built, so renaming one of them must not turn the threat back to unread; changing the threat's own text must.
#[test]
fn a_read_mark_survives_a_linked_record_being_renamed_but_not_the_threat_changing() {
    let d = tempfile::tempdir().unwrap();
    let kept = |edit: &dyn Fn(&mut Value)| -> String {
        let path = variant(&d, |v| {
            for s in v["sections"].as_array_mut().unwrap() {
                for r in s["rows"].as_array_mut().into_iter().flatten() {
                    if r["id"] == "TH-1" {
                        edit(&mut r["threat"]);
                    }
                }
            }
        });
        let r = run(&path, Size::Desktop, "
            $('[data-record=\"TH-1\"] [data-read-toggle]').click(); await raf(); await raf();
            for (const k of Object.keys(localStorage)) {
                try { const o = JSON.parse(localStorage.getItem(k)); const m = o && o.marks; const hit = m && Object.keys(m).find(x => x.endsWith('~TH-1')); if (hit) return m[hit].h; } catch (e) { }
            }
            return null;");
        r.result.as_str().unwrap_or_else(|| panic!("no read mark was kept: {}", r.result)).to_string()
    };
    let base = kept(&|_| {});
    let renamed = kept(&|t| t["links"][0]["title"] = Value::String("Renamed later".into()));
    let changed = kept(&|t| t["attack"] = Value::String("A different attack.".into()));
    assert_eq!(base, renamed, "a link title is looked up, not part of what the viewer read");
    assert_ne!(base, changed, "the threat's own text is");
}

/// A lean kept in this browser by an earlier visit is on the card's buttons when the page opens, not only its tag.
#[test]
fn a_lean_kept_by_an_earlier_visit_is_pressed_on_the_buttons_when_the_page_opens() {
    let id = serde_json::from_str::<Value>(&std::fs::read_to_string(sample()).unwrap()).unwrap()["id"].as_str().unwrap().to_string();
    let init = format!("try {{ localStorage.setItem('bf:{id}:picks', JSON.stringify({{ 'r:TH-1': 'stronger' }})); }} catch (e) {{}}");
    let body = "
        const c = $('[data-record=\"TH-1\"]');
        const tag = c.querySelector('[data-lean-tag]');
        return { pressed: [...c.querySelectorAll('[data-field=\"lean\"] .picks button')].map(b => b.getAttribute('aria-pressed')), tag: tag.textContent, shown: !tag.hidden,
                 other: [...$('[data-record=\"TH-3\"]').querySelectorAll('.picks button')].map(b => b.getAttribute('aria-pressed')) };";
    let r = run_sample_init(&sample(), Size::Desktop, Scheme::Light, "", false, &init, &format!("{PRE}{body}"));
    assert!(r.errors.is_empty(), "script errors: {:?}", r.errors);
    let v = &r.result;
    assert_eq!(v["pressed"], serde_json::json!(["false", "true", "false"]), "{v}");
    assert_eq!(v["tag"], word("threat.lean_tag").replace("{word}", &word("threat.pick_stronger")));
    assert_eq!(v["shown"], true);
    assert_eq!(v["other"], serde_json::json!(["false", "false", "false"]), "another threat is untouched");
}

#[test]
fn a_threat_card_takes_the_viewers_lean_in_three_buttons_kept_with_the_page_and_shown_when_folded() {
    let r = run(&sample(), Size::Desktop, "
        /* the unread filter would hide a card once it is read, so it is put off to look at the card */
        $('#bar .rd-filter').click(); await raf();
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const box = c.querySelector('[data-field=\"lean\"]');
        const btns = [...box.querySelectorAll('.picks button')];
        const state = () => ({ pressed: btns.map(b => b.getAttribute('aria-pressed')), tag: c.querySelector('[data-lean-tag]').textContent, shown: !c.querySelector('[data-lean-tag]').hidden,
                               read: c.querySelector('[data-read-toggle]').getAttribute('aria-pressed') });
        const first = { words: btns.map(b => [b.dataset.pick, b.textContent]), state: state(), head: box.querySelector('h4').textContent, group: box.querySelector('.picks').getAttribute('aria-label'),
                        other: [...$('[data-record=\"TH-3\"]').querySelectorAll('.picks button')].map(b => b.getAttribute('aria-pressed')) };
        btns[1].click(); await raf(); await raf();
        const picked = state();
        const id = JSON.parse(document.getElementById('bf-data').textContent).id;
        const stored = () => JSON.parse(localStorage.getItem('bf:' + id + ':picks') || '{}')['r:TH-1'] || '';
        const kept = stored();
        c.querySelector('.gr-open').click(); await raf();
        const folded = { open: c.querySelector('.gr-open').getAttribute('aria-expanded'), tagSeen: c.querySelector('[data-lean-tag]').getBoundingClientRect().height > 0 };
        c.querySelector('.gr-open').click(); await raf();
        btns[1].click(); await raf(); await raf();
        return { first, picked, kept, folded, cleared: state(), clearedKept: stored() };");
    let v = &r.result;
    let w = |k: &str| word(k);
    assert_eq!(v["first"]["words"], serde_json::json!([["accept", w("threat.pick_accept")], ["stronger", w("threat.pick_stronger")], ["drop", w("threat.pick_drop")]]), "{v}");
    assert_eq!(v["first"]["state"]["pressed"], serde_json::json!(["false", "false", "false"]), "nothing is chosen for the viewer");
    assert_eq!(v["first"]["state"]["shown"], false);
    assert_eq!(v["first"]["head"], w("threat.lean"));
    assert_eq!(v["first"]["group"], w("threat.pick_label").replace("{id}", "TH-1"));
    assert_eq!(v["first"]["other"], serde_json::json!(["false", "false", "false"]), "another threat is untouched");
    assert_eq!(v["picked"]["pressed"], serde_json::json!(["false", "true", "false"]));
    assert_eq!(v["picked"]["tag"], w("threat.lean_tag").replace("{word}", &w("threat.pick_stronger")));
    assert_eq!(v["picked"]["shown"], true);
    assert_eq!(v["picked"]["read"], "true", "giving a lean marks the threat read");
    assert_eq!(v["kept"], "stronger", "the lean is kept with the page: {v}");
    assert_eq!(v["folded"], serde_json::json!({"open": "false", "tagSeen": true}), "a folded card still shows the lean");
    assert_eq!(v["cleared"]["pressed"], serde_json::json!(["false", "false", "false"]));
    assert_eq!(v["cleared"]["shown"], false);
    assert_eq!(v["clearedKept"], "", "pressing the same button again takes the lean back");
}

#[test]
fn the_signals_section_folds_has_no_mark_all_read_and_each_signal_sits_beside_its_records() {
    let r = run(&sample(), Size::Desktop, "
        const sec = $('#sec-signals');
        const tiles = $$('#sec-signals [data-signal]').map(t => [t.dataset.signal, t.dataset.count, t.className]);
        const badge = id => { const b = $('[data-record=\"' + id + '\"] .rc-badge'); return b ? b.textContent : ''; };
        sec.querySelector('.sx-fold').click(); await raf(); await raf();
        return { tiles, mark: sec.querySelector('.sx-mark') === null, folded: sec.querySelector('.ar-body').hidden, b2: badge('C-2'), b3: badge('C-3'), b1: badge('C-1'),
                 order: $$('main > section.card').map(s => s.id) };");
    let v = &r.result;
    let tiles = v["tiles"].as_array().unwrap();
    assert_eq!(tiles.len(), 5);
    let t = |k: &str| tiles.iter().find(|x| x[0] == k).unwrap();
    assert_eq!(t("layer_rule_broken")[1], "1");
    assert!(t("layer_rule_broken")[2].as_str().unwrap().contains("bad"));
    assert_eq!(t("requirement_without_component")[1], "0");
    assert!(t("requirement_without_component")[2].as_str().unwrap().contains("good"));
    assert_eq!(v["mark"], true);
    assert_eq!(v["folded"], true);
    assert!(v["b2"].as_str().unwrap().contains("Signal"));
    assert!(v["b3"].as_str().unwrap().contains("Signal"));
    assert_eq!(v["b1"], "");
    assert_eq!(v["order"][1], "sec-signals");
}

#[test]
fn files_fold_by_module_entities_list_their_fields_and_a_card_opens_in_place() {
    let r = run(&sample(), Size::Desktop, "
        const card = id => $('[data-record=\"' + id + '\"]');
        card('C-2').querySelector('.ar-fold').click(); await raf(); await raf();
        const tree = card('C-2').querySelector('.ar-ft');
        const top = [...tree.children[0].children].map(li => li.dataset.module);
        const mods = [...tree.querySelectorAll('[data-module]')].map(li => [li.dataset.module, li.querySelector('.ft-fold').getAttribute('aria-expanded'), li.querySelector('.ft-n').textContent]);
        const filesBefore = tree.querySelectorAll('.ft-file').length;
        const reports = [...tree.querySelectorAll('.ft-fold')].find(b => b.textContent.startsWith('reports'));
        const hiddenBefore = reports.nextElementSibling.hidden;
        reports.click(); await raf(); await raf();
        const after = [reports.getAttribute('aria-expanded'), reports.nextElementSibling.hidden];
        const names = [...tree.querySelectorAll('.ft-file')].map(f => f.textContent);
        card('C-1').querySelector('.ar-fold').click(); await raf(); await raf();
        return { top, mods, filesBefore, hiddenBefore, after, unique: new Set(names).size === names.length && names.length === 8,
                 ents: [...card('C-2').querySelectorAll('.ar-ents > li')].map(l => l.dataset.entity + ':' + l.querySelectorAll('li').length), noEnts: card('C-1').querySelector('.ar-ents') === null,
                 facts: [...card('C-2').querySelectorAll('.ar-facts [data-fact]')].map(f => f.dataset.fact), factsFirst: card('C-2').querySelector('.ar-cardbody').firstElementChild.className };");
    let v = &r.result;
    assert_eq!(v["top"], serde_json::json!(["src"]));
    let mods = v["mods"].as_array().unwrap();
    let m = |n: &str| mods.iter().find(|x| x[0] == n).unwrap();
    assert_eq!(m("reports")[1], "false");
    assert_eq!(m("reports")[2], "6");
    assert_eq!(m("view")[1], "true");
    assert_eq!(v["hiddenBefore"], true);
    assert_eq!(v["after"], serde_json::json!(["true", false]));
    assert_eq!(v["unique"], true);
    assert_eq!(v["ents"], serde_json::json!(["Report:2", "Photo:2"]));
    assert_eq!(v["noEnts"], true);
    assert_eq!(v["facts"], serde_json::json!(["layer", "depends_on", "requirements"]));
    assert_eq!(v["factsFirst"], "ar-facts");
}

#[test]
fn two_top_level_folders_are_two_branches_and_a_small_one_starts_open() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        for c in v["architecture"]["components"].as_array_mut().unwrap() {
            if c["id"] == "C-1" { c["files"] = serde_json::json!(["src/ui/a.rs", "lib/b.rs"]); }
        }
    });
    let r = run(&p, Size::Desktop, "
        node('C-1').click(); await raf(); await raf();
        const t = $('#ar-panel [data-panel=\"files\"] .ar-ft');
        return { top: [...t.children[0].children].map(li => li.dataset.module), open: [...t.querySelectorAll('.ft-fold')].map(b => b.getAttribute('aria-expanded')) };");
    assert_eq!(r.result["top"], serde_json::json!(["lib", "src"]));
    assert!(r.result["open"].as_array().unwrap().iter().all(|o| o == "true"));
}

#[test]
fn a_gate_with_no_components_says_so_and_the_threats_stay_first() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        v["sections"].as_array_mut().unwrap()[1]["rows"] = serde_json::json!([]);
        v["architecture"]["nodes"] = serde_json::json!([]);
        v["architecture"]["edges"] = serde_json::json!([]);
        v["architecture"]["components"] = serde_json::json!([]);
    });
    let r = run(&p, Size::Desktop, "
        return { empty: ($('[data-empty-graph]') || {}).textContent, canvas: $('.ar-canvas') === null, first: $('main > section.card').id };");
    assert_eq!(r.result["empty"], word("graph.empty"));
    assert_eq!(r.result["canvas"], true);
    assert_eq!(r.result["first"], "sec-threats_security_legal");
}

#[test]
fn the_graph_draws_with_no_script_error_and_no_blocked_request_at_390() {
    let r = run(&sample(), Size::Phone, "return $$('[data-node]').length;");
    assert_eq!(r.result, 5);
    assert!(r.blocked.iter().all(|u| u.contains("fonts.g")), "{:?}", r.blocked);
}

#[test]
fn the_sample_threat_with_edges_that_break_the_layer_rule_numbers_them_in_the_list() {
    let r = run(&sample(), Size::Desktop, "
        return { bad: $$('path.ar-edge.bad').map(e => e.dataset.from + '>' + e.dataset.to), nums: $$('.ar-num').map(n => n.textContent), items: $$('.ar-edges li').map(l => l.textContent) };");
    let bad: Vec<&str> = r.result["bad"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(bad, ["C-4>C-2", "C-5>C-3"]);
    assert_eq!(r.result["nums"].as_array().unwrap().len(), 2);
    let items = r.result["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    assert!(items.iter().any(|i| i.as_str().unwrap().contains(&word("edge.breaks")) && i.as_str().unwrap().contains(&word("edge.cycle"))));
}

#[test]
fn only_the_sections_the_part_draws_again_are_removed_so_a_questions_section_survives() {
    let dir = tempfile::TempDir::new().unwrap();
    let q: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("views/samples/questions.json")).unwrap()).unwrap();
    let path = variant(&dir, |v| v["questions"] = q["questions"].clone());
    let r = run(&path, Size::Desktop, "return { secs: $$('main > section').map(s => s.id), qs: !!$('#sec-questions') };");
    assert_eq!(r.result["qs"], true, "{}", r.result);
    assert!(r.result["secs"].as_array().unwrap().iter().any(|s| s == "sec-threats_security_legal"));
}

#[test]
fn a_record_link_in_the_url_hash_opens_the_card_and_moves_focus_to_its_title_row() {
    let body = format!(
        "{PRE}
        const c = $('[data-record=\"C-2\"]');
        return {{ open: c.querySelector('[aria-expanded]').getAttribute('aria-expanded'), focus: c.contains(document.activeElement) }};"
    );
    let r = run_sample_at(&sample(), Size::Desktop, Scheme::Light, "#C-2", &body);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.result["open"], "true");
    assert_eq!(r.result["focus"], true);
}

#[test]
fn the_status_strip_says_what_the_markets_statement_says_and_the_problems_tab_has_its_count() {
    let r = run(
        &sample(),
        Size::Desktop,
        "return { strip: $('#sec-threats_security_legal .ar-strip').textContent, tab: $('#ar-nav [data-ar-sec=\"signals\"]').textContent };",
    );
    let strip = r.result["strip"].as_str().unwrap();
    assert!(strip.contains(&word("section.markets")) && strip.contains("EU, US"), "{strip}");
    let tab = r.result["tab"].as_str().unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(sample()).unwrap()).unwrap();
    let n = v["architecture"]["signals"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n > 0 && tab.contains(&format!("({n})")), "{tab}");
}

#[test]
fn the_unread_filter_hides_a_read_card_and_the_bar_counts_the_read_ones() {
    let r = run(&sample(), Size::Desktop, "
        const f = $('#bar .rd-filter'), card = id => $('[data-record=\"' + id + '\"]');
        const before = [f.getAttribute('aria-pressed'), card('TH-1').hidden, $('#bar-count').textContent];
        card('TH-1').querySelector('[data-read-toggle]').click(); await raf(); await raf();
        const read = [card('TH-1').hidden, $('#bar-count').textContent, $('#sec-threats_security_legal .sx-counts').textContent];
        f.click(); await raf(); await raf();
        const off = [f.getAttribute('aria-pressed'), card('TH-1').hidden];
        return { before, read, off };");
    let v = &r.result;
    assert_eq!(v["before"][0], "true");
    assert_eq!(v["before"][1], false);
    assert!(v["before"][2].as_str().unwrap().starts_with("0 of "), "{}", v["before"][2]);
    assert_eq!(v["read"][0], true);
    assert!(v["read"][1].as_str().unwrap().starts_with("1 of "), "{}", v["read"][1]);
    assert!(v["read"][2].as_str().unwrap().contains("hidden"), "{}", v["read"][2]);
    assert_eq!(v["off"], serde_json::json!(["false", false]));
}

#[test]
fn a_threat_card_starts_folded_and_opens_and_folds_with_its_title_button() {
    let r = run(&sample(), Size::Desktop, "
        const card = $('[data-record=\"TH-1\"]'), b = card.querySelector('.gr-open'), body = card.querySelector('.ar-cardbody');
        const start = [b.getAttribute('aria-expanded'), body.hidden, b.getAttribute('aria-controls') === body.id];
        b.click(); await raf(); await raf();
        const open = [b.getAttribute('aria-expanded'), body.hidden, body.getBoundingClientRect().height > 0];
        b.click(); await raf(); await raf();
        return { start, open, closed: [b.getAttribute('aria-expanded'), body.hidden], toggle: !!card.querySelector('.rc-title > [data-read-toggle]') };");
    let v = &r.result;
    assert_eq!(v["start"], serde_json::json!(["false", true, true]));
    assert_eq!(v["open"], serde_json::json!(["true", false, true]));
    assert_eq!(v["closed"], serde_json::json!(["false", true]));
    assert_eq!(v["toggle"], true);
}

#[test]
fn the_parts_of_a_threat_are_lists_cut_at_the_separator_each_under_its_own_heading() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        let t = &mut v["sections"][0]["rows"][0]["threat"];
        t["attack"] = serde_json::json!("copy the file; guess the key; replay a request");
        t["protects"] = serde_json::json!("the reports; the history");
        t["not_covered"] = serde_json::json!(["a stolen phone; a rooted phone"]);
    });
    let r = run(&p, Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const f = n => { const b = c.querySelector('[data-field=\"' + n + '\"]'); return b ? [b.querySelectorAll('li').length, b.className, b.querySelector('h4').textContent] : null; };
        return { attack: f('attack'), mitigation: f('mitigation'), not_covered: f('not_covered'), protects: f('protects'), grid: getComputedStyle(c.querySelector('.ar-lists')).display };");
    let v = &r.result;
    assert_eq!(v["attack"][0], 3);
    assert!(v["attack"][1].as_str().unwrap().contains("ar-attack"));
    assert!(v["attack"][2].as_str().unwrap().contains("3 points"));
    assert_eq!(v["protects"][0], 2);
    assert_eq!(v["not_covered"][0], 2);
    assert!(v["mitigation"][1].as_str().unwrap().contains("ar-mitigation"));
    assert_eq!(v["grid"], "grid");
}

#[test]
fn a_multi_line_part_is_one_point_a_line_and_the_threat_text_shows_under_the_parts() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        let row = &mut v["sections"][0]["rows"][0];
        row["threat"]["mitigation"] = serde_json::json!(["D-1: the token expires.\nD-2: the server refuses an old revision.\n"]);
        row["body"] = serde_json::json!([
            {"type": "text", "text": "Proved by: the replay test (T-1).\nWhat if this extends to a second device: the same token holds.\n"}
        ]);
    });
    let r = run(&p, Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const m = c.querySelector('[data-field=\"mitigation\"]');
        const t = c.querySelector('.ar-text');
        return { mitigation: m.querySelectorAll('li').length, head: m.querySelector('h4').textContent, text: t ? t.querySelectorAll('li').length : 0, words: t ? t.textContent : '' };");
    let v = &r.result;
    assert_eq!(v["mitigation"], 2);
    assert!(v["head"].as_str().unwrap().contains("2 points"));
    assert_eq!(v["text"], 2);
    assert!(v["words"].as_str().unwrap().contains("Proved by: the replay test"));
}

fn large() -> PathBuf {
    root().join("views/samples/architecture-large.json")
}

/// Every card of the 32 component sample sits inside the frame, no two cards overlap, no title is cut off, and
/// nothing scrolls sideways, at both sizes.
#[test]
fn thirty_two_components_fit_the_frame_with_no_card_cut_off_or_overlapping() {
    for size in [Size::Desktop, Size::Phone] {
        let r = run(&large(), size, "
            const f = $('[data-frame]').getBoundingClientRect();
            const boxes = $$('[data-node]').map(n => { const b = n.getBoundingClientRect(); const t = n.querySelector('.ar-nt'); return { id: n.dataset.node, l: b.left, r: b.right, t: b.top, b: b.bottom, clip: t.scrollHeight > t.clientHeight + 1 || t.getBoundingClientRect().bottom > b.bottom + 0.5 }; });
            const out = boxes.filter(b => b.l < f.left - 0.5 || b.r > f.right + 0.5).map(b => b.id);
            const over = [];
            boxes.forEach((a, i) => boxes.slice(i + 1).forEach(b => { if (a.l < b.r - 0.5 && b.l < a.r - 0.5 && a.t < b.b - 0.5 && b.t < a.b - 0.5) over.push(a.id + '/' + b.id); }));
            return { n: boxes.length, out, over, clipped: boxes.filter(b => b.clip).map(b => b.id), frameScrolls: $('[data-frame]').scrollWidth > $('[data-frame]').clientWidth + 1, edges: $$('path.ar-edge').filter(p => (p.getAttribute('d') || '').startsWith('M')).length };");
        let v = &r.result;
        assert_eq!(v["n"], 32, "{v}");
        assert_eq!(v["out"], serde_json::json!([]), "{v}");
        assert_eq!(v["over"], serde_json::json!([]), "{v}");
        assert_eq!(v["clipped"], serde_json::json!([]), "{v}");
        assert_eq!(v["frameScrolls"], false, "{v}");
        assert_eq!(v["edges"], 59, "{v}");
        assert!(!r.scrolls_sideways());
    }
}

/// Selecting a component by the keyboard lights its direct dependencies and its direct dependents in two marks, the
/// lines to them in the same two marks, and dims every other card and line; arrow keys move between cards.
#[test]
fn the_keyboard_selects_a_component_and_its_direct_neighbours_light_in_two_marks() {
    let r = run(&large(), Size::Desktop, "
        node('C-9').focus(); key(node('C-9'), 'ArrowRight'); await raf();
        const right = document.activeElement.dataset.node;
        key(document.activeElement, 'ArrowDown'); await raf();
        const down = document.activeElement.dataset.node;
        key(document.activeElement, 'ArrowUp'); await raf();
        const up = document.activeElement.dataset.node;
        key(document.activeElement, 'Enter'); await raf(); await raf();
        const rel = k => $$('[data-node][data-rel=\"' + k + '\"]').map(n => n.dataset.node).sort();
        const dep = rel('dep'), user = rel('user'), both = rel('both');
        const dim = $$('[data-node].dim').map(n => n.dataset.node);
        const lines = $$('path.ar-edge').map(p => ({ from: p.dataset.from, to: p.dataset.to, rel: p.dataset.rel || '', dim: p.classList.contains('dim'), stroke: getComputedStyle(p).stroke }));
        const chip = id => getComputedStyle(node(id).querySelector('.ar-rel')).backgroundColor;
        const colours = { dep: chip(dep[0]), user: chip(user[0]) };
        key(document.activeElement, 'Escape'); await raf(); await raf();
        return { right, down, up, dep, user, both, dim, lines, colours,
                 after: { rel: $$('[data-node][data-rel]').length, dim: $$('.dim').length } };");
    let v = &r.result;
    assert_eq!(v["right"], "C-10");
    assert_eq!(v["down"], "C-14", "the nearest card in the row below");
    assert_eq!(v["up"], "C-10");
    assert_eq!(v["dep"], serde_json::json!(["C-14", "C-20", "C-32"]));
    assert_eq!(v["user"], serde_json::json!(["C-5", "C-8"]));
    assert_eq!(v["both"], serde_json::json!([]));
    assert_eq!(v["dim"].as_array().unwrap().len(), 32 - 6, "{v}");
    for l in v["lines"].as_array().unwrap() {
        let want = if l["from"] == "C-10" { "out" } else if l["to"] == "C-10" { "in" } else { "" };
        assert_eq!(l["rel"], want, "{l}");
        assert_eq!(l["dim"], want.is_empty(), "{l}");
    }
    let stroke = |k: &str| v["lines"].as_array().unwrap().iter().find(|l| l["rel"] == k).unwrap()["stroke"].clone();
    assert_ne!(stroke("out"), stroke("in"), "the two marks differ in colour");
    assert_ne!(v["colours"]["dep"], v["colours"]["user"]);
    assert_eq!(v["after"], serde_json::json!({ "rel": 0, "dim": 0 }), "Escape clears the marks");
}

/// The panel marks a component and the records it lists as read: each one keeps its place on the graph and in the panel
/// with a read mark, while its card below leaves under the unread filter. Each list item is one line with its whole
/// title on hover and behind a fold, which also names the other components the record is on.
#[test]
fn the_panel_marks_a_component_and_its_records_read_and_they_stay_on_the_graph_with_a_read_mark() {
    let dir = tempfile::tempdir().unwrap();
    let p = variant(&dir, |v| {
        let comps = v["architecture"]["components"].as_array_mut().unwrap();
        let c4 = comps.iter_mut().find(|c| c["id"] == "C-4").unwrap();
        c4["decisions"] = serde_json::json!([{ "id": "D-905", "title": "Keep reports on disk" }]);
    });
    for size in [Size::Desktop, Size::Phone] {
        let r = run(&p, size, "
            const card = id => $('[data-record=\"' + id + '\"]') || document.getElementById(id);
            const shown = e => !!e && !e.closest('[hidden]') && e.getClientRects().length > 0;
            const until = async (f, ms) => { const t0 = performance.now(); while (!f() && performance.now() - t0 < ms) await raf(); };
            node('C-2').click(); await raf(); await raf();
            const before = node('C-2').dataset.read, cardsBefore = [shown(card('C-2')), shown(card('D-905'))];
            $('#ar-panel .ar-head .rd-toggle').click(); await until(() => !shown(card('C-2')), 10000);
            const comp = { read: node('C-2').dataset.read, onGraph: shown(node('C-2')), pressed: $('#ar-panel .ar-head .rd-toggle').getAttribute('aria-pressed'),
                           label: node('C-2').getAttribute('aria-label'), card: shown(card('C-2')) };
            const item = () => $('#ar-panel [data-panel=\"decisions\"] .ar-li');
            const lt = item().querySelector('.ar-ll').getAttribute('title'), nowrap = getComputedStyle(item().querySelector('.ar-ll')).whiteSpace;
            const foldBtn = item().querySelector('.ar-lf'), more = item().querySelector('.ar-lx');
            const closed = more.hidden; foldBtn.click(); await raf();
            const also = [...item().querySelectorAll('.ar-also a')].map(a => a.textContent);
            item().querySelector('.rd-toggle').click(); await until(() => !shown(card('D-905')), 10000);
            const dec = { read: item().dataset.read, listed: shown(item()), card: shown(card('D-905')), pressed: item().querySelector('.rd-toggle').getAttribute('aria-pressed') };
            return { before, cardsBefore, comp, lt, nowrap, closed, open: !more.hidden, also, dec, key: $$('#ar-relkey [data-key]').map(k => k.dataset.key) };");
        let v = &r.result;
        assert_eq!(v["before"], "unread", "{v}");
        assert_eq!(v["cardsBefore"], serde_json::json!([true, true]), "both cards show while unread: {v}");
        assert_eq!(v["comp"]["read"], "read", "the graph marks the component read: {v}");
        assert_eq!(v["comp"]["onGraph"], true, "a read component stays on the graph: {v}");
        assert_eq!(v["comp"]["pressed"], "true", "{v}");
        assert!(v["comp"]["label"].as_str().unwrap().ends_with(", Read"), "{v}");
        assert_eq!(v["comp"]["card"], false, "its card below leaves under the unread filter: {v}");
        assert_eq!(v["lt"], "D-905 Keep reports on disk", "the whole title on hover: {v}");
        assert_eq!(v["nowrap"], "nowrap", "one line an item: {v}");
        assert_eq!(v["closed"], true, "{v}");
        assert_eq!(v["open"], true, "{v}");
        assert_eq!(v["also"], serde_json::json!(["C-4"]), "the other components the record is on, not the selected one: {v}");
        assert_eq!(v["dec"]["read"], "read", "{v}");
        assert_eq!(v["dec"]["listed"], true, "a read record stays in the panel: {v}");
        assert_eq!(v["dec"]["card"], false, "its card below leaves under the unread filter: {v}");
        assert_eq!(v["dec"]["pressed"], "true", "{v}");
        assert_eq!(v["key"], serde_json::json!(["dep", "user", "unread", "read"]), "{v}");
    }
}

#[test]
fn an_open_card_offers_a_note_and_the_note_is_kept_with_the_read_marks() {
    let r = run(&sample(), Size::Desktop, "
        const card = $('[data-record=\"TH-1\"]');
        card.querySelector('.gr-open').click(); await raf(); await raf();
        const add = card.querySelector('.ar-cardbody .rc-addnote');
        add.click(); await raf();
        const ta = card.querySelector('.gr-note .gr-ta');
        ta.value = 'ask about keys'; ta.dispatchEvent(new Event('input', { bubbles: true })); await raf();
        const k = Object.keys(localStorage).find(k => k.startsWith('bf:purpose:'));
        const notes = JSON.parse(localStorage.getItem(k)).notes;
        return { focus: document.activeElement === ta, kept: Object.keys(notes).filter(n => n.endsWith('~TH-1')).map(n => notes[n]) };");
    let v = &r.result;
    assert_eq!(v["focus"], true, "{v}");
    assert_eq!(v["kept"], serde_json::json!(["ask about keys"]), "{v}");
}

/// A threat whose only change in a round is its title shows it in the card's head, the removed words struck through and
/// the added words marked with their revision; the engine's line with the earlier title is left out, and a change to a
/// field the card does not draw (its links) gets a note that names the field.
#[test]
fn a_threat_whose_only_change_is_its_title_shows_the_title_change_in_its_head() {
    let dir = tempfile::tempdir().unwrap();
    let p = variant(&dir, |v| {
        let rows = v["sections"].as_array_mut().unwrap().iter_mut().find(|s| s["id"] == "threats_security_legal").unwrap()
            ["rows"]
            .as_array_mut()
            .unwrap();
        let t = rows.iter_mut().find(|r| r["id"] == "TH-1").unwrap();
        t["title"] = serde_json::json!("Stored reports stolen");
        t["round"] = serde_json::json!("changed");
        t["body"] = serde_json::json!([{"type": "was", "text": "Someone takes the stored reports away."}]);
        t["changes"] = serde_json::json!([
            {"field": "title", "kind": "removed", "revision": 5, "index": 0, "word": "Someone"},
            {"field": "title", "kind": "removed", "revision": 5, "index": 0, "word": "takes"},
            {"field": "title", "kind": "removed", "revision": 5, "index": 0, "word": "the"},
            {"field": "title", "kind": "added", "revision": 5, "index": 0, "word": "Stored"},
            {"field": "title", "kind": "added", "revision": 5, "index": 2, "word": "stolen"},
            {"field": "title", "kind": "removed", "revision": 5, "index": 3, "word": "away."},
            {"field": "links", "kind": "changed", "revision": 3}
        ]);
    });
    let r = run(&p, Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]'), head = c.querySelector('.gr-open');
        const notes = [...c.querySelectorAll('.tx-only')].map(n => [n.getAttribute('data-field'), n.getAttribute('data-rev'), n.textContent]);
        return { dels: [...head.querySelectorAll('del.tx-rm')].map(d => [d.textContent, d.getAttribute('data-rev')]),
                 marks: [...head.querySelectorAll('mark.tx-w')].map(m => [m.textContent, m.getAttribute('data-rev')]),
                 was: !!c.querySelector('.was'), text: c.querySelector('.ar-cardbody').textContent, notes };");
    let v = &r.result;
    assert_eq!(v["dels"], serde_json::json!([["Someone takes the5", "5"], ["away.5", "5"]]), "{v}");
    assert_eq!(v["marks"], serde_json::json!([["Stored5", "5"], ["stolen5", "5"]]), "{v}");
    assert_eq!(v["was"], false, "{v}");
    assert!(!v["text"].as_str().unwrap().contains("takes the stored"), "{v}");
    let notes = v["notes"].as_array().unwrap();
    assert!(notes.iter().all(|n| n[0] != "title"), "no changed-only note for the title: {v}");
    let links = notes.iter().find(|n| n[0] == "links").unwrap_or_else(|| panic!("no note for the links: {v}"));
    assert_eq!(links[1], "3");
    assert_eq!(links[2], "Links changed in revision 3");
}

/// On the architecture gate a threat that two revisions changed carries both labels in their colours, and the header
/// lists the revisions with how many records each changed.
#[test]
fn a_threat_two_revisions_changed_carries_both_labels_and_the_header_lists_the_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let p = variant(&dir, |v| {
        v["page"]["revisions"] = serde_json::json!([{"n": 1}, {"n": 2}, {"n": 3, "note": "Name the stolen backup."}]);
        let t = &mut v["sections"][0]["rows"][0];
        t["changes"] = serde_json::json!([
            {"field": "attack", "kind": "added", "revision": 2, "index": 0, "word": "steal"},
            {"field": "attack", "kind": "added", "revision": 3, "index": 6, "word": "backup"}
        ]);
    });
    let r = run(&p, Size::Desktop, "
        const c = $('[data-record=\"TH-1\"]');
        c.querySelector('.gr-open').click(); await raf(); await raf();
        const tags = [...c.querySelectorAll('.rc-title .rv-tag')];
        const mark = n => c.querySelector('mark.tx-w[data-rev=\"' + n + '\"]');
        const list = [...document.querySelectorAll('#bar-revisions .rv-item')].map(i => [i.dataset.rev, i.textContent]);
        return { tags: tags.map(t => t.textContent), same: tags.every(t => mark(t.dataset.rev) && getComputedStyle(t).color === getComputedStyle(mark(t.dataset.rev)).color), list };");
    let v = &r.result;
    assert_eq!(v["tags"], serde_json::json!(["r2", "r3"]), "{v}");
    assert_eq!(v["same"], true, "each label has the colour of its revision's words: {v}");
    let list = v["list"].as_array().unwrap();
    assert_eq!(list.len(), 3, "{v}");
    assert!(list[2][1].as_str().unwrap().contains("1 item changed") && list[2][1].as_str().unwrap().contains("Name the stolen backup."), "{v}");
}

#[test]
fn the_review_findings_show_first_open_before_settled_with_their_picks_and_counts() {
    let d = tempfile::TempDir::new().unwrap();
    let p = variant(&d, |v| {
        v["review"] = serde_json::json!({ "parked": false, "round": 1, "max_rounds": 3, "findings": {
            "holding": [{ "id": "F-902", "severity": "medium", "title": "Covered by a later check", "outcome": "fixed", "asks": "", "words": "", "action": "Add the check" }],
            "low": [{ "id": "F-901", "severity": "low", "title": "A label reads loosely", "outcome": "open", "asks": "", "words": "", "action": "Reword the label" }] } });
    });
    for size in [Size::Desktop, Size::Phone] {
        let r = run(&p, size, "
            const fb = $('.rd-filter'); if (fb && fb.getAttribute('aria-pressed') === 'true') { fb.click(); await raf(); }
            const sec = $('#sec-review_findings');
            const open = document.getElementById('F-901'), fixed = document.getElementById('F-902');
            const secs = $$('main > section').map(s => s.id);
            return { has: !!sec, title: sec && $('.sx-fold', sec).textContent.trim(), first: secs[0],
                     ids: sec ? [...sec.querySelectorAll('.gr-fcard')].map(c => c.id) : [],
                     picks: open ? open.querySelectorAll('.picks button').length : -1, fixedPicks: fixed ? fixed.querySelectorAll('.picks').length : -1,
                     fixedSettled: !!fixed && fixed.classList.contains('settled'), counts: sec ? $('.sx-counts', sec).textContent : '',
                     dot: open ? !!$('[data-read-toggle]', open) : false, bar: document.getElementById('bar').textContent };");
        assert_eq!(r.result["has"], true, "{size:?}");
        assert_eq!(r.result["title"], shared_word("common-findings.json", "findings.review"));
        assert_eq!(r.result["first"], "sec-review_findings", "it comes before the records");
        assert_eq!(r.result["ids"], serde_json::json!(["F-901", "F-902"]), "open first, then the fixed one");
        assert_eq!(r.result["picks"], 3);
        assert_eq!(r.result["fixedPicks"], 0);
        assert_eq!(r.result["fixedSettled"], true);
        assert_eq!(r.result["dot"], true);
        let level = shared_word("common-findings.json", "findings.level_count").replace("{level}", &shared_word("common-findings.json", "findings.level_low")).replace("{n}", "1");
        assert!(r.result["counts"].as_str().unwrap().contains(&level), "{}", r.result["counts"]);
    }
}

#[test]
fn a_page_with_no_review_findings_has_no_review_section() {
    let r = run(&sample(), Size::Desktop, "return { has: !!$('#sec-review_findings') };");
    assert_eq!(r.result["has"], false);
}
