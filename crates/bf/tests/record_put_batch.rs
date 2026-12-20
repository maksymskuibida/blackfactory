//! U-155 (C-34, R-108, TH-33): `bf record put` takes many files in one call that checks them all before it
//! writes any, takes each file's kind from its draft, takes the lock and reads the log once, and
//! `bf id new --count` reserves many IDs in one call that two agents may make at once.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

fn req(id: &str, title: &str) -> String {
    format!(
        "id=\"{id}\"\nkind=\"requirement\"\ntitle=\"{title}\"\ntext=\"A detail.\"\nacceptance=[\"it works\"]\n"
    )
}

fn dec(id: &str, title: &str) -> String {
    format!("id=\"{id}\"\nkind=\"decision\"\ntitle=\"{title}\"\nchosen=\"A\"\nrejected=\"B\"\n")
}

/// Write each text as a draft of its own and return the paths.
fn drafts(fx: &Fx, texts: &[String]) -> Vec<String> {
    let dir = fx.root.join("drafts-batch");
    fs::create_dir_all(&dir).unwrap();
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let f: PathBuf = dir.join(format!("d{i}.toml"));
            fs::write(&f, t).unwrap();
            f.to_str().unwrap().to_string()
        })
        .collect()
}

fn put_args<'a>(kind: Option<&'a str>, files: &'a [String]) -> Vec<&'a str> {
    let mut a = vec!["record", "put"];
    a.extend(kind);
    for f in files {
        a.push("--file");
        a.push(f);
    }
    a
}

fn json_args(mut a: Vec<&str>) -> Vec<&str> {
    a.push("--json");
    a
}

fn exists(fx: &Fx, id: &str) -> bool {
    fx.root.join(format!("factory/records/{id}.toml")).exists()
}

fn stats(fx: &Fx, args: &[&str]) -> (Out, serde_json::Value) {
    let f = fx.root.join("put-stats.json");
    let _ = fs::remove_file(&f);
    let o = fx.bf_env(
        &fx.root,
        args,
        "",
        &[("BF_TEST_PUT_STATS", f.to_str().unwrap())],
    );
    let v = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    (o, v)
}

#[test]
fn many_files_of_different_kinds_each_take_their_kind_from_their_draft() {
    let fx = Fx::tiny_project();
    let files = drafts(
        &fx,
        &[req("R-40", "Forty"), dec("D-40", "Decide forty"), req("R-41", "Forty one")],
    );
    let o = fx.must(&json_args(put_args(None, &files)));
    for id in ["R-40", "D-40", "R-41"] {
        assert!(exists(&fx, id), "{id} is on disk: {}", o.all());
    }
    let v = o.json();
    assert_eq!(v["put"], serde_json::json!(["R-40", "D-40", "R-41"]), "{v}");
    // Each record is what a put of its file alone makes.
    let got = fx.must(&["record", "get", "D-40", "--json"]).json();
    assert_eq!(got["kind"], "decision");
    assert_eq!(got["title"], "Decide forty");
}

#[test]
fn a_kind_word_gives_the_kind_to_files_that_name_none_and_ids_are_numbered() {
    let fx = Fx::tiny_project();
    let files = drafts(
        &fx,
        &[
            "title=\"No id one\"\ntext=\"t\"\nacceptance=[\"a\"]\n".to_string(),
            "title=\"No id two\"\ntext=\"t\"\nacceptance=[\"a\"]\n".to_string(),
        ],
    );
    let o = fx.must(&json_args(put_args(Some("requirement"), &files)));
    let ids: Vec<String> = o.json()["put"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1], "two files of one call take two numbers");
    for id in &ids {
        assert!(exists(&fx, id), "{id}");
    }
}

#[test]
fn a_put_of_one_file_prints_what_it_always_printed() {
    let fx = Fx::tiny_project();
    let files = drafts(&fx, &[req("R-40", "Forty")]);
    let o = fx.must(&json_args(put_args(Some("requirement"), &files)));
    let v = o.json();
    assert_eq!(v["put"], "R-40");
    assert_eq!(v["assigned"], false);
    assert_eq!(v["reset_to_open"], false);
}

