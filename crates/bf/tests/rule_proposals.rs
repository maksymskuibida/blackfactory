//! `bf rule propose`: a rule worth keeping goes on the list for the human at the level that it names, the rule file
//! stays as it is, and only the human's words that ask for it put it in force.

use crate::rule_files::{rules, Rules, SESSION};
use crate::rule_judge::{ask, asked, give, judged, no, the_judge_says_asked, token, JUDGE};
use crate::rule_sync::{net, own_lines};
use serde_json::{json, Value};
use std::fs;

const CLAUDE: &str = "# Rules\n\nBe kind.\n";
const RULE: &str = "Run the tests before each push.";
const SPACE: &str = "factory/spaces/default/rules.md";
const WHY: &str = "A broken push cost an hour.";

fn args<'a>(level: &'a str, rule: &'a str) -> Vec<&'a str> {
    vec!["rule", "propose", "--level", level, "--text", rule, "--why", WHY]
}

fn propose(r: &Rules, level: &str, rule: &str) -> Value {
    r.fx.must(&[args(level, rule), vec!["--json"]].concat()).json()
}

fn words_of(row: &Value) -> String {
    row["what"].as_str().unwrap().to_string()
}

#[test]
fn a_proposal_names_its_level_and_is_refused_without_one() {
    let r = rules();
    r.starts();
    let text = no(r.fx.bf(&["rule", "propose", "--text", RULE, "--why", WHY]));
    assert!(text.contains("--level space"), "{text}");
    // The levels of an older engine are none now.
    for old in ["project", "team", "workspace", "planet"] {
        let text = no(r.fx.bf(&args(old, RULE)));
        for level in ["`factory`", "`space`", "`intent`"] {
            assert!(text.contains(level), "{old}: {text}");
        }
    }
    let factory = ["rule", "propose", "--level", "factory"];
    for more in [
        &["--text", RULE][..],
        &["--why", WHY],
        &["--why", WHY, "--text", " "],
        &["--why", WHY, "--text", RULE, "--new", "-"],
        &["--why", WHY, "--text", RULE, "--remove", RULE],
        &["--why", WHY, "--change", RULE],
    ] {
        no(r.fx.bf(&[&factory[..], more].concat()));
    }
    assert!(r.lines("rulefile.proposed").is_empty());
    for (n, (level, says, path)) in [
        ("factory", "for the whole factory, which is every space and intent,", "CLAUDE.md"),
        ("space", "for the intents of the space default and no others,", SPACE),
    ]
    .into_iter()
    .enumerate()
    {
        let made = propose(&r, level, &format!("Rule {n}."));
        assert_eq!((&made["level"], &made["path"]), (&json!(level), &json!(path)));
        let line = r.lines("rulefile.proposed").remove(n);
        assert_eq!((&line["level"], &line["why"]), (&json!(level), &json!(WHY)));
        assert!(words_of(&r.row("RP-").unwrap()).contains(says), "{:?}", r.list());
    }
}

/// A line that an older engine wrote names a level that is none now.
#[test]
fn an_older_proposal_shows_as_one_for_the_factory() {
    let r = rules();
    r.starts();
    for (n, level) in ["project", "team", "workspace"].into_iter().enumerate() {
        let rule = format!("Rule {n}.");
        let new = format!("{CLAUDE}\n# Added rules\n\n- {rule}\n");
        let sha = |text: &str| bf::util::sha256_hex(text.as_bytes());
        let line = json!({"id": format!("RP-{}", n + 1), "path": "CLAUDE.md", "old": CLAUDE, "new": new,
            "old_sha256": sha(CLAUDE), "new_sha256": sha(&new), "session": SESSION, "level": level,
            "meant_for": "workspace", "why": WHY, "rule": rule});
        let place = bf::events::Place::Workspace;
        let line = vec![("rulefile.proposed".to_string(), line)];
        bf::context::record::append_many_at(&r.fx.project(), place, line).unwrap();
        let said = words_of(&r.row("RP-").unwrap());
        assert!(said.contains("for the whole factory"), "{said}");
        assert!(!said.contains(level) && said.contains(&rule), "{said}");
    }
}

