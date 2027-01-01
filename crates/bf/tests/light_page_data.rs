//! The page data of a gate: what the decision reads, what the page shows, and that the page template can build it.

use crate::common;
use bf::flow::decide::GateKind;
use bf::flowcmd::events::{decision_added, gate_opened};
use bf::flowcmd::gather::append;
use bf::statecache::Cx;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(fx: &Fx, name: &str, text: &str) {
    let path = fx.project().records_dir().join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn ok(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    o.stdout
}

fn no(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    o.all()
}

fn open(fx: &Fx, args: &[&str]) -> (PathBuf, Value) {
    let mut all = vec!["gate", "open"];
    all.extend(args);
    all.push("--json");
    let v: Value = serde_json::from_str(&ok(fx, &all)).unwrap();
    let path = PathBuf::from(v["data_json"].as_str().unwrap());
    let data = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    (path, data)
}

fn items(data: &Value) -> Vec<&Value> {
    let sections = data["sections"].as_array().unwrap().iter();
    let groups = sections.flat_map(|s| s["groups"].as_array().unwrap());
    groups.flat_map(|g| g["items"].as_array().unwrap()).collect()
}

fn approve(fx: &Fx, gate: &str) {
    ok(fx, &["page", "set", &format!("gate-{gate}"), "https://example.com/x"]);
    assert_eq!(fx.human("Yes, I approve this page.").code, 0);
    ok(fx, &["gate", "approve", gate, "--quote", "I approve this page"]);
}

#[test]
fn the_template_builds_the_page_with_an_engine_id_a_picture_and_a_record_that_shares_the_id() {
    let fx = Fx::light_intent();
    write(
        &fx,
        "ui/design.md",
        "# Design\n\napprove: rule\n\n## Rules\nnote: What holds.\n\n- N-1 | rule | It loads fast.\n  picture: shot.png | The screen\n  link: https://a.example | A\n  link: https://b.example | B\n  code:\n    if a:\n        b\n- D-1 | context | A record with an id the engine uses too.\n",
    );
    write(&fx, "other.md", "# Other\n\n## More\n\n- N-2 | rule | Of a kind this record does not name.\n");
    fs::write(fx.project().records_dir().join("ui/shot.png"), [0x89, b'P', b'N', b'G']).unwrap();
    append(
        &mut Cx::new(&fx.project()),
        vec![(
            "decision.added".into(),
            decision_added("D-1", true, "Chose the small plan.", "Cheaper.", "Revert.", "A day.", "s1"),
        )],
    )
    .unwrap();
    let (path, data) = open(&fx, &["plan", "--kind", "design"]);
    let all = items(&data);
    let of = |id: &str| *all.iter().find(|i| i["id"] == id).unwrap_or_else(|| panic!("{id}: {data}"));
    assert_eq!(of("list.D-1")["facts"][0]["value"], "D-1");
    assert_eq!(of("N-1")["approve"], true);
    assert!(of("N-2").get("approve").is_none(), "it is not in the snapshot");
    assert_eq!(of("N-1")["picture"][0], "../records/ui/shot.png | The screen");
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains(fx.root.to_str().unwrap()), "no path of this machine");

    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let out = tempfile::tempdir().unwrap();
    let built = Command::new("python3")
        .arg(tool)
        .arg(&path)
        .args(["--name", "p", "--out"])
        .arg(out.path())
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let page: Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("p/data.json")).unwrap()).unwrap();
    let shown = items(&page);
    let flagged: Vec<&str> = shown
        .iter()
        .filter(|i| i["approve"] == true)
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(flagged, ["N-1"]);
}