#[test]
fn one_refused_file_writes_none_and_the_refusal_names_the_file_and_its_field() {
    let fx = Fx::tiny_project();
    let files = drafts(
        &fx,
        &[
            req("R-40", "Forty"),
            // No title: the schema refuses it.
            "id=\"R-41\"\nkind=\"requirement\"\ntext=\"t\"\nacceptance=[\"a\"]\n".to_string(),
            req("R-42", "Forty two"),
        ],
    );
    let o = fx.refused(&put_args(None, &files));
    assert!(o.stderr.contains(&files[1]), "names the file: {}", o.stderr);
    assert!(o.stderr.contains("title"), "names the field: {}", o.stderr);
    for id in ["R-40", "R-41", "R-42"] {
        assert!(!exists(&fx, id), "{id} was written");
    }
}

#[test]
fn two_files_of_one_id_are_refused_and_nothing_is_written() {
    let fx = Fx::tiny_project();
    let files = drafts(&fx, &[req("R-40", "Forty"), req("R-40", "Forty again")]);
    let o = fx.refused(&put_args(None, &files));
    assert!(o.stderr.contains("R-40"), "{}", o.stderr);
    assert!(o.stderr.contains(&files[1]), "{}", o.stderr);
    assert!(!exists(&fx, "R-40"));
}

#[test]
fn a_file_that_would_replace_a_record_is_refused_as_a_single_put_is_and_none_is_written() {
    let fx = Fx::tiny_project();
    // R-1 exists in the project with another title.
    let files = drafts(&fx, &[req("R-40", "Forty"), req("R-1", "Not the title it has")]);
    let o = fx.refused(&put_args(None, &files));
    assert!(o.stderr.contains(&files[1]), "{}", o.stderr);
    assert!(!exists(&fx, "R-40"), "the file before the refused one was written");
}

#[test]
fn a_file_with_no_kind_and_no_kind_word_is_refused_naming_it() {
    let fx = Fx::tiny_project();
    let files = drafts(&fx, &["title=\"Nothing says what I am\"\n".to_string()]);
    let o = fx.refused(&put_args(None, &files));
    assert!(o.stderr.contains(&files[0]), "{}", o.stderr);
}

#[test]
fn each_file_is_checked_for_the_parts_of_its_row_when_a_token_comes_with_the_call() {
    let fx = Fx::new();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("implementer.md"), "stand-in\n").unwrap();
    // The second requirement lists no link to a decision, which the row of a requirement asks.
    let good = "id=\"R-40\"\nkind=\"requirement\"\ntitle=\"One\"\ntext=\"t\"\nacceptance=[\"a\"]\nlinks=[\"D-1\"]\n";
    let files = drafts(&fx, &[good.to_string(), req("R-41", "Two")]);
    let mut a = put_args(None, &files);
    a.extend(["--token", "t"]);
    let o = fx.refused(&a);
    assert!(o.stderr.contains("decision_link"), "{}", o.stderr);
    assert!(o.stderr.contains(&files[1]), "{}", o.stderr);
    assert!(!exists(&fx, "R-40") && !exists(&fx, "R-41"));
}

#[test]
fn a_put_of_many_files_takes_the_lock_once_and_reads_the_log_once() {
    let fx = Fx::tiny_project();
    let many = drafts(
        &fx,
        &[req("R-40", "Forty"), dec("D-40", "Decide"), req("R-41", "Forty one"), dec("D-41", "Again")],
    );
    let (o, v) = stats(&fx, &put_args(None, &many));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!((v["locks"].as_u64(), v["chains"].as_u64()), (Some(1), Some(1)), "{v}");
    // A put from the main checkout makes no replay of its own.
    assert_eq!(v["replays"].as_u64(), Some(0), "{v}");
    // A single put is the same code with one file: the same counts.
    let one = drafts(&fx, &[req("R-50", "Fifty")]);
    let (o, v) = stats(&fx, &put_args(None, &one));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!((v["locks"].as_u64(), v["chains"].as_u64()), (Some(1), Some(1)), "{v}");
}

