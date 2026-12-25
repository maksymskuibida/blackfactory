//! An archived space and an archived intent: what goes, what comes back, and what does not.

use crate::common;
use common::*;
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-reg";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

/// The human's message, recorded by the hook for the session of these tests.
fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = serde_json::json!({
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
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn new_intent(fx: &Fx, name: &str, words: &str) -> Out {
    say(fx, words);
    bfs(fx, &["intent", "new", name, "--quote", words])
}

fn names(o: &Out) -> Vec<String> {
    o.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_token_of_an_archived_intent_is_gone_after_it_is_unarchived() {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    let tokens = fx.state_dir().join("intents/default/alpha/tokens.json");
    fs::write(&tokens, r#"{"U-1:builder":"abc"}"#).unwrap();
    say(&fx, "Archive alpha for now.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "alpha",
            "--quote",
            "Archive alpha for now.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(&tokens).unwrap().trim(), "{}");
    say(&fx, "Bring back alpha.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "unarchive",
            "alpha",
            "--quote",
            "Bring back alpha.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(&tokens).unwrap().trim(), "{}");
}

#[test]
fn an_archived_space_leaves_the_list_takes_no_intent_and_comes_back_with_its_intents_archived() {
    let fx = Fx::new();
    say(&fx, "Make a new space called docs.");
    assert_eq!(
        bfs(
            &fx,
            &[
                "space",
                "new",
                "docs",
                "--quote",
                "Make a new space called docs."
            ]
        )
        .code,
        0
    );
    say(&fx, "Start the manual in space docs.");
    let o = bfs(
        &fx,
        &[
            "--space",
            "docs",
            "intent",
            "new",
            "manual",
            "--quote",
            "Start the manual in space docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // All spaces: a column with the space and one group each.
    let all = bfs(&fx, &["intent", "list", "--all-spaces"]);
    assert!(
        all.stdout.contains("docs") && all.stdout.contains("manual"),
        "{}",
        all.stdout
    );
    assert!(all.stdout.contains("first"), "{}", all.stdout);
    let j = bfs(&fx, &["intent", "list", "--all-spaces", "--json"]);
    assert_eq!(names(&j), vec!["first", "manual"]);
    // The session works on manual; archive it, then the space, from a session tied to default.
    say(&fx, "Archive manual please.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "manual",
            "--quote",
            "Archive manual please.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Archive the space docs.");
    let o = bfs(
        &fx,
        &[
            "space",
            "archive",
            "docs",
            "--quote",
            "Archive the space docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let l = bfs(&fx, &["space", "list", "--json"]);
    assert!(l.json()["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["name"] != "docs"));
    let l = bfs(&fx, &["space", "list", "--all"]);
    assert!(
        l.stdout.contains("docs") && l.stdout.contains("archived"),
        "{}",
        l.stdout
    );
    // No intent is created in it; the refusal names the way back.
    say(&fx, "Start the guide in space docs.");
    let o = bfs(
        &fx,
        &[
            "--space",
            "docs",
            "intent",
            "new",
            "guide",
            "--quote",
            "Start the guide in space docs.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("unarchive"), "{}", o.stderr);
    say(&fx, "Bring back the space docs.");
    let o = bfs(
        &fx,
        &[
            "space",
            "unarchive",
            "docs",
            "--quote",
            "Bring back the space docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("still archived"), "{}", o.stdout);
    let all = bfs(&fx, &["intent", "list", "--all-spaces", "--all", "--json"]);
    let m = all.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "manual")
        .unwrap()
        .clone();
    assert_eq!(m["archived"], true);
    say(&fx, "Bring back manual.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "unarchive",
            "manual",
            "--quote",
            "Bring back manual.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}


/// The same with the acts and the commands themselves: the tokens of a verification and of an ask that were open when
/// the intent was archived count no more, also after it is brought back.
#[test]
fn the_open_acts_of_an_archived_intent_are_over_after_it_is_unarchived() {
    use bf::flowcmd::verdict;
    use bf::context::caller::Caller;
    use bf::statecache::Cx;
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    let p = fx.project().with_intent("default", "alpha").unwrap();
    let design = "# D\n\n- N-1 | promise | It works in a second.\n";
    let file = p.records_dir().join("design.md");
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(&file, design).unwrap();
    for args in [
        &["gate", "open", "plan", "--kind", "design"][..],
        &["page", "set", "gate-plan", "https://example.com/x"],
    ] {
        let o = bfs(&fx, args);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    say(&fx, "Yes, I approve the plan.");
    let o = bfs(&fx, &["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let asker = Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let started = bf::verify::start::start(&mut Cx::new(&p), &asker, &[]).unwrap().token;
    fs::write(&file, design.replace("a second", "one second")).unwrap();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    let judge = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::copy(judge.join("../../harness/claude/agents/judge.md"), agents.join("judge.md")).unwrap();
    let asked = verdict::ask(&mut Cx::new(&p), &Ok(bf::context::caller::Caller { session: "main".into(), agent: "".into(), agent_type: "".into() })).unwrap().token;
    assert_eq!(bf::verify::tokens::n_of(&p, &started), Some(1));

    say(&fx, "Archive alpha for now.");
    let o = bfs(&fx, &["intent", "archive", "alpha", "--quote", "Archive alpha for now."]);
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Bring back alpha.");
    let o = bfs(&fx, &["intent", "unarchive", "alpha", "--quote", "Bring back alpha."]);
    assert_eq!(o.code, 0, "{}", o.all());

    assert_eq!(bf::verify::tokens::n_of(&p, &started), None);
    let run = ["--intent", "alpha", "verify", "run", "--token", &started, "x", "--", "true"];
    let o = bfs(&fx, &run);
    assert_eq!(o.code, 2, "{}", o.all());
    let given = verdict::give(&mut Cx::new(&p), &Ok(bf::context::caller::Caller { session: "main".into(), agent: "judge-1".into(), agent_type: "judge".into() }), &asked, "- N-1 | fix | Wording.");
    assert!(given.is_err(), "{given:?}");
    let lines = bf::events::load_log(&p).unwrap().events;
    assert!(lines.iter().all(|e| e["kind"] != "verdict.given"));
}
