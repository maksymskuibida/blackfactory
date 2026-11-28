//! The five architecture problem signals (R-19, D-63, C-27), worked out from the records only:
//! a requirement with no component, a component with no requirement, unit files outside their
//! component, a broken layer rule and a dependency cycle. No built code is read.

use crate::store::{s, str_list};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const REQUIREMENT_UNSERVED: &str = "requirement_without_component";
pub const COMPONENT_UNSERVED: &str = "component_without_requirement";
pub const FILE_OUTSIDE: &str = "file_outside_component";
pub const LAYER_BROKEN: &str = "layer_rule_broken";
pub const CYCLE: &str = "dependency_cycle";

/// One problem signal: its kind, the IDs of the records it concerns and its detail (the unknown layer,
/// the file outside, the broken dependency, or empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub kind: String,
    pub ids: Vec<String>,
    pub detail: String,
}

fn sig(kind: &str, ids: Vec<String>, detail: String) -> Signal {
    Signal {
        kind: kind.to_string(),
        ids,
        detail,
    }
}

/// A file is inside a component's path when equal to it or below it by whole path segments.
pub fn file_inside(file: &str, path: &str) -> bool {
    if file == path {
        return true;
    }
    let base = path.trim_end_matches('/');
    !base.is_empty() && file.starts_with(&format!("{base}/"))
}

/// Compute the signals from the records and the project's layer list, in a fixed order.
pub fn compute(
    requirements: &[Value],
    components: &[Value],
    units: &[Value],
    layers: &[String],
) -> Vec<Signal> {
    let mut out = Vec::new();
    serving(requirements, components, &mut out);
    files_outside(components, units, &mut out);
    layer_rule(components, layers, &mut out);
    cycles(components, &mut out);
    out
}

fn serving(reqs: &[Value], comps: &[Value], out: &mut Vec<Signal>) {
    let link = |a: &Value, b: &Value| str_list(a, "links").iter().any(|l| l == s(b, "id"));
    for r in reqs {
        if !comps.iter().any(|c| link(r, c) || link(c, r)) {
            out.push(sig(
                REQUIREMENT_UNSERVED,
                vec![s(r, "id").to_string()],
                String::new(),
            ));
        }
    }
    for c in comps {
        if !reqs.iter().any(|r| link(r, c) || link(c, r)) {
            out.push(sig(
                COMPONENT_UNSERVED,
                vec![s(c, "id").to_string()],
                String::new(),
            ));
        }
    }
}

fn files_outside(comps: &[Value], units: &[Value], out: &mut Vec<Signal>) {
    for u in units {
        let uid = s(u, "id");
        let mut named: BTreeSet<String> = BTreeSet::new();
        for k in ["delivers", "links"] {
            for id in str_list(u, k) {
                named.insert(id);
            }
        }
        let owners: Vec<&Value> = comps
            .iter()
            .filter(|c| named.contains(s(c, "id")) || str_list(c, "links").iter().any(|l| l == uid))
            .collect();
        let paths: Vec<String> = owners.iter().flat_map(|c| str_list(c, "files")).collect();
        if paths.is_empty() {
            continue;
        }
        for f in str_list(u, "files") {
            if !paths.iter().any(|p| file_inside(&f, p)) {
                let mut ids = vec![uid.to_string()];
                ids.extend(
                    owners
                        .iter()
                        .filter(|c| c.get("files").is_some())
                        .map(|c| s(c, "id").to_string()),
                );
                out.push(sig(FILE_OUTSIDE, ids, f));
            }
        }
    }
}

fn layer_rule(comps: &[Value], layers: &[String], out: &mut Vec<Signal>) {
    let pos = |c: &Value| {
        c.get("layer")
            .and_then(|v| v.as_str())
            .and_then(|l| layers.iter().position(|x| x == l))
    };
    let by_id: BTreeMap<&str, &Value> = comps.iter().map(|c| (s(c, "id"), c)).collect();
    for c in comps {
        let Some(layer) = c.get("layer").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(from) = pos(c) else {
            out.push(sig(
                LAYER_BROKEN,
                vec![s(c, "id").to_string()],
                layer.to_string(),
            ));
            continue;
        };
        for d in str_list(c, "depends_on") {
            let Some(t) = by_id.get(d.as_str()) else {
                continue;
            };
            if let Some(to) = pos(t) {
                if to < from {
                    let detail = format!("{layer} -> {}", s(t, "layer"));
                    out.push(sig(
                        LAYER_BROKEN,
                        vec![s(c, "id").to_string(), d.clone()],
                        detail,
                    ));
                }
            }
        }
    }
}

/// Each cycle once: the strongly connected components of the `depends_on` graph with more than one
/// member, or one member that depends on itself.
fn cycles(comps: &[Value], out: &mut Vec<Signal>) {
    let ids: Vec<String> = comps.iter().map(|c| s(c, "id").to_string()).collect();
    let index: BTreeMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, x)| (x.as_str(), i))
        .collect();
    let adj: Vec<Vec<usize>> = comps
        .iter()
        .map(|c| {
            str_list(c, "depends_on")
                .iter()
                .filter_map(|d| index.get(d.as_str()).copied())
                .collect()
        })
        .collect();
    let n = ids.len();
    let mut st = Tarjan {
        adj: &adj,
        idx: vec![None; n],
        low: vec![0; n],
        on: vec![false; n],
        stack: Vec::new(),
        next: 0,
        found: Vec::new(),
    };
    for v in 0..n {
        if st.idx[v].is_none() {
            st.visit(v);
        }
    }
    let mut groups: Vec<Vec<String>> = st
        .found
        .into_iter()
        .filter(|g| g.len() > 1 || adj[g[0]].contains(&g[0]))
        .map(|g| {
            let mut names: Vec<String> = g.into_iter().map(|i| ids[i].clone()).collect();
            names.sort();
            names
        })
        .collect();
    groups.sort();
    for g in groups {
        out.push(sig(CYCLE, g.clone(), g.join(" -> ")));
    }
}

