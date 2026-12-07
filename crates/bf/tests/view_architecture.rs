//! The architecture gate data (C-19): the components' four fields, the layer list, the graph, the
//! signals on their records and the threats, markets and legal section first.

mod common;
use common::*;
use serde_json::Value;

const HEAD: &str = "title=\"A thing\"\n";

fn page(fx: &Fx) -> Value {
    let v = fx.must(&["view", "gate", "architecture", "--json"]).json();
    assert_contract("gate", &v);
    v
}

fn put(fx: &Fx, kind: &str, id: &str, extra: &str) {
    let t = format!("id=\"{id}\"\nkind=\"{kind}\"\n{HEAD}{extra}");
    let o = fx.put(kind, &t);
    assert_eq!(o.code, 0, "{id}: {}", o.all());
}

fn section<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no section {id}"))
}

fn row<'a>(v: &'a Value, sec: &str, id: &str) -> &'a Value {
    section(v, sec)["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn sample(fx: &Fx) {
    put(fx, "requirement", "R-1", "");
    put(
        fx,
        "component",
        "C-1",
        "links=[\"R-1\"]\nlayer=\"application\"\ndepends_on=[\"C-2\"]\nfiles=[\"src/a\",\"src/b/x.rs\"]\n[[entities]]\nname=\"Order\"\nfields=[\"id\",\"total\"]\n",
    );
    put(fx, "component", "C-2", "links=[\"R-1\"]\nlayer=\"domain\"\n");
    put(fx, "component", "C-3", "layer=\"interface\"\ndepends_on=[\"C-2\"]\n");
    put(fx, "decision", "D-1", "links=[\"C-1\"]\n");
    put(
        fx,
        "threat",
        "TH-1",
        "protects=\"the data of C-1\"\nattack=\"steal it\"\nmitigation=[\"encrypt\",\"audit\"]\nnot_covered=[\"insiders\"]\n",
    );
    put(
        fx,
        "threat",
        "TH-2",
        "protects=\"logins\"\nattack=[\"guess\"]\nmitigation=\"lock out\"\n",
    );
}

#[test]
fn component_fields_graph_and_layer_list() {
    let fx = Fx::new();
    sample(&fx);
    let v = page(&fx);
    let a = &v["architecture"];
    assert_eq!(a["layers"]["source"], "preset");
    assert_eq!(
        a["layers"]["list"],
        serde_json::json!(["interface", "application", "domain", "infrastructure"])
    );
    assert_eq!(a["nodes"].as_array().unwrap().len(), 3);
    // One edge for every depends_on link.
    assert_eq!(a["edges"].as_array().unwrap().len(), 2);
    let c1 = row(&v, "component", "C-1")["component"].clone();
    assert_eq!(c1["layer"], "application");
    assert_eq!(c1["known_layer"], true);
    assert_eq!(c1["depends_on"][0], "C-2");
    assert_eq!(c1["files"][1], "src/b/x.rs");
    assert_eq!(c1["entities"][0]["name"], "Order");
    assert_eq!(c1["entities"][0]["fields"][1], "total");
    // The panel facts: what depends on C-2, the decision, the threat and the requirement of C-1.
    let comps = a["components"].as_array().unwrap();
    let d2 = comps.iter().find(|c| c["id"] == "C-2").unwrap();
    assert_eq!(d2["depended_by"], serde_json::json!(["C-1", "C-3"]));
    let d1 = comps.iter().find(|c| c["id"] == "C-1").unwrap();
    assert_eq!(d1["requirements"][0]["id"], "R-1");
    assert_eq!(d1["requirements"][0]["title"], "A thing");
    assert_eq!(d1["decisions"][0]["id"], "D-1");
    assert_eq!(d1["threats"][0]["id"], "TH-1");
}

#[test]
fn a_component_with_no_fields_shows_empty_ones() {
    let fx = Fx::new();
    put(&fx, "component", "C-1", "");
    let v = page(&fx);
    let c = row(&v, "component", "C-1")["component"].clone();
    assert!(c["layer"].is_null());
    assert_eq!(c["known_layer"], false);
    assert_eq!(c["entities"], serde_json::json!([]));
}