#[test]
fn a_proposal_in_the_middle_of_a_build_lands_on_the_list_and_leaves_the_file_alone() {
    let r = rules();
    r.prompted("Go on with the build.");
    let made = propose(&r, "factory", &format!("  - {RULE}\n"));
    assert_eq!((&made["id"], &made["path"]), (&json!("RP-1"), &json!("CLAUDE.md")));
    let line = r.lines("rulefile.proposed").remove(0);
    let new = format!("{CLAUDE}\n# Added rules\n\n- {RULE}\n");
    assert_eq!((&line["old"], &line["new"]), (&json!(CLAUDE), &json!(new)));
    assert_eq!((&line["path"], &line["rule"]), (&json!("CLAUDE.md"), &json!(RULE)));
    assert_eq!(line["intent"], "default/first");
    // The end of the turn has nothing to take back, and the proposal still waits.
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    let row = r.row("RP-1").unwrap();
    let said = words_of(&row);
    for part in [
        RULE,
        "Why: A broken push cost an hour.",
        "for the whole factory",
        "not in force",
        "only when you ask for it in your own words",
        "closes it without effect",
        "\nA no leaves the accepted text in CLAUDE.md.",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert_eq!((&row["was"], &row["now"]), (&json!("(no such rule)"), &json!(RULE)));
    let next = r.fx.must(&["next"]).stdout;
    let list = r.fx.must(&["decision", "list"]).stdout;
    for said in [next, list] {
        assert!(said.contains("RP-1") && said.contains(RULE), "{said}");
        assert_eq!(said.matches(WHY).count(), 1, "{said}");
    }
    // The same rule again, in lines of another length, writes nothing.
    let again = propose(&r, "factory", "Run the tests\n  before each push.");
    assert_eq!((&again["id"], &again["known"]), (&json!("RP-1"), &json!(true)));
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
}

#[test]
fn asking_for_a_proposed_rule_puts_it_in_force_and_a_no_does_not() {
    let r = judged();
    for (n, close) in ["no", "seen", "gate"].into_iter().enumerate() {
        let id = propose(&r, "factory", &format!("Rule {n}."))["id"].clone();
        let id = id.as_str().unwrap().to_string();
        r.shows_the_list();
        let o = match close {
            "no" => r.word(&format!("I do not want {id}."), &["--decline", &id]),
            "seen" => r.word("I saw the list.", &["--seen"]),
            _ => {
                let records = r.fx.project().records_dir();
                fs::create_dir_all(&records).unwrap();
                let record = "# A\n\n- N-1 | promise | It works.\n";
                fs::write(records.join("a.md"), record).unwrap();
                r.fx.must(&["gate", "open", "plan", "--kind", "design"]);
                r.fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
                r.word("Yes, I approve it.", &["--gate", "plan"])
            }
        };
        assert_eq!(o.code, 0, "{close}: {}", o.all());
        // A yes to a gate says nothing of the rule.
        assert_eq!(r.row(&id).is_some(), close == "gate", "{close}");
        if close == "gate" {
            assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
        }
        assert!(r.row(&id).is_none(), "{close}");
        assert_eq!(r.read("CLAUDE.md"), CLAUDE);
        assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    }
    // What the human closed is not put in front of them again.
    let again = propose(&r, "factory", "Rule 0.");
    assert_eq!((&again["id"], &again["closed"]), (&json!("RP-1"), &json!(true)));
    assert!(r.row("RP-").is_none());
    // Newer words that ask for it count, and the judge's answer puts it in force.
    r.fx.human("Make rule 0 a rule from now on.");
    let t = token(&ask(&r, &["--proposal", "RP-1"], "Make rule 0 a rule"));
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    let with = format!("{CLAUDE}\n# Added rules\n\n- Rule 0.\n");
    assert_eq!(r.read("CLAUDE.md"), with);
    assert_eq!(r.accepted("CLAUDE.md"), Some(with));
    let text = no(r.fx.bf(&args("factory", "Rule 0.")));
    assert!(text.contains("in force"), "{text}");
}

#[test]
fn a_rule_put_in_force_loses_no_other_one() {
    let r = judged();
    for rule in ["Rule A.", "Rule B.", "Rule C.", "Rule D."] {
        propose(&r, "factory", rule);
    }
    let accept = |id: &str, words: &str| {
        r.fx.human(words);
        let o = ask(&r, &["--proposal", id], words);
        // The judge sees one line more and nothing taken away.
        let items = o.json()["items"][0].clone();
        assert!(
            items["now"].as_str().unwrap().starts_with(items["was"].as_str().unwrap()),
            "{items}"
        );
        assert_eq!(give(&r, JUDGE, &token(&o), &asked("CLAUDE.md")).code, 0);
    };
    accept("RP-2", "I want rule B.");
    accept("RP-1", "I want rule A as well.");
    assert_eq!(r.read("CLAUDE.md"), format!("{CLAUDE}\n# Added rules\n\n- Rule B.\n- Rule A.\n"));
    let left: Vec<Value> = r.lines_open();
    assert_eq!(left, [json!("RP-3"), json!("RP-4")]);
    // One edit that brings several proposed rules answers all of them.
    let words = "I want C and D too.";
    r.starts();
    r.fx.human(words);
    let all = format!("{CLAUDE}\n# Added rules\n\n- Rule B.\n- Rule A.\n- Rule C.\n- Rule D.\n");
    r.write("CLAUDE.md", &all);
    the_judge_says_asked(&r, "CLAUDE.md", words);
    assert!(r.lines_open().is_empty());
    // A rule that the human takes out later does not wait on the list again.
    let words = "Take rule D out.";
    r.fx.human(words);
    r.write("CLAUDE.md", &all.replace("- Rule D.\n", ""));
    the_judge_says_asked(&r, "CLAUDE.md", words);
    assert!(r.lines_open().is_empty());
}

#[test]
fn keep_asks_for_a_proposed_change_and_one_sentence_is_enough() {
    let r = judged();
    propose(&r, "factory", "Rule A.");
    r.starts();
    r.write("CLAUDE.md", "One.\n");
    r.ends();
    r.shows_the_list();
    let list = r.fx.must(&["decision", "list"]).stdout;
    for (id, words) in [("RP-1", "Keep RP-1."), ("RP-2", "Yes to RP-2.")] {
        for form in [format!("\"I do not want {id}\""), format!("\"Keep {id}\"")] {
            assert!(list.contains(&form), "{form}: {list}");
        }
        r.fx.human(words);
        for flag in ["--keep", "--decline"] {
            let text = no(r.word(words, &[flag, id]));
            assert!(text.contains(&format!("bf verdict ask --proposal {id}")), "{text}");
        }
        assert!(r.row(id).is_some());
        // The same words are enough for the judge.
        let t = token(&ask(&r, &["--proposal", id], words));
        assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
        assert!(r.row(id).is_none());
    }
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("One.\n"));
}