fn unit_copy(fx: &Fx) -> PathBuf {
    PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    )
}

#[test]
fn a_put_from_a_working_copy_must_name_the_kind_word() {
    let fx = Fx::tiny_run();
    let wc = unit_copy(&fx);
    let files = drafts(
        &fx,
        &["id=\"F-9\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\nseverity=\"high\"\n".to_string()],
    );
    let o = fx.bf_in(&wc, &put_args(None, &files));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("kind word"), "{}", o.stderr);
    assert!(!exists(&fx, "F-9"));
}

#[test]
fn a_put_from_a_working_copy_takes_no_file_of_another_kind_than_the_kind_word() {
    let fx = Fx::tiny_run();
    let wc = unit_copy(&fx);
    let files = drafts(
        &fx,
        &[
            "id=\"F-9\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\nseverity=\"high\"\n".to_string(),
            req("R-40", "A requirement rides along"),
        ],
    );
    let o = fx.bf_in(&wc, &put_args(Some("finding"), &files));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains(&files[1]), "{}", o.stderr);
    assert!(!exists(&fx, "F-9") && !exists(&fx, "R-40"));
}

#[test]
fn a_token_that_may_put_one_kind_carries_no_other_from_a_working_copy() {
    let fx = Fx::tiny_run();
    let wc = unit_copy(&fx);
    // The unit is not in review, so a worker may put no finding; nothing of the call is written.
    let files = drafts(
        &fx,
        &[
            "id=\"F-9\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\nseverity=\"high\"\n".to_string(),
            "id=\"F-10\"\nkind=\"finding\"\ntitle=\"u\"\nunit=\"U-1\"\nseverity=\"low\"\n".to_string(),
        ],
    );
    let o = fx.bf_in(&wc, &put_args(Some("finding"), &files));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(!exists(&fx, "F-9") && !exists(&fx, "F-10"));
}

fn ids_of(o: &Out) -> Vec<String> {
    o.stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

#[test]
fn id_new_with_a_count_prints_that_many_ids_in_order_and_the_next_reserve_goes_on_after_them() {
    let fx = Fx::tiny_project();
    let o = fx.must(&["id", "new", "requirement", "--count", "3"]);
    let ids = ids_of(&o);
    let first: u32 = ids[0].trim_start_matches("R-").parse().unwrap();
    assert_eq!(
        ids,
        (0..3).map(|i| format!("R-{}", first + i)).collect::<Vec<_>>()
    );
    let j = fx.must(&["id", "new", "requirement", "--count", "2", "--json"]).json();
    assert_eq!(j["ids"][0], format!("R-{}", first + 3));
    let one = fx.must(&["id", "new", "requirement"]);
    assert_eq!(one.stdout.trim(), format!("R-{}", first + 5));
}

#[test]
fn id_new_refuses_a_count_below_one_or_above_fifty_or_not_a_number() {
    let fx = Fx::tiny_project();
    for bad in ["0", "51", "-2", "many", "1.5"] {
        let o = fx.refused(&["id", "new", "requirement", "--count", bad]);
        assert!(o.stderr.contains(bad), "{bad}: {}", o.stderr);
    }
    // The edge itself is taken.
    assert_eq!(ids_of(&fx.must(&["id", "new", "requirement", "--count", "50"])).len(), 50);
    assert_eq!(ids_of(&fx.must(&["id", "new", "requirement", "--count", "1"])).len(), 1);
}

#[test]
fn two_reserves_of_fifty_ids_at_once_share_no_id() {
    let fx = Fx::tiny_project();
    let (a, b) = std::thread::scope(|s| {
        let x = s.spawn(|| fx.must(&["id", "new", "requirement", "--count", "50"]));
        let y = s.spawn(|| fx.must(&["id", "new", "requirement", "--count", "50"]));
        (x.join().unwrap(), y.join().unwrap())
    });
    let (a, b) = (ids_of(&a), ids_of(&b));
    assert_eq!((a.len(), b.len()), (50, 50));
    let mut all: Vec<&String> = a.iter().chain(b.iter()).collect();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 100, "the two lists share an ID");
    // Each list is in order, one number after the other.
    for list in [&a, &b] {
        let n: Vec<u32> = list
            .iter()
            .map(|x| x.trim_start_matches("R-").parse().unwrap())
            .collect();
        assert!(n.windows(2).all(|w| w[1] == w[0] + 1), "{list:?}");
    }
}

