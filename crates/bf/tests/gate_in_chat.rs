//! A gate shown in the chat, where no page can be published: `bf page set gate-NAME --chat` counts as the link.

use crate::common;
use common::*;
use std::fs;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | It prints on one sheet.\n";
const SESSION: &str = "0b6f1c3e-1111-2222-3333-1234567890ab";

fn records(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

fn design() -> Fx {
    let fx = Fx::light_intent();
    records(&fx, DESIGN);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx
}

fn approves(fx: &Fx, words: &str) -> Out {
    assert_eq!(fx.human(words).code, 0);
    fx.bf(&["word", "--quote", words, "--gate", "plan"])
}

#[test]
fn a_gate_shown_in_the_chat_takes_a_yes() {
    let fx = design();
    let o = approves(&fx, "Yes, build it.");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("bf page set gate-plan --chat"), "{}", o.stderr);
    fx.must(&["page", "set", "gate-plan", "--chat"]);
    let shown = fx.must(&["gate", "show", "plan"]).stdout;
    assert!(shown.contains("Shown in the chat, without a page."), "{shown}");
    assert!(fx.must(&["page", "list"]).stdout.contains("gate-plan shown in the chat"));
    let o = approves(&fx, "Yes, build it now.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fx.must(&["status", "--json"]).json()["design_approved"], true);
}

/// It holds for the text that was opened: opened again the gate waits to be shown again, and a yes covers no later edit.
#[test]
fn a_change_makes_what_the_chat_showed_old() {
    let fx = design();
    fx.must(&["page", "set", "gate-plan", "--chat"]);
    records(&fx, &DESIGN.replace("a second", "two seconds"));
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    let o = approves(&fx, "Yes, build it.");
    assert_eq!(o.code, 2, "{}", o.all());
    fx.must(&["page", "set", "gate-plan", "--chat"]);
    records(&fx, &DESIGN.replace("a second", "three seconds"));
    let o = approves(&fx, "Yes, build it now.");
    assert_eq!(o.code, 0, "{}", o.all());
    let next = fx.must(&["next"]).stdout;
    assert!(next.contains("Changed after the human approved") && next.contains("N-1"), "{next}");
}

#[test]
fn it_needs_a_gate_that_was_opened_and_takes_no_link_beside_it() {
    let fx = design();
    fx.refused(&["page", "set", "gate-other", "--chat"]);
    fx.refused(&["page", "set", "gate-plan", "https://example.com/x", "--chat"]);
    assert!(fx.must(&["gate", "show", "plan"]).stdout.contains("not linked yet"));
}

/// The transcript tells whether the promises stood in the chat. The engine names those that did not and refuses nothing.
#[test]
fn it_names_the_promises_that_the_chat_does_not_hold() {
    let fx = design();
    let folder = fx.transcript_root().join("project");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{SESSION}.jsonl"));
    let row = |at: &str, side: bool, text: &str| {
        serde_json::json!({"type": "assistant", "timestamp": at, "isSidechain": side,
            "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}})
        .to_string()
            + "\n"
    };
    let (old, new) = ("2001-01-01T00:00:00.000Z", "2999-01-01T00:00:00.000Z");
    // Said before the gate was opened, or by an agent, is not shown.
    let before = row(old, false, "It prints on one sheet.") + &row(new, true, "It prints on one sheet.");
    let first = row(new, false, "Here is the plan:\n\n- **N-1** The page\n  loads in a *second*.\n");
    let set = || {
        let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
        let args = ["page", "set", "gate-plan", "--chat", "--intent", "first"];
        let o = fx.bf_env(&fx.root, &args, "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    assert!(!set().contains("does not seem"), "without a transcript nothing is said");
    fs::write(&file, before.clone() + &first).unwrap();
    let said = set();
    assert!(said.contains("since the gate was opened: N-2."), "{said}");
    assert!(said.contains("once more"), "{said}");
    // The harness writes the transcript a moment later than the command starts.
    let whole = before + &first + &row(new, false, "N-2: It prints on one sheet.");
    let said = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            fs::write(&file, whole).unwrap();
        });
        set()
    });
    assert!(!said.contains("does not seem"), "{said}");
}
