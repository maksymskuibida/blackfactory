//! The consistency script of the `design-consistency` skill (C-40, R-93): one fault of each kind
//! is reported, clean records give no line, and the script keeps to the standard library.

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/skills/design-consistency/scripts/consistency.py")
}

/// The records a fixture holds, in the shape of `bf record list --json`.
fn listing(items: Vec<Value>) -> Value {
    json!({"space": "s", "intent": "i", "items": items})
}

fn component(id: &str, depends: Option<&[&str]>) -> Value {
    let mut c = json!({"id": id, "kind": "component", "title": "A part", "links": []});
    if let Some(d) = depends {
        c["depends_on"] = json!(d);
    }
    c
}

fn unit(id: &str, depends: &[&str]) -> Value {
    json!({"id": id, "kind": "unit", "title": "A unit", "depends_on": depends,
           "delivers": []})
}

fn requirement(id: &str, title: &str, links: &[&str], text: &str) -> Value {
    json!({"id": id, "kind": "requirement", "title": title, "links": links, "text": text})
}

/// Run the script on a fixture file given by path, as the tests do.
fn run_file(data: &Value, extra: &[&str]) -> (String, i32) {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("records.json");
    fs::write(&file, data.to_string()).unwrap();
    let out = Command::new("python3")
        .arg(script())
        .arg("--in")
        .arg(&file)
        .args(extra)
        .current_dir(tmp.path())
        .output()
        .unwrap();
    (
        String::from_utf8(out.stdout).unwrap(),
        out.status.code().unwrap(),
    )
}

fn lines(out: &str) -> Vec<&str> {
    out.lines().collect()
}

fn faults() -> Value {
    listing(vec![
        component("C-1", Some(&["C-2"])),
        component("C-2", Some(&["C-1"])),
        component("C-3", None),
        unit("U-1", &["U-2"]),
        unit("U-2", &["U-1"]),
        requirement("R-1", "Fine", &["R-99"], ""),
        requirement("R-2", &"t".repeat(141), &[], ""),
    ])
}

#[test]
fn each_kind_of_fault_is_reported_once_on_its_own_line() {
    let (out, code) = run_file(&faults(), &[]);
    assert_eq!(code, 0);
    let got = lines(&out);
    assert_eq!(got.len(), 5, "{out}");
    assert!(got.contains(&"missing-link R-1 links R-99 does not exist"));
    assert!(got.contains(&"no-depends C-3 is a component with no depends_on"));
    assert!(got.contains(&"cycle component C-1 -> C-2 -> C-1"));
    assert!(got.contains(&"cycle unit U-1 -> U-2 -> U-1"));
    assert!(got.contains(&"long-title R-2 has 141 characters, over 140"));
}

#[test]
fn clean_records_with_a_title_of_140_characters_give_no_line() {
    let clean = listing(vec![
        component("C-1", Some(&["C-2"])),
        component("C-2", Some(&[])),
        unit("U-1", &[]),
        unit("U-2", &["U-1"]),
        requirement(
            "R-1",
            &"t".repeat(140),
            &["C-1", "U-2"],
            "Names C-1 and U-1.",
        ),
    ]);
    let (out, code) = run_file(&clean, &[]);
    assert_eq!((out.as_str(), code), ("", 0));
}

#[test]
fn a_title_of_140_passes_and_one_of_141_is_named_with_its_length() {
    let both = listing(vec![
        requirement("R-1", &"a".repeat(140), &[], ""),
        requirement("R-2", &"b".repeat(141), &[], ""),
    ]);
    let (out, _) = run_file(&both, &[]);
    assert_eq!(
        lines(&out),
        vec!["long-title R-2 has 141 characters, over 140"]
    );
}

#[test]
fn the_title_limit_is_one_named_constant_of_140() {
    let src = fs::read_to_string(script()).unwrap();
    let defs: Vec<&str> = src.lines().filter(|l| l.starts_with("TITLE_MAX")).collect();
    assert_eq!(defs, vec!["TITLE_MAX = 140"]);
}

#[test]
fn a_single_component_with_no_depends_on_is_reported_and_a_self_loop_is_a_cycle() {
    let one = listing(vec![component("C-1", None)]);
    assert_eq!(
        run_file(&one, &[]).0,
        "no-depends C-1 is a component with no depends_on\n"
    );
    let looped = listing(vec![unit("U-1", &["U-1"])]);
    assert_eq!(run_file(&looped, &[]).0, "cycle unit U-1 -> U-1\n");
}

