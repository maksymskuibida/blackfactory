//! Hotfixes after the K-13 review: the usage text names every command, `bf roles show` needs no
//! intent, `bf intent list --all-spaces` heads each space, and the refusal of a bare `bf intent`
//! names `--quote`.

mod common;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;

/// The words the arms of the command match name, read from the dispatch of the command line.
fn dispatched_commands() -> Vec<String> {
    let src = include_str!("../src/cli.rs");
    let start = src.find("fn dispatch(").expect("dispatch");
    let body = &src[start..];
    let from = body.find("match cmd {").expect("match cmd");
    let body = &body[from..];
    let to = body.find("other =>").expect("other arm");
    let mut found = Vec::new();
    for line in body[..to].lines() {
        let t = line.trim();
        let Some((pat, _)) = t.split_once("=>") else {
            continue;
        };
        // Only the arms of the command match: a pattern of quoted words joined by `|`.
        if !pat.trim().starts_with('"') {
            continue;
        }
        for alt in pat.split('|') {
            let w = alt.trim().trim_matches('"').to_string();
            if !w.is_empty() && !w.starts_with('-') {
                found.push(w);
            }
        }
    }
    found
}

#[test]
fn help_names_every_command_the_engine_accepts() {
    let fx = Fx::new();
    let o = fx.must(&["help"]);
    let words: Vec<String> = o
        .stdout
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(str::to_string)
        .collect();
    let cmds = dispatched_commands();
    assert!(cmds.len() > 40, "{cmds:?}");
    for c in ["intent", "space", "rules", "waiting", "audit", "policy"] {
        assert!(cmds.iter().any(|x| x == c), "dispatch lost {c}");
    }
    let missing: Vec<&String> = cmds.iter().filter(|c| !words.contains(c)).collect();
    assert!(missing.is_empty(), "bf help does not name: {missing:?}");
}

#[test]
fn the_guard_knows_every_command_the_engine_accepts() {
    // A command the guard does not list is refused for every agent, so the list follows the dispatch.
    let src = include_str!("../src/guard.rs");
    let start = src.find("const BF_KNOWN").expect("BF_KNOWN");
    let list = &src[start..start + src[start..].find("];").expect("end of BF_KNOWN")];
    let missing: Vec<String> = dispatched_commands()
        .into_iter()
        .filter(|c| !list.contains(&format!("\"{c}\"")))
        .collect();
    assert!(missing.is_empty(), "the guard does not list: {missing:?}");
}

fn no_intent_session(fx: &Fx, session: &str) {
    files::write(
        &fx.project(),
        session,
        &SessionFile {
            space: Some("default".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
}

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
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
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    std::io::Write::write_all(&mut f, line.as_bytes()).unwrap();
}

const SESSION: &str = "sess-reg";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

#[test]
fn roles_show_works_with_no_intent_chosen() {
    let fx = Fx::new();
    no_intent_session(&fx, "sess-none");
    let env = [("BF_SESSION", "sess-none")];
    let o = fx.bf_env(&fx.root, &["roles", "show", "lawyer", "--json"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["name"], "lawyer");
    let o = fx.bf_env(&fx.root, &["roles", "list", "--json"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    // A command of the group that needs an intent is still refused, and the steps name the command.
    let o = fx.bf_env(&fx.root, &["roles", "token", "U-1", "lawyer"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf intent use"), "{}", o.all());
}

#[test]
fn the_list_of_all_spaces_gives_each_space_its_own_heading() {
    let fx = Fx::new();
    let words = "create the space docs";
    say(&fx, words);
    let o = bfs(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the manual in space docs.";
    say(&fx, words);
    let o = bfs(
        &fx,
        &["--space", "docs", "intent", "new", "manual", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, &["intent", "list", "--all-spaces"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("Intents of the space docs"),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains("Intents of the space default"),
        "{}",
        o.stdout
    );
}

#[test]
fn a_bare_intent_is_refused_with_steps_that_name_quote() {
    let fx = Fx::new();
    let o = fx.bf(&["intent"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let steps = o.all();
    assert!(steps.contains("--quote <words>"), "{steps}");
    assert!(steps.contains("`use <name> --quote <words>`"), "{steps}");
}
