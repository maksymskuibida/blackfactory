//! What the comparisons of `tools/compare` need and the engine does not print. It is an example of the crate, so
//! no build of the engine holds it. It is built once from the old sources and once from the new ones, and both must
//! answer the same.
//!
//! ```text
//! compare_probe guard             one payload of the tool hook as JSON on each line of standard input; the
//!                                 answer of the guard for each, on one line
//! compare_probe fold              one case as JSON on each line (`lines`, and for the lines of an intent also
//!                                 `promises`, `content`, `mode`); what the engine makes of it, on one line
//! compare_probe generate N SEED   N such cases, from the generator of the flow's own tests
//! compare_probe shell             one shell line as a JSON text on each line; the commands and the calls of the engine
//!                                 that the reader of shell lines finds in it, on one line
//! compare_probe paths             one path with the places it is asked in, or the start of a log, as JSON on each
//!                                 line; what the engine takes it for, on one line
//! ```

use bf::events::Log;
use bf::flow::decide::{decide, Content, Ev, Input, JudgeMode, RepoContent};
use bf::flow::{decide, fingerprint};
use bf::flowcmd::events as lines;
use bf::flowcmd::snapshot::Snap;
use bf::state::fold::Fold;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::Path;

// The generator reads `super::decide` and `super::fingerprint`, which are the engine's here.
#[path = "../src/flow/gen.rs"]
#[allow(dead_code)]
mod gen;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args.get(i).and_then(|n| n.parse::<u64>().ok());
    match (args.first().map(String::as_str), number(1), number(2)) {
        (Some("guard"), ..) => each_line(guard),
        (Some("fold"), ..) => each_line(fold),
        (Some("paths"), ..) => each_line(paths),
        (Some("shell"), ..) => each_line(shell),
        (Some("generate"), Some(count), Some(seed)) => generate(count, seed),
        _ => {
            eprintln!("usage: compare_probe guard | fold | shell | paths | generate N SEED");
            std::process::exit(2);
        }
    }
}

/// Answers every line of standard input at once, so that a caller can look at the disk between two.
fn each_line(answer: fn(&Value) -> Value) {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("standard input is text");
        let asked: Value = serde_json::from_str(&line).expect("each line is JSON");
        writeln!(out, "{}", answer(&asked)).expect("standard output takes the answer");
        out.flush().expect("standard output takes the answer");
    }
}

fn guard(asked: &Value) -> Value {
    let cwd = Path::new(asked["cwd"].as_str().unwrap_or("/"));
    json!(bf::guard::run_hook(
        &asked.to_string(),
        cwd,
        asked["root"].as_str()
    ))
}

/// Everything that the reader of shell lines gives of one line: each command with its subshells, and each call.
fn shell(asked: &Value) -> Value {
    let line = asked.as_str().unwrap_or("");
    json!([
        format!("{:?}", bf::shell::commands(line)),
        format!("{:?}", bf::shell::engine_calls(line)),
    ])
}

/// What a path is: a file of the factory, a rule file, the name of a job, a word of a command. Or, for the text of a
/// log, which flow wrote it. `top` is a project on the disk, and `run` one of its intents.
fn paths(asked: &Value) -> Value {
    use bf::{hook::shape, jobs, oldrun, remote, remote::own};
    let text = |key: &str| asked[key].as_str().unwrap_or("");
    if let Some(log) = asked["log"].as_str() {
        return json!(format!("{:?}", shape::of_text(log.as_bytes())));
    }
    let top = Path::new(text("top"));
    if let Some(run) = asked["run"].as_array() {
        let part = |i: usize| run.get(i).and_then(Value::as_str).unwrap_or("");
        let place = Some((part(0).to_string(), Some(part(1).to_string())));
        return json!({
            "old": oldrun::is_old(top, part(0), part(1)),
            "words": oldrun::words_place(top, place),
            "log": oldrun::detect::log_file(top, part(0), part(1)),
        });
    }
    let (path, factory) = (text("path"), text("factory"));
    let roots: Vec<String> = serde_json::from_value(asked["roots"].clone()).unwrap_or_default();
    json!({
        "kind": own::factory_kind(path).map(own::Kind::key),
        "rule": own::is_rule(factory, &roots, path),
        "rules of": own::space_of_rules(factory, path),
        "space": own::space_of(factory, path),
        "inside": own::inside(path),
        "spelled": own::spelled(top, path),
        "line": own::rules_line(&format!("# Policy\nrules: {path}\n")),
        "listed": own::listed(&json!({"files": [{"path": path}]}).to_string()),
        "job": jobs::is_name(path.rsplit('/').next().unwrap_or("")),
        "shown": remote::shown_dir(Path::new(path)),
        "name": remote::shown_name(path),
    })
}