#[test]
fn a_layers_decision_gives_the_project_list_and_an_unknown_layer() {
    let fx = Fx::new();
    sample(&fx);
    put(&fx, "decision", "D-40", "layers=[\"domain\",\"application\"]\n");
    let f = fx.root.join("D-40.toml");
    std::fs::write(
        &f,
        format!("id=\"D-40\"\nkind=\"decision\"\n{HEAD}layers=[\"domain\"]\n"),
    )
    .unwrap();
    fx.must(&[
        "record",
        "put",
        "decision",
        "--file",
        f.to_str().unwrap(),
        "--replace",
    ]);
    let v = page(&fx);
    let a = &v["architecture"];
    assert_eq!(a["layers"]["source"], "project");
    assert_eq!(a["layers"]["decision"], "D-40");
    let node = |id: &str| {
        a["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(node("C-1")["known_layer"], false);
    assert_eq!(node("C-2")["known_layer"], true);
    let sig = a["signals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["kind"] == "layer_rule_broken" && g["detail"] == "application")
        .expect("the unknown layer is reported");
    assert_eq!(sig["ids"][0], "C-1");
    let p = row(&v, "component", "C-1")["problems"].clone();
    assert!(p
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["signal"] == "layer_rule_broken" && x["detail"] == "application"));
}

#[test]
fn each_signal_lands_on_every_record_it_concerns() {
    let fx = Fx::new();
    put(&fx, "requirement", "R-1", "");
    put(&fx, "requirement", "R-2", "");
    put(
        &fx,
        "component",
        "C-1",
        "links=[\"R-1\"]\nlayer=\"domain\"\ndepends_on=[\"C-2\"]\n",
    );
    put(
        &fx,
        "component",
        "C-2",
        "links=[\"R-1\"]\nlayer=\"application\"\ndepends_on=[\"C-1\"]\n",
    );
    put(&fx, "component", "C-3", "");
    let v = page(&fx);
    let kinds = |sec: &str, id: &str| -> Vec<String> {
        row(&v, sec, id)["problems"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|p| p["signal"].as_str().unwrap().to_string())
            .collect()
    };
    // C-1 depends on C-2 (domain -> application) and breaks the rule; C-1 and C-2 form a cycle.
    let c1 = kinds("component", "C-1");
    assert!(c1.contains(&"layer_rule_broken".to_string()));
    assert!(c1.contains(&"dependency_cycle".to_string()));
    let c2 = kinds("component", "C-2");
    assert!(c2.contains(&"dependency_cycle".to_string()));
    // The layer signal names both ends of the broken dependency.
    assert!(c2.contains(&"layer_rule_broken".to_string()));
    assert_eq!(
        kinds("component", "C-3"),
        vec!["component_without_requirement".to_string()]
    );
    let a = &v["architecture"]["signals"];
    assert!(a
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["kind"] == "requirement_without_component" && g["ids"][0] == "R-2"));
}

#[test]
fn a_clean_sample_has_no_signal() {
    let fx = Fx::new();
    put(&fx, "requirement", "R-1", "links=[\"C-1\"]\n");
    put(&fx, "component", "C-1", "");
    let v = page(&fx);
    assert_eq!(v["architecture"]["signals"], serde_json::json!([]));
    assert!(row(&v, "component", "C-1").get("problems").is_none());
}

#[test]
fn the_threats_section_comes_first_with_points() {
    let fx = Fx::new();
    sample(&fx);
    let v = page(&fx);
    let secs = v["sections"].as_array().unwrap();
    assert_eq!(secs[0]["id"], "threats_security_legal");
    assert_eq!(secs[0]["label_key"], "section.threats_security_legal");
    // Each record shows once: the plain threat section is gone.
    assert!(secs.iter().all(|s| s["id"] != "threat"));
    let t1 = row(&v, "threats_security_legal", "TH-1");
    assert_eq!(t1["threat"]["protects"], "the data of C-1");
    let lists: Vec<&Value> = t1["body"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["type"] == "list")
        .collect();
    let field = |f: &str| lists.iter().find(|b| b["field"] == f).unwrap()["items"].clone();
    // A string is one point; a list is its points.
    assert_eq!(field("attack"), serde_json::json!(["steal it"]));
    assert_eq!(field("mitigation"), serde_json::json!(["encrypt", "audit"]));
    assert_eq!(field("rejected"), serde_json::json!([]));
    assert_eq!(field("not_covered"), serde_json::json!(["insiders"]));
    let t2 = row(&v, "threats_security_legal", "TH-2");
    assert_eq!(t2["threat"]["not_covered"], serde_json::json!([]));
    assert_eq!(v["architecture"]["threats"]["count"], 2);
    assert_eq!(v["architecture"]["threats"]["gaps_open"], 1);
}

#[test]
fn a_threat_carries_its_severity_and_the_records_it_links_to() {
    let fx = Fx::new();
    put(&fx, "requirement", "R-1", "");
    put(&fx, "component", "C-1", "");
    put(
        &fx,
        "threat",
        "TH-1",
        "protects=\"the data of C-1\"\nattack=\"steal it\"\nmitigation=\"encrypt\"\nseverity=\"high\"\nlinks=[\"R-1\"]\n",
    );
    // A record written before severity and links existed gives the data it always gave.
    put(&fx, "threat", "TH-2", "protects=\"logins\"\nattack=\"guess\"\nmitigation=\"lock out\"\n");
    let v = page(&fx);
    let t1 = &row(&v, "threats_security_legal", "TH-1")["threat"];
    assert_eq!(t1["severity"], "high");
    // The links the record names come first, then the records its protects text names; each once.
    assert_eq!(
        t1["links"],
        serde_json::json!([{"id": "R-1", "title": "A thing"}, {"id": "C-1", "title": "A thing"}])
    );
    let t2 = &row(&v, "threats_security_legal", "TH-2")["threat"];
    assert!(t2.get("severity").is_none() && t2.get("links").is_none(), "{t2}");
    assert_eq!(t2["attack"], serde_json::json!(["guess"]));
}

#[test]
fn a_threat_that_links_to_a_record_that_does_not_exist_still_names_it() {
    let fx = Fx::new();
    put(&fx, "requirement", "R-1", "");
    put(
        &fx,
        "threat",
        "TH-1",
        "protects=\"logins\"\nattack=\"guess\"\nmitigation=\"lock out\"\nlinks=[\"R-1\", \"R-9\", \"TH-1\"]\n",
    );
    let v = page(&fx);
    let t1 = &row(&v, "threats_security_legal", "TH-1")["threat"];
    // It never links to itself; a link to nothing keeps its ID and has no title.
    assert_eq!(t1["links"], serde_json::json!([{"id": "R-1", "title": "A thing"}, {"id": "R-9", "title": ""}]));
}

#[test]
fn a_severity_outside_the_scale_is_refused_when_the_threat_is_put() {
    let fx = Fx::new();
    let t = format!(
        "id=\"TH-1\"\nkind=\"threat\"\n{HEAD}protects=\"logins\"\nattack=\"guess\"\nmitigation=\"lock out\"\nseverity=\"urgent\"\n"
    );
    let o = fx.put("threat", &t);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("severity"), "{}", o.all());
}

