//! The glance review samples (C-33, R-34): two workspaces of 50 architecture gate records with the
//! same counts of each kind and one seeded problem of each of the five signal kinds, and the stored
//! page of A drawn by the binary from before the run. The seeds are found here by their plain shape,
//! so they are checked before the signals of the engine exist. No timing test lives here.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

/// The SHA-256 of `views/samples/glance-a/baseline.html`. A missing or changed page fails the test.
const BASELINE_SHA256: &str = "55cd6c51a4fec70006a3699126768323432bd9e3edc2590736cf1472cb49f412";

const ARCH_KINDS: [&str; 5] = ["component", "decision", "target", "threat", "markets"];
const LAYERS: [&str; 4] = ["interface", "application", "domain", "infrastructure"];

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../views/samples")
}

type Rec = toml::Table;

fn load(ws: &str) -> Vec<Rec> {
    let dir = samples().join(ws).join("factory/records");
    let mut out = Vec::new();
    for e in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = e.unwrap().path();
        let text = fs::read_to_string(&p).unwrap();
        out.push(
            text.parse::<Rec>()
                .unwrap_or_else(|e| panic!("{}: {e}", p.display())),
        );
    }
    out.sort_by_key(|r| r["id"].as_str().unwrap().to_string());
    out
}

fn kind(r: &Rec) -> &str {
    r["kind"].as_str().unwrap()
}
fn id(r: &Rec) -> String {
    r["id"].as_str().unwrap().to_string()
}
fn strs(r: &Rec, k: &str) -> Vec<String> {
    r.get(k)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}
fn of_kind<'a>(recs: &'a [Rec], k: &str) -> Vec<&'a Rec> {
    recs.iter().filter(|r| kind(r) == k).collect()
}

fn counts(recs: &[Rec]) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for r in recs {
        if ARCH_KINDS.contains(&kind(r)) {
            *m.entry(kind(r).to_string()).or_insert(0) += 1;
        }
    }
    m
}

/// The seeded record IDs of each problem, found by their plain shape.
struct Seeds {
    req_without_component: Vec<String>,
    component_without_req: Vec<String>,
    unit_file_outside: Vec<String>,
    layer_break: Vec<String>,
    cycle: Vec<String>,
}

fn seeds(recs: &[Rec]) -> Seeds {
    let comps = of_kind(recs, "component");
    let comp_ids: BTreeSet<String> = comps.iter().map(|c| id(c)).collect();
    let req_ids: BTreeSet<String> = of_kind(recs, "requirement").iter().map(|r| id(r)).collect();
    let mut served: BTreeSet<String> = BTreeSet::new();
    let mut serving: BTreeSet<String> = BTreeSet::new();
    for c in &comps {
        for l in strs(c, "links") {
            if req_ids.contains(&l) {
                served.insert(l);
                serving.insert(id(c));
            }
        }
    }
    for r in of_kind(recs, "requirement") {
        for l in strs(r, "links") {
            if comp_ids.contains(&l) {
                served.insert(id(r));
                serving.insert(l);
            }
        }
    }
    let req_without_component = req_ids.difference(&served).cloned().collect();
    let component_without_req = comp_ids.difference(&serving).cloned().collect();

    let by_id: BTreeMap<String, &Rec> = comps.iter().map(|c| (id(c), *c)).collect();
    let mut unit_file_outside = Vec::new();
    for u in of_kind(recs, "unit") {
        let mut owned: Vec<String> = Vec::new();
        for k in ["delivers", "links"] {
            for d in strs(u, k) {
                if let Some(c) = by_id.get(&d) {
                    owned.extend(strs(c, "files"));
                }
            }
        }
        let outside = strs(u, "files").iter().any(|f| {
            !owned
                .iter()
                .any(|o| f == o || f.starts_with(&format!("{o}/")))
        });
        if outside {
            unit_file_outside.push(id(u));
        }
    }

    let rank = |c: &Rec| {
        LAYERS
            .iter()
            .position(|l| Some(*l) == c.get("layer").and_then(|v| v.as_str()))
    };
    let mut layer_break = Vec::new();
    for c in &comps {
        let me = rank(c);
        let bad =
            strs(c, "depends_on")
                .iter()
                .any(|d| match (me, by_id.get(d).and_then(|x| rank(x))) {
                    (Some(a), Some(b)) => b < a,
                    _ => true,
                });
        if bad {
            layer_break.push(id(c));
        }
    }

    let edges: BTreeMap<String, Vec<String>> = comps
        .iter()
        .map(|c| (id(c), strs(c, "depends_on")))
        .collect();
    let mut cycle = Vec::new();
    for start in edges.keys() {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = edges[start].clone();
        let mut back = false;
        while let Some(n) = stack.pop() {
            if n == *start {
                back = true;
                break;
            }
            if seen.insert(n.clone()) {
                stack.extend(edges.get(&n).cloned().unwrap_or_default());
            }
        }
        if back {
            cycle.push(start.clone());
        }
    }
    Seeds {
        req_without_component,
        component_without_req,
        unit_file_outside,
        layer_break,
        cycle,
    }
}