/// Every file below a folder with its bytes.
#[test]
fn an_article_is_checked_against_the_data_that_the_engine_wrote() {
    let fx = Fx::light_intent();
    write(&fx, "design.md", "# Design\n\n## Rules\n\n- N-1 | promise | It loads fast.\n- Q-1 | question | How fast?\n  options:\n    a) one second\n    b) two seconds [my pick]\n");
    append(
        &mut Cx::new(&fx.project()),
        vec![("decision.added".into(), decision_added("D-1", true, "Chose the small plan.", "Cheaper.", "Revert.", "A day.", "s1"))],
    )
    .unwrap();
    let (path, _) = open(&fx, &["plan", "--kind", "design"]);
    let build = |body: &str| {
        let page = fx.root.join("article.html");
        fs::write(&page, format!("<title>Fast</title>{body}")).unwrap();
        let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
        let o = Command::new("python3").arg("-I").arg(tool).args([&page, &path]).args(["--name", "fast", "--out"]).arg(fx.root.join("out")).output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())
    };
    let (built, said) = build("<p data-point=\"speed\">Fast.</p>");
    for id in ["N-1", "Q-1", "D-1"] {
        assert!(!built && said.contains(id), "{id}: {said}");
    }
    let (built, said) = build("<p data-point=\"speed\" data-promise=\"N-1\" data-question=\"Q-1\">Fast.</p><p data-item=\"D-1\"></p><div data-kit=\"everything\"></div>");
    assert!(built, "{said}");
    let asks = "<p data-point=\"speed\" data-promise=\"N-1\">Fast.</p><div data-point=\"q\"><div data-question=\"Q-1\" data-kit=\"answer\"></div></div><div data-kit=\"done\"></div><p data-item=\"D-1\"></p><div data-kit=\"everything\"></div>";
    let (built, said) = build(asks);
    assert!(built && !said.contains("no option is marked"), "{said}");
    let manifest: Value = serde_json::from_str(&fs::read_to_string(fx.root.join("out/fast/manifest.json")).unwrap()).unwrap();
    let log = fs::read(&path).unwrap();
    assert_eq!(manifest["page_data_hash"], bf::util::sha256_hex(&log).as_str(), "the hash that the log keeps of the opening");
}

fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        match path.is_dir() {
            true => out.extend(tree(&path)),
            false => out.push((path.clone(), fs::read(&path).unwrap())),
        }
    }
    out.sort();
    out
}

/// Run a command as `bf gate open` prints it, with the page tool of this repository.
fn build(fx: &Fx, command: &str) {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let tool = format!("'{}'", tool.display());
    let command = command.replace(".claude/skills/factory/page/build.py", &tool);
    let o = Command::new("sh").args(["-c", &command]).current_dir(&fx.root).output().unwrap();
    assert!(o.status.success(), "{command}: {}", String::from_utf8_lossy(&o.stderr));
}

