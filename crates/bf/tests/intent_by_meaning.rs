//! The human never has to name an intent. A yes that names another open intent does not count here, and words that say which
//! work is meant tie a session without the name.

use crate::common::*;
use bf::session::files::{self, SessionFile};
use serde_json::{json, Value};
use std::fs;

const MAIN: &str = "sess-main";
const OTHER: &str = "sess-other";

/// A workspace with the open intents of the list, each made by a session of its own on words that say what it is about.
struct World {
    fx: Fx,
}

impl World {
    fn of(intents: &[(&str, &str)]) -> World {
        let w = World { fx: Fx::new() };
        // The fixture's own first intent is out of the way.
        let words = "Archive the intent first, it is done.";
        w.ties_by_file(OTHER, "first");
        w.says(OTHER, words);
        w.ok(OTHER, &["intent", "archive", "first", "--quote", words]);
        for (name, words) in intents {
            let maker = format!("maker-{name}");
            w.says(&maker, words);
            w.ok(&maker, &["intent", "new", name, "--quote", words]);
        }
        w
    }

    /// A message that the human typed in a session.
    fn says(&self, session: &str, text: &str) -> Out {
        let payload = json!({"session_id": session, "cwd": self.fx.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        let o = self.fx.bf_env(&self.fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
        assert_eq!(o.code, 0, "{}", o.all());
        o
    }

    /// An answer that the human picked in a question box.
    fn picks(&self, session: &str, question: &str, answer: &str) {
        let payload = json!({"session_id": session, "cwd": self.fx.root.to_string_lossy(),
            "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_use_id": format!("box-{}", question.len() * 1000 + answer.len()),
            "tool_input": {"questions": [{"question": question}]},
            "tool_response": {"questions": [{"question": question}], "answers": {question: answer}}});
        let o = self.fx.bf_env(&self.fx.root, &["hook", "ask-answer"], &payload.to_string(), &[]);
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// A command of a session whose caller the engine is not told.
    fn bf(&self, session: &str, args: &[&str]) -> Out {
        self.fx.bf_env(&self.fx.root, args, "", &[("BF_SESSION", session)])
    }

    /// A command as the harness runs it, for the session or an agent of it: the guard sees the call and names the caller. The
    /// second text is what the hook after the call shows the human.
    fn harness(&self, session: &str, agent: &str, args: &[&str]) -> (Out, String) {
        let words: Vec<String> = args.iter().map(|a| format!("'{}'", a.replace('\'', "'\\''"))).collect();
        let root = self.fx.root.to_string_lossy().to_string();
        let mut call = json!({"session_id": session, "cwd": root, "hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_use_id": "t-1", "tool_input": {"command": format!("bf {}", words.join(" "))}});
        if !agent.is_empty() {
            call["agent_id"] = json!(agent);
            call["agent_type"] = json!("reviewer");
        }
        let untied = [("BF_TEST_UNTIED", "1")];
        let said = self.fx.bf_env(&self.fx.root, &["guard", "--root", &root], &call.to_string(), &untied);
        assert!(!said.stdout.contains("\"deny\""), "{}", said.all());
        let out = self.bf(session, args);
        call["hook_event_name"] = json!("PostToolUse");
        let after = self.fx.bf_env(&self.fx.root, &["hook", "post-tool"], &call.to_string(), &[]);
        assert_eq!(after.code, 0, "{}", after.all());
        let shown = serde_json::from_str::<Value>(&after.stdout).unwrap_or(Value::Null);
        let shown = shown["systemMessage"].as_str().unwrap_or("").to_string();
        (out, shown)
    }

    /// The main session ties itself on these words, and what the human is shown.
    fn uses(&self, intent: &str, words: &str) -> (Out, String) {
        self.harness(MAIN, "", &["intent", "use", intent, "--quote", words])
    }

    fn ok(&self, session: &str, args: &[&str]) -> Out {
        let o = self.bf(session, args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o
    }

    fn ties_by_file(&self, session: &str, intent: &str) {
        let tie = SessionFile {
            space: Some("default".into()),
            intent: Some(intent.into()),
            ..Default::default()
        };
        files::write(&self.fx.project(), session, &tie).unwrap();
        self.fx.project().write_guard().unwrap();
    }

    fn intent_of(&self, session: &str) -> Option<String> {
        files::read(&self.fx.project(), session).unwrap().and_then(|f| f.intent)
    }

    /// A gate of an intent with its page linked, so that only the human's word is missing.
    fn gate_waits(&self, intent: &str, gate: &str, kind: &str) {
        let p = self.fx.project().with_intent("default", intent).unwrap();
        fs::create_dir_all(p.records_dir()).unwrap();
        fs::write(p.records_dir().join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
        self.fx.must(&["gate", "open", gate, "--kind", kind, "--intent", intent]);
        let (page, url) = (format!("gate-{gate}"), format!("https://example.com/pages/{intent}-{gate}"));
        self.fx.must(&["page", "set", &page, &url, "--intent", intent]);
    }

    fn is_approved(&self, intent: &str, gate: &str) -> bool {
        let all = self.fx.must(&["gate", "list", "--json", "--intent", intent]).json();
        let row = |g: &&Value| g["name"] == gate;
        let state = all["items"].as_array().unwrap().iter().rfind(row).unwrap()["state"].clone();
        state == "approved"
    }
}

const BLOG: (&str, &str) = ("blog", "Start new work: write articles about gardening.");
const SHOP: (&str, &str) = ("shop", "Start new work: sell concert tickets online.");

/// Both intents have a gate `look` that waits, and the session works on `blog`.
fn on_blog() -> World {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("blog", "look", "look");
    w.gate_waits("shop", "look", "look");
    w.ties_by_file(MAIN, "blog");
    w
}

#[test]
fn a_yes_that_names_another_waiting_intent_does_not_count_here_and_offers_both_gates() {
    let w = on_blog();
    for (text, key) in [
        ("Yes, the shop page looks good, approved.", "maybe_other_intent"),
        ("Yes, approved for shop.", "names_other_intent"),
        ("I approve the look of blog and the look of shop.", "names_other_intent"),
    ] {
        w.says(MAIN, text);
        let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "look"]);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        let why = bf::strings::t(&format!("flowcmd.word.{key}.because"), &[("other", "shop")]);
        assert!(o.stderr.contains(&why), "{text}: {}", o.stderr);
        for choice in ["The gate look of blog", "The gate look of shop"] {
            assert!(o.stderr.contains(choice), "{text}: {}", o.stderr);
        }
    }
    assert!(!w.is_approved("blog", "look") && !w.is_approved("shop", "look"));
    // The question names both, so a bare yes to it is no answer.
    let question = "Which one do you approve, the look of blog or the look of shop?";
    w.picks(MAIN, question, "Yes");
    let o = w.bf(MAIN, &["word", "--quote", "Yes", "--gate", "look"]);
    assert_eq!(o.code, 2, "{}", o.all());
    w.picks(MAIN, question, "The gate look of blog");
    w.ok(MAIN, &["word", "--quote", "The gate look of blog", "--gate", "look"]);
    assert!(w.is_approved("blog", "look") && !w.is_approved("shop", "look"));
}

#[test]
fn a_pick_of_the_other_gate_takes_the_session_there() {
    let w = on_blog();
    let answer = "The gate look of shop";
    w.picks(MAIN, "Which one do you approve?", answer);
    let o = w.bf(MAIN, &["word", "--quote", answer, "--gate", "look"]);
    assert_eq!(o.code, 2, "{}", o.all());
    w.ok(MAIN, &["intent", "use", "shop", "--quote", answer]);
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"));
    w.picks(MAIN, "Do you approve the gate look of shop?", "Yes");
    w.ok(MAIN, &["word", "--quote", "Yes", "--gate", "look"]);
    assert!(w.is_approved("shop", "look") && !w.is_approved("blog", "look"));
}

#[test]
fn an_everyday_word_that_is_an_intents_name_refuses_no_yes() {
    // Nothing waits in `shop`.
    let w = World::of(&[BLOG, SHOP, ("look", "Start new work: a new colour for the site.")]);
    w.gate_waits("blog", "plan", "design");
    w.ties_by_file(MAIN, "blog");
    let approves = |text: &str, gate: &str| {
        w.says(MAIN, text);
        w.ok(MAIN, &["word", "--quote", text, "--gate", gate]);
        assert!(w.is_approved("blog", gate), "{text}");
    };
    approves("Yes, the shop page looks good, approved.", "plan");
    // This intent's gate has the name of another intent, where a gate waits.
    w.gate_waits("look", "plan", "design");
    w.gate_waits("blog", "look", "look");
    approves("Yes, I approve the look.", "look");
    // The message names this intent, and the other one only by a word.
    w.gate_waits("shop", "plan", "design");
    w.gate_waits("blog", "colours", "look");
    approves("Approved for blog. The shop page is another matter.", "colours");
    // This intent has the name of its own gate.
    w.ties_by_file(MAIN, "look");
    w.gate_waits("look", "look", "look");
    let text = "Yes, the gate look of the intent look. The shop page is another matter.";
    w.says(MAIN, text);
    w.ok(MAIN, &["word", "--quote", text, "--gate", "look"]);
}

fn why(key: &str, word: &str) -> String {
    let key = format!("cli.refusal.which_intent.why.{key}");
    bf::strings::t(&key, &[("word", word), ("name", "shop")])
}

#[test]
fn words_without_a_name_tie_the_main_session_to_the_one_unfinished_intent() {
    let w = World::of(&[SHOP]);
    let words = "The buyers cannot pay by card.";
    w.says(MAIN, words);
    let (o, shown) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"));
    assert!(o.stdout.contains("the engine shows the human one line"), "{}", o.stdout);
    // The human is told once where the session works, why, and how to change it.
    for part in ["now works on shop", "sell concert tickets", words, "say so in your own words"] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let (_, again) = w.harness(MAIN, "", &["status"]);
    assert_eq!(again, "");
    // The message is not used up, and the lines of the move say what they rest on.
    let ws = bf::events::load_workspace_log(&w.fx.project()).unwrap().events;
    let line = ws.iter().rfind(|l| l["kind"] == "session.switched").unwrap();
    assert_eq!(line["by_meaning"]["quote"], words, "{line}");
    assert!(line["message"].is_null(), "{line}");
    let turn = line["by_meaning"]["turn"].clone();
    assert!(!ws.iter().any(|l| l["kind"] == "message.used" && l["turn"] == turn));
}

#[test]
fn only_the_main_session_is_tied_without_the_name() {
    let w = World::of(&[SHOP]);
    let words = "The buyers cannot pay by card.";
    let args = ["intent", "use", "shop", "--quote", words];
    w.says(MAIN, words);
    let old = bf::strings::t("decisions.turn.name_not_held.because", &[("kind", "intent"), ("name", "shop")]);
    // An agent of the session, and a caller that nobody named.
    let (agent, _) = w.harness(MAIN, "a1", &args);
    for o in [agent, w.bf(MAIN, &args)] {
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains(&old), "{}", o.stderr);
    }
    // A session that another one started, whose brief has the very words.
    started(&w, words);
    let (o, _) = w.harness("worker", "", &args);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!((w.intent_of(MAIN), w.intent_of("worker")), (None, None));
    // The same words tie the main session.
    let (o, _) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A session that another one started with this brief.
fn started(w: &World, brief: &str) {
    w.says("worker", &format!("<cross-session-message from-session=\"lead\">\n{brief}\n</cross-session-message>"));
}

/// Words typed in a session that another one started tie it as they would an ordinary one, and no agent of it.
#[test]
fn words_typed_in_a_started_session_tie_it_without_the_name() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    started(&w, "Build it.");
    later();
    let uses = |agent: &str, words: &str| w.harness("worker", agent, &["intent", "use", "shop", "--quote", words]);
    // What speaks against the choice does so here too, and the refusal gives the choices.
    let doubt = "The article about roses has a typo.";
    w.says("worker", doubt);
    let (o, _) = uses("", doubt);
    assert!(o.code == 2 && o.stderr.contains("blog: ") && o.stderr.contains("shop: "), "{}", o.all());
    let words = "The buyers like the tickets.";
    w.says("worker", words);
    assert_eq!(uses("a1", words).0.code, 2);
    let (o, shown) = uses("", words);
    assert!(o.code == 0 && shown.contains("now works on shop"), "{}, {shown}", o.all());
    for words in ["Go on with shop. Yes, I approve the plan.", "The buyers like the tickets. Yes, I approve the plan."] {
        a_yes_ties_a_started_session_and_counts(words);
    }
}

/// The message that ties the session says yes too, and it counts, whether it names the intent or only the gate.
fn a_yes_ties_a_started_session_and_counts(words: &str) {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    started(&w, "Build it.");
    later();
    let uses = |agent: &str, words: &str| w.harness("worker", agent, &["intent", "use", "shop", "--quote", words]);
    w.says("worker", words);
    let (o, _) = uses("", words);
    assert_eq!(o.code, 0, "{words}: {}", o.all());
    assert_eq!(w.intent_of("worker").as_deref(), Some("shop"));
    w.ok("worker", &["word", "--quote", "Yes, I approve the plan.", "--gate", "plan"]);
    assert!(w.is_approved("shop", "plan"));
}

#[test]
fn words_that_only_mention_the_name_tie_the_main_session_too() {
    let w = World::of(&[SHOP]);
    let words = "The shop page is slow.";
    w.says(MAIN, words);
    let (o, shown) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(shown.contains("now works on shop"), "{shown}");
}

#[test]
fn a_question_a_no_and_other_work_tie_nothing() {
    let w = World::of(&[SHOP]);
    for (words, reason) in [
        ("Can the buyers pay by card?", bf::strings::t("decisions.turn.switch_question.because", &[])),
        ("No, leave it.", why("says_no", "")),
        ("Start a new project for my recipes.", why("other_work", "new project")),
    ] {
        w.says(MAIN, words);
        let (o, shown) = w.uses("shop", words);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert!(o.stderr.contains(&reason), "{words}: {}", o.stderr);
        assert_eq!((w.intent_of(MAIN), shown.as_str()), (None, ""), "{words}");
    }
}

#[test]
fn with_several_unfinished_intents_a_doubt_is_a_box_with_what_each_is_about() {
    let w = World::of(&[BLOG, SHOP]);
    for (words, reason) in [
        ("Go on with the build, please.", why("says_nothing", "")),
        ("The article about roses has a typo.", why("fits", "blog")),
        ("The blog is slow.", why("names", "blog")),
        ("Not blog, the other one.", why("names", "blog")),
    ] {
        w.says(MAIN, words);
        let (o, _) = w.uses("shop", words);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert!(o.stderr.contains(&reason), "{words}: {}", o.stderr);
        for choice in [BLOG, SHOP].map(|(name, about)| format!("\"{name}: {about}\"")) {
            assert!(o.stderr.contains(&choice), "{words}: {}", o.stderr);
        }
        assert_eq!(w.intent_of(MAIN), None, "{words}");
    }
    // The pick ties, with no name typed. It holds the name, so it is no guess.
    let answer = "shop: Start new work: sell concert tickets online.";
    w.picks(MAIN, "Which work do you mean?", answer);
    let (o, shown) = w.uses("shop", answer);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!((w.intent_of(MAIN).as_deref(), shown.as_str()), (Some("shop"), ""));
    // Words that tell them apart need no box, in any language.
    for (session, words) in [("s-1", "The tickets have no date."), ("s-2", "Продовжуй з квитками.")] {
        w.says(session, words);
        let (o, _) = w.harness(session, "", &["intent", "use", "shop", "--quote", words]);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
    }
}

#[test]
fn a_finished_or_archived_intent_is_not_tied_by_meaning() {
    let w = World::of(&[BLOG, SHOP]);
    let words = "Archive the intent blog.";
    w.ties_by_file(OTHER, "blog");
    w.says(OTHER, words);
    w.ok(OTHER, &["intent", "archive", "blog", "--quote", words]);
    let words = "The article about roses has a typo.";
    w.says(MAIN, words);
    let (o, _) = w.uses("blog", words);
    assert_eq!(o.code, 2, "{}", o.all());
    // Only one is unfinished now, and words that name the archived one for sure do not mean it.
    let words = "Change the title of the intent blog.";
    w.says(MAIN, words);
    let (o, _) = w.uses("shop", words);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(&why("names", "blog")), "{}", o.stderr);
    let words = "The buyers cannot pay.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
}

/// The logs give whole seconds, and a yes counts only for what stood there before it.
fn later() {
    std::thread::sleep(std::time::Duration::from_millis(2_100));
}

#[test]
fn a_yes_in_the_message_that_ties_counts_when_it_names_the_intent_or_the_gate() {
    for words in ["Go on with shop. Yes, I approve the plan.", "The buyers like it. Yes, I approve the plan."] {
        let w = World::of(&[BLOG, SHOP]);
        w.gate_waits("shop", "plan", "design");
        later();
        w.says(MAIN, words);
        assert_eq!(w.uses("shop", words).0.code, 0, "{words}");
        w.ok(MAIN, &["word", "--quote", "Yes, I approve the plan.", "--gate", "plan"]);
        assert!(w.is_approved("shop", "plan"), "{words}");
        // It counts once, and the words that made the tie do not move it.
        assert_eq!(w.uses("blog", words).0.code, 2, "{words}");
    }
}

#[test]
fn a_yes_in_the_message_that_ties_does_not_count_in_doubt() {
    let before = bf::strings::t("decisions.turn.before_the_tie.because", &[("intent", "shop")]);
    let refused = |w: &World, quote: &str| {
        let o = w.bf(MAIN, &["word", "--quote", quote, "--gate", "plan"]);
        assert_eq!(o.code, 2, "{quote}: {}", o.all());
        assert!(!w.is_approved("shop", "plan"), "{quote}");
        o.stderr
    };
    // It names neither the intent nor the gate.
    let w = World::of(&[SHOP]);
    w.gate_waits("shop", "plan", "design");
    later();
    let words = "The buyers like it. Yes, approved.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    assert!(refused(&w, words).contains(&before));
    w.picks(MAIN, "Do you approve the gate plan of shop?", "Yes");
    w.ok(MAIN, &["word", "--quote", "Yes", "--gate", "plan"]);
    // The same gate waits in another intent, and the message names only the gate.
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    w.gate_waits("blog", "plan", "look");
    later();
    let words = "The buyers like it. Yes, I approve the plan.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    assert!(refused(&w, words).contains("The gate plan of blog"));
    // The gate was opened after the message, or the human wrote again before the tie.
    let words = "Go on with shop. Yes, I approve the plan.";
    let w = World::of(&[SHOP]);
    w.says(MAIN, words);
    w.gate_waits("shop", "plan", "design");
    assert_eq!(w.uses("shop", words).0.code, 0);
    refused(&w, words);
    let w = World::of(&[SHOP]);
    w.gate_waits("shop", "plan", "design");
    later();
    w.says(MAIN, words);
    w.says(MAIN, "Wait, not yet.");
    assert_eq!(w.uses("shop", words).0.code, 0);
    refused(&w, words);
}

#[test]
fn a_message_that_ties_and_names_only_a_gate_settles_nothing_else() {
    let w = World::of(&[SHOP]);
    w.gate_waits("shop", "plan", "design");
    later();
    let words = "The buyers like the plan, and I am away now.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    let o = w.bf(MAIN, &["word", "--quote", words, "--absent"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let before = bf::strings::t("decisions.turn.before_the_tie.because", &[("intent", "shop")]);
    assert!(o.stderr.contains(&before), "{}", o.stderr);
}

#[test]
fn after_a_guess_a_yes_names_intent_and_gate_while_the_same_step_waits_elsewhere() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    let words = "The tickets have no date.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    // Another kind of gate is another step.
    w.gate_waits("blog", "colours", "look");
    w.gate_waits("blog", "idea", "design");
    let text = "Yes, I approve the plan.";
    w.says(MAIN, text);
    let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("The gate idea of blog"), "{}", o.stderr);
    w.picks(MAIN, "Do you approve the plan?", "Yes");
    let o = w.bf(MAIN, &["word", "--quote", "Yes", "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // The question that the refusal gives is one that counts.
    w.picks(MAIN, "Do you approve this: The gate plan of shop?", "Yes");
    w.ok(MAIN, &["word", "--quote", "Yes", "--gate", "plan"]);
    assert!(w.is_approved("shop", "plan"));
}

#[test]
fn after_a_guess_a_plain_yes_counts_where_the_step_waits_here_alone() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    w.gate_waits("blog", "colours", "look");
    let words = "The tickets have no date.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    let text = "Yes, I approve the plan.";
    w.says(MAIN, text);
    w.ok(MAIN, &["word", "--quote", text, "--gate", "plan"]);
}

#[test]
fn a_wrong_guess_is_moved_once_without_a_name() {
    let w = World::of(&[BLOG, SHOP]);
    let words = "The buyers cannot pay by card.";
    w.says(MAIN, words);
    assert_eq!(w.uses("blog", words).0.code, 0);
    // The words that tied it do not move it.
    assert_eq!(w.uses("shop", words).0.code, 2);
    let words = "No, I meant the other one.";
    w.says(MAIN, words);
    let (o, shown) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(shown.contains("now works on shop"), "{shown}");
    let back = "No, the other one after all.";
    w.says(MAIN, back);
    let (o, _) = w.uses("blog", back);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"));
    // A pick still moves it.
    w.picks(MAIN, "Shall I switch to blog?", "Yes");
    assert_eq!(w.uses("blog", "Yes").0.code, 0);
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("blog"));
}