#[test]
fn a_longer_ring_is_one_line_and_a_dependency_on_no_record_is_a_missing_link() {
    let ring = listing(vec![
        unit("U-1", &["U-2"]),
        unit("U-2", &["U-3"]),
        unit("U-3", &["U-1", "U-9"]),
    ]);
    let (out, _) = run_file(&ring, &[]);
    assert_eq!(
        lines(&out),
        vec![
            "missing-link U-3 depends_on U-9 does not exist",
            "cycle unit U-1 -> U-2 -> U-3 -> U-1"
        ]
    );
}

#[test]
fn every_field_that_holds_record_ids_is_checked_for_a_missing_link() {
    let items = vec![
        json!({"id": "X-1", "kind": "check", "title": "c", "proves": ["C-1", "TH-25"], "unit": "U-8"}),
        json!({"id": "H-1", "kind": "handoff", "title": "h", "from": "U-1", "to": "U-7"}),
        json!({"id": "K-1", "kind": "checkpoint", "title": "k", "after": ["U-1", "U-6"],
               "checks": ["X-1", "X-5"], "proves": ["C-1", "D-9"]}),
        json!({"id": "F-1", "kind": "finding", "title": "f", "unit": "U-1"}),
        component("C-1", Some(&[])),
        unit("U-1", &[]),
    ];
    let (out, _) = run_file(&listing(items), &[]);
    let mut got = lines(&out);
    got.sort();
    assert_eq!(
        got,
        vec![
            "missing-link H-1 to U-7 does not exist",
            "missing-link K-1 after U-6 does not exist",
            "missing-link K-1 checks X-5 does not exist",
            "missing-link K-1 proves D-9 does not exist",
            "missing-link X-1 proves TH-25 does not exist",
            "missing-link X-1 unit U-8 does not exist",
        ]
    );
    let removed = vec![json!({"id": "H-2", "kind": "handoff", "title": "h", "from": "U-3", "to": "U-1"}), unit("U-1", &[])];
    let (out, _) = run_file(&listing(removed), &[]);
    assert_eq!(lines(&out), vec!["missing-link H-2 from U-3 does not exist"]);
}

#[test]
fn the_records_come_on_standard_input_as_one_pipe() {
    let mut child = Command::new("python3")
        .arg(script())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(faults().to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(said.lines().count(), 5, "{said}");
}

#[test]
fn input_that_is_not_records_is_refused_with_2_and_nothing_on_standard_output() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("bad.json");
    fs::write(&file, "not json").unwrap();
    let out = Command::new("python3")
        .arg(script())
        .arg("--in")
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let usage = Command::new("python3")
        .arg(script())
        .arg("--nope")
        .output()
        .unwrap();
    assert_eq!(usage.status.code(), Some(2));
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A workspace whose last commit holds the records R-1 (old title), R-2 and R-3.
fn committed() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("factory/spaces/s/intents/i/records");
    fs::create_dir_all(&dir).unwrap();
    for (id, title) in [("R-1", "The old name"), ("R-2", "Second"), ("R-3", "Third")] {
        let body = format!("id = \"{id}\"\nkind = \"requirement\"\ntitle = \"{title}\"\n");
        fs::write(dir.join(format!("{id}.toml")), body).unwrap();
    }
    git(tmp.path(), &["init", "-q", "-b", "main"]);
    git(tmp.path(), &["add", "."]);
    git(tmp.path(), &["commit", "-q", "-m", "records"]);
    tmp
}

#[test]
fn with_repo_a_changed_title_and_a_gone_id_are_named_where_they_are_still_quoted() {
    let ws = committed();
    let now = listing(vec![
        requirement("R-1", "The new name", &[], ""),
        requirement("R-2", "Second", &[], "Quotes The old name here and R-3."),
        requirement("R-4", "Fourth", &[], "Wrote R-3 before; R-30 is another."),
    ]);
    let repo = ws.path().to_str().unwrap();
    let (out, code) = run_file(&now, &["--repo", repo]);
    assert_eq!(code, 0);
    let got = lines(&out);
    assert!(
        got.contains(&"old-title R-2 names the old title of R-1: \"The old name\""),
        "{out}"
    );
    assert!(
        got.contains(&"gone-id R-2 names R-3, a record gone since the last commit"),
        "{out}"
    );
    assert!(
        got.contains(&"gone-id R-4 names R-3, a record gone since the last commit"),
        "{out}"
    );
    assert_eq!(got.len(), 3, "R-30 is not R-3: {out}");
}

