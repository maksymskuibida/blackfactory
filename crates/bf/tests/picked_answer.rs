//! What the human picks in a question box is the human's word: it is recorded like a typed message, a command
//! may quote it, and it is not asked for twice. The question is Claude's text and never becomes a word of the
//! human.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;

const DESIGN: &str =
    "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | The footer is small.\n";
const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

fn fixture() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&[
        "page",
        "set",
        "gate-plan",
        "https://example.com/pages/plan",
    ]);
    fx
}

/// The payload the harness hands to the hook when a question box was answered.
fn payload(fx: &Fx, answers: &[(&str, Value)]) -> Value {
    let questions: Vec<Value> = answers
        .iter()
        .map(|(q, _)| {
            json!({"question": q, "header": "Plan", "multiSelect": false, "options": [
                {"label": "Yes, build it", "description": "Go on."},
                {"label": "Not yet", "description": "Change it first."}]})
        })
        .collect();
    let given: serde_json::Map<String, Value> = answers
        .iter()
        .map(|(q, a)| (q.to_string(), a.clone()))
        .collect();
    json!({
        "session_id": SESSION,
        "transcript_path": fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "PostToolUse",
        "tool_name": "AskUserQuestion",
        "tool_input": {"questions": questions.clone()},
        "tool_response": {"questions": questions, "answers": given},
        "tool_use_id": "toolu_1",
    })
}

fn hook(fx: &Fx, payload: &Value) {
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
}

fn turns(fx: &Fx) -> Vec<Value> {
    fx.intent_log_lines()
        .into_iter()
        .filter(|e| e["kind"] == "human.turn")
        .collect()
}

#[test]
fn a_picked_answer_is_recorded_and_approves_a_gate() {
    let fx = fixture();
    let before = turns(&fx).len();
    hook(
        &fx,
        &payload(
            &fx,
            &[("Shall I build the plan?", json!("Yes, build it"))],
        ),
    );
    let all = turns(&fx);
    assert_eq!(all.len(), before + 1);
    let last = all.last().unwrap();
    assert_eq!(last["text"], "Yes, build it");
    assert_eq!(last["session"], SESSION);
    assert_eq!(last["picked"][0]["question"], "Shall I build the plan?");
    fx.must(&["word", "--quote", "Yes, build it", "--gate", "plan"]);
    // One message decides once: the same pick is not a second word.
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    fx.refused(&["word", "--quote", "Yes, build it", "--gate", "plan"]);
}

#[test]
fn the_question_itself_is_never_the_humans_word() {
    let fx = fixture();
    hook(
        &fx,
        &payload(
            &fx,
            &[("Yes, approve the plan. Which colour?", json!("Blue"))],
        ),
    );
    fx.refused(&["word", "--quote", "Yes, approve the plan", "--gate", "plan"]);
}

