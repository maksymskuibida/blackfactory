//! K-11, the checkpoint review's later findings, against the design of D-51: the commands a session with
//! no intent may run, the steps of the refusals of a switch with no session id, and the context that
//! the refusals raised while the context resolves still name; the flags of the command groups; the
//! branch mark of a checkpoint.

mod common;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn payload(root: &Path, session: Option<&str>, text: &str) -> String {
    let mut v = json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    if let Some(s) = session {
        v["session_id"] = json!(s);
    }
    v.to_string()
}

fn make(w: &TwoIntents, name: &str) {
    let words = format!("create the intent {name}");
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, &words));
    let o = w.bf_env(&["intent", "new", name, "--quote", &words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
}

// ---- a session in a space with no intent -----------------------------------------------------------

/// The reads a session with no intent is answered, each with exit 0, in its own space and with no intent.
const READS: [&[&str]; 7] = [
    &["status", "--json"],
    &["progress", "--json"],
    &["doctor", "--json"],
    &["log", "--json"],
    &["policy", "diff", "--json"],
    &["policy", "--json"],
    &["next", "--json"],
];

fn in_space_with_no_intent(fx: &Fx, session: &str, space: &str) {
    files::write(
        &fx.project(),
        session,
        &SessionFile {
            space: Some(space.into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn a_command_spared_from_the_no_intent_refusal_never_opens_the_flat_first_intent() {
    let fx = Fx::new();
    // The space docs exists, made on the words of a message that carries no session id.
    let words = "create the space docs";
    fx.bf_stdin(&fx.root, &["human-turn"], &payload(&fx.root, None, words));
    let o = fx.bf(&["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    in_space_with_no_intent(&fx, "sess-docs", "docs");
    in_space_with_no_intent(&fx, "sess-def", "default");
    let first_log = fx.root.join("factory/log/events.jsonl");
    let before = fs::read_to_string(&first_log).unwrap();
    for (session, space) in [("sess-docs", "docs"), ("sess-def", "default")] {
        let env = [("BF_SESSION", session)];
        // Every read answers, for the session's own space and for no intent, never as default/first.
        for args in READS {
            let o = fx.bf_env(&fx.root, args, "", &env);
            assert_eq!(o.code, 0, "{session} {args:?}: {}", o.all());
            let j = o.json();
            assert_eq!(j["space"], space, "{session} {args:?}: {}", o.all());
            assert!(j["intent"].is_null(), "{session} {args:?}: {}", o.all());
        }
        // The log of an intent is none to give: the command is refused with the steps for a session with
        // no intent, and writes nothing.
        let o = fx.bf_env(&fx.root, &["head", "accept", "--quote", "accept the log"], "", &env);
        assert_eq!(o.code, 2, "{session}: {}", o.all());
        assert!(o.all().contains("this session works on no intent"), "{session}: {}", o.all());
        // A policy is accepted for the space of the session. The default space's policy lies in an
        // intent's log, so there the session is told it needs an intent; in another space the command
        // goes on to judge the words, which are not the human's here.
        let o = fx.bf_env(&fx.root, &["policy", "accept", "--quote", "accept the policy"], "", &env);
        assert_eq!(o.code, 2, "{session}: {}", o.all());
        let all = o.all();
        assert!(!all.contains("tied to no space"), "{session}: {all}");
        assert!(!all.contains("this session works on no intent"), "{session}: {all}");
        if space == "default" {
            assert!(all.contains("in the space `default` and in no intent"), "{all}");
        } else {
            assert!(!all.contains("in no intent"), "{all}");
            // The judge's own refusal: no message of the human is recorded that can decide it.
            assert!(
                all.contains("refused: record a decision (space: docs)")
                    && all.contains("no message of the human is recorded that can decide it"),
                "{all}"
            );
        }
    }
    // A command that needs an intent is refused and names the space the session is in.
    let o = fx.bf_env(&fx.root, &["gate", "open", "idea", "--json"], "", &[("BF_SESSION", "sess-docs")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(o.json()["space"], "docs", "{}", o.all());
    assert!(o.json()["intent"].is_null(), "{}", o.all());
    // A session tied to nothing is refused a policy and told so.
    let o = fx.bf_env(
        &fx.root,
        &["policy", "accept", "--quote", "accept the policy"],
        "",
        &[("BF_SESSION", "sess-none")],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("tied to no space"), "{}", o.all());
    assert_eq!(fs::read_to_string(&first_log).unwrap(), before, "the first intent's log changed");
}

// ---- the refusals of a switch with no session id ---------------------------------------------------

#[test]
fn each_refusal_of_a_switch_with_no_id_names_a_step_that_works() {
    let w = TwoIntents::new();
    make(&w, "gamma");
    // `bf space use` takes the human's words of a session; with no session id --quote is no step for it.
    for args in [
        &["space", "use", "default"][..],
        &["space", "use", "default", "--quote", "go to space default"][..],
    ] {
        let o = w.bf_env(args, &[]);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(!o.all().contains("--quote"), "{args:?}: {}", o.all());
    }
    // The intent switch with no words may be sent again with them.
    let o = w.bf_env(&["intent", "use", "gamma"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("--quote"), "{}", o.all());
}

// ---- the context of a refusal raised while the context resolves -------------------------------------

#[test]
fn an_error_that_is_not_a_refusal_names_the_space_and_the_intent_in_json() {
    let fx = Fx::new();
    let o = fx.bf_env(&fx.root, &["-C", "/definitely/not/a/folder/of/bf", "next", "--json"], "", &[]);
    assert_ne!(o.code, 0, "{}", o.all());
    let j = o.json();
    assert!(j.get("space").is_some() && j.get("intent").is_some(), "{}", o.all());
}

fn copy_of_alpha(w: &TwoIntents) -> PathBuf {
    let copy = w.root.join(".bf/work/default/alpha/U-1");
    fs::create_dir_all(&copy).unwrap();
    copy
}

#[test]
fn a_refusal_raised_while_the_context_resolves_names_the_space_and_the_intent() {
    let w = TwoIntents::new();
    let copy = copy_of_alpha(&w);
    let o = w.bf_in(&copy, &["--intent", "beta", "status", "--json"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    assert_eq!(j["space"], "default", "{}", o.all());
    assert_eq!(j["intent"], "alpha", "{}", o.all());
}

#[test]
fn a_refusal_of_the_session_id_names_the_context_it_knows() {
    let w = TwoIntents::new();
    let o = w.bf_env(
        &["--intent", "alpha", "next", "--json"],
        &[("BF_SESSION", "bad id with spaces")],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    assert_eq!(j["intent"], "alpha", "{}", o.all());
    assert_eq!(j["space"], "default", "{}", o.all());
}

// ---- the flags of the command groups ---------------------------------------------------------------

#[test]
fn the_flags_reach_scan_legal_preset_and_uiux() {
    let w = TwoIntents::new();
    // No flat intent lies in this workspace, so a command that opened the project again from the folder
    // would be refused as having no intent chosen. With the flags it acts on alpha.
    for args in [
        &["--space", "default", "--intent", "alpha", "legal", "list", "--json"][..],
        &["--space", "default", "--intent", "alpha", "preset", "list", "--json"],
    ] {
        let o = w.bf_env(args, &[]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        assert_eq!(o.json()["intent"], "alpha", "{args:?}: {}", o.all());
    }
    // The scan itself runs on alpha: this fixture has no gitleaks, so it answers with the scan's own
    // refusal to run the tool, which names alpha; a call that opened the project again from the folder
    // is refused earlier, for no intent.
    let o = w.bf_env(
        &["--space", "default", "--intent", "alpha", "scan", "secrets", "--json"],
        &[],
    );
    let j = o.json();
    assert_eq!(j["intent"], "alpha", "{}", o.all());
    if o.code == 0 {
        assert_eq!(j["ok"], true, "{}", o.all());
    } else {
        assert_eq!(j["refused"], "run the secret scan", "{}", o.all());
    }
    let o = w.bf_env(
        &["--space", "default", "--intent", "alpha", "uiux", "coverage", "X-NOPE", "--json"],
        &[],
    );
    assert!(!o.all().contains("no intent"), "{}", o.all());
    assert_eq!(o.json()["intent"], "alpha", "{}", o.all());
}

#[test]
fn a_draft_of_preset_fill_lands_in_the_drafts_folder_of_the_intent_named() {
    let w = TwoIntents::new();
    let flags = ["--space", "default", "--intent", "alpha"];
    let run = |rest: &[&str]| {
        let mut args = flags.to_vec();
        args.extend_from_slice(rest);
        w.bf_env(&args, &[])
    };
    let l = run(&["preset", "list", "--json"]);
    assert_eq!(l.code, 0, "{}", l.all());
    let preset = l.json()["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "impressum" && p["language"] == "en")
        .expect("the impressum preset")
        .clone();
    let mut vals = serde_json::Map::new();
    for b in preset["blanks"].as_array().unwrap() {
        vals.insert(b["name"].as_str().unwrap().into(), json!("Filled-Value"));
    }
    let vf = w.root.join("values.json");
    fs::write(&vf, serde_json::Value::Object(vals).to_string()).unwrap();
    let o = run(&["preset", "fill", "impressum", "en", vf.to_str().unwrap(), "out.md", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let alpha = w.project("default", "alpha").drafts_dir().join("out.md");
    let beta = w.project("default", "beta").drafts_dir().join("out.md");
    assert!(alpha.is_file(), "the draft is not in alpha's drafts folder: {}", o.all());
    assert!(!beta.exists());
}

// ---- the branch mark of a checkpoint ---------------------------------------------------------------

#[test]
fn the_branch_mark_is_written_for_no_flat_intent_and_is_gone_once_the_working_copy_exists() {
    // The flat first intent never reads the mark, so none is written.
    let fx = Fx::tiny_run();
    let p = fx.project();
    bf::run::unit_start(&p, "U-1").unwrap();
    assert!(p.work_dir().join("K-1").join(".git").exists());
    assert!(!bf::lock::branch_is_made(&p, &p.checkpoint_branch("K-1")));
    // Another intent's mark did its work when the working copy was made, and is removed then.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    bf::run::unit_start(&a, "U-1").unwrap();
    assert!(a.work_dir().join("K-1").join(".git").exists());
    assert!(!bf::lock::branch_is_made(&a, &a.checkpoint_branch("K-1")));
}

// ---- one rule for the path of a working copy -------------------------------------------------------

#[test]
fn the_path_of_a_working_copy_is_split_by_one_function_for_the_opening_and_the_fence() {
    use bf::store::layout::{copy_of, split_work_path, work_root};
    let root = Path::new("/ws");
    let work = work_root(root);
    // The flat first intent's copy, and a path inside it.
    let s = split_work_path(root, &work.join("U-1/src")).unwrap();
    assert_eq!((s.folder, s.owner, s.id), (work.join("U-1"), None, Some("U-1".into())));
    assert_eq!(copy_of(root, &work.join("U-1/src")), Some((None, "U-1".into())));
    // Another intent's copy.
    let s = split_work_path(root, &work.join("docs/manual/K-2/x")).unwrap();
    assert_eq!(s.folder, work.join("docs/manual/K-2"));
    assert_eq!(s.owner, Some(("docs".into(), "manual".into())));
    assert_eq!(
        copy_of(root, &work.join("docs/manual/K-2")),
        Some((Some(("docs".into(), "manual".into())), "K-2".into()))
    );
    // A space's or an intent's own folder holds no copy: the opening takes the first part, the fence none.
    for dir in ["docs", "docs/manual"] {
        let s = split_work_path(root, &work.join(dir)).unwrap();
        assert_eq!(s.folder, work.join("docs"), "{dir}");
        assert!(s.id.is_none(), "{dir}");
        assert_eq!(copy_of(root, &work.join(dir)), None, "{dir}");
    }
    // Outside the work folder, and the work folder itself.
    assert!(split_work_path(root, Path::new("/ws/src")).is_none());
    assert!(split_work_path(root, &work).is_none());
}