/// Two runs of one project open a gate of the same name, each twice and by turns. Each has a page of its own with its own
/// versions, and the pages that were built before under the name of the gate alone stay as they are.
#[test]
fn two_runs_with_a_gate_of_one_name_share_no_page() {
    let fx = Fx::light_intent();
    let first = fx.project().intent().to_string();
    assert_eq!(fx.human("Please make an intent named second.").code, 0);
    ok(&fx, &["intent", "new", "second", "--quote", "make an intent named second"]);
    let runs = [first.as_str(), "second"];
    let record = |run: &str, text: &str| {
        let dir = fx.project().with_intent("default", run).unwrap().records_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("design.md"), format!("# D\n\n## D\n- N-1 | promise | {text}\n")).unwrap();
    };
    let opened = |run: &str, round: u64| {
        record(run, &format!("What {run} says in round {round}."));
        if round > 1 {
            assert_eq!(fx.human(&format!("Yes, change N-1 of {run}.")).code, 0);
        }
        ok(&fx, &["gate", "open", "plan", "--kind", "design", "--intent", run])
    };
    let command = |said: &str| {
        let mut words = said.split('`').filter(|w| w.starts_with("python3 ") && w.contains("/build.py "));
        words.next().unwrap_or_else(|| panic!("no command: {said}")).to_string()
    };
    let folder = |said: &str| {
        let mut words = said.split('`').filter(|w| w.ends_with("/index.html"));
        fx.root.join(words.next().unwrap()).parent().unwrap().to_path_buf()
    };

    // What an engine of before built for the first run, twice.
    let pages = fx.root.join(".bf/pages");
    let data = fx.root.join("before.json");
    for version in [1, 2] {
        let page = json!({"title": "Gate plan", "version": version, "name": "gate-plan", "sections": [{"name": "D",
            "groups": [{"id": "", "name": "", "items": [{"id": "N-1", "kind": "promise", "text": format!("Round {version}.")}]}]}]});
        fs::write(&data, page.to_string()).unwrap();
        build(&fx, "python3 .claude/skills/factory/page/build.py before.json --name gate-plan --out .bf/pages");
    }
    let before = tree(&pages.join("gate-plan"));
    assert!(before.iter().any(|(path, _)| path.ends_with("history.json")));

    let mut folders = Vec::new();
    for round in [1, 2] {
        for run in runs {
            let said = opened(run, round);
            let kept: Vec<_> = tree(&pages).into_iter().filter(|(at, _)| !at.starts_with(folder(&said))).collect();
            build(&fx, &command(&said));
            for (at, bytes) in kept {
                assert_eq!(fs::read(&at).unwrap(), bytes, "{run} {round} wrote {}", at.display());
            }
            let page = fs::read_to_string(folder(&said).join("index.html")).unwrap();
            assert!(page.contains(&format!("What {run} says in round {round}.")));
            let history = fs::read_to_string(folder(&said).join("history.json")).unwrap();
            let history: Value = serde_json::from_str(&history).unwrap();
            let versions: Vec<u64> = history["versions"].as_array().unwrap().iter().map(|v| v["version"].as_u64().unwrap()).collect();
            assert_eq!(versions, (1..=round).collect::<Vec<u64>>(), "{run}");
            folders.push(folder(&said));
        }
    }
    assert_eq!(folders[0], folders[2], "one page for all rounds of a run");
    assert_eq!(folders[1], folders[3]);
    assert_ne!(folders[0], folders[1]);
    assert_eq!(tree(&pages.join("gate-plan")), before);
}

/// The page of a run that was built under the name of the gate alone does not go on under the new name. The first page that is
/// built there names the old one in one line, and no later page does.
#[test]
fn the_first_page_under_the_new_name_names_the_old_page() {
    let fx = Fx::light_intent();
    write(&fx, "design.md", "# D\n\n## D\n- N-1 | promise | It loads fast.\n");
    let open_it = |gate: &str| {
        let v: Value =
            serde_json::from_str(&ok(&fx, &["gate", "open", gate, "--kind", "design", "--json"])).unwrap();
        let path = PathBuf::from(v["data_json"].as_str().unwrap());
        let data: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let command = format!(
            "python3 .claude/skills/factory/page/build.py '{}' --name {} --out .bf/pages",
            path.display(),
            v["page"].as_str().unwrap()
        );
        (path, data, command)
    };
    let named = |data: &Value| {
        let intro = data["intro"].as_str().unwrap();
        intro.lines().filter(|l| l.contains("old page `gate-plan`")).count()
    };
    // As an engine of before left it: the data names the page by the gate alone.
    let (path, mut data, _) = open_it("plan");
    assert_eq!(named(&data), 0, "a gate that is new has no old page");
    data["name"] = json!("gate-plan");
    data.as_object_mut().unwrap().remove("press");
    fs::write(&path, data.to_string()).unwrap();
    build(&fx, &format!("python3 .claude/skills/factory/page/build.py '{}' --out .bf/pages", path.display()));

    // Opened twice before a page is built: the one that is built has the line all the same.
    assert_eq!(named(&open_it("plan").1), 1);
    let (path, data, command) = open_it("plan");
    assert_eq!(named(&data), 1, "{data}");
    let text = fs::read_to_string(path.with_extension("md")).unwrap();
    assert_eq!(text.matches("old page `gate-plan`").count(), 1, "{text}");
    build(&fx, &command);
    let page = fx.root.join(".bf/pages").join(data["name"].as_str().unwrap()).join("data.json");
    let page: Value = serde_json::from_str(&fs::read_to_string(page).unwrap()).unwrap();
    assert_eq!(named(&page), 1);

    assert_eq!(named(&open_it("plan").1), 0, "the page before it has the line");
    assert_eq!(named(&open_it("other").1), 0);
}