fn fold(case: &Value) -> Value {
    let events: Vec<Value> = case["lines"].as_array().cloned().unwrap_or_default();
    let words = bf::policy::HumanPol::default().words();
    let mut fold = Fold::new(&words);
    fold.extend(&events);
    let state = fold.into_state();
    let decoded = lines::decode_with(&events, &state.human_words, &state.absent_moves);
    let promises: Vec<fingerprint::Promise> = case["promises"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            gen::promise(
                p["id"].as_str().unwrap_or(""),
                p["fp"].as_str().unwrap_or(""),
            )
        })
        .collect();
    let content = Content {
        clean: case["clean"].as_bool().unwrap_or(false),
        ..lines::content_from_json(&case["content"])
    };
    let standing = decide(&Input {
        events: &decoded.events,
        promises: &promises,
        content: &content,
        mode: decoded.start_mode.unwrap_or(JudgeMode::Normal),
    });
    let workspace = bf::state::workspace::replay_log_words(
        &Log {
            last_hash: String::new(),
            chain_ok: true,
            chain_error: None,
            head_error: None,
            valid_len: 0,
            file_len: 0,
            events,
        },
        &words,
    );
    json!({
        "state": serde_json::to_value(&state).expect("the state is JSON"),
        "decoded": format!("{decoded:?}"),
        "standing": format!("{standing:?}"),
        "workspace": format!("{workspace:?}"),
    })
}

fn generate(count: u64, seed: u64) {
    let mut out = std::io::stdout().lock();
    for n in 0..count {
        let case = gen::scenario(&mut gen::Rng::new(seed.wrapping_add(n)));
        let promises: Vec<Value> = case
            .promises
            .iter()
            .map(|p| json!({"id": p.id, "fp": p.fp}))
            .collect();
        let case = json!({
            "lines": log_of(&case.events, case.mode),
            "promises": promises,
            "content": lines::content_json(&case.content),
            "clean": case.content.clean,
        });
        writeln!(out, "{case}").expect("standard output takes the case");
    }
}

