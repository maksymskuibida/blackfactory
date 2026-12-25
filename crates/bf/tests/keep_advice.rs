//! A list that was seen leaves a rule entry open when the human named it since. The answer names a step for each
//! kind of id, a proposed change (`RP-`) and a change by hand (`RC-`), and each step it names is taken.

use crate::rule_files::{rules, Rules};
use crate::rule_judge::seen;

const SEEN: &str = "I saw the list.";
const CLAUDE: &str = "# Rules\n\nBe kind.\n";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Proposal,
    ByHand,
}

/// One entry of the kind, shown on a list and then named by the human. With `beside` another entry stands on the
/// list too, so that the list as seen is taken and the answer says what stays; alone, the command is refused.
fn named(kind: Kind, beside: bool) -> (Rules, String, String) {
    let r = rules();
    r.starts();
    r.shows_the_list();
    assert_eq!(r.word(SEEN, &["--seen"]).code, 0);
    match kind {
        Kind::Proposal => {
            r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."]);
        }
        Kind::ByHand => r.by_hand("CLAUDE.md", "By hand.\n"),
    }
    if beside {
        r.fx.must(&["decision", "add", "--important", "--what", "Use tabs.", "--why", "They are short.",
            "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    }
    r.shows_the_list();
    let start = if kind == Kind::Proposal { "RP-" } else { "RC-" };
    let id = r.row(start).unwrap()["id"].as_str().unwrap().to_string();
    r.fx.human(&format!("Wait with {id}."));
    let o = r.word(SEEN, &["--seen"]);
    assert_eq!(o.code, if beside { 0 } else { 2 }, "{}", o.all());
    assert!(r.row(&id).is_some(), "{}", o.all());
    (r, id, o.all())
}

/// The commands that the answer names for this id.
fn steps(said: &str, id: &str) -> Vec<String> {
    let (_, after) = said.split_once(&format!("For {id}: ")).unwrap_or_else(|| panic!("{said}"));
    let line = after.lines().next().unwrap();
    let quoted = line.split('`').skip(1).step_by(2);
    quoted.filter(|c| c.starts_with("bf ")).map(str::to_string).collect()
}

/// Run a named command as printed, with the id and the human's newest words in it.
fn run(r: &Rules, command: &str, id: &str) {
    let words = match () {
        _ if command.contains("--decline") => format!("I do not want {id}."),
        _ if command.contains("verdict ask") => format!("Yes to {id}."),
        _ => format!("Keep {id}."),
    };
    r.fx.human(&words);
    let args: Vec<&str> = command
        .split_whitespace()
        .skip(1)
        .map(|a| match a {
            "ID" => id,
            "\"WORDS\"" => &words,
            other => other,
        })
        .collect();
    let o = seen(r, None, &args, "");
    assert_eq!(o.code, 0, "{command}: {}", o.all());
}

#[test]
fn each_step_named_for_a_proposed_change_is_taken() {
    for beside in [true, false] {
        let count = steps(&named(Kind::Proposal, beside).2, "RP-1").len();
        assert_eq!(count, 2, "a no and a yes");
        for at in 0..count {
            let (r, id, said) = named(Kind::Proposal, beside);
            run(&r, &steps(&said, &id)[at], &id);
        }
    }
}

#[test]
fn each_step_named_for_a_change_by_hand_is_taken() {
    for beside in [true, false] {
        let (r, id, said) = named(Kind::ByHand, beside);
        let all = steps(&said, &id);
        assert_eq!(all.len(), 1, "{said}");
        assert!(!said.contains("--decline") && !said.contains("--proposal"), "{said}");
        run(&r, &all[0], &id);
        assert!(r.row(&id).is_none());
        assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("By hand.\n"));
        // The way it names for a no: the accepted text goes back into the file.
        let (r, id, said) = named(Kind::ByHand, beside);
        assert!(said.contains("put the accepted text back into the file"), "{said}");
        r.write("CLAUDE.md", CLAUDE);
        r.ends();
        assert!(r.row(&id).is_none(), "{:?}", r.list());
    }
}