#[test]
fn the_architecture_gate_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = page(&fx);
    assert_eq!(v["kind"], "gate");
    assert_eq!(v["id"], "architecture-draft");
    assert_eq!(v["sections"][0]["id"], "threats_security_legal");
}

#[test]
fn markets_and_legal_records_sit_in_the_first_section_after_the_threats() {
    let fx = Fx::new();
    sample(&fx);
    put(&fx, "markets", "M-1", "markets=[\"EU\",\"US\"]\n");
    put(&fx, "legal", "L-1", "severity=\"high\"\nmarket=\"EU\"\n");
    let v = page(&fx);
    let secs = v["sections"].as_array().unwrap();
    assert_eq!(secs[0]["id"], "threats_security_legal");
    assert!(secs
        .iter()
        .all(|s| s["id"] != "markets" && s["id"] != "legal" && s["id"] != "threat"));
    let ids: Vec<&str> = secs[0]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["TH-1", "TH-2", "M-1", "L-1"]);
    // Each record shows once on the page.
    for id in &ids {
        let n: usize = secs
            .iter()
            .map(|s| {
                s["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["id"] == *id)
                    .count()
            })
            .sum();
        assert_eq!(n, 1, "{id}");
    }
    let m = row(&v, "threats_security_legal", "M-1");
    let list = m["body"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["field"] == "markets")
        .unwrap();
    assert_eq!(list["items"], serde_json::json!(["EU", "US"]));
    let l = row(&v, "threats_security_legal", "L-1");
    let text: Vec<&str> = l["body"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["text"].as_str())
        .collect();
    assert!(text.iter().any(|t| t.contains("high")));
    assert!(text.iter().any(|t| t.contains("EU")));
}

#[test]
fn a_legal_row_keeps_its_round_mark_and_the_title_comes_from_the_strings() {
    let fx = Fx::new();
    put(&fx, "legal", "L-1", "severity=\"high\"\n");
    let v = page(&fx);
    let sec = section(&v, "threats_security_legal");
    assert_eq!(sec["title"], "Threats, security and legal");
    assert!(v["records"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["title"] == "L-1.toml"));
}

#[test]
fn the_architecture_sample_keeps_the_contract_and_puts_the_threats_first() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../views/samples/gate-architecture.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_contract("gate-architecture sample", &v);
    assert_eq!(v["sections"][0]["id"], "threats_security_legal");
    assert_eq!(v["architecture"]["edges"].as_array().unwrap().len(), 1);
}
