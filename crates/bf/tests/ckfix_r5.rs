//! K-11, the gaps the checkpoint review left in the earlier fixes, each proved through the real command:
//! the conductor's session and a change of a space's files (r2.1), the policy a session in a space with
//! no intent reads (r2.2), the fence of a working copy for the commands that open the workspace
//! themselves (r2.3), and the holder of a heavy check's place with two intents (r2.5).

mod common;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ---- r2.1 and r2.2: one space, one intent in it, a policy of the space that differs -----------------

fn say(fx: &Fx, session: &str, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn as_session(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

fn docs_with_a_changed_policy(fx: &Fx) {
    let words = "make a new space called docs";
    say(fx, "maker", words);
    let o = as_session(fx, "maker", &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "start the work manual in space docs";
    say(fx, "maker", words);
    let o = as_session(
        fx,
        "maker",
        &["--space", "docs", "intent", "new", "manual", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    let t = fs::read_to_string(&file).unwrap();
    assert!(t.contains("builder = \"standard\""), "{t}");
    fs::write(&file, t.replace("builder = \"standard\"", "builder = \"strong\"")).unwrap();
}

fn in_docs_with_no_intent(fx: &Fx, session: &str) {
    files::write(
        &fx.project(),
        session,
        &SessionFile {
            space: Some("docs".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn r2_1_the_hook_fills_the_conductor_field_of_a_message_that_the_space_files_rule_reads() {
    let fx = Fx::new();
    docs_with_a_changed_policy(&fx);
    // A session of the conductor: a state-changing command through the real binary marks it.
    say(&fx, "boss", "hello");
    let o = as_session(&fx, "boss", &["gate", "open", "idea"]);
    assert_eq!(o.code, 0, "{}", o.all());
    in_docs_with_no_intent(&fx, "boss");
    in_docs_with_no_intent(&fx, "plain");
    say(&fx, "boss", "the conductor's words");
    say(&fx, "plain", "the plain session's words");
    let log = bf::store::layout::workspace_log(&fx.root);
    let turns: Vec<Value> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == "human.turn")
        .collect();
    let of = |text: &str| turns.iter().find(|t| t["text"] == text).cloned().unwrap();
    // The rule of `decisions::turns` (`why_not`, kind SpaceFiles) reads these two fields of the turn:
    // the conductor's message holds the mark, the plain session's does not, both in the space docs.
    let c = of("the conductor's words");
    let p = of("the plain session's words");
    assert_eq!(c["conductor"], true, "{c}");
    assert_eq!(p["conductor"], false, "{p}");
    assert_eq!(c["space"], "docs", "{c}");
    assert_eq!(c["intent"], "", "{c}");
    // The decision itself has no command yet: `bf space edit` is not built, and the policy file is no
    // part of a change of a space's files (D-65, D-56), so `bf policy accept` keeps judging as a policy.
    let o = as_session(&fx, "boss", &["space", "edit", "diff"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn r2_2_a_bare_policy_of_a_session_in_a_space_with_no_intent_is_that_spaces_policy() {
    let fx = Fx::new();
    docs_with_a_changed_policy(&fx);
    // The change waits for its acceptance; accept it, so the policy in force of docs differs.
    in_docs_with_no_intent(&fx, "plain");
    let o = as_session(&fx, "plain", &["policy", "diff", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "yes, accept the policy of space docs";
    say(&fx, "plain", words);
    let o = as_session(&fx, "plain", &["policy", "accept", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = as_session(&fx, "plain", &["policy", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let j = o.json();
    assert_eq!(j["space"], "docs", "{}", o.all());
    assert!(j["intent"].is_null(), "{}", o.all());
    assert_eq!(j["work"]["builder"]["tier"], "strong", "{}", o.all());
    // The default space's policy is another: the same words with the flags of the default say so.
    let o = as_session(&fx, "plain", &["--space", "default", "--intent", "first", "policy", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["work"]["builder"]["tier"], "standard", "{}", o.all());
}

// ---- r2.3: the fence of a working copy for the commands that open the workspace themselves ------------

fn copy_of_alpha(w: &TwoIntents) -> PathBuf {
    let copy = w.root.join(".bf/work/default/alpha/U-1");
    fs::create_dir_all(&copy).unwrap();
    copy
}

#[test]
fn r2_3_the_registry_and_the_policy_acceptance_are_refused_from_a_working_copy() {
    let w = TwoIntents::new();
    let copy = copy_of_alpha(&w);
    for args in [
        &["intent", "new", "gamma", "--quote", "create the intent gamma"][..],
        &["intent", "list", "--json"][..],
        &["intent", "archive", "beta", "--quote", "archive the intent beta"][..],
        &["space", "new", "docs", "--quote", "create the space docs"][..],
        &["space", "use", "default", "--quote", "go to the space default"][..],
        &["policy", "accept", "--space", "docs", "--quote", "accept the policy of docs"][..],
    ] {
        let o = w.bf_in(&copy, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.all().contains("working copy"), "{args:?}: {}", o.all());
        assert!(o.all().contains("U-1"), "{args:?}: {}", o.all());
    }
    // From the project folder the same registry commands answer.
    let o = w.bf_env(&["intent", "list", "--json"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    // And nothing was made behind the refusals.
    assert!(!w.root.join("factory/spaces/default/intents/gamma").exists());
    assert!(!w.root.join("factory/spaces/docs").exists());
}

// ---- r2.5: the place file the engine writes and the line it prints, with two intents ---------------------

/// The records a heavy check needs, written into the intent's own records folder: the plan gate of the
/// fixture is approved, so a new record cannot be put through the command.
fn heavy_records(w: &TwoIntents, intent: &str) {
    let dir = w.project("default", intent).records_dir();
    fs::write(
        dir.join("PL-1.toml"),
        "id=\"PL-1\"\nkind=\"plan_settings\"\ntitle=\"s\"\nheavy_limit=1\n",
    )
    .unwrap();
    let x = fs::read_to_string(dir.join("X-1.toml")).unwrap();
    let x = x
        .lines()
        .filter(|l| !l.starts_with("command") && !l.starts_with("heavy"))
        .chain(["command=\"true\"", "heavy=true"])
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(dir.join("X-1.toml"), x).unwrap();
}

fn holder_in(dir: &Path) -> Vec<Value> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("place-") {
            let t = fs::read_to_string(e.path()).unwrap();
            if let Ok(j) = serde_json::from_str::<Value>(&t) {
                v.push(j);
            }
        }
    }
    v
}

#[test]
fn r2_5_two_intents_leave_their_own_names_in_the_place_file_and_the_holder_line() {
    let w = TwoIntents::new();
    for i in ["alpha", "beta"] {
        heavy_records(&w, i);
    }
    let run = |intent: &str| {
        hermetic(Command::new(bin()))
            .env("BF_STATE_HOME", &w.state_base)
            .args(["--intent", intent, "evidence", "run", "X-1", "--", "true"])
            .current_dir(&w.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let pa = w.project("default", "alpha");
    let places = bf::evidence::places_dir(&pa);
    // Alpha takes the one place through the engine's own function and holds it.
    let held = bf::evidence::take_place(&pa, "X-1", None).unwrap().unwrap();
    let on_disk: Value = serde_json::from_str(&fs::read_to_string(held.path()).unwrap()).unwrap();
    assert_eq!(on_disk["space"], "default", "{on_disk}");
    assert_eq!(on_disk["intent"], "alpha", "{on_disk}");
    assert_ne!(on_disk["intent"], on_disk["project"], "{on_disk}");
    // Beta's check, run by the real command, waits and prints the line naming alpha.
    let mut beta = run("beta");
    let mut line = String::new();
    let mut err = BufReader::new(beta.stderr.take().unwrap());
    let mut told = String::new();
    while err.read_line(&mut line).unwrap() > 0 {
        told.push_str(&line);
        if line.contains("default/alpha") {
            break;
        }
        line.clear();
    }
    assert!(told.contains("default/alpha"), "{told}");
    assert!(!told.contains("default/beta"), "{told}");
    // Alpha lets go; beta's check takes the place and writes its own names in the file.
    drop(held);
    let out = beta.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stdout));
    let all = holder_in(&places);
    assert!(
        all.iter().any(|h| h["space"] == "default" && h["intent"] == "beta"),
        "{all:?}"
    );
}

// ---- f2.1 and f2.2: the project a session in a space with no intent opens, and the fence for a
// non-default space named from a working copy of that space --------------------------------------

#[test]
fn f2_1_doctor_of_a_session_in_a_space_with_no_intent_reads_that_spaces_checks() {
    let fx = Fx::new();
    docs_with_a_changed_policy(&fx);
    in_docs_with_no_intent(&fx, "plain");
    let o = as_session(&fx, "plain", &["doctor", "--json"]);
    // The workspace of the space opens with no intent: the health checks are those of the workspace and
    // of the space's policy (docs' changed policy waits for its acceptance), none are the first intent's
    // records or plan.
    // Exit 2: the changed policy of docs is not accepted, so the policy check is a problem.
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    let checks = j["checks"].as_array().unwrap_or_else(|| panic!("{}", o.all()));
    let named = |n: &str| checks.iter().find(|c| c["check"] == n);
    let policy = named("policy").unwrap_or_else(|| panic!("{}", o.all()));
    assert!(!policy["note"].as_str().unwrap_or("").starts_with("Accepted"), "{}", o.all());
    assert!(named("record files").is_none(), "{}", o.all());
    assert!(named("plan").is_none(), "{}", o.all());
    assert_eq!(j["space"], "docs", "{}", o.all());
    assert!(j["intent"].is_null(), "{}", o.all());
    let o2 = as_session(&fx, "plain", &["policy", "--json"]);
    assert_eq!(o2.code, 0, "{}", o2.all());
    assert_eq!(o2.json()["space"], "docs", "{}", o2.all());
}

#[test]
fn f2_2_the_policy_acceptance_naming_its_own_space_is_refused_from_a_copy_of_that_space() {
    let fx = Fx::new();
    docs_with_a_changed_policy(&fx);
    let copy = fx.root.join(".bf/work/docs/manual/U-1");
    fs::create_dir_all(&copy).unwrap();
    let o = fx.bf_in(
        &copy,
        &["policy", "accept", "--space", "docs", "--quote", "accept the policy of docs"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("working copy"), "{}", o.all());
    assert!(o.all().contains("U-1"), "{}", o.all());
}