impl Rules {
    /// The ids of the proposals on the list.
    fn lines_open(&self) -> Vec<Value> {
        let rows = self.list().into_iter().map(|x| x["id"].clone());
        rows.filter(|id| id.as_str().unwrap().starts_with("RP-")).collect()
    }
}

#[test]
fn words_from_before_a_no_put_no_proposed_rule_in_force() {
    let r = judged();
    propose(&r, "factory", "Rule A.");
    propose(&r, "factory", "Rule B.");
    let early = "Rule A sounds good to me.";
    r.fx.human(early);
    r.shows_the_list();
    assert_eq!(r.word("I do not want RP-1.", &["--decline", "RP-1"]).code, 0);
    // The accepted text moved on, so the rule would come with another text than the one that was closed.
    r.fx.human("I want rule B.");
    let t = token(&ask(&r, &["--proposal", "RP-2"], "I want rule B."));
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    no(ask(&r, &["--proposal", "RP-1"], early));
    r.fx.human("Now I want rule A.");
    token(&ask(&r, &["--proposal", "RP-1"], "Now I want rule A."));
}

#[test]
fn a_new_text_of_a_whole_file_is_proposed_too() {
    let r = judged();
    let to = ["rule", "propose", "--level", "factory", "--why", WHY, "--new", "-", "--file"];
    let whole = |file: &str, text: &str| {
        r.fx.bf_stdin(&r.fx.root, &[&to[..], &[file]].concat(), text)
    };
    let o = whole("CLAUDE.md", "# Rules\n\nBe brave.\n");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
    let row = r.row("RP-1").unwrap();
    assert_eq!((&row["was"], &row["now"]), (&json!(CLAUDE), &json!("# Rules\n\nBe brave.\n")));
    assert!(words_of(&row).contains("A new text of CLAUDE.md is proposed for the whole factory"));
    // The section on the way of building is the lead's own and is no proposal.
    let way = "# Policy\n\nAsk before a release.\n\n## The way of building\n\nIn small steps.\n";
    let text = no(whole("factory/policy.md", way));
    assert!(text.contains("way of building needs no proposal"), "{text}");
    // A rule in words does not go into the settings, and none goes into a file that holds no rules.
    for file in ["factory/policy.toml", "README.md", ".claude/rules"] {
        no(r.fx.bf(&[args("factory", RULE), vec!["--file", file]].concat()));
    }
    let o = r.fx.bf(&[args("factory", RULE), vec!["--file", ".claude/rules/push.md"]].concat());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!r.path(".claude/rules/push.md").exists());
    r.fx.human("Yes, make that a rule.");
    let t = token(&ask(&r, &["--proposal", "RP-2"], "make that a rule"));
    assert_eq!(give(&r, JUDGE, &t, &asked(".claude/rules/push.md")).code, 0);
    assert_eq!(r.read(".claude/rules/push.md"), format!("# Added rules\n\n- {RULE}\n"));
}

