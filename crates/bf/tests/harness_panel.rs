//! The desktop panel (R-81, R-83, C-22): its manifest and hooks file, the events its module hooks, the
//! commands it runs, its drawing code, its tokens and the CI step that checks it. Each test reads the
//! shipped files or runs the real engine; none needs the Claude desktop app.

mod common;
use common::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn json(rel: &str) -> serde_json::Value {
    serde_json::from_str(&read(rel)).unwrap_or_else(|e| panic!("{rel} is not JSON: {e}"))
}

const PANEL: &str = "harness/claude/panel";

#[test]
fn the_manifest_names_the_panel_and_its_three_options() {
    let m = json(&format!("{PANEL}/.claude-plugin/plugin.json"));
    assert_eq!(m["name"], "factory-panel");
    assert_eq!(m["types"], "./types/index.d.ts");
    let o = &m["userConfig"];
    let panel = &o["panel"];
    assert_eq!(panel["default"], "auto");
    let choices: Vec<&str> = panel["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(choices, ["auto", "command", "off"]);
    assert_eq!(o["pollSeconds"]["default"], 5);
    assert_eq!(o["pollSeconds"]["type"], "number");
    assert_eq!(o["bf"]["default"], "bf");
    assert_eq!(
        o.as_object().unwrap().len(),
        3,
        "the panel has exactly three options"
    );
    let version = read(&format!("{PANEL}/src/version.ts"));
    assert!(
        version.contains(&format!("'{}'", m["version"].as_str().unwrap())),
        "src/version.ts must carry the manifest's version"
    );
}

#[test]
fn the_hooks_file_names_the_one_module() {
    let h = json(&format!("{PANEL}/hooks/hooks.json"));
    assert_eq!(h["modules"], serde_json::json!(["register.tsx"]));
    assert!(repo(&format!("{PANEL}/hooks/register.tsx")).is_file());
    assert!(repo(&format!("{PANEL}/types/index.d.ts")).is_file());
    for f in ["README.md", "src/reads.ts", "src/model.ts", "src/refresh.ts"] {
        assert!(repo(&format!("{PANEL}/{f}")).is_file(), "{f} is missing");
    }
}

#[test]
fn the_module_hooks_exactly_the_listed_events() {
    let src = read(&format!("{PANEL}/hooks/register.tsx"));
    let mut seen = BTreeSet::new();
    for part in src.split("on('").skip(1) {
        let name: String = part.chars().take_while(|c| *c != '\'').collect();
        seen.insert(name);
    }
    let want: BTreeSet<String> = [
        "session.start",
        "session.attach",
        "command.run",
        "ui.close",
        "turn.complete",
        "ui.render",
        "ui.press",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(seen, want);
    // ui.render is matched on the Pane and on the AbovePrompt band only.
    let renders: Vec<&str> = src
        .split("on('ui.render', ")
        .skip(1)
        .map(|p| p.split("async").next().unwrap())
        .collect();
    assert_eq!(renders.len(), 2, "{renders:?}");
    assert!(renders.iter().any(|r| r.contains("component: 'Pane'")));
    assert!(renders
        .iter()
        .any(|r| r.contains("component: 'AbovePrompt'")));
    for banned in ["tool.", "prompt.", "$.prompt", "$.tool", "import("] {
        assert!(!src.contains(banned), "the module must not use `{banned}`");
    }
}

/// The argument lists of src/reads.ts: the fixed ones, and one view per kind.
fn listed_reads() -> Vec<Vec<String>> {
    let src = read(&format!("{PANEL}/src/reads.ts"));
    let block = src
        .split("export const READS = {")
        .nth(1)
        .unwrap()
        .split("} as const")
        .next()
        .unwrap();
    let mut out = Vec::new();
    for line in block.lines().filter(|l| l.contains('[')) {
        let inside = line.split('[').nth(1).unwrap().split(']').next().unwrap();
        out.push(
            inside
                .split(',')
                .map(|w| w.trim().trim_matches('\'').to_string())
                .collect(),
        );
    }
    let kinds = src
        .split("export const VIEW_KINDS = [")
        .nth(1)
        .unwrap()
        .split("] as const")
        .next()
        .unwrap();
    for k in kinds.split(',').map(|k| k.trim().trim_matches('\'')) {
        if k.is_empty() {
            continue;
        }
        let mut v = vec!["view".to_string(), k.to_string()];
        if k == "checkpoint" {
            v.push("K-1".into());
        }
        if k == "questions" {
            v.push("requirements".into());
        }
        v.push("--json".into());
        out.push(v);
    }
    out
}

#[test]
fn every_listed_read_exits_zero_prints_json_and_changes_nothing() {
    let reads = listed_reads();
    assert!(
        reads.len() >= 3 + 8,
        "reads.ts lists the three fixed reads and every page kind: {reads:?}"
    );
    let fx = Fx::tiny_run();
    let before = fx.must(&["status", "--json"]).json()["events"].clone();
    assert!(before.as_u64().unwrap() > 0);
    for args in &reads {
        let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        // The gate page needs a gate: the plan gate was approved in the test run.
        let a = if a[..2] == ["view", "gate"] {
            vec!["view", "gate", "plan", "--json"]
        } else {
            a
        };
        let o = fx.bf(&a);
        assert_eq!(o.code, 0, "bf {a:?}:\n{}", o.all());
        let _ = o.json();
    }
    let after = fx.must(&["status", "--json"]).json()["events"].clone();
    assert_eq!(before, after, "a read must not append an event");
    // The refusal the reader tells apart from every other failure.
    let nowhere = tempfile::tempdir().unwrap();
    let o = fx.bf_in(nowhere.path(), &["status", "--json"]);
    assert_eq!(o.code, 2);
    assert_eq!(o.json()["refused"], "use a Black Factory project here");
    assert!(read(&format!("{PANEL}/src/reader.ts")).contains("'use a Black Factory project here'"));
}

#[test]
fn reads_ts_holds_no_command_that_changes_state() {
    let src = read(&format!("{PANEL}/src/reads.ts"));
    for banned in ["'next'", "'put'", "'gate'", "'unit'", "'run'", "'report'", "'evidence'", "'amend'"] {
        assert!(!src.contains(&format!("[{banned}")), "{banned} is not a read");
    }
    // No file is read or written, no other program run, by any file of src/ or hooks/.
    for dir in ["src", "hooks"] {
        for f in files_under(&repo(&format!("{PANEL}/{dir}"))) {
            let text = fs::read_to_string(&f).unwrap();
            for banned in ["$.fs", "$.store", "$.http", "$.process.spawn", "factory/", ".bf/"] {
                assert!(!text.contains(banned), "{} uses `{banned}`", f.display());
            }
        }
    }
    let register = read(&format!("{PANEL}/hooks/register.tsx"));
    assert_eq!(register.matches("$.process.run").count(), 1);
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// Text with a letter between two drawing tags, as `<Text>words</Text>` has.
fn letter_text_between_tags(source: &str) -> Vec<String> {
    let b: Vec<char> = source.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '>' && !(i > 0 && matches!(b[i - 1], '=' | '-')) {
            let mut j = i + 1;
            while j < b.len() && !matches!(b[j], '<' | '>' | '{' | '}') {
                j += 1;
            }
            let opens_tag = j + 1 < b.len()
                && b[j] == '<'
                && (b[j + 1] == '/' || b[j + 1].is_ascii_uppercase());
            let text: String = b[i + 1..j].iter().collect();
            let is_code = text.contains([')', ';', '(']);
            if opens_tag && !is_code && text.chars().any(|c| c.is_alphabetic()) {
                found.push(text.trim().to_string());
            }
        }
        i += 1;
    }
    found
}

#[test]
fn no_renderer_holds_a_letter_text_between_drawing_tags() {
    assert_eq!(
        letter_text_between_tags("<Text>words</Text>"),
        ["words"],
        "the detector must see words between tags"
    );
    assert!(letter_text_between_tags("<Text>{t('key')}</Text> <Text>{x}</Text>").is_empty());
    let files = files_under(&repo(&format!("{PANEL}/src/render")));
    assert!(files.iter().any(|f| f.extension().is_some_and(|e| e == "tsx")));
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        let found = letter_text_between_tags(&text);
        assert!(found.is_empty(), "{} holds letter text: {found:?}", f.display());
    }
}

#[test]
fn the_stage_record_and_scheme_screens_hold_no_letter_text_between_drawing_tags() {
    for f in ["tabs.tsx", "record.tsx", "schemes.tsx", "refs.tsx"] {
        let rel = format!("{PANEL}/src/render/{f}");
        let text = read(&rel);
        let found = letter_text_between_tags(&text);
        assert!(found.is_empty(), "{rel} holds letter text: {found:?}");
        assert!(!text.contains("localisedOr"), "{rel}");
    }
    // The pictures are drawn from data: no drawing tag holds a word of its own.
    let layout = read(&format!("{PANEL}/src/layout.ts"));
    assert!(!layout.contains("'closed'") && !layout.contains("'open'"), "layout.ts writes its words itself");
    // The panel's own words for these screens are in the strings file.
    let en = read(&format!("{PANEL}/src/strings/en.ts"));
    for key in ["showMore:", "searchNone:", "notPublished:", "openFullPage:", "tooLarge:", "noComponentLinks:"] {
        assert!(en.contains(key), "{key} is missing from en.ts");
    }
}

#[test]
fn the_panels_tokens_match_the_tokens_file() {
    let o = Command::new("python3")
        .args(["views/dev/build.py", "--check"])
        .current_dir(repo(""))
        .output()
        .expect("python3 runs");
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let tokens = read(&format!("{PANEL}/src/tokens.ts"));
    assert!(tokens.starts_with("// generated by views/dev/build.py"));
    let file = json("views/tokens/tokens.json");
    let accent = file["dark"]["accent"].as_str().unwrap();
    assert!(tokens.contains(accent), "the dark accent is in the panel's copy");
}

#[test]
fn ci_runs_the_panel_checks_on_every_run_without_a_secret() {
    let ci = read(".github/workflows/ci.yml");
    for needed in [
        "actions/setup-node",
        "@anthropic-ai/claude-code@",
        "claude plugin validate harness/claude/panel",
        "claude plugin test harness/claude/panel",
        "python3 views/dev/build.py --check",
    ] {
        assert!(ci.contains(needed), "ci.yml must hold `{needed}`");
    }
    assert!(!ci.contains("secrets."), "the panel step needs no secret");
    let pinned = ci
        .split("@anthropic-ai/claude-code@")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    assert!(
        pinned.chars().all(|c| c.is_ascii_digit() || c == '.') && pinned.matches('.').count() == 2,
        "the Claude Code version is pinned: {pinned}"
    );
    // The step has no condition: it runs on every run.
    let step = ci.split("Desktop panel").nth(1).unwrap();
    let head: Vec<&str> = step.lines().take(3).collect();
    assert!(!head.iter().any(|l| l.trim_start().starts_with("if:")));
}

#[test]
fn the_readme_names_no_person_home_path_or_private_link() {
    let text = read(&format!("{PANEL}/README.md"));
    for banned in ["/Users/", "/home/", "@gmail", "claude.ai/artifact", "C:\\"] {
        assert!(!text.contains(banned), "README holds `{banned}`");
    }
    for needed in ["panel", "pollSeconds", "bf status --json", "claude plugin validate"] {
        assert!(text.contains(needed), "README should say `{needed}`");
    }
}

#[test]
fn the_panel_reads_what_waits_and_draws_it_from_keys_of_its_strings_file() {
    let reads = listed_reads();
    assert!(
        reads.iter().any(|r| r == &["waiting", "--json"]),
        "reads.ts lists bf waiting --json: {reads:?}"
    );
    let en = read(&format!("{PANEL}/src/strings/en.ts"));
    for key in [
        "contextSpace",
        "contextIntent",
        "contextNoIntent",
        "intentStateDesign",
        "intentStateBuilding",
        "intentStateComplete",
        "intentStateArchived",
        "waitingIntents",
        "waitingNone",
        "waitingThisSession",
        "waitingRules",
        "waitingSpaceChange",
        "waitWorkerQuestion",
        "waitPlanQuestions",
        "waitCheckFailed",
        "waitCheckUnreachable",
        "waitSyncParked",
        "waitFixParked",
        "waitReviewParked",
        "waitFindings",
        "waitFixDesign",
        "waitPolicy",
        "waitBudgetCap",
        "waitGateMerge",
    ] {
        assert!(en.contains(&format!("  {key}:")), "{key} is missing from en.ts");
    }
    // The card holds no list of kinds of its own: the tag's key is `wait` and the kind's name.
    let card = read(&format!("{PANEL}/src/render/waiting.tsx"));
    assert!(card.contains("`wait${cap("), "the tag key is built from the kind's name");
    assert!(!card.contains("'worker_question'") && !card.contains("'plan_questions'"));
}

#[test]
fn the_frames_run_reads_captures_only_and_prints_the_states() {
    let sh = read(&format!("{PANEL}/frames/run.sh"));
    assert!(sh.contains("claude plugin test"));
    assert!(sh.contains("mktemp -d"), "the run works on a scratch copy");
    assert!(sh.contains("exit 3"), "a missing program is unreachable");
    for banned in ["bf ", "git ", "curl", "rm -rf /", "sudo"] {
        let code: String = sh
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && !l.contains("echo"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!code.contains(banned), "run.sh runs `{banned}`");
    }
    assert!(repo(&format!("{PANEL}/frames/captures.ts")).is_file());
    let test = read(&format!("{PANEL}/tests/frames.test.tsx"));
    for needed in ["40, 64, 120", "== frame", "contrast", "link ->"] {
        assert!(test.contains(needed), "frames.test.tsx should hold `{needed}`");
    }
}

// The captures of one state for the frames run: the output of each read command the panel runs.
fn write_capture(root: &Path, state: &str, waiting: &str, omit_waiting: bool) {
    let dir = root.join(state);
    fs::create_dir_all(&dir).unwrap();
    let status = r#"{"project":"p","space":"default","intent":"first","intent_state":"design","run":null,"events":1,"units":[],"gates":[],"amendments":[],"checkpoints_closed":[],"pages":[],"unit_counts":{}}"#;
    fs::write(dir.join("status.json"), status).unwrap();
    fs::write(dir.join("progress.json"), r#"{"line":""}"#).unwrap();
    fs::write(dir.join("records.json"), r#"{"items":[]}"#).unwrap();
    fs::write(dir.join("index.json"), "{}").unwrap();
    if !omit_waiting {
        fs::write(dir.join("waiting.json"), waiting).unwrap();
    }
}

const WAITING_THREE: &str = r#"{"entries":[
 {"space":"default","intent":"first","kind":"gate","variant":"","sentence":"Decide the ui gate","link":"https://example.invalid/a","fields":{}},
 {"space":"default","intent":"second","kind":"worker_question","variant":"","sentence":"Answer U-3","link":"https://example.invalid/b","fields":{}},
 {"space":"shop","intent":"orders","kind":"gate","variant":"","sentence":"Decide the plan gate","link":"https://example.invalid/c","fields":{}}],
 "holds":[],"proposals":[],"space_changes":[],"count":{"entries":3,"intents":3},"nothing_waits":false}"#;

const WAITING_NONE: &str = r#"{"entries":[],"holds":[],"proposals":[],"space_changes":[],"count":{"entries":0,"intents":0},"nothing_waits":true}"#;

fn run_frames(dir: &Path) -> (Option<i32>, String) {
    let sh = repo(&format!("{PANEL}/frames/run.sh"));
    let out = Command::new("sh").arg(sh).arg(dir).output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

fn three_and_empty(root: &Path) {
    write_capture(root, "three-intents", WAITING_THREE, false);
    write_capture(root, "empty", WAITING_NONE, false);
}

fn assert_frames_of_both_states(out: &str) {
    for needed in [
        "== frame three-intents width 40",
        "== frame three-intents width 120",
        "== frame empty width 64",
        "card rows 3",
        "card rows 0",
        "row 1:",
        "link -> https://example.invalid/b",
        "band [",
    ] {
        assert!(out.contains(needed), "the frames run prints `{needed}`:\n{out}");
    }
}

#[test]
fn the_frames_run_turns_captures_into_frames_and_refuses_what_it_cannot_read() {
    let root = tempfile::tempdir().unwrap();
    three_and_empty(root.path());
    let (code, out) = run_frames(root.path());
    if code == Some(3) {
        // The one skip: run.sh itself says the claude command is not on this machine.
        assert!(out.contains("unreachable"), "{out}");
        eprintln!("the frames run is unreachable here: {out}");
        return;
    }
    assert_eq!(code, Some(0), "{out}");
    assert_frames_of_both_states(&out);

    // A capture that is not JSON is refused, never pasted in as code.
    let notjson = tempfile::tempdir().unwrap();
    write_capture(notjson.path(), "empty", WAITING_NONE, false);
    fs::write(notjson.path().join("empty/waiting.json"), "{}; process.exit(0)").unwrap();
    let (code, out) = run_frames(notjson.path());
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("refused") && out.contains("not JSON"), "{out}");

    // A state name with a character outside letters, digits and . _ - is refused.
    let bad = tempfile::tempdir().unwrap();
    write_capture(bad.path(), "bad name", WAITING_NONE, false);
    let (code, out) = run_frames(bad.path());
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("refused"), "{out}");

    // A state with no waiting.json is refused too.
    let missing = tempfile::tempdir().unwrap();
    write_capture(missing.path(), "empty", WAITING_NONE, true);
    let (code, out) = run_frames(missing.path());
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("waiting.json is missing"), "{out}");
}

// A timing test (T-12): the run of the frames script on small captures holds a time limit.
#[test]
fn timing_the_frames_run_on_small_captures_ends_within_the_time_limit() {
    let root = tempfile::tempdir().unwrap();
    three_and_empty(root.path());
    let start = std::time::Instant::now();
    let (code, out) = run_frames(root.path());
    let took = start.elapsed();
    if code == Some(3) {
        assert!(out.contains("unreachable"), "{out}");
        eprintln!("the frames run is unreachable here: {out}");
        return;
    }
    assert_eq!(code, Some(0), "{out}");
    assert_frames_of_both_states(&out);
    assert!(
        took < std::time::Duration::from_secs(30),
        "the frames run took {took:?}"
    );
}

#[test]
fn every_word_the_panel_writes_is_in_the_strings_file() {
    let en = read(&format!("{PANEL}/src/strings/en.ts"));
    assert!(en.contains("refresh: 'Refresh'"));
    for f in files_under(&repo(&format!("{PANEL}/src/render"))) {
        let text = fs::read_to_string(&f).unwrap();
        assert!(!text.contains("localisedOr"), "{}", f.display());
    }
}
