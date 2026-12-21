//! The gate page of the view split (U-1): the page builds as before through the gate module.

mod common;
use common::*;

#[test]
fn the_idea_gate_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "gate", "idea", "--json"]).json();
    assert_contract("gate", &v);
    assert_eq!(v["kind"], "gate");
}

use bf::view::gate::order_problems_first;
use bf::view::gate::plan::{apply_problems, block};
use serde_json::{json, Value};

fn section(ids: &[&str], bad: &[&str]) -> Value {
    let rows: Vec<Value> = ids
        .iter()
        .map(|i| {
            if bad.contains(i) {
                json!({"id": i, "title": i, "problems": [{"kind": "x"}]})
            } else {
                json!({"id": i, "title": i})
            }
        })
        .collect();
    json!({"id": "s", "title": "S", "rows": rows})
}

fn ids(sec: &Value) -> Vec<String> {
    sec["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn rows_with_a_problem_come_first_in_record_order() {
    let mut secs = vec![section(&["R-1", "R-2", "R-3", "R-4", "R-5", "R-6"], &["R-4", "R-6"])];
    order_problems_first(&mut secs);
    assert_eq!(ids(&secs[0]), ["R-4", "R-6", "R-1", "R-2", "R-3", "R-5"]);
    // The same input gives the same order every time.
    let mut again = vec![section(&["R-1", "R-2", "R-3", "R-4", "R-5", "R-6"], &["R-4", "R-6"])];
    order_problems_first(&mut again);
    assert_eq!(secs, again);
}

#[test]
fn rows_without_a_problem_keep_record_order() {
    let mut secs = vec![section(&["R-3", "R-1", "R-2"], &[])];
    order_problems_first(&mut secs);
    assert_eq!(ids(&secs[0]), ["R-3", "R-1", "R-2"]);
}

#[test]
fn an_empty_problem_list_is_no_problem_and_each_section_sorts_on_its_own() {
    let mut a = section(&["R-1", "R-2"], &[]);
    a["rows"][0]["problems"] = json!([]);
    let mut secs = vec![a, section(&["D-1", "D-2"], &["D-2"])];
    order_problems_first(&mut secs);
    assert_eq!(ids(&secs[0]), ["R-1", "R-2"]);
    assert_eq!(ids(&secs[1]), ["D-2", "D-1"]);
}

fn finding(id: &str, level: &str, records: &[&str]) -> Value {
    json!({"id": id, "title": format!("title of {id}"), "level": level,
           "words": "I accept this", "records": records})
}

#[test]
fn open_findings_show_title_level_words_and_count_per_level() {
    let b = block(&[finding("F-1", "high", &["U-1"]), finding("F-2", "low", &[])]).unwrap();
    assert_eq!(b["counts"]["high"], 1);
    assert_eq!(b["counts"]["low"], 1);
    assert_eq!(b["counts"]["medium"], 0);
    let f = &b["findings"][0];
    assert_eq!(f["title"], "title of F-1");
    assert_eq!(f["level"], "high");
    assert_eq!(f["words"], "I accept this");
}

#[test]
fn no_open_finding_gives_no_findings_block() {
    assert!(block(&[]).is_none());
}

#[test]
fn an_open_finding_raises_a_problem_on_the_records_it_names_and_sorts_them_first() {
    let mut secs = vec![section(&["U-1", "U-2", "U-3"], &[])];
    apply_problems(&mut secs, &[finding("F-1", "high", &["U-3"])]);
    assert!(secs[0]["rows"][0].get("problems").is_none());
    assert_eq!(secs[0]["rows"][2]["problems"][0]["id"], "F-1");
    order_problems_first(&mut secs);
    assert_eq!(ids(&secs[0]), ["U-3", "U-1", "U-2"]);
}

#[test]
fn a_record_cannot_set_its_own_badge_or_place() {
    // Rows built from record data carry no `problems` whatever the record says.
    let rec = json!({"id": "R-1", "kind": "requirement", "title": "t",
                     "problems": ["fake"], "order": 0});
    let row = bf::view::shared::design_row(&rec, None);
    assert!(row.get("problems").is_none());
    // The engine refuses a record that carries the field at all.
    let fx = Fx::tiny_project();
    let out = fx.put(
        "requirement",
        "id = \"R-901\"\nkind = \"requirement\"\ntitle = \"x\"\nproblems = [\"fake\"]\n",
    );
    assert_ne!(out.code, 0);
    assert!(
        out.all().contains("problems"),
        "the refusal must name the unknown field `problems`: {}",
        out.all()
    );
}

#[test]
fn the_gate_page_without_open_findings_has_no_findings_block_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "gate", "plan", "--json"]).json();
    assert_contract("gate", &v);
    assert!(v.get("open_findings").is_none());
}