#[test]
fn a_reader_s_proposal_goes_to_its_own_file() {
    let n = net();
    let there = n.elsewhere();
    let o = n.there(&args("factory", RULE), "");
    assert_eq!(o.code, 0, "{}", o.all());
    // Once more, in the same words, writes nothing.
    assert_eq!(n.there(&args("factory", RULE), "").code, 0);
    let lines = own_lines(&there);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(line["act"], "rulefile.proposed");
    assert_eq!((&line["data"]["level"], &line["data"]["rule"]), (&json!("factory"), &json!(RULE)));
    assert_eq!(fs::read_to_string(there.join("CLAUDE.md")).unwrap(), CLAUDE);
    assert!(n.r.lines("rulefile.proposed").is_empty());
    // A sync carries it, and the list of the key machine says that it has no seal.
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    n.sync();
    let row = n.r.row("from-").unwrap();
    let said = words_of(&row);
    assert!(said.contains(RULE) && said.contains("not sealed"), "{said}");
    let row_id = row["id"].as_str().unwrap();
    n.r.shows_the_list();
    // The words have to name it, for either option.
    for (words, flag) in [("Keep that one.", "--keep"), ("I do not want that one.", "--decline")] {
        assert_eq!(n.r.word(words, &[flag, row_id]).code, 2, "{words}");
    }
    let words = format!("I do not want {row_id}.");
    assert_eq!(n.r.word(&words, &["--decline", row_id]).code, 0);
    assert!(n.r.row("from-").is_none());
    let again = propose(&n.r, "factory", RULE);
    assert_eq!(again["closed"], true, "{again}");
}

