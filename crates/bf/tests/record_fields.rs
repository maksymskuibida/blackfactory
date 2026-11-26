//! U-4: the new optional record fields (R-15, R-20, R-22, R-29) in each shape, old records still valid,
//! and the layer list checked when a component is put (D-14, R-16).

mod common;
use common::Fx;
use serde_json::Value;

const HEAD: &str = "title=\"A thing\"\n";

fn get(fx: &Fx, id: &str) -> Value {
    fx.must(&["record", "get", id, "--json"]).json()
}

fn refused(fx: &Fx, kind: &str, text: &str, word: &str) {
    let o = fx.put(kind, text);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains(word), "{word} not named: {}", o.all());
}

#[test]
fn component_fields_are_put_and_printed_back() {
    let fx = Fx::tiny_project();
    let t = format!(
        "id=\"C-40\"\nkind=\"component\"\n{HEAD}depends_on=[\"C-1\"]\nlayer=\"domain\"\nfiles=[\"src/a.rs\"]\n\
         [[entities]]\nname=\"Order\"\nfields=[\"id\",\"total\"]\n"
    );
    assert_eq!(fx.put("component", &t).code, 0);
    let r = get(&fx, "C-40");
    assert_eq!(r["depends_on"][0], "C-1");
    assert_eq!(r["layer"], "domain");
    assert_eq!(r["files"][0], "src/a.rs");
    assert_eq!(r["entities"][0]["name"], "Order");
    assert_eq!(r["entities"][0]["fields"][1], "total");
}

#[test]
fn old_component_still_validates() {
    let fx = Fx::tiny_project();
    let t = format!("id=\"C-41\"\nkind=\"component\"\n{HEAD}");
    assert_eq!(fx.put("component", &t).code, 0);
}

#[test]
fn component_refusals_name_the_field() {
    let fx = Fx::tiny_project();
    let base = format!("id=\"C-42\"\nkind=\"component\"\n{HEAD}");
    refused(&fx, "component", &format!("{base}depends_on=[\"R-1\"]\n"), "depends_on");
    refused(&fx, "component", &format!("{base}layer=\"storage\"\n"), "layer");
    refused(&fx, "component", &format!("{base}[[entities]]\nfields=[\"a\"]\n"), "name");
}

#[test]
fn preset_layers_without_a_layers_decision() {
    let fx = Fx::tiny_project();
    for (i, l) in ["interface", "application", "domain", "infrastructure"].iter().enumerate() {
        let t = format!("id=\"C-{}\"\nkind=\"component\"\n{HEAD}layer=\"{l}\"\n", 50 + i);
        assert_eq!(fx.put("component", &t).code, 0, "{l}");
    }
    let t = format!("id=\"C-60\"\nkind=\"component\"\n{HEAD}layer=\"service\"\n");
    refused(&fx, "component", &t, "layer");
}

fn layers_decision(id: &str, layers: &str) -> String {
    format!("id=\"{id}\"\nkind=\"decision\"\n{HEAD}layers={layers}\n")
}

#[test]
fn own_layers_replace_the_preset_and_a_later_revision_leaves_a_component_valid() {
    let fx = Fx::tiny_project();
    assert_eq!(fx.put("decision", &layers_decision("D-40", "[\"core\",\"edge\"]")).code, 0);
    let ok = format!("id=\"C-61\"\nkind=\"component\"\n{HEAD}layer=\"edge\"\n");
    assert_eq!(fx.put("component", &ok).code, 0);
    let preset = format!("id=\"C-62\"\nkind=\"component\"\n{HEAD}layer=\"domain\"\n");
    refused(&fx, "component", &preset, "layer");
    // The list is revised: the component stays valid and prints back unchanged.
    let f = fx.root.join("D-40.toml");
    std::fs::write(&f, layers_decision("D-40", "[\"core\"]")).unwrap();
    fx.must(&["record", "put", "decision", "--file", f.to_str().unwrap(), "--replace"]);
    assert_eq!(get(&fx, "C-61")["layer"], "edge");
}

#[test]
fn a_second_decision_with_layers_is_refused() {
    let fx = Fx::tiny_project();
    assert_eq!(fx.put("decision", &layers_decision("D-41", "[\"a\"]")).code, 0);
    refused(&fx, "decision", &layers_decision("D-42", "[\"b\"]"), "D-41");
    refused(&fx, "decision", &layers_decision("D-43", "[]"), "layers");
}

