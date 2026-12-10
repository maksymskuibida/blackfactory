//! The cost count looks only where the engine noted a session's transcripts, writes the pieces of one
//! take in one write, and leaves a session whose transcripts did not change alone (C-9, D-58).
//! The transcripts are small invented files in the shape the harness writes.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::Fx;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "message": {"model": model, "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_creation_input_tokens": 3, "cache_read_input_tokens": 4}}})
    )
}

fn first_line(text: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    )
}

fn tokens_run() -> Fx {
    let fx = Fx::tiny_project();
    fx.set_policy("tokens = false", "tokens = true");
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.start_test_run();
    fx
}

fn append(f: &Path, line: &str) {
    use std::io::Write;
    let mut h = fs::OpenOptions::new().append(true).open(f).unwrap();
    h.write_all(line.as_bytes()).unwrap();
}

/// Hand out `n` extra role tokens as the engine would, and report each piece of work as done with no
/// cost passed.
fn pieces(fx: &Fx, n: usize) -> Vec<String> {
    let p = fx.project();
    let path = p.tokens_path();
    let mut map: serde_json::Map<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let toks: Vec<String> = (0..n).map(|i| format!("tok-walk-{i}-abcdef12")).collect();
    for (i, t) in toks.iter().enumerate() {
        map.insert(format!("U-{}:builder", 70 + i), json!(t));
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, Value::Object(map).to_string()).unwrap();
    bf::cost::note_tokens(&p);
    for t in &toks {
        bf::cost::mark_reported(&p, Some(t), false, None);
    }
    toks
}

fn piece_file(dir: &Path, name: &str, token: &str, lines: &[String]) -> PathBuf {
    let f = dir.join(name);
    let mut text = first_line(&format!("You are the builder. Your token is {token}."));
    lines.iter().for_each(|l| text.push_str(l));
    fs::write(&f, text).unwrap();
    f
}

fn recorded(fx: &Fx) -> Vec<Value> {
    events::load_log(&fx.project())
        .unwrap()
        .events
        .into_iter()
        .filter(|e| e["kind"] == "cost.recorded")
        .collect()
}

#[test]
fn the_pieces_of_one_take_are_written_in_one_write_and_the_totals_are_the_files() {
    let fx = tokens_run();
    let toks = pieces(&fx, 3);
    let dir = fx.worker_dir();
    // A nested folder is still the session's.
    let nested = dir.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let a = piece_file(&dir, "agent-0.jsonl", &toks[0], &[usage_line("model-1", 10, 20)]);
    piece_file(&nested, "agent-1.jsonl", &toks[1], &[usage_line("model-1", 1, 2)]);
    piece_file(&dir, "agent-2.jsonl", &toks[2], &[usage_line("model-1", 100, 0)]);
    // A transcript with a token of nobody is not a piece of work and adds nothing here.
    piece_file(&dir, "agent-x.jsonl", "tok-of-nobody", &[usage_line("model-1", 999, 999)]);
    let p = fx.project();
    let before = recorded(&fx).len();
    let l0 = events::load_counts().0;
    bf::cost::take(&p);
    let three = events::load_counts().0 - l0;
    let rows = recorded(&fx);
    assert_eq!(rows.len() - before, 3, "{rows:?}");
    let sum: f64 = rows.iter().filter_map(|e| e["delta"].as_f64()).sum();
    // 10+20+3+4, 1+2+3+4 and 100+0+3+4 tokens.
    assert_eq!(sum, 154.0, "{rows:?}");
    // One piece grows: a take that changes one piece asks for as many loads as one that changed three.
    append(&a, &usage_line("model-1", 5, 5));
    let l1 = events::load_counts().0;
    bf::cost::take(&p);
    let one = events::load_counts().0 - l1;
    assert!(three <= one + 1, "three pieces took {three} loads, one piece {one}");
    let rows = recorded(&fx);
    assert_eq!(rows.len() - before, 4, "{rows:?}");
    let sum: f64 = rows.iter().filter_map(|e| e["delta"].as_f64()).sum();
    assert_eq!(sum, 154.0 + 17.0, "{rows:?}");
    // The log's chain still checks after a batch.
    let log = events::load_log(&p).unwrap();
    assert!(log.chain_ok, "the chain of the log broke");
    // Nothing new: nothing is written.
    bf::cost::take(&p);
    assert_eq!(recorded(&fx).len() - before, 4);
}

#[test]
fn a_transcript_outside_every_noted_session_folder_is_not_read() {
    let fx = tokens_run();
    // The account's home holds the harness's folder, as a real one does: the whole tree under it was
    // once walked, and a piece of work lying in another project's session folder was found there.
    let home = fx.root.parent().unwrap().join("walk-home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    let link = home.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let tree = fx.transcript_root().join("other-project/someone-else/subagents");
    fs::create_dir_all(&tree).unwrap();
    piece_file(&tree, "agent-0.jsonl", &token, &[usage_line("model-1", 10, 20)]);
    let _ = fx.worker_dir();
    let h = home.to_string_lossy().to_string();
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str())];
    let o = fx.bf_env(
        &fx.root,
        &["report", "U-1", "--result", "built", "--role", "builder", "--token", &token],
        "",
        &env,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let c = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 0.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
    // The same file in the folder of a noted session is read.
    fs::rename(tree.join("agent-0.jsonl"), fx.worker_dir().join("agent-0.jsonl")).unwrap();
    let c = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 37.0, "{c}");
}

fn tie_session(fx: &Fx, id: &str, transcript: &Path) {
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some("default".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    files::note_transcript(&fx.project(), id, &transcript.to_string_lossy()).unwrap();
    fx.project().write_guard().unwrap();
}

#[test]
fn a_session_whose_transcripts_did_not_change_is_not_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let fx = tokens_run();
    let tr = fx.transcript_root().join("s-skip.jsonl");
    fs::write(&tr, format!("{}{}", first_line("hello"), usage_line("model-1", 10, 20))).unwrap();
    tie_session(&fx, "s-skip", &tr);
    let p = fx.project();
    let sessions = |fx: &Fx| {
        recorded_workspace(fx)
            .into_iter()
            .filter(|e| e["what"] == "session")
            .collect::<Vec<_>>()
    };
    bf::cost::take(&p);
    let first = sessions(&fx);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0]["delta"].as_f64(), Some(37.0));
    let file = p.state_dir().join("sessions").join("s-skip.json");
    let bytes = fs::read(&file).unwrap();
    // The transcript can no longer be opened, its length is the same. A count that read it again would
    // find it unreadable and count the session as unknown.
    fs::set_permissions(&tr, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&tr).is_ok() {
        // Running as a user that reads anything: the proof cannot be made here.
        fs::set_permissions(&tr, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }
    bf::cost::take(&p);
    assert_eq!(sessions(&fx).len(), 1, "an unchanged session was read again");
    assert_eq!(fs::read(&file).unwrap(), bytes, "the session's file was rewritten");
    // It grows: it is read again from where it stopped.
    fs::set_permissions(&tr, fs::Permissions::from_mode(0o644)).unwrap();
    append(&tr, &usage_line("model-1", 1, 1));
    bf::cost::take(&p);
    let after = sessions(&fx);
    assert_eq!(after.len(), 2, "{after:?}");
    assert_eq!(after[1]["delta"].as_f64(), Some(9.0));
}

fn recorded_workspace(fx: &Fx) -> Vec<Value> {
    let p = fx.project();
    let mut rows = recorded(fx);
    rows.extend(
        events::load_workspace_log(&p)
            .unwrap()
            .events
            .into_iter()
            .filter(|e| e["kind"] == "cost.recorded"),
    );
    rows
}