#[test]
fn a_page_with_some_records_still_decides_on_all_of_them() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n");
    write(&fx, "b.md", "# B\n\n## B\n- N-2 | promise | Two.\n");
    open(&fx, &["plan", "--kind", "design"]);
    approve(&fx, "plan");
    let a = fx.project().records_dir().join("a.md");
    let a = a.to_str().unwrap();
    // The page of a.md does not show the promises of b.md as removed, and has none of them.
    let (_, data) = open(&fx, &["part", "--kind", "look", "--file", a]);
    let ids: Vec<&str> = items(&data).iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["N-1"]);
    // An edit in b.md with no verdict stops it.
    write(&fx, "b.md", "# B\n\n## B\n- N-2 | promise | Two, edited.\n");
    let said = no(&fx, &["gate", "open", "part", "--kind", "look", "--file", a]);
    assert!(said.contains("N-2"), "{said}");
    let said = no(&fx, &["gate", "open", "ship", "--kind", "final", "--file", a]);
    assert!(said.contains("without `--file`"), "{said}");
    let said = no(&fx, &["gate", "open", "part", "--kind", "look", "--records", a]);
    assert!(said.contains("--file PATH"), "{said}");
}

#[test]
fn an_id_twice_and_two_names_for_one_page_are_named_with_their_places() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n- X-1 | context | A.\n- X.1 | context | B.\n");
    let said = no(&fx, &["gate", "open", "plan", "--kind", "design"]);
    assert!(said.contains("a.md line 6") && said.contains("a.md line 5"), "{said}");
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n");
    open(&fx, &["plan-2", "--kind", "design"]);
    let said = no(&fx, &["gate", "open", "Plan.2", "--kind", "design"]);
    assert!(said.contains("plan-2"), "{said}");
}

#[test]
fn both_texts_of_a_change_stand_on_lines_of_their_own_and_the_log_keeps_the_hash_of_the_json() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n  more: on a phone\n");
    open(&fx, &["plan", "--kind", "design"]);
    approve(&fx, "plan");
    ok(&fx, &["judge", "mode", "strict"]);
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | Two.\n  more: on a desk\n");
    let (path, data) = open(&fx, &["plan", "--kind", "design"]);
    let change = items(&data)[0];
    assert_eq!(change["id"], "chg-N-1");
    assert!(!change["text"].as_str().unwrap().contains("the judge says"), "{change}");
    let facts: Vec<(&str, &str)> = change["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["k"].as_str().unwrap(), f["value"].as_str().unwrap()))
        .collect();
    let want = [("was", "One."), ("was-part", "more: on a phone"), ("now", "Two."), ("now-part", "more: on a desk")];
    assert_eq!(facts, want);
    let log = bf::events::load_log(&fx.project()).unwrap().events;
    let opened = log.iter().rev().find(|e| e["kind"] == "gate.opened").unwrap();
    let hash = bf::util::sha256_hex(&fs::read(path).unwrap());
    assert_eq!(opened["page_data_hash"], hash.as_str());
}