#[test]
fn threat_fields_take_a_string_or_a_list() {
    let fx = Fx::tiny_project();
    let old = format!("id=\"TH-40\"\nkind=\"threat\"\n{HEAD}protects=\"data\"\nattack=\"a\"\nmitigation=\"m\"\n");
    assert_eq!(fx.put("threat", &old).code, 0);
    let new = format!(
        "id=\"TH-41\"\nkind=\"threat\"\n{HEAD}protects=\"data\"\nattack=[\"a\",\"b\"]\nmitigation=[\"m\",\"n\"]\nrejected=[\"r\"]\nnot_covered=\"n\"\n"
    );
    assert_eq!(fx.put("threat", &new).code, 0);
    let r = get(&fx, "TH-41");
    assert_eq!(r["attack"][1], "b");
    assert_eq!(r["not_covered"], "n");
    let s = format!(
        "id=\"TH-42\"\nkind=\"threat\"\n{HEAD}protects=\"d\"\nattack=\"a\"\nmitigation=\"m\"\nrejected=\"r\"\nnot_covered=[\"x\"]\n"
    );
    assert_eq!(fx.put("threat", &s).code, 0);
}

#[test]
fn threat_refuses_an_empty_list() {
    let fx = Fx::tiny_project();
    let a = format!("id=\"TH-43\"\nkind=\"threat\"\n{HEAD}protects=\"d\"\nattack=[]\nmitigation=\"m\"\n");
    refused(&fx, "threat", &a, "attack");
    let m = format!("id=\"TH-44\"\nkind=\"threat\"\n{HEAD}protects=\"d\"\nattack=\"a\"\nmitigation=[]\n");
    refused(&fx, "threat", &m, "mitigation");
}

#[test]
fn screen_states() {
    let fx = Fx::tiny_project();
    let old = format!("id=\"S-40\"\nkind=\"screen\"\n{HEAD}");
    assert_eq!(fx.put("screen", &old).code, 0);
    let t = format!(
        "id=\"S-41\"\nkind=\"screen\"\n{HEAD}[[states]]\nname=\"empty\"\nartboard=\"ui/empty.png\"\nsteps=[\"look\",\"press\"]\n[[states]]\nname=\"loading\"\n"
    );
    assert_eq!(fx.put("screen", &t).code, 0);
    let r = get(&fx, "S-41");
    assert_eq!(r["states"][0]["steps"][1], "press");
    assert!(r["states"][1].get("artboard").is_none());
    refused(&fx, "screen", &format!("id=\"S-42\"\nkind=\"screen\"\n{HEAD}[[states]]\nartboard=\"x\"\n"), "name");
    refused(
        &fx,
        "screen",
        &format!("id=\"S-43\"\nkind=\"screen\"\n{HEAD}[[states]]\nname=\"a\"\n[[states]]\nname=\"a\"\n"),
        "states",
    );
}

#[test]
fn finding_pin_of_either_shape() {
    let fx = Fx::tiny_project();
    let base = "kind=\"finding\"\ntitle=\"F\"\nunit=\"U-1\"\n";
    let a = format!("id=\"F-300\"\n{base}[pin]\nscreen=\"S-1\"\nstate=\"empty\"\nelement=\"button\"\n");
    assert_eq!(fx.put("finding", &a).code, 0, "screen shape");
    assert_eq!(get(&fx, "F-300")["pin"]["element"], "button");
    let b = format!("id=\"F-301\"\n{base}[pin]\nrecord=\"R-1\"\nfield=\"text\"\nphrase=\"quoted\"\n");
    assert_eq!(fx.put("finding", &b).code, 0, "record shape");
    assert_eq!(get(&fx, "F-301")["pin"]["phrase"], "quoted");
    let none = format!("id=\"F-302\"\n{base}");
    assert_eq!(fx.put("finding", &none).code, 0);
    let mixed = format!("id=\"F-303\"\n{base}[pin]\nscreen=\"S-1\"\nstate=\"a\"\nelement=\"b\"\nrecord=\"R-1\"\n");
    refused(&fx, "finding", &mixed, "pin");
    let short = format!("id=\"F-304\"\n{base}[pin]\nscreen=\"S-1\"\nstate=\"a\"\n");
    refused(&fx, "finding", &short, "element");
}

#[test]
fn unit_depends_on_takes_a_checkpoint() {
    let fx = Fx::tiny_project();
    let t = "id=\"U-40\"\nkind=\"unit\"\ntitle=\"U\"\ndelivers=[\"R-1\"]\nfiles=[\"a\"]\ncheckpoint=\"K-1\"\ndepends_on=[\"U-1\",\"K-1\"]\n";
    assert_eq!(fx.put("unit", t).code, 0);
    let bad = t.replace("\"K-1\"]", "\"R-1\"]").replace("U-40", "U-41");
    refused(&fx, "unit", &bad, "depends_on");
}
