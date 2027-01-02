//! The desktop panel: its manifest and hooks file, the events its module hooks, the
//! commands it runs, its drawing code, its tokens and the CI step that checks it. Each test reads the
//! shipped files or runs the real engine; none needs the Claude desktop app.

#[path = "support/wall_time.rs"]
mod wall_time;
use crate::common::Fx;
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
    // People get a new panel only when this is raised, and the panel compares it with the engine's.
    assert_eq!(
        m["version"],
        env!("CARGO_PKG_VERSION"),
        "raise the version of the panel with the engine's, in plugin.json and src/version.ts"
    );
}

#[test]
fn the_marketplace_at_the_root_names_the_panel_and_the_manifest_names_the_repository() {
    let market = json(".claude-plugin/marketplace.json");
    assert_eq!(market["name"], "blackfactory");
    assert!(market["owner"]["name"].is_string());
    let plugins = market["plugins"].as_array().unwrap();
    assert_eq!(plugins.len(), 1);
    let m = json(&format!("{PANEL}/.claude-plugin/plugin.json"));
    assert_eq!(plugins[0]["name"], m["name"]);
    assert_eq!(plugins[0]["source"], format!("./{PANEL}"));
    assert!(plugins[0].get("version").is_none(), "the version stands in plugin.json alone");
    // The installer prints the install line from it.
    assert_eq!(m["repository"], env!("CARGO_PKG_REPOSITORY"));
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
    // ui.render is matched on the Pane, on the AbovePrompt band and on the row of a tool call only.
    let renders: Vec<&str> = src
        .split("on('ui.render', ")
        .skip(1)
        .map(|p| p.split("async").next().unwrap())
        .collect();
    assert_eq!(renders.len(), 3, "{renders:?}");
    assert!(renders.iter().any(|r| r.contains("component: 'ToolUse'")));
    assert!(renders.iter().any(|r| r.contains("component: 'Pane'")));
    assert!(renders
        .iter()
        .any(|r| r.contains("component: 'AbovePrompt'")));
    for banned in ["tool.", "prompt.", "$.prompt", "$.tool", "import("] {
        assert!(!src.contains(banned), "the module must not use `{banned}`");
    }
}

/// The argument lists of src/reads.ts.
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
    out
}

#[test]
fn the_engine_answers_every_read_the_panel_runs() {
    let fx = Fx::new();
    let reads = listed_reads();
    assert_eq!(reads.len(), 7, "{reads:?}");
    for words in reads {
        let args: Vec<&str> = words.iter().map(String::as_str).collect();
        // The old flow is off, as in the engine that ships.
        let o = fx.bf_env(&fx.root, &args, "", &[("BF_TEST_OLD_FLOW", "0")]);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        let got = o.json();
        assert!(got.is_object(), "bf {args:?}: {}", o.all());
        // The keys the panel's model reads: a field renamed here would empty a card.
        let keys: &[&str] = match words[0].as_str() {
            "status" => &["events", "texts", "progress", "progress_plain", "waiting", "checklist", "gates", "finished", "notes"],
            "progress" => &["line"],
            "waiting" => &["waiting"],
            "ledger" => &["engine", "ledger", "jobs", "states_without_job", "checks", "session"],
            "cleanup" => &["entries", "nobodys"],
            "--version" => &["version"],
            other => panic!("a read with no keys named: {other}"),
        };
        for key in keys {
            assert!(got.get(key).is_some(), "bf {args:?} lacks `{key}`: {got}");
        }
    }
}

/// The fields inside the lists, on a project that has one of each.
#[test]
fn the_fields_inside_the_panels_reads_are_the_engines() {
    let fx = Fx::new().light();
    let bf = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("BF_TEST_OLD_FLOW", "0")]);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        o
    };
    let records = fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n## S\n\n- N-1 | promise | It works.\n").unwrap();
    fs::write(
        fx.project().layout.intent_git().join("ledger.md"),
        "# L\nnow: Reading.\n\n## S\ndraw: folded\n\n- L-1 | task | Pick a name.\n  waits: you\nA loose line.\n",
    )
    .unwrap();
    let layout = &fx.project().layout;
    for (dir, text) in [
        (layout.jobs_dir(), "# The map\n"),
        (layout.states_dir(), "now: Drawing.\n"),
        (layout.handbacks_dir(), "state: done\n"),
    ] {
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("map"), text).unwrap();
    }
    bf(&["pulse", "record", "style", "passed"]);
    bf(&["gate", "open", "plan", "--kind", "design"]);
    bf(&["cleanup", "add", "other", "a-thing", "--why", "a test"]);
    bf(&["cleanup", "stays", "C-1", "--why", "kept on purpose"]);
    let has = |v: &serde_json::Value, keys: &[&str]| {
        for key in keys {
            assert!(v.get(key).is_some(), "lacks `{key}`: {v}");
        }
    };
    bf(&["page", "set", "gate-plan", "https://example.com/plan"]);
    let status = bf(&["status", "--json"]).json();
    has(&status["gates"][0], &["name", "page_linked", "approved", "page"]);
    let cleanup = bf(&["cleanup", "list", "--json"]).json();
    has(
        &cleanup["entries"][0],
        &["key", "kind", "target", "why", "state", "stays_why", "present", "size", "who", "sealed"],
    );
    let ledger = bf(&["ledger", "--json"]).json();
    has(&ledger, &["title", "waiting_for_you", "sections"]);
    has(&ledger["waiting_for_you"][0], &["id", "kind", "sentence", "parts", "waits_for_you"]);
    has(&ledger["sections"][0], &["name", "draw", "groups"]);
    has(&ledger["sections"][0]["groups"][0], &["name", "items"]);
    has(&ledger["sections"][0]["groups"][0]["items"][1], &["sentence", "as_written"]);
    has(&ledger["ledger"], &["written", "worked_after"]);
    let job = &ledger["jobs"][0];
    has(job, &["name", "title", "for", "branch", "waits", "open", "read"]);
    has(&job["handback"], &["state", "at", "waits"]);
    has(&job["state"], &["title", "head", "sections", "waiting_for_you", "written", "worked_after"]);
    has(&ledger["checks"][0], &["name", "passed", "at"]);
}