/// Each answer speaks of its own question, so each is a message of its own.
#[test]
fn each_answer_of_a_box_is_a_message_with_its_question_and_its_note() {
    let fx = fixture();
    let before = turns(&fx).len();
    let mut p = payload(
        &fx,
        &[
            ("Build it?", json!("Yes, but leave the footer out")),
            ("Which parts?", json!(["Header", "Body"])),
        ],
    );
    p["tool_response"]["annotations"] = json!({"Build it?": {"notes": "And be quick."}});
    hook(&fx, &p);
    hook(&fx, &p);
    let all = turns(&fx);
    let new: Vec<(&str, &str)> = all[before..]
        .iter()
        .map(|t| {
            let asked = t["picked"][0]["question"].as_str().unwrap();
            (asked, t["text"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        new,
        [
            ("Build it?", "Yes, but leave the footer out\nAnd be quick."),
            ("Which parts?", "Header, Body")
        ]
    );
}

/// A "Yes" approves what its own question named and nothing else.
#[test]
fn an_answer_to_another_question_approves_nothing() {
    let fx = fixture();
    let approve = ["word", "--quote", "Yes", "--gate", "plan"];
    let why = |question: &str, id: &str| {
        let mut p = payload(&fx, &[(question, json!("Yes"))]);
        p["tool_use_id"] = json!(id);
        hook(&fx, &p);
        fx.refused(&approve).all()
    };
    let said = why("Shall I also tidy the README?", "toolu_1");
    assert!(said.contains("tidy the README"), "{said}");
    // A question on one promise is not about the whole gate, also when it names the gate.
    why("Is N-2 of the plan fine?", "toolu_2");
    fx.refused(&["word", "--quote", "Yes", "--seen"]);
    fx.refused(&["word", "--quote", "Yes", "--absent"]);
    // The question that names the gate counts, and the words show with it wherever the approval shows.
    let mut p = payload(&fx, &[("Shall I build the plan as it is?", json!("Yes"))]);
    p["tool_use_id"] = json!("toolu_3");
    hook(&fx, &p);
    let done = fx.must(&approve).stdout;
    assert!(done.contains("Shall I build the plan as it is?"), "{done}");
    for args in [&["gate", "show", "plan"][..], &["audit"]] {
        let o = fx.must(args).stdout;
        assert!(o.contains("Shall I build the plan as it is?"), "{args:?}: {o}");
    }
}

/// What the human said is judged by itself first: an id that Claude wrote into the question is none the human named,
/// and a clause of the question is no yes.
#[test]
fn the_question_adds_no_name_and_no_yes_to_the_answer() {
    let pick = |question: &str, answer: &str, args: &[&str]| {
        let fx = fixture();
        hook(&fx, &payload(&fx, &[(question, json!(answer))]));
        let mut all = vec!["word", "--quote", answer];
        all.extend_from_slice(args);
        (fx.bf(&all), fx)
    };
    let no = |question: &str, answer: &str, args: &[&str], why: &str| {
        let (o, _) = pick(question, answer, args);
        assert_eq!(o.code, 2, "{question} {answer}: {}", o.all());
        assert!(o.all().contains(why), "{question} {answer}: {}", o.all());
    };
    let gate = ["--gate", "plan"];
    no("Do you approve the plan with N-1 and N-2?", "Only N-1", &gate, "names N-1");
    no("Do you approve the plan?", "No", &gate, "refusal");
    no("Do you approve the plan?", "Not yet, change the footer", &gate, "");
    no("Do you approve the plan?", "No, make it shorter", &gate, "");
    no("Do you approve the plan?", "Yes, but change it", &gate, "");
    assert_eq!(pick("Do you approve the plan?", "Yes, no changes", &gate).0.code, 0);
    no("Shall I approve the plan now or later?", "Later", &gate, "");
    no("   ", "Yes", &gate, "names `plan`");
    no("Shall I put D-4 on the list too?", "Yes", &["--seen"], "seen the list");
    no("Shall I tell the judge?", "Yes", &["--loosen-judge"], "less strict");
    // Honest answers count, and a word in the question that points the other way is shown as a caution.
    let (o, _) = pick("Is the plan with N-1/N-2 fine?", "Yes", &gate);
    assert_eq!(o.code, 0, "{}", o.all());
    let (o, _) = pick("Do you approve the plan with the changes to N-1 and N-2?", "Yes", &gate);
    assert_eq!(o.code, 0, "{}", o.all());
    let leaves_out = ["--gate", "plan", "--except", "N-1"];
    for args in [&leaves_out[..], &gate] {
        no("Do you approve the plan?", "Yes, but not N-1", args, "recorded as a no");
    }
    let (o, _) = pick("Is the plan not ready yet?", "Yes", &gate);
    assert!(o.all().contains("Caution"), "{}", o.all());
}

/// A "no" is never a yes, also for the acts that approve nothing.
#[test]
fn a_no_to_are_you_back_leaves_the_flag_on() {
    let fx = fixture();
    let on = |fx: &Fx| fx.must(&["absent", "status", "--json"]).json()["on"] == true;
    let mut p = payload(&fx, &[("Are you away now?", json!("Yes"))]);
    hook(&fx, &p);
    fx.must(&["word", "--quote", "Yes", "--absent"]);
    assert!(on(&fx));
    for (id, answer, ends) in [("toolu_2", "No", false), ("toolu_3", "Yes", true)] {
        p = payload(&fx, &[("Are you back?", json!(answer))]);
        p["tool_use_id"] = json!(id);
        fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &p.to_string());
        let o = fx.bf(&["word", "--quote", answer, "--back"]);
        assert_eq!(o.code, if ends { 0 } else { 2 }, "{answer}: {}", o.all());
        assert_eq!(on(&fx), !ends, "{answer}");
    }
}

/// A no that the policy's words of refusal do not hold is a no to a gate all the same.
#[test]
fn a_picked_no_in_another_language_approves_no_gate() {
    let fx = fixture();
    for (id, answer, code) in [("a", "\u{41d}\u{456}.", 2), ("b", "Nay", 2), ("c", "\u{1f44e}", 2), ("d", "Yes", 0)] {
        let mut p = payload(&fx, &[("Approve the plan?", json!(answer))]);
        p["tool_use_id"] = json!(id);
        hook(&fx, &p);
        let o = fx.bf(&["word", "--quote", answer, "--gate", "plan"]);
        assert_eq!(o.code, code, "{answer}: {}", o.all());
    }
}

/// "Redo it" is the yes to a redo, though the word refuses an approval.
#[test]
fn a_picked_redo_is_taken_and_a_no_is_not() {
    let fx = fixture();
    fx.must(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo", "Split it.",
        "--redo-cost", "An hour.",
    ]);
    fx.must(&["next"]);
    let answers = [("a", "No", 2), ("b", "Don't redo it", 2), ("c", "Keep it", 2), ("d", "Redo it instead", 0)];
    for (id, answer, code) in answers {
        let mut p = payload(&fx, &[("Shall I keep D-1 or redo it?", json!(answer))]);
        p["tool_use_id"] = json!(id);
        hook(&fx, &p);
        let o = fx.bf(&["word", "--quote", answer, "--redo", "D-1"]);
        assert_eq!(o.code, code, "{answer}: {}", o.all());
    }
}

/// The other commands that take the human's words ask the same of an answer in a question box.
#[test]
fn an_answer_makes_and_ties_only_the_intent_its_question_names() {
    let fx = fixture();
    let env = [("BF_SESSION", SESSION)];
    let ask = |question: &str, answer: &str, id: &str| {
        let mut p = payload(&fx, &[(question, json!(answer))]);
        p["tool_use_id"] = json!(id);
        hook(&fx, &p);
    };
    let new = ["intent", "new", "shop", "--quote", "Yes"];
    ask("Shall I also tidy the README?", "Yes", "toolu_1");
    let o = fx.bf_env(&fx.root, &new, "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    ask("Shall I make an intent named shop?", "Yes", "toolu_2");
    let o = fx.bf_env(&fx.root, &new, "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    // An answer that names another intent is no yes to this one.
    ask("Shall I work on first, or on shop?", "On shop", "toolu_3");
    let o = fx.bf_env(&fx.root, &["intent", "use", "first", "--quote", "On shop"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    // A name that only the answer holds may be an ordinary word.
    ask("Shall I go on with shop?", "Yes, but first run the tests", "toolu_4");
    let words = "Yes, but first run the tests";
    let o = fx.bf_env(&fx.root, &["intent", "use", "shop", "--quote", words], "", &env);
    assert!(!o.all().contains("the message holds first"), "{}", o.all());
    // A tie, an archiving and the way back: a question that only mentions the name asks for none of them.
    let steps: [(&str, &str, &[&str]); 4] = [
        ("Shall I show the status of first?", "Shall I switch to first?", &["intent", "use", "first"]),
        ("Is the README right?", "Shall I archive shop?", &["intent", "archive", "shop"]),
        ("Is shop done?", "Shall I bring back the intent shop?", &["intent", "unarchive", "shop"]),
        ("Is the README right?", "Shall I make a space named lab?", &["space", "new", "lab"]),
    ];
    for (n, (other, right, command)) in steps.iter().enumerate() {
        let mut call = command.to_vec();
        call.extend(["--quote", "Yes"]);
        ask(other, "Yes", &format!("toolu_a{n}"));
        let o = fx.bf_env(&fx.root, &call, "", &env);
        assert_eq!(o.code, 2, "{other}: {}", o.all());
        ask(right, "Yes", &format!("toolu_b{n}"));
        let o = fx.bf_env(&fx.root, &call, "", &env);
        assert_eq!(o.code, 0, "{right}: {}", o.all());
    }
}

/// One box with a no and a yes: the yes is the answer to its own question, in whichever order they stand.
#[test]
fn a_no_and_a_yes_of_one_box_are_never_mixed() {
    for turned in [false, true] {
        let fx = fixture();
        let mut box_ = vec![
            ("Do you approve the plan?", json!("No")),
            ("Shall I also tidy the README?", json!("Yes")),
        ];
        if turned {
            box_.reverse();
        }
        hook(&fx, &payload(&fx, &box_));
        fx.refused(&["word", "--quote", "Yes", "--gate", "plan"]);
    }
    // Two yeses: each is taken for the act its question names, whichever came last.
    for turned in [false, true] {
        let fx = fixture();
        let mut box_ = vec![
            ("Do you approve the plan?", json!("Yes")),
            ("Have you seen the list?", json!("Yes")),
        ];
        if turned {
            box_.reverse();
        }
        hook(&fx, &payload(&fx, &box_));
        fx.must(&["word", "--quote", "Yes", "--gate", "plan"]);
        fx.refused(&["word", "--quote", "Yes", "--absent"]);
    }
}

#[test]
fn what_is_not_a_pick_of_the_main_session_records_nothing() {
    let fx = fixture();
    let before = turns(&fx).len();
    let good = payload(&fx, &[("Build it?", json!("Yes, build it"))]);
    let with = |f: &dyn Fn(&mut Value)| {
        let mut p = good.clone();
        f(&mut p);
        p
    };
    for (why, p) in [
        ("an agent's box", with(&|p| p["agent_id"] = json!("a1"))),
        ("an agent's box by its type", with(&|p| p["agent_type"] = json!("builder"))),
        ("no session", with(&|p| p["session_id"] = json!(""))),
        ("another tool", with(&|p| p["tool_name"] = json!("Bash"))),
        ("a closed box", with(&|p| p["tool_response"]["answers"] = json!({}))),
        ("an empty answer", with(&|p| p["tool_response"]["answers"]["Build it?"] = json!("  "))),
        (
            "an answer to a question nobody asked",
            with(&|p| p["tool_response"]["answers"] = json!({"Other?": "Yes, build it"})),
        ),
        ("an answer only in the call", with(&|p| {
            p["tool_input"]["answers"] = json!({"Build it?": "Yes, build it"});
            p["tool_response"] = json!("");
        })),
        ("a folder outside the project", with(&|p| p["cwd"] = json!("/"))),
    ] {
        hook(&fx, &p);
        assert_eq!(turns(&fx).len(), before, "{why}");
    }
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], "not json");
    assert_eq!(o.code, 0);
    assert_eq!(turns(&fx).len(), before);
}

/// A project that takes typed messages only says so when the human picks an answer, instead of dropping it.
#[test]
fn a_pick_that_is_not_recorded_is_said_to_the_human() {
    let fx = fixture();
    let path = fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&path).unwrap();
    let mut policy: toml::Table = toml::from_str(&text).unwrap();
    policy["human"]
        .as_table_mut()
        .unwrap()
        .insert("transcript_match".into(), "strict".into());
    fs::write(&path, toml::to_string(&policy).unwrap()).unwrap();
    let before = turns(&fx).len();
    let p = payload(&fx, &[("Shall I build the plan?", json!("Yes"))]);
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &p.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let said = o.json()["systemMessage"].as_str().unwrap().to_string();
    assert!(said.contains("Type the answer"), "{said}");
    assert_eq!(turns(&fx).len(), before);
}

/// Two settings files can each hold the hook. One answer is one message, however often it is delivered.
#[test]
fn an_answer_delivered_twice_is_one_message() {
    let fx = fixture();
    let before = turns(&fx).len();
    let mut p = payload(&fx, &[("Build it?", json!("Yes, build it"))]);
    hook(&fx, &p);
    hook(&fx, &p);
    assert_eq!(turns(&fx).len(), before + 1);
    // The same answer in another box is another message.
    p["tool_use_id"] = json!("toolu_2");
    hook(&fx, &p);
    assert_eq!(turns(&fx).len(), before + 2);
}

/// A call that brings its own answer would put it into the human's mouth.
#[test]
fn a_question_box_that_answers_itself_is_refused() {
    let fx = fixture();
    let ask = |input: Value| {
        let payload = json!({"tool_name": "AskUserQuestion", "session_id": SESSION,
            "tool_input": input, "cwd": fx.root.to_string_lossy()});
        let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
        o.stdout.contains("\"deny\"")
    };
    let questions = json!([{"question": "Build it?", "header": "Plan", "options": []}]);
    assert!(!ask(json!({"questions": questions})));
    assert!(!ask(json!({"questions": questions, "answers": {}})));
    assert!(ask(json!({"questions": questions, "answers": {"Build it?": "Yes"}})));
    assert!(ask(json!({"questions": questions, "annotations": {"Build it?": {"notes": "Yes"}}})));
}

/// Claude writes the question, so a yes to it takes no log. The answer itself has to say it.
#[test]
fn a_picked_answer_takes_a_log_only_by_its_own_text() {
    let fx = fixture();
    let log = fx.project().log_path();
    let text = std::fs::read_to_string(&log).unwrap();
    let cut = text.trim_end().rfind('\n').unwrap() + 1;
    std::fs::write(&log, &text[..cut]).unwrap();
    assert_eq!(fx.bf(&["status"]).code, 2);
    let env = [("BF_SESSION", SESSION)];
    for (n, (answer, code)) in [("Yes", 2), ("Leave it (Recommended)", 2), ("Take the log (Recommended)", 0)].into_iter().enumerate() {
        let mut p = payload(&fx, &[("The log is short. Shall I take the log?", json!(answer))]);
        p["tool_use_id"] = json!(format!("toolu_{n}"));
        hook(&fx, &p);
        let o = fx.bf_env(&fx.root, &["head", "accept", "--quote", answer], "", &env);
        assert_eq!(o.code, code, "{answer}: {}", o.all());
    }
}

/// The way of `small-work.md` for a session that works on no intent. Its yes to a changed promise does not reach the
/// intent, so it is tied first, by a yes to a question that asks for that, and then the yes to the new text counts.
#[test]
fn a_session_on_no_intent_is_tied_before_the_yes_to_a_changed_promise() {
    const LOOSE: &str = "0b6f1c3e-aaaa-bbbb-cccc-000000000002";
    let fx = fixture();
    let approve = "Yes, build it.";
    fx.human(approve);
    fx.must(&["word", "--quote", approve, "--gate", "plan"]);
    let env = [("BF_TEST_UNTIED", "1"), ("CLAUDE_CODE_SESSION_ID", LOOSE)];
    let run = |args: &[&str], stdin: &str| fx.bf_env(&fx.root, args, stdin, &env);
    let says = |text: &str| {
        let tr = fx.transcript_root().join("transcript.jsonl");
        let payload = json!({"session_id": LOOSE, "transcript_path": tr.to_string_lossy(),
            "cwd": fx.root.to_string_lossy(), "hook_event_name": "UserPromptSubmit", "prompt": text});
        let o = run(&["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    };
    // A list counts as shown when the guard saw who printed it.
    let shows = |args: &[&str]| {
        let command = format!("bf {}", args.join(" "));
        let call = json!({"tool_name": "Bash", "tool_input": {"command": command},
            "session_id": LOOSE, "cwd": fx.root.to_string_lossy()});
        run(&["guard"], &call.to_string());
        let o = run(args, "");
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    says("Promise as well that it prints on one sheet.");
    let more = format!("{DESIGN}- N-3 | promise | It prints on one sheet.\n");
    fs::write(fx.project().records_dir().join("design.md"), more).unwrap();
    shows(&["next", "--intent", "first"]);
    says("Yes, merge it.");
    let word = ["word", "--quote", "Yes, merge it.", "--change", "N-3", "--intent", "first"];
    let o = run(&word, "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("bf intent use NAME"), "the refusal names the way out: {}", o.stderr);

    let mut box_ = payload(&fx, &[("Shall I work on first?", json!("Yes"))]);
    box_["session_id"] = json!(LOOSE);
    let o = run(&["hook", "ask-answer"], &box_.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let o = run(&["intent", "use", "first", "--quote", "Yes"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(shows(&["next"]).contains("N-3"));
    says("Yes, merge it now.");
    let o = run(&["word", "--quote", "Yes, merge it now.", "--change", "N-3"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!shows(&["next"]).contains("N-3 is a change"));
}

/// The three answers on a design, with and without the mark that a session writes behind the one it would pick.
#[test]
fn the_answer_that_lets_the_build_wait_counts_with_the_mark_of_the_pick() {
    let question = "Do you approve the design gate plan, and when is it built?";
    for (answer, approved, waits) in [
        ("Approve", true, false),
        ("Approve (Recommended)", true, false),
        ("Approve and build later", true, true),
        ("Approve and build later (Recommended)", true, true),
        ("Approve, build later (recommended)", true, true),
        ("Do not build yet, I want to read it (Recommended)", false, false),
    ] {
        let fx = fixture();
        hook(&fx, &payload(&fx, &[(question, json!(answer))]));
        let o = fx.bf(&["word", "--gate", "plan", "--quote", answer]);
        assert_eq!(o.code == 0, approved, "{answer}: {}", o.all());
        let v = fx.must(&["status", "--json"]).json();
        assert_eq!(v["design_approved"], approved, "{answer}");
        assert_eq!(!v["build_waits"].as_array().unwrap().is_empty(), waits, "{answer}");
    }
}

/// A picked yes does not do the opposite of what was asked, and the question that the refusal gives works.
#[test]
fn a_yes_to_the_opposite_question_does_nothing() {
    let fx = fixture();
    fx.must(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo", "Split it.",
        "--redo-cost", "An hour.",
    ]);
    fx.must(&["next"]);
    let mut ids = 0;
    let mut ask = |question: &str, cmd: &[&str]| {
        ids += 1;
        let mut p = payload(&fx, &[(question, json!("Yes"))]);
        p["tool_use_id"] = json!(format!("o{ids}"));
        hook(&fx, &p);
        fx.bf_env(&fx.root, &[cmd, &["--quote", "Yes"]].concat(), "", &[("BF_SESSION", SESSION)])
    };
    let hooks = ["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*"];
    let cases: [(&str, &str, &[&str]); 6] = [
        // First, because it reads the messages of every log, and two of one second have no order between logs.
        ("May we do without `git push*`?", "Set this rule: git push*?", &hooks),
        ("May D-1 stay?", "Redo D-1?", &["word", "--redo", "D-1"]),
        ("May the plan wait?", "Approve plan?", &["word", "--gate", "plan"]),
        ("Shall I do without an intent shop?", "Make shop?", &["intent", "new", "shop", "--do-not-make-current"]),
        ("Shall the intent shop stay open?", "Archive shop?", &["intent", "archive", "shop"]),
        ("May the intent shop stay archived?", "Shall I bring back shop?", &["intent", "unarchive", "shop"]),
    ];
    for (opposite, works, cmd) in cases {
        let o = ask(opposite, cmd);
        assert!(o.code == 2 && o.stderr.contains(works) && o.stderr.contains(opposite), "{opposite}: {}", o.all());
        assert_four_parts(&o.stderr);
        let o = ask(works, cmd);
        assert_eq!(o.code, 0, "{works}: {}", o.all());
    }
}

/// A no in any short form gives leave to nothing, and neither does one that keeps things as they are.
#[test]
fn a_short_no_makes_closes_redoes_and_sets_nothing() {
    let fx = fixture();
    fx.must(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo", "Split it.",
        "--redo-cost", "An hour.",
    ]);
    fx.must(&["next"]);
    let env = [("BF_SESSION", SESSION)];
    let says = |text: &str, cmd: &[&str]| {
        fx.human(text);
        fx.bf_env(&fx.root, &[cmd, &["--quote", text]].concat(), "", &env)
    };
    let hooks: &[&str] = &["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*"];
    let commands: [&[&str]; 4] = [
        &["word", "--redo", "D-1"],
        &["intent", "new", "shop", "--do-not-make-current"],
        hooks,
        &["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--check", "true", "--why", "It helps."],
    ];
    let noes = [
        "No, not that.", "n", "I disagree.", "Nej tak", "No, keep it.", "I refuse", "Rejected.", "ok, no",
        "Yes, but not now.", "не згоден", "стоп", "lieber nicht",
    ];
    for text in noes {
        for cmd in commands {
            let o = says(text, cmd);
            assert!(o.code == 2 && o.stderr.contains("only a no"), "{text} {cmd:?}: {}", o.all());
        }
    }
    let o = says("Make an intent named shop.", commands[1]);
    assert_eq!(o.code, 0, "{}", o.all());
    for text in noes.iter().chain(&["Not ready.", "Not sure.", "Bad idea."]) {
        let o = says(text, &["intent", "archive", "shop"]);
        assert!(o.code == 2 && o.stderr.contains("only a no"), "{text}: {}", o.all());
    }
    // The known limit: such an order has to be said without the yes and in full.
    for no in ["Yes, stop it.", "yes, stop it"] {
        let o = says(no, &["intent", "archive", "shop"]);
        assert!(o.code == 2 && o.stderr.contains("such as \"Archive shop.\""), "{}", o.all());
        assert_four_parts(&o.stderr);
    }
    assert_eq!(says("Yes, never.", hooks).code, 2);
    let o = says("Never push.", hooks);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = says("genehmigt", &["intent", "archive", "shop"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Where another thing has the name too, the sentence says which one is meant.
#[test]
fn the_sentence_for_archiving_names_the_kind_and_the_space_where_the_name_is_shared() {
    let fx = fixture();
    let env = [("BF_SESSION", SESSION)];
    let says = |text: &str, cmd: &[&str]| {
        fx.human(text);
        fx.bf_env(&fx.root, &[cmd, &["--quote", text]].concat(), "", &env)
    };
    let made = |o: Out| assert_eq!(o.code, 0, "{}", o.all());
    for space in ["blog", "shop"] {
        made(says(&format!("Make a space named {space}."), &["space", "new", space]));
    }
    for (space, name) in [("default", "site"), ("blog", "site"), ("default", "shop")] {
        let text = format!("Make an intent named {name} in the space {space}.");
        made(says(&text, &["intent", "new", name, "--space", space, "--do-not-make-current"]));
    }
    for (cmd, say) in [
        (&["intent", "archive", "site", "--space", "blog"][..], "Archive the intent site in the space blog."),
        (&["intent", "archive", "site", "--space", "default"], "Archive the intent site in the space default."),
        (&["space", "archive", "shop"], "Archive the space shop."),
        (&["intent", "archive", "shop", "--space", "default"], "Archive the intent shop in the space default."),
    ] {
        let o = says("yes, stop it", cmd);
        assert!(o.code == 2 && o.stderr.contains(&format!("such as \"{say}\"")), "{say}: {}", o.all());
        made(says(say, cmd));
    }
}

/// The refusal of an order behind a yes gives a sentence, and the same command takes that sentence when the human says it.
#[test]
fn the_sentence_for_archiving_works_when_it_is_said_back() {
    let fx = fixture();
    let env = [("BF_SESSION", SESSION)];
    let says = |text: &str, cmd: &[&str]| {
        fx.human(text);
        fx.bf_env(&fx.root, &[cmd, &["--quote", text]].concat(), "", &env)
    };
    let made = |o: Out| assert_eq!(o.code, 0, "{}", o.all());
    made(says("Make a space named blog.", &["space", "new", "blog"]));
    // The last two names hold words that the engine reads as a no or as another thing.
    let names = ["shop", "web-shop", "list-2", "stop-words", "stop"];
    for name in names {
        made(says(&format!("Make an intent named {name}."), &["intent", "new", name, "--do-not-make-current"]));
    }
    let mut given = 0;
    let all = names.map(|name| ("intent", name));
    for (kind, name) in all.iter().chain(&[("space", "blog")]) {
        let cmd = [*kind, "archive", *name];
        let o = says("yes, stop it", &cmd);
        assert_eq!(o.code, 2, "{name}: {}", o.all());
        assert_four_parts(&o.stderr);
        // Where no such sentence works, none is given.
        let Some((_, rest)) = o.stderr.split_once("such as \"") else {
            assert!(name.starts_with("stop") && o.stderr.contains("ask so that a yes means this command"), "{}", o.all());
            continue;
        };
        let say = rest.split_once('"').unwrap().0;
        assert!(say.contains(name), "{say}");
        let o = says(say, &cmd);
        assert_eq!(o.code, 0, "{say}: {}", o.all());
        given += 1;
    }
    assert!(given >= 4, "{given}");
}