#[test]
fn without_repo_the_commit_is_not_read_and_a_record_unchanged_since_it_is_quiet() {
    let ws = committed();
    let same = listing(vec![
        requirement("R-1", "The old name", &[], "Quotes The old name."),
        requirement("R-2", "Second", &[], ""),
        requirement("R-3", "Third", &[], "Names R-1."),
    ]);
    let repo = ws.path().to_str().unwrap();
    assert_eq!(run_file(&same, &["--repo", repo]).0, "");
    let gone = listing(vec![requirement("R-2", "Second", &[], "Names R-3.")]);
    assert_eq!(run_file(&gone, &[]).0, "");
}

#[test]
fn the_script_imports_the_standard_library_only_and_calls_only_git_show() {
    let src = fs::read_to_string(script()).unwrap();
    let std_lib = ["json", "re", "subprocess", "sys"];
    for l in src
        .lines()
        .filter(|l| l.starts_with("import ") || l.starts_with("from "))
    {
        let name = l.split_whitespace().nth(1).unwrap();
        assert!(std_lib.contains(&name), "{l}");
    }
    assert_eq!(src.matches("subprocess.run(").count(), 1);
    assert!(src.contains("[\"git\", \"show\", spec]"));
    for bad in [
        "urllib",
        "socket",
        "requests",
        "open(path, \"w",
        "os.system",
    ] {
        assert!(!src.contains(bad), "{bad}");
    }
}

#[test]
fn the_script_stays_within_the_line_limit_and_the_skill_names_what_it_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/skills/design-consistency");
    let n = fs::read_to_string(script()).unwrap().lines().count();
    assert!(n <= 200, "{n} lines");
    let skill = fs::read_to_string(root.join("SKILL.md")).unwrap();
    for word in [
        "missing-link",
        "no-depends",
        "cycle",
        "long-title",
        "old-title",
        "gone-id",
        "TITLE_MAX",
        "after every edit",
        "before every report",
        "bf record list --json | python3 .claude/skills/design-consistency/scripts/consistency.py",
    ] {
        assert!(
            skill.to_lowercase().contains(&word.to_lowercase()),
            "{word}"
        );
    }
}

#[test]
fn every_prose_field_family_is_searched_for_a_gone_id_and_an_old_title() {
    let ws = committed();
    let said = "names R-3 and quotes The old name";
    let base = |id: &str| json!({"id": id, "kind": "x", "title": "T", "links": []});
    let with = |id: &str, field: &str, value: Value| {
        let mut r = base(id);
        r[field] = value;
        r
    };
    let families: Vec<(&str, &str, Value)> = vec![
        ("R-10", "acceptance", json!([said])),
        ("R-11", "chosen", json!(said)),
        ("R-12", "rejected", json!(said)),
        ("R-13", "attack", json!([said])),
        ("R-14", "mitigation", json!([said])),
        ("R-15", "not_covered", json!([said])),
        ("R-16", "measure", json!(said)),
        ("R-17", "action", json!(said)),
        ("R-18", "context", json!(said)),
        ("R-19", "contract", json!(said)),
        ("R-20", "options", json!([{"id": "a", "text": said}])),
    ];
    let mut items = vec![requirement("R-1", "The new name", &[], "")];
    items.extend(families.iter().map(|(id, f, v)| with(id, f, v.clone())));
    // A gone ID only in a link field is the missing-link check's, not a gone-id.
    items.push(requirement("R-30", "Linked", &["R-3"], ""));
    let repo = ws.path().to_str().unwrap();
    let (out, code) = run_file(&listing(items), &["--repo", repo]);
    assert_eq!(code, 0);
    let got = lines(&out);
    for (id, field, _) in &families {
        let gone = format!("gone-id {id} names R-3, a record gone since the last commit");
        let old = format!("old-title {id} names the old title of R-1: \"The old name\"");
        assert_eq!(got.iter().filter(|l| **l == gone).count(), 1, "{field}: {out}");
        assert_eq!(got.iter().filter(|l| **l == old).count(), 1, "{field}: {out}");
    }
    assert!(got.contains(&"missing-link R-30 links R-3 does not exist"), "{out}");
    assert!(!out.contains("gone-id R-30"), "{out}");
    // The gone ID and the old title are not read from the id or the title of a record.
    assert!(!out.contains("R-1 names"), "{out}");
    assert_eq!(got.len(), families.len() * 2 + 1, "{out}");
}
