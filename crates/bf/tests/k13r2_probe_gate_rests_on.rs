//! K-13 review round 2 probe: the gate page lists the space documents a record rests on (S-6, R-21).

mod common;
use bf::spacefiles::{self, Change};
use common::*;

fn put_doc(fx: &Fx, rel: &str, bytes: &[u8]) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    spacefiles::write(
        &p,
        &lock,
        "default",
        &[Change::put(rel, bytes.to_vec())],
        "space.edit.accepted",
        serde_json::json!({"change": "t"}),
    )
    .unwrap();
}

#[test]
fn k13r2_probe_gate_page_rests_on_lists_space_documents() {
    let fx = Fx::new();
    put_doc(&fx, "documents/notes.md", b"# notes\n");
    let o = fx.put(
        "requirement",
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Rests on notes and a gone file\"\nacceptance=[\"as in documents/notes.md and documents/gone.md\"]\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v = fx.must(&["view", "gate", "requirements", "--json"]).json();
    let rows = v["sections"][0]["rows"].as_array().unwrap();
    let r = rows.iter().find(|r| r["id"] == "R-1").unwrap();
    let body = serde_json::to_string(&r["body"]).unwrap();
    let label = bf::strings::t("page.gate.rests_on.label", &[]);
    assert!(
        body.contains(&label),
        "no rests-on list for a space document: {body}"
    );
    assert_eq!(r["needs_you"], true, "a named document missing from the folder does not put the row in the needs-you filter: {r}");
}