/// The lines of a log that hold these events. A word names the line of its message, so the turns of the generator
/// become positions. A word that is not the human's quotes something else than its message says.
fn log_of(events: &[Ev], mode: JudgeMode) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut said: std::collections::BTreeMap<u64, u64> = Default::default();
    let put = |out: &mut Vec<Value>, kind: &str, mut v: Value| {
        let seq = out.len() as u64 + 1;
        v["kind"] = json!(kind);
        v["seq"] = json!(seq);
        v["at"] = json!(format!(
            "2026-01-01T00:{:02}:{:02}Z",
            seq / 60 % 60,
            seq % 60
        ));
        out.push(v);
        seq
    };
    const TEXT: &str = "Yes, approved. I saw the list, go on.";
    let message = json!({"text": TEXT, "session": "main-session"});
    put(
        &mut out,
        lines::BEGUN,
        json!({"judge_mode": lines::mode_name(mode)}),
    );
    for ev in events {
        match ev {
            Ev::GateOpened {
                gate,
                kind,
                snapshot,
                shown,
            } => {
                let snapshot: Vec<Snap> = snapshot
                    .iter()
                    .map(|(id, fp)| Snap {
                        id: id.clone(),
                        fp: fp.clone(),
                        text: format!("- {id} | promise | Text."),
                    })
                    .collect();
                put(
                    &mut out,
                    lines::GATE_OPENED,
                    lines::gate_opened(gate, *kind, &snapshot, shown, &[], "hash"),
                );
            }
            Ev::PageLinked { gate } => {
                let page = json!({"name": lines::page_name(gate), "url": "https://pages.example.invalid/1"});
                put(&mut out, lines::PAGE_PUBLISHED, page);
            }
            Ev::Redone { entry } => {
                put(&mut out, lines::ENTRY_REDONE, lines::entry_redone(entry));
            }
            Ev::Settled { .. } => unreachable!("the random events settle no entry"),
            Ev::ReminderGiven { turn } => {
                let turn = said.get(turn).copied().unwrap_or(*turn);
                put(&mut out, lines::REMINDER_GIVEN, lines::reminder_given(turn));
            }
            Ev::ModeSet { to } => {
                put(&mut out, lines::MODE_SET, lines::mode_set(*to));
            }
            Ev::Said { turn } => {
                let seq = put(&mut out, "human.turn", message.clone());
                said.insert(*turn, seq);
            }
            Ev::Listed { changes, entries } => {
                put(
                    &mut out,
                    lines::LIST_SHOWN,
                    lines::list_shown(changes, entries, &[]),
                );
            }
            Ev::Word { turn, human, acts } => {
                let at = match said.get(turn) {
                    Some(at) => *at,
                    None => put(&mut out, "human.turn", message.clone()),
                };
                said.insert(*turn, at);
                let quote = if *human {
                    TEXT
                } else {
                    "something nobody said"
                };
                put(
                    &mut out,
                    lines::WORD_RECORDED,
                    lines::word_recorded(at, quote, 0, acts),
                );
            }
            Ev::Verdict {
                id,
                from,
                to,
                kind,
                by_judge,
            } => {
                let given = lines::verdict_given(id, from, to, *kind, "judge", *by_judge, "Why.");
                put(&mut out, lines::VERDICT_GIVEN, given);
            }
            Ev::Decision { id, important } => {
                let added = lines::decision_added(
                    id, *important, "What.", "Why.", "Undo.", "Cost.", "main",
                );
                put(&mut out, lines::DECISION_ADDED, added);
            }
            Ev::PolicyEdited { id } => {
                put(&mut out, lines::POLICY_NOTICED, json!({"id": id}));
            }
            Ev::CleanupAdded { key } => {
                put(&mut out, lines::CLEANUP_ADDED, json!({"key": key}));
            }
            Ev::CleanupRemoved { key } => {
                put(&mut out, lines::CLEANUP_REMOVED, json!({"key": key}));
            }
            Ev::CleanupStays { key } => {
                put(&mut out, lines::CLEANUP_STAYS, json!({"key": key}));
            }
            Ev::VerifyStarted {
                n,
                asker,
                content,
                set_hash,
            } => {
                put(
                    &mut out,
                    lines::VERIFY_STARTED,
                    lines::verify_started(*n, asker, content, set_hash),
                );
            }
            Ev::VerifyRecorded {
                n,
                holder,
                holds_token,
                content,
                set_hash,
                items,
            } => {
                let v = lines::verify_recorded(*n, holder, *holds_token, content, set_hash, items);
                put(&mut out, lines::VERIFY_RECORDED, v);
            }
            Ev::VerifyAbandoned { n, why } => {
                put(
                    &mut out,
                    lines::VERIFY_ABANDONED,
                    json!({"n": n, "why": why}),
                );
            }
            // The hook moves the flag on the words of the message itself.
            Ev::Absent { on, .. } => {
                let text = if *on { "/bf-absent" } else { "I am back." };
                put(
                    &mut out,
                    "human.turn",
                    json!({"text": text, "session": "main-session"}),
                );
            }
            // What was read again stands inside the word, and parts come from a sync, which has its own comparison.
            Ev::Reread { .. } | Ev::Part { .. } => {}
        }
    }
    out
}

/// Keeps the import that the generator needs used here as well.
#[allow(dead_code)]
type Repo = RepoContent;