#[test]
fn a_guess_with_a_decision_and_a_named_tie_are_not_moved_without_a_name() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("blog", "plan", "design");
    let words = "The buyers cannot pay by card.";
    w.says(MAIN, words);
    assert_eq!(w.uses("blog", words).0.code, 0);
    let text = "Yes, I approve the plan.";
    w.says(MAIN, text);
    w.ok(MAIN, &["word", "--quote", text, "--gate", "plan"]);
    let words = "No, I meant the other one.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 2);
    // A session that was tied by name.
    w.says("s-1", "Work on blog.");
    w.ok("s-1", &["intent", "use", "blog", "--quote", "Work on blog."]);
    w.says("s-1", words);
    let (o, _) = w.harness("s-1", "", &["intent", "use", "shop", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_press_ties_a_session_to_its_intent_and_counts_there() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("blog", "plan", "design");
    w.gate_waits("shop", "plan", "design");
    let p = w.fx.project().with_intent("default", "shop").unwrap();
    let log = bf::events::load_log(&p).unwrap().events;
    let opened = log.iter().rfind(|l| l["kind"] == "gate.opened").unwrap();
    let press = opened["press"]["approve"].as_str().unwrap().to_string();
    later();
    // As the app hands it over, with its own lines around the sentence.
    let framed = crate::checked_article::framed(&press);
    let came = w.says(MAIN, &framed);
    assert!(came.stdout.contains("bf intent use shop"), "{}", came.all());
    // Only to the intent that it names.
    assert_eq!(w.uses("blog", &press).0.code, 2);
    let (o, _) = w.uses("shop", &press);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"));
    w.ok(MAIN, &["word", "--quote", &press, "--gate", "plan"]);
    assert!(w.is_approved("shop", "plan") && !w.is_approved("blog", "plan"));
    // It is used up, and it ties no second session.
    let o = w.bf(MAIN, &["word", "--quote", &press, "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_press_on_a_page_that_is_not_open_any_more_ties_nothing() {
    let w = World::of(&[SHOP]);
    w.gate_waits("shop", "plan", "design");
    let p = w.fx.project().with_intent("default", "shop").unwrap();
    let log = bf::events::load_log(&p).unwrap().events;
    let press = log.iter().rfind(|l| l["kind"] == "gate.opened").unwrap()["press"]["approve"].clone();
    let press = press.as_str().unwrap();
    w.gate_waits("shop", "plan", "design");
    w.says(MAIN, press);
    let (o, _) = w.uses("shop", press);
    assert_eq!(o.code, 2, "{}", o.all());
    let because = bf::strings::t("cli.refusal.press_of_no_open_page.because", &[("name", "shop")]);
    assert!(o.stderr.contains(&because), "{}", o.stderr);
    assert_eq!(w.intent_of(MAIN), None);
}

#[test]
fn an_archiving_still_needs_the_name() {
    let w = World::of(&[SHOP]);
    let words = "The buyers are gone.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    let words = "Archive it, it is done.";
    w.says(MAIN, words);
    let (o, _) = w.harness(MAIN, "", &["intent", "archive", "shop", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    let list = w.fx.must(&["intent", "list", "--json"]).json();
    assert_eq!(list["intents"][0]["name"], "shop", "{list}");
    w.picks(MAIN, "Shall I archive shop?", "Yes");
    w.ok(MAIN, &["intent", "archive", "shop", "--quote", "Yes"]);
}

#[test]
fn a_shared_factory_says_how_old_the_list_of_intents_is() {
    let w = World::of(&[SHOP]);
    let git = |args: &[&str]| crate::common::git(&w.fx.root, args);
    git(&["remote", "add", "origin", "https://example.com/factory.git"]);
    let words = "The buyers cannot pay by card.";
    w.says(MAIN, words);
    let (o, shown) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(shown.contains("has not synced with the remote yet"), "{shown}");
    fs::write(w.fx.root.join(".git/FETCH_HEAD"), "").unwrap();
    w.says("s-1", "No.");
    let (o, _) = w.harness("s-1", "", &["intent", "use", "shop", "--quote", "No."]);
    assert!(o.stderr.contains("as of the last sync"), "{}", o.stderr);
}

/// The state of a gate as `bf gate list` has it.
fn state_of(w: &World, intent: &str, gate: &str) -> String {
    let all = w.fx.must(&["gate", "list", "--json", "--intent", intent]).json();
    let row = |g: &&Value| g["name"] == gate;
    let row = all["items"].as_array().unwrap().iter().rfind(row).unwrap().clone();
    row["state"].as_str().unwrap().to_string()
}

/// A record that does not read.
fn break_records(w: &World, intent: &str) {
    let p = w.fx.project().with_intent("default", intent).unwrap();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("broken.md"), [0xff, 0xfe, 0x00, 0xff]).unwrap();
}

/// A message that ties a session and holds a yes, one world for each, because a gate is approved once.
#[test]
fn a_yes_about_something_else_in_the_message_that_ties_approves_nothing() {
    let before = bf::strings::t("decisions.turn.before_the_tie.because", &[("intent", "shop")]);
    for (gate, words, counts) in [
        ("plan", "Yes, the plan was to print the date on the tickets.", false),
        ("plan", "Yes, work on shop.", false),
        ("search", "The tickets are broken in search. Yes, on the phone too.", false),
        ("plan", "Yes, approved for blog. Now go on with shop.", false),
        ("plan", "Go on with shop. Do I approve the plan? Yes, the tickets are fine.", false),
        ("plan", "Go on with shop. When the tickets print, I approve the plan.", false),
        ("plan", "Go on with shop. Is the plan approved", false),
        ("plan", "Go on with shop. Are the plan and the page approved", false),
        ("plan", "Yes to shop.", false),
        ("plan", "Go on with shop. Yes to the plan, thank you.", true),
        ("plan", "Approved for shop, thanks!", true),
        ("plan", "Approved for shop.", true),
        ("plan", "Go on with shop, I approve the gate plan.", true),
    ] {
        let w = World::of(&[BLOG, SHOP]);
        w.gate_waits("shop", gate, "design");
        later();
        w.says(MAIN, words);
        let (tied, _) = w.uses("shop", words);
        let o = w.bf(MAIN, &["word", "--quote", words, "--gate", gate]);
        assert_eq!(w.is_approved("shop", gate), counts, "{words}: {}", o.all());
        if counts || tied.code == 0 {
            assert_eq!(tied.code, 0, "{words}: {}", tied.all());
            assert_eq!(o.code, if counts { 0 } else { 2 }, "{words}: {}", o.all());
        }
        if tied.code == 0 && !counts {
            assert!(o.stderr.contains(&before), "{words}: {}", o.stderr);
            assert_eq!(state_of(&w, "shop", gate), "waiting_word", "{words}");
        }
    }
}

#[test]
fn a_yes_that_names_only_the_intent_does_not_count_while_two_gates_wait_there() {
    let w = World::of(&[SHOP]);
    w.gate_waits("shop", "plan", "design");
    w.gate_waits("shop", "colours", "look");
    later();
    let words = "Approved for shop.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    let o = w.bf(MAIN, &["word", "--quote", words, "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_named_tie_reaches_an_intent_whose_log_takes_no_line() {
    // A log that does not verify.
    let w = World::of(&[SHOP]);
    let p = w.fx.project().with_intent("default", "shop").unwrap();
    w.fx.must(&["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter.", "--intent", "shop"]);
    let log = fs::read_to_string(p.log_path()).unwrap();
    fs::write(p.log_path(), log.replace("A helper.", "A changed one.")).unwrap();
    let broken = fs::read(p.log_path()).unwrap();
    let words = "Go on with shop.";
    w.says(MAIN, words);
    let (o, _) = w.uses("shop", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"));
    assert_eq!(fs::read(p.log_path()).unwrap(), broken);
    // A run of the old flow.
    let w = World { fx: Fx::new().old_run() };
    w.fx.project().write_guard().unwrap();
    let log = fs::read(w.fx.project().log_path()).unwrap();
    let words = "Go on with first.";
    w.says(MAIN, words);
    let (o, _) = w.uses("first", words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(w.intent_of(MAIN).as_deref(), Some("first"));
    assert_eq!(fs::read(w.fx.project().log_path()).unwrap(), log);
}

#[test]
fn a_yes_for_another_intent_counts_for_none_here_whatever_waits_there() {
    let clear = "Yes, approved for shop.";
    let maybe = "Yes, the shop page looks good, approved.";
    let refused = |w: &World, text: &str| {
        w.says(MAIN, text);
        let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "look"]);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        assert!(!w.is_approved("blog", "look"), "{text}");
    };
    let blog = || {
        let w = World::of(&[BLOG, SHOP]);
        w.gate_waits("blog", "look", "look");
        w.ties_by_file(MAIN, "blog");
        w
    };
    // Nothing waits there.
    let w = blog();
    refused(&w, clear);
    // A gate whose page has no link yet.
    let p = w.fx.project().with_intent("default", "shop").unwrap();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
    w.fx.must(&["gate", "open", "look", "--kind", "look", "--intent", "shop"]);
    refused(&w, clear);
    // Records that do not read can hide something that waits.
    let w = blog();
    break_records(&w, "shop");
    refused(&w, clear);
    refused(&w, maybe);
}

#[test]
fn after_a_guess_unreadable_records_count_as_a_step_that_waits() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("shop", "plan", "design");
    let words = "The tickets have no date.";
    w.says(MAIN, words);
    assert_eq!(w.uses("shop", words).0.code, 0);
    break_records(&w, "blog");
    let text = "Yes, I approve the plan.";
    w.says(MAIN, text);
    let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("blog, whose records do not read"), "{}", o.stderr);
    w.picks(MAIN, "Do you approve this: The gate plan of shop?", "Yes");
    w.ok(MAIN, &["word", "--quote", "Yes", "--gate", "plan"]);
}

#[test]
fn an_intent_with_the_name_of_another_kind_of_gate_is_not_passed_over() {
    let w = World::of(&[BLOG, ("look", "Start new work: a new colour for the site.")]);
    w.gate_waits("blog", "plan", "design");
    w.gate_waits("look", "colours", "look");
    w.ties_by_file(MAIN, "blog");
    let text = "Yes, the look is approved.";
    w.says(MAIN, text);
    let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("The gate colours of look"), "{}", o.stderr);
}

#[test]
fn a_no_for_another_intent_is_not_recorded_here() {
    let w = on_blog();
    let text = "No, the look of shop is not approved.";
    w.says(MAIN, text);
    let o = w.bf(MAIN, &["word", "--quote", text, "--gate", "look"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("No to: The gate look of blog"), "{}", o.stderr);
    assert_eq!(state_of(&w, "blog", "look"), "waiting_word");
    // The pick approves nothing either.
    let answer = "No to: The gate look of blog";
    w.picks(MAIN, "What is the no about?", answer);
    assert_eq!(w.bf(MAIN, &["word", "--quote", answer, "--gate", "look"]).code, 2);
    assert!(!w.is_approved("blog", "look"));
    // A newer no for the other one takes an older yes back, and leaves no mark on the page.
    let w = on_blog();
    w.says(MAIN, "Yes, I approve the look of blog.");
    w.says(MAIN, text);
    let o = w.bf(MAIN, &["word", "--quote", "Yes, I approve the look of blog.", "--gate", "look"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(state_of(&w, "blog", "look"), "waiting_word");
}

#[test]
fn a_yes_or_words_on_the_intent_in_hand_do_not_move_a_guess() {
    let w = World::of(&[BLOG, SHOP]);
    w.gate_waits("blog", "plan", "design");
    let words = "The roses have no picture.";
    w.says(MAIN, words);
    assert_eq!(w.uses("blog", words).0.code, 0);
    for text in ["Good, approved.", "The blog is too slow.", "The article has a typo."] {
        w.says(MAIN, text);
        let (o, _) = w.uses("shop", text);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        assert_eq!(w.intent_of(MAIN).as_deref(), Some("blog"), "{text}");
    }
    // The yes was not used up.
    let yes = "Yes, I approve the plan.";
    w.says(MAIN, yes);
    assert_eq!(w.uses("shop", yes).0.code, 2);
    w.ok(MAIN, &["word", "--quote", yes, "--gate", "plan"]);
}

#[test]
fn only_the_newest_message_ties_by_meaning() {
    let w = World::of(&[BLOG, SHOP]);
    let old = "The tickets have no date.";
    w.says(MAIN, old);
    let new = "Forget that, the roses need a picture.";
    w.says(MAIN, new);
    let (o, _) = w.uses("shop", old);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(&why("newer", "")), "{}", o.stderr);
    assert_eq!(w.intent_of(MAIN), None);
    assert_eq!(w.uses("blog", new).0.code, 0);
}

#[test]
fn an_intent_named_in_passing_does_not_say_which_yes_is_meant() {
    let search = ("search", "Start new work: find a ticket by its number.");
    for (words, counts) in [
        ("The tickets are broken in search. Yes, I approve the plan.", false),
        ("The tickets are slow. I approve the plan of search.", true),
        ("Go on with search. Yes, I approve the plan.", true),
    ] {
        let w = World::of(&[SHOP, search]);
        w.gate_waits("shop", "plan", "design");
        w.gate_waits("search", "plan", "design");
        later();
        w.says(MAIN, words);
        assert_eq!(w.uses("search", words).0.code, 0, "{words}");
        let o = w.bf(MAIN, &["word", "--quote", words, "--gate", "plan"]);
        assert_eq!(w.is_approved("search", "plan"), counts, "{words}: {}", o.all());
        if !counts {
            assert!(o.stderr.contains("The gate plan of shop"), "{}", o.stderr);
            // Nor does it in a message that comes after the tie.
            w.says(MAIN, words);
            let o = w.bf(MAIN, &["word", "--quote", words, "--gate", "plan"]);
            assert_eq!(o.code, 2, "{}", o.all());
        }
    }
}

/// Two open intents called `shop`, in the spaces `default` and `docs`.
fn twins() -> World {
    let w = World::of(&[SHOP]);
    let words = "Make a new space called docs.";
    w.says("maker-docs", words);
    w.ok("maker-docs", &["space", "new", "docs", "--quote", words]);
    let words = "Start new work: the manual of the ticket office.";
    w.says("maker-docs", words);
    w.ok("maker-docs", &["--space", "docs", "intent", "new", "shop", "--quote", words]);
    w.gate_waits("shop", "plan", "design");
    w
}

#[test]
fn a_name_that_two_spaces_have_needs_the_space() {
    let approved = |w: &World| {
        let all = w.fx.must(&["gate", "list", "--json", "--space", "default", "--intent", "shop"]).json();
        all["items"][0]["state"] == "approved"
    };
    let ties = |w: &World, words: &str| {
        later();
        w.says(MAIN, words);
        w.harness(MAIN, "", &["intent", "use", "shop", "--space", "default", "--quote", words]).0
    };
    // Tied by the name, and the yes in the same message is asked again.
    let w = twins();
    let words = "Go on with shop. Yes, I approve the plan.";
    assert_eq!(ties(&w, words).code, 0);
    let o = w.bf(MAIN, &["word", "--quote", words, "--gate", "plan"]);
    assert!(o.code == 2 && !approved(&w), "{}", o.all());
    // The space tells them apart.
    let w = twins();
    let words = "Go on with shop. Yes, I approve the plan. That is in the space default.";
    assert_eq!(ties(&w, words).code, 0);
    w.ok(MAIN, &["word", "--quote", words, "--gate", "plan"]);
    assert!(approved(&w));
    // Without the name nothing is tied, and the refusal says why.
    let w = twins();
    let o = ties(&w, "The shop page has no tickets.");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("another open intent is called shop too"), "{}", o.stderr);
    assert!(!o.stderr.contains("names another intent, shop"), "{}", o.stderr);
    for choice in ["shop (space default): Start", "shop (space docs): Start"] {
        assert!(o.stderr.contains(choice), "{}", o.stderr);
    }
}

#[test]
fn a_correction_that_names_what_it_leaves_moves_the_session() {
    for words in ["No, not the articles, I meant the tickets.", "Not blog, the tickets."] {
        let w = World::of(&[BLOG, SHOP]);
        let first = "The roses have no picture.";
        w.says(MAIN, first);
        assert_eq!(w.uses("blog", first).0.code, 0);
        w.says(MAIN, words);
        let (o, _) = w.uses("shop", words);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        assert_eq!(w.intent_of(MAIN).as_deref(), Some("shop"), "{words}");
    }
}