/// An engine that moved old runs wrote which run and which old rule a proposal carried over. Its list still says so.
#[test]
fn a_carried_rule_names_its_run_and_no_other_proposal_hides_it() {
    let r = rules();
    r.hook("prompt", SESSION, &[]);
    propose(&r, "space", RULE);
    let mut line = r.lines("rulefile.proposed").remove(0);
    let fields = line.as_object_mut().unwrap();
    for own in ["seq", "at", "h", "prev", "kind", "_in"] {
        fields.remove(own);
    }
    let sentence = bf::rulefiles::layer::sentence(bf::rulefiles::layer::UNKNOWN);
    let new = format!("{}  {sentence}\n", fields["new"].as_str().unwrap());
    fields.insert("new_sha256".into(), json!(bf::util::sha256_hex(new.as_bytes())));
    fields.insert("new".into(), json!(new));
    fields.insert("id".into(), json!("RP-2"));
    fields.insert("layer".into(), json!(bf::rulefiles::layer::UNKNOWN));
    fields.insert("carried".into(), json!({"run": "main/shop", "rule": "P-1"}));
    let place = bf::events::Place::Workspace;
    let carried = vec![("rulefile.proposed".to_string(), line)];
    bf::context::record::append_many_at(&r.fx.project(), place, carried).unwrap();
    assert!(r.row("RP-1").is_some());
    assert_eq!(propose(&r, "space", RULE)["known"], true);
    let said = words_of(&r.row("RP-2").unwrap());
    assert!(said.contains("main/shop") && said.contains("P-1"), "{said}");
    // The machine that wrote it did not have that run, so nobody says that the human accepted it.
    assert!(said.contains("not checked") && !said.contains("You accepted"), "{said}");
    let line = json!({"id": "RP-3", "path": "factory/spaces/default/rules.md", "level": "space", "why": "It held.",
        "rule": "Be short.", "layer": "build", "carried": {"run": "main/shop", "rule": "P-2"}, "carried_as": "accepted",
        "session": SESSION, "old_sha256": "", "new_sha256": bf::util::sha256_hex(b"- Be short.\n"), "new": "- Be short.\n"});
    bf::context::record::append_many_at(&r.fx.project(), place, vec![("rulefile.proposed".into(), line)]).unwrap();
    let said = words_of(&r.row("RP-3").unwrap());
    assert!(said.contains("You accepted it") && said.contains("P-2"), "{said}");
}

#[test]
fn a_proposed_rule_goes_on_with_no_list_that_turns_it_around() {
    let r = rules();
    let never = "# Rules\n\nNever do these:\n\n- Push on a Friday.\n";
    r.write("CLAUDE.md", never);
    r.fx.commit_all("never");
    crate::rule_judge::install_judge(&r);
    r.starts();
    propose(&r, "factory", RULE);
    let said = words_of(&r.row("RP-1").unwrap());
    assert!(said.contains("at the end of CLAUDE.md, under the heading \"Added rules\""), "{said}");
    r.fx.human("Yes, make that a rule.");
    let t = token(&ask(&r, &["--proposal", "RP-1"], "make that a rule"));
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    assert_eq!(r.read("CLAUDE.md"), format!("{never}\n# Added rules\n\n- {RULE}\n"));
    assert!(r.row("RP-1").is_none());
}

#[test]
fn a_rule_from_standard_input_keeps_its_signs_and_a_link_takes_none() {
    let r = rules();
    let away = tempfile::tempdir().unwrap();
    fs::write(away.path().join("far.md"), "Far.\n").unwrap();
    fs::create_dir_all(r.path(".claude/rules")).unwrap();
    std::os::unix::fs::symlink(away.path().join("far.md"), r.path(".claude/rules/far.md")).unwrap();
    r.starts();
    let rule = "Don't run `make $TARGET` twice.";
    let o = r.fx.bf_stdin(&r.fx.root, &args("factory", "-"), rule);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.lines("rulefile.proposed")[0]["rule"], rule);
    let to_link = [args("factory", RULE), vec!["--file", ".claude/rules/far.md"]].concat();
    let text = no(r.fx.bf(&to_link));
    assert!(text.contains("does not write through"), "{text}");
    assert_eq!(r.lines("rulefile.proposed").len(), 1);
}