const WORDS: &str = "I accept this risk and go on with the plan.";

/// What the plan-review hook does for a failed review: the sealed receipt and the evidence event.
fn attach_plan_review(fx: &Fx) {
    use bf::checks::review;
    use bf::events;
    let p = fx.project();
    let st = events::replay(&p).unwrap();
    let rec = p.get_record("X-14").unwrap().unwrap();
    let a = review::on_attach(&p, &st, &rec, "failed", None, None, None)
        .unwrap()
        .expect("a design review check");
    let mut v = json!({
        "type": "fail", "check": "X-14", "reason": "I read every record of the stage",
        "file_hash": "ab12", "file_name": "review.md", "content_hash": "c0",
        "at": "2026-01-01T00:00:00Z", "check_hash": bf::evidence::record_hash(&rec),
    });
    for (k, x) in a.fields().as_object().unwrap() {
        v[k] = x.clone();
    }
    let n = std::fs::read_dir(p.receipts_dir()).map(|d| d.count()).unwrap_or(0) + 1;
    let id = format!("rc-{n:05}");
    v["id"] = json!(id);
    let key = bf::evidence::read_key(&p).unwrap();
    v["seal"] = json!(bf::evidence::seal(&key, &v));
    std::fs::create_dir_all(p.receipts_dir()).unwrap();
    std::fs::write(
        p.receipts_dir().join(format!("{id}.toml")),
        toml::to_string_pretty(&bf::store::strip_nulls(v)).unwrap(),
    )
    .unwrap();
    events::append(&p, "evidence.attach", json!({"receipt": id, "check": "X-14"})).unwrap();
}

#[test]
fn a_finding_accepted_at_the_plan_gate_shows_from_engine_data_and_raises_its_badge() {
    let fx = Fx::with_checks();
    fx.tiny();
    let o = fx.put(
        "check",
        "id=\"X-14\"\nkind=\"check\"\ntitle=\"plan-review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"plan-review\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.put(
        "finding",
        "id=\"F-1\"\nkind=\"finding\"\ntitle=\"The farewell unit is too thin\"\ngate=\"plan\"\nseverity=\"high\"\naction=\"Widen it\"\nwhere=\"U-2\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    attach_plan_review(&fx);
    fx.human(WORDS);
    fx.must(&["review", "finding", "plan", "--accept", "F-1", "--reason", "the human gave this reason for the accept", "--quote", "accept this risk"]);

    let v = fx.must(&["view", "gate", "plan", "--json"]).json();
    assert_contract("gate", &v);
    let f = &v["open_findings"]["findings"][0];
    assert_eq!(f["id"], "F-1");
    assert_eq!(f["title"], "The farewell unit is too thin");
    assert_eq!(f["level"], "high");
    // The words shown are the quote the engine recorded, with the reason the human gave beside it.
    let why = bf::strings::t("accept_why.line.reason", &[("reason", "the human gave this reason for the accept")]);
    assert_eq!(f["words"], format!("accept this risk\n\n{why}"));
    assert_eq!(v["open_findings"]["counts"]["high"], 1);

    // The named row carries the finding as a problem and comes first in its section.
    let sec = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| {
            s["rows"]
                .as_array()
                .is_some_and(|r| r.iter().any(|x| x["id"] == "U-2"))
        })
        .expect("a section holding U-2");
    let rows = sec["rows"].as_array().unwrap();
    let u2 = rows.iter().position(|r| r["id"] == "U-2").unwrap();
    assert_eq!(rows[u2]["problems"][0]["id"], "F-1");
    assert!(rows[..u2]
        .iter()
        .all(|r| r["problems"].as_array().is_some_and(|p| !p.is_empty())));
    assert!(rows[u2 + 1..].iter().all(|r| r.get("problems").is_none()));
}

#[test]
fn the_plan_gate_sample_holds_open_findings_and_problem_rows_first_and_keeps_the_contract() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/samples/gate-plan.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_contract("gate-plan sample", &v);
    assert_eq!(v["open_findings"]["findings"].as_array().unwrap().len(), 3);
    let sec = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "checkpoints")
        .unwrap();
    assert_eq!(sec["rows"][0]["id"], "K-2");
    assert!(sec["rows"][0]["problems"].as_array().unwrap().len() == 2);
    assert!(sec["rows"][1].get("problems").is_none());
}