#[test]
fn two_decisions_at_one_moment_get_two_ids() {
    let fx = Fx::light_intent();
    let ids: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = (0..4)
            .map(|n| {
                let fx = &fx;
                s.spawn(move || {
                    let what = format!("Choice {n}.");
                    let o = ok(fx, &["decision", "add", "--note", "--what", &what, "--why", "It is.", "--json"]);
                    let v: Value = serde_json::from_str(&o).unwrap();
                    v["id"].as_str().unwrap().to_string()
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(sorted, ["D-1", "D-2", "D-3", "D-4"], "{ids:?}");
}

#[test]
fn a_payload_with_no_changes_reads_as_none() {
    let line = gate_opened("g", GateKind::Look, &[], &[], &[], "h");
    assert_eq!(line["changes"], serde_json::json!([]));
}

#[test]
fn a_group_with_the_id_of_an_item_is_named_and_an_engine_row_makes_room_for_a_group() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n### N-1 The first\n- N-1 | promise | One.\n");
    let said = no(&fx, &["gate", "open", "plan", "--kind", "design"]);
    assert!(said.contains("a.md line 4") && said.contains("a.md line 5"), "{said}");
    write(&fx, "a.md", "# A\n\n## A\n### D-1 Data\n- N-1 | promise | One.\n");
    let add = ["decision", "add", "--important", "--what", "A.", "--why", "B.", "--undo", "C.", "--redo-cost", "D."];
    ok(&fx, &add);
    let (_, data) = open(&fx, &["plan", "--kind", "design"]);
    assert_eq!(items(&data)[0]["id"], "list.D-1");
}

#[test]
fn a_record_named_from_the_folder_the_command_runs_in_keeps_its_pictures() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n  picture: shot.png\n");
    let dir = fx.project().records_dir();
    // From the folder above too, where the name of the file is no path from the folder of the records.
    for (place, name) in [(dir.as_path(), "a.md"), (dir.parent().unwrap(), "records/a.md")] {
        let o = fx.bf_in(place, &["gate", "open", "plan", "--kind", "design", "--file", name, "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        let v: Value = serde_json::from_str(&o.stdout).unwrap();
        let data = fs::read_to_string(v["data_json"].as_str().unwrap()).unwrap();
        let data: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(items(&data)[0]["picture"][0], "../records/shot.png", "{name}");
    }
}

#[test]
fn what_reads_the_records_names_their_folder() {
    let fx = Fx::light_intent();
    write(&fx, "a.md", "# A\n\n## A\n- N-1 | promise | One.\n");
    let line = format!("Records: {}", fx.project().records_dir().display());
    for args in [
        &["gate", "open", "plan", "--kind", "design"][..],
        &["next"],
        &["status"],
        &["waiting"],
        &["decision", "list"],
    ] {
        assert!(ok(&fx, args).contains(&line), "{args:?}");
    }
    // Those that write a line of the log, too.
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    fx.must(&["decision", "add", "--important", "--what", "A.", "--why", "B.", "--undo", "C.", "--redo-cost", "D."]);
    fx.human("Approve the plan.");
    fx.must(&["word", "--quote", "Approve the plan", "--gate", "plan"]);
    fx.human("Redo D-1.");
    for args in [
        &["word", "--quote", "Redo D-1", "--redo", "D-1"][..],
        &["decision", "redone", "D-1"],
    ] {
        assert!(ok(&fx, args).contains(&line), "{args:?}");
    }
    // The guard says who starts a verification.
    let call = json!({"session_id": "s-1", "cwd": fx.root.to_string_lossy(), "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_input": {"command": "bf verify start"}});
    fx.bf_stdin(&fx.root, &["guard"], &call.to_string());
    assert!(ok(&fx, &["verify", "start"]).contains(&line));
    assert!(!ok(&fx, &["progress"]).contains("Records:"));
}

/// The page tool takes the same hash of the data as the engine, so it can hold the buttons against the page.
#[test]
fn the_page_tool_builds_the_buttons_from_the_file_of_the_engine() {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    let text = "# Design\n\n- N-1 | promise | A \"page\" with \u{fc}, \u{1f469} and a \\ loads in a second.\n  more: Two\n    lines.\n";
    fs::write(dir.join("design.md"), text).unwrap();
    for kind in ["design", "look"] {
        fx.must(&["gate", "open", kind, "--kind", kind]);
        let file = fx.project().records_dir().parent().unwrap().join(format!("data/gate-{kind}.json"));
        let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
        let build = || {
            let mut run = std::process::Command::new("python3");
            run.arg("-I").arg(&tool).arg(&file).arg("--out").arg(fx.root.join(".bf/pages"));
            run.output().unwrap()
        };
        let o = build();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let changed = fs::read_to_string(&file).unwrap().replace("in a second", "in a minute");
        fs::write(&file, changed).unwrap();
        let o = build();
        assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("does not belong to this page"));
    }
}