struct Tarjan<'a> {
    adj: &'a [Vec<usize>],
    idx: Vec<Option<usize>>,
    low: Vec<usize>,
    on: Vec<bool>,
    stack: Vec<usize>,
    next: usize,
    found: Vec<Vec<usize>>,
}

impl Tarjan<'_> {
    fn visit(&mut self, v: usize) {
        self.idx[v] = Some(self.next);
        self.low[v] = self.next;
        self.next += 1;
        self.stack.push(v);
        self.on[v] = true;
        for i in 0..self.adj[v].len() {
            let w = self.adj[v][i];
            match self.idx[w] {
                None => {
                    self.visit(w);
                    self.low[v] = self.low[v].min(self.low[w]);
                }
                Some(iw) if self.on[w] => self.low[v] = self.low[v].min(iw),
                _ => {}
            }
        }
        if Some(self.low[v]) == self.idx[v] {
            let mut g = Vec::new();
            while let Some(w) = self.stack.pop() {
                self.on[w] = false;
                g.push(w);
                if w == v {
                    break;
                }
            }
            self.found.push(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn preset() -> Vec<String> {
        crate::layers::PRESET
            .iter()
            .map(|s| s.to_string())
            .collect()
    }
    fn kinds(v: &[Signal]) -> Vec<&str> {
        v.iter().map(|s| s.kind.as_str()).collect()
    }

    #[test]
    fn requirement_and_component_serving() {
        let r = vec![json!({"id":"R-1"}), json!({"id":"R-2"})];
        let c = vec![json!({"id":"C-1","links":["R-1"]}), json!({"id":"C-2"})];
        let v = compute(&r, &c, &[], &preset());
        assert_eq!(v.len(), 2);
        assert_eq!(
            v[0],
            sig(REQUIREMENT_UNSERVED, vec!["R-2".into()], String::new())
        );
        assert_eq!(
            v[1],
            sig(COMPONENT_UNSERVED, vec!["C-2".into()], String::new())
        );
        // a link from the requirement counts too
        let r = vec![json!({"id":"R-1","links":["C-1"]})];
        let c = vec![json!({"id":"C-1"})];
        assert!(compute(&r, &c, &[], &preset()).is_empty());
    }

    #[test]
    fn file_segments() {
        let r = vec![json!({"id":"R-1","links":["C-1"]})];
        let c = vec![json!({"id":"C-1","files":["src/a"]})];
        let u = |f: &str| vec![json!({"id":"U-1","delivers":["C-1"],"files":[f]})];
        let v = compute(&r, &c, &u("src/ab.rs"), &preset());
        assert_eq!(kinds(&v), vec![FILE_OUTSIDE]);
        assert_eq!(v[0].ids, vec!["U-1", "C-1"]);
        assert_eq!(v[0].detail, "src/ab.rs");
        assert!(compute(&r, &c, &u("src/a/b.rs"), &preset()).is_empty());
        assert!(compute(&r, &c, &u("src/a"), &preset()).is_empty());
    }

    #[test]
    fn no_component_fields_no_signal() {
        let r = vec![json!({"id":"R-1","links":["C-1"]})];
        let c = vec![json!({"id":"C-1","depends_on":[]})];
        let u = vec![json!({"id":"U-1","delivers":["C-1"],"files":["x.rs"]})];
        assert!(compute(&r, &c, &u, &preset()).is_empty());
    }

    #[test]
    fn layer_rule_and_unknown() {
        let r = vec![json!({"id":"R-1","links":["C-1","C-2"]})];
        let c = vec![
            json!({"id":"C-1","layer":"domain","depends_on":["C-2"]}),
            json!({"id":"C-2","layer":"application"}),
        ];
        let v = compute(&r, &c, &[], &preset());
        assert_eq!(kinds(&v), vec![LAYER_BROKEN]);
        assert_eq!(v[0].ids, vec!["C-1", "C-2"]);
        let other: Vec<String> = ["interface", "domain", "application", "infrastructure"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(compute(&r, &c, &[], &other).is_empty());
        let odd = vec![
            json!({"id":"C-1","layer":"weird"}),
            json!({"id":"C-2","layer":"domain"}),
        ];
        let v = compute(&r, &odd, &[], &preset());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].ids, vec!["C-1"]);
        assert_eq!(v[0].detail, "weird");
    }

    #[test]
    fn cycle_reported_once() {
        let r = vec![json!({"id":"R-1","links":["C-1","C-2","C-3","C-4"]})];
        let c = vec![
            json!({"id":"C-1","depends_on":["C-2"]}),
            json!({"id":"C-2","depends_on":["C-3"]}),
            json!({"id":"C-3","depends_on":["C-1","C-4"]}),
            json!({"id":"C-4"}),
        ];
        let v = compute(&r, &c, &[], &preset());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].kind, CYCLE);
        assert_eq!(v[0].ids, vec!["C-1", "C-2", "C-3"]);
        let c = vec![
            json!({"id":"C-1","depends_on":["C-2"]}),
            json!({"id":"C-2"}),
        ];
        let r = vec![json!({"id":"R-1","links":["C-1","C-2"]})];
        assert!(compute(&r, &c, &[], &preset()).is_empty());
    }
}