#[test]
fn each_workspace_holds_fifty_architecture_records_and_units_that_do_not_count() {
    let a = load("glance-a");
    let b = load("glance-b");
    assert_eq!(counts(&a).values().sum::<usize>(), 50);
    assert_eq!(counts(&b).values().sum::<usize>(), 50);
    assert_eq!(counts(&a), counts(&b), "the same counts of each kind");
    for recs in [&a, &b] {
        assert!(
            !of_kind(recs, "unit").is_empty(),
            "unit records are present"
        );
        assert!(!of_kind(recs, "requirement").is_empty());
        let mut ids = BTreeSet::new();
        for r in recs.iter() {
            assert!(ids.insert(id(r)), "one file per ID");
        }
    }
}

#[test]
fn each_workspace_holds_one_seed_of_each_of_the_five_problems() {
    for ws in ["glance-a", "glance-b"] {
        let s = seeds(&load(ws));
        assert_eq!(
            s.req_without_component.len(),
            1,
            "{ws}: requirement with no component"
        );
        assert_eq!(
            s.component_without_req.len(),
            1,
            "{ws}: component with no requirement"
        );
        assert_eq!(
            s.unit_file_outside.len(),
            1,
            "{ws}: unit file outside its component"
        );
        assert_eq!(s.layer_break.len(), 1, "{ws}: layer rule broken");
        assert_eq!(s.cycle.len(), 3, "{ws}: one cycle of three components");
    }
}

#[test]
fn the_seeds_sit_in_different_records_in_a_and_b() {
    let (a, b) = (seeds(&load("glance-a")), seeds(&load("glance-b")));
    let pairs = [
        (&a.req_without_component, &b.req_without_component),
        (&a.component_without_req, &b.component_without_req),
        (&a.unit_file_outside, &b.unit_file_outside),
        (&a.layer_break, &b.layer_break),
        (&a.cycle, &b.cycle),
    ];
    for (x, y) in pairs {
        let xs: BTreeSet<_> = x.iter().collect();
        let ys: BTreeSet<_> = y.iter().collect();
        assert!(xs.is_disjoint(&ys), "{x:?} and {y:?} share a record");
    }
    // The content differs too, not only the numbers.
    let (ra, rb) = (load("glance-a"), load("glance-b"));
    for (x, y) in [
        (&a.req_without_component[0], &b.req_without_component[0]),
        (&a.component_without_req[0], &b.component_without_req[0]),
        (&a.layer_break[0], &b.layer_break[0]),
        (&a.cycle[0], &b.cycle[0]),
        (&a.unit_file_outside[0], &b.unit_file_outside[0]),
    ] {
        let find = |recs: &Vec<Rec>, i: &String| recs.iter().find(|r| &id(r) == i).unwrap().clone();
        assert_ne!(find(&ra, x)["title"], find(&rb, y)["title"]);
    }
}

#[test]
fn the_samples_hold_no_private_link_name_or_home_path() {
    for ws in ["glance-a", "glance-b"] {
        let dir = samples().join(ws);
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().and_then(|x| x.to_str()) != Some("toml") {
                    continue;
                }
                let t = fs::read_to_string(&p).unwrap();
                assert!(
                    !t.contains("/Users/") && !t.contains("/home/"),
                    "{}",
                    p.display()
                );
                for w in t.split_whitespace().filter(|w| w.contains("://")) {
                    assert!(
                        w.trim_matches(|c| c == '"' || c == ',')
                            .starts_with("https://claude.ai/design/example"),
                        "{}: {w}",
                        p.display()
                    );
                }
            }
        }
    }
}

#[test]
fn the_stored_page_of_a_names_all_fifty_records_and_has_the_held_hash() {
    let page = samples().join("glance-a/baseline.html");
    let bytes = fs::read(&page).unwrap_or_else(|e| panic!("{}: {e}", page.display()));
    let text = String::from_utf8_lossy(&bytes);
    let a = load("glance-a");
    let mut n = 0;
    for r in &a {
        if ARCH_KINDS.contains(&kind(r)) {
            n += 1;
            assert!(
                text.contains(&format!("\"{}\"", id(r))),
                "the page does not name {}",
                id(r)
            );
        }
    }
    assert_eq!(n, 50);
    assert!(
        !text.contains("\"depends_on\"") && !text.contains("\"entities\""),
        "the binary from before the run leaves the new component fields out"
    );
    let hex: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(hex, BASELINE_SHA256, "the stored page of A changed");
}