#[test]
fn reads_ts_holds_no_command_that_changes_state() {
    let src = read(&format!("{PANEL}/src/reads.ts"));
    for banned in ["'next'", "'put'", "'gate'", "'unit'", "'run'", "'report'", "'evidence'", "'amend'"] {
        assert!(!src.contains(&format!("[{banned}")), "{banned} is not a read");
    }
    // Of the cleanup list only `list` is a read.
    for words in listed_reads() {
        if words[0] == "cleanup" {
            assert_eq!(words[1], "list", "{words:?}");
        }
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
    let page = read("harness/claude/page/template/system.css");
    assert!(page.contains(accent), "the dark accent is in the page's copy");
}

#[test]
fn ci_runs_the_panel_checks_on_every_run_without_a_secret() {
    let ci = read(".github/workflows/ci.yml");
    for needed in [
        "actions/setup-node",
        "@anthropic-ai/claude-code@",
        "claude plugin validate .\n",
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
        reads.iter().any(|r| r == &["waiting", "--json", "--panel"]),
        "reads.ts lists bf waiting --json: {reads:?}"
    );
    let en = read(&format!("{PANEL}/src/strings/en.ts"));
    for key in [
        "contextNoIntent",
        "waitsOnYou",
        "nothingWaits",
        "leftToDo",
        "checksAndGates",
        "thisSession",
        "sessions",
        "cleanupNobodys",
    ] {
        assert!(en.contains(&format!("  {key}:")), "{key} is missing from en.ts");
    }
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
    for needed in ["40, 64, 120", "== frame", "contrast", "card rows"] {
        assert!(test.contains(needed), "frames.test.tsx should hold `{needed}`");
    }
}

// The captures of one state for the frames run: the output of each read command the panel runs.
fn write_capture(root: &Path, state: &str, waiting: &str, omit_waiting: bool) {
    let dir = root.join(state);
    fs::create_dir_all(&dir).unwrap();
    let waits: serde_json::Value = serde_json::from_str(waiting).unwrap();
    let status = serde_json::json!({"space":"default","intent":"first","events":1,"progress":"design open",
        "waiting":waits["waiting"],"checklist":[],"gates":[]});
    fs::write(dir.join("status.json"), status.to_string()).unwrap();
    fs::write(dir.join("progress.json"), r#"{"line":"design open"}"#).unwrap();
    fs::write(dir.join("ledger.json"), r#"{"engine":{}}"#).unwrap();
    fs::write(dir.join("cleanup.json"), r#"{"entries":[],"nobodys":[]}"#).unwrap();
    if !omit_waiting {
        fs::write(dir.join("waiting.json"), waiting).unwrap();
    }
}

const WAITING_THREE: &str = r#"{"waiting":["The gate design waits for your approval.","L-1: Pick a name.","D-1 is on the open list and waits for you."]}"#;

const WAITING_NONE: &str = r#"{"waiting":[]}"#;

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
    write_capture(root, "three-waits", WAITING_THREE, false);
    write_capture(root, "empty", WAITING_NONE, false);
}

fn assert_frames_of_both_states(out: &str) {
    for needed in [
        "== frame three-waits width 40",
        "== frame three-waits width 120",
        "== frame empty width 64",
        "card rows 3",
        "card rows 0",
        "row 1:",
        "L-1: Pick a name.",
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
    let ((code, out), took) = wall_time::measure(|| run_frames(root.path()));
    if code == Some(3) {
        assert!(out.contains("unreachable"), "{out}");
        eprintln!("the frames run is unreachable here: {out}");
        return;
    }
    assert_eq!(code, Some(0), "{out}");
    assert_frames_of_both_states(&out);
    wall_time::budget("the frames run", wall_time::ms(took), 30_000.0);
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