#[test]
fn ids_reserved_in_one_call_are_the_ids_a_put_of_drafts_that_link_each_other_uses() {
    let fx = Fx::tiny_project();
    let ids = ids_of(&fx.must(&["id", "new", "decision", "--count", "2"]));
    let files = drafts(&fx, &[dec(&ids[0], "First"), dec(&ids[1], "Second")]);
    fx.must(&put_args(Some("decision"), &files));
    assert!(exists(&fx, &ids[0]) && exists(&fx, &ids[1]));
}

fn with_implementer(fx: &Fx) {
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("implementer.md"), "stand-in\n").unwrap();
}

#[test]
fn a_put_by_folder_with_a_token_is_checked_for_the_parts_of_its_row() {
    let fx = Fx::new();
    with_implementer(&fx);
    let dir = fx.root.join("drafts-dir");
    fs::create_dir_all(&dir).unwrap();
    // No link to a decision, which the row of a requirement asks.
    let json = r#"{"id":"R-40","kind":"requirement","title":"One","text":"t","acceptance":["a"]}"#;
    fs::write(dir.join("a.json"), json).unwrap();
    let d = dir.to_str().unwrap();
    let o = fx.refused(&["record", "put", "--dir", d, "--token", "t"]);
    assert!(o.stderr.contains("decision_link"), "{}", o.stderr);
    assert!(!exists(&fx, "R-40"));
}

#[test]
fn a_change_file_with_a_token_is_checked_for_the_parts_of_its_row() {
    let fx = Fx::new();
    with_implementer(&fx);
    let f = fx.root.join("changes-parts.json");
    let json = r#"[{"record":{"id":"R-40","kind":"requirement","title":"One","text":"t","acceptance":["a"]}}]"#;
    fs::write(&f, json).unwrap();
    let o = fx.refused(&["record", "apply", "--changes", f.to_str().unwrap(), "--token", "t"]);
    assert!(o.stderr.contains("decision_link"), "{}", o.stderr);
    assert!(!exists(&fx, "R-40"));
}

#[test]
fn a_put_by_folder_or_a_change_file_from_a_working_copy_needs_the_kind_word() {
    let fx = Fx::tiny_run();
    let wc = unit_copy(&fx);
    let dir = fx.root.join("drafts-dir-copy");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("a.json"),
        r#"{"id":"F-9","kind":"finding","title":"t","unit":"U-1","severity":"high"}"#,
    )
    .unwrap();
    let d = dir.to_str().unwrap();
    let o = fx.bf_in(&wc, &["record", "put", "--dir", d]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("kind word"), "{}", o.stderr);
    let o = fx.bf_in(&wc, &["record", "put", "requirement", "--dir", d]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!exists(&fx, "F-9"));
    let f = fx.root.join("changes-copy.json");
    fs::write(&f, r#"[{"record":{"id":"F-9","kind":"finding","title":"t","unit":"U-1","severity":"high"}}]"#).unwrap();
    let o = fx.bf_in(&wc, &["record", "apply", "--changes", f.to_str().unwrap()]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!exists(&fx, "F-9"));
}
