//! The rule file of a space, `rules.md` in the folder of the space: it is kept as every other rule file is, and the
//! files that an earlier engine kept in the folder `rules/` beside it are none.

use crate::common;
use crate::rule_files::{rules, Rules};
use crate::rule_judge::{ask, asked, give, install_judge, judged, no, the_judge_says_asked, token, JUDGE};
use crate::rule_sync::{net, own_lines};
use common::*;
use serde_json::json;
use std::fs;

const RULES: &str = "factory/spaces/default/rules.md";
const SIDE: &str = "factory/spaces/side/rules.md";
const OLD: &str = "factory/spaces/default/rules/team.md";
const TEXT: &str = "# Rules\n\n- Write short sentences.\n";
const WORDS: &str = "In this space, write short sentences.";

/// A rule file of the default space that the human asked for.
fn accept(r: &Rules) {
    r.fx.human(WORDS);
    r.write(RULES, TEXT);
    the_judge_says_asked(r, RULES, WORDS);
}

/// Propose for the space of its rule file, and else for the factory.
fn propose(r: &Rules, file: &str, rule: &str) -> Out {
    let space = file.strip_prefix("factory/spaces/").and_then(|f| f.strip_suffix("/rules.md"));
    let space = space.map(|name| ["space", "--space", name]);
    let to = space.unwrap_or(["factory", "--file", file]);
    let args = ["--text", rule, "--why", "It helps.", "--json"];
    r.fx.bf(&[&["rule", "propose", "--level"][..], &to, &args].concat())
}

/// The human makes the space `side`.
fn make_side(r: &Rules) {
    says(r, "Make a space named side.", &["space", "new", "side"]);
}

/// Propose a step in the rules of the default space.
fn step(r: &Rules, args: &[&str]) -> Out {
    let to = ["rule", "propose", "--level", "space", "--space", "default", "--why", "It helps.", "--json"];
    r.fx.bf(&[&to[..], args].concat())
}

fn id_of(o: &Out) -> String {
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["id"].as_str().unwrap().to_string()
}

/// The human asks for a proposal, and the judge finds that they do.
fn in_force(r: &Rules, id: &str, path: &str, words: &str) {
    r.fx.human(words);
    let o = give(r, JUDGE, &token(&ask(r, &["--proposal", id], words)), &asked(path));
    assert_eq!(o.code, 0, "{}", o.all());
}

fn what(r: &Rules, id: &str) -> String {
    r.row(id).unwrap()["what"].as_str().unwrap().to_string()
}

#[test]
fn an_unasked_edit_of_a_spaces_rules_goes_back_and_waits() {
    let r = judged();
    // A new file, an edit and a deletion.
    r.write(RULES, TEXT);
    r.ends();
    assert!(!r.path(RULES).exists());
    let line = r.lines("rulefile.proposed").remove(0);
    assert_eq!((&line["path"], &line["new"]), (&json!(RULES), &json!(TEXT)));
    let row = r.row("RP-1").unwrap();
    assert!(row["what"].as_str().unwrap().contains(RULES), "{row}");
    r.starts();
    accept(&r);
    assert!(r.ends().is_null());
    assert_eq!(r.accepted(RULES).as_deref(), Some(TEXT));
    r.starts();
    r.write(RULES, "Do as you like.\n");
    r.ends();
    assert_eq!(r.read(RULES), TEXT);
    r.starts();
    fs::remove_file(r.path(RULES)).unwrap();
    r.ends();
    assert_eq!(r.read(RULES), TEXT);
}

#[test]
fn a_spaces_rules_changed_by_hand_are_shown_and_not_accepted() {
    let r = judged();
    r.by_hand(RULES, TEXT);
    assert!(r.row("RC-").unwrap()["what"].as_str().unwrap().contains(RULES));
    assert!(r.lines("rulefile.accepted").iter().all(|e| e["path"] != RULES));
    r.ends();
    assert_eq!(r.read(RULES), TEXT);
}

#[test]
fn the_old_folder_of_rules_is_left_alone() {
    let r = rules();
    r.write(OLD, "Never push.\n");
    r.starts();
    r.write(OLD, "Always push.\n");
    r.write("factory/spaces/default/rules/rules.md", "More.\n");
    assert!(r.ends().is_null());
    assert_eq!(r.read(OLD), "Always push.\n");
    for kind in ["rulefile.accepted", "rulefile.proposed"] {
        let folder = "factory/spaces/default/rules/";
        assert!(r.lines(kind).iter().all(|e| !e["path"].as_str().unwrap().starts_with(folder)), "{kind}");
    }
    // The same words there are no rule in force.
    assert_eq!(propose(&r, "CLAUDE.md", "Always push.").code, 0);
    assert_eq!(propose(&r, OLD, "Be kind to all.").code, 2);
    // Neither are they for the space itself.
    assert_eq!(propose(&r, RULES, "Always push.").code, 0);
}

#[test]
fn the_commands_that_look_after_a_spaces_files_leave_its_rules_alone() {
    let r = judged();
    accept(&r);
    r.fx.must(&["doctor"]);
    r.fx.must(&["space", "show", "default"]);
    assert_eq!(r.read(RULES), TEXT);
    r.write(RULES, "By hand.\n");
    r.fx.must(&["doctor"]);
    r.fx.must(&["space", "show", "default"]);
    assert_eq!(r.read(RULES), "By hand.\n");
    assert!(r.lines("space.edit.put_back").is_empty());
}

#[test]
fn a_new_space_has_no_rules() {
    let r = judged();
    accept(&r);
    let quote = "Make a space named side.";
    r.fx.human(quote);
    r.fx.must(&["space", "new", "side", "--quote", quote]);
    assert!(r.ends().is_null());
    assert!(!r.path(SIDE).exists());
    assert!(r.lines("rulefile.accepted").iter().all(|e| e["path"] != SIDE));
    // The first text there is a change as any other.
    r.starts();
    r.write(SIDE, TEXT);
    r.ends();
    assert!(!r.path(SIDE).exists());
}

/// A rule of one space is in force in no other one, and not for the whole factory. One of the factory is in force in all.
#[test]
fn a_rule_of_a_space_is_in_force_there_alone() {
    let r = judged();
    accept(&r);
    let rule = "Write short sentences.";
    assert_eq!(propose(&r, RULES, rule).code, 2);
    says(&r, "Make a space named side.", &["space", "new", "side"]);
    let mut ids = Vec::new();
    for file in [SIDE, "CLAUDE.md"] {
        let o = propose(&r, file, rule);
        assert_eq!(o.code, 0, "{file}: {}", o.all());
        ids.push(o.json()["id"].as_str().unwrap().to_string());
    }
    for id in &ids {
        assert!(r.row(id).is_some(), "{id} waits");
    }
    assert_eq!(propose(&r, SIDE, "Be kind.").code, 2);
    // Once it is in force for the whole factory, the proposal for one space waits no more.
    let words = "Write short sentences everywhere.";
    r.fx.human(words);
    let t = token(&ask(&r, &["--proposal", &ids[1]], words));
    let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(ids.iter().all(|id| r.row(id).is_none()));
}

#[test]
fn a_sync_carries_the_accepted_rules_of_a_space_and_no_others() {
    let n = net();
    install_judge(&n.r);
    n.r.write(RULES, TEXT);
    let held = n.sync();
    assert_eq!(held["rules_held"], json!([RULES]));
    assert!(!n.elsewhere().join(RULES).exists());
    accept(&n.r);
    n.sync();
    assert_eq!(fs::read_to_string(n.elsewhere().join(RULES)).unwrap(), TEXT);
    // The text that came is the accepted one on the other machine too, where an edit of it goes back.
    n.hook_there("prompt", "0b6f1c3e-dddd-eeee-ffff-1234567890ab");
    fs::write(n.elsewhere().join(RULES), "Other.\n").unwrap();
    n.hook_there("stop", "0b6f1c3e-dddd-eeee-ffff-1234567890ab");
    assert_eq!(fs::read_to_string(n.elsewhere().join(RULES)).unwrap(), TEXT);
}

#[test]
fn rules_of_a_space_that_a_sync_brings_unaccepted_become_a_proposal() {
    let n = net();
    let dir = n.elsewhere();
    fs::create_dir_all(dir.join("factory/spaces/default")).unwrap();
    n.pushed_elsewhere(RULES, TEXT);
    n.sync();
    assert!(!n.r.path(RULES).exists());
    let line = n.r.lines("rulefile.proposed").pop().unwrap();
    assert_eq!((&line["path"], &line["new"]), (&json!(RULES), &json!(TEXT)));
}

const HEADING: &str = "## The rules of the space ";
const HOLDS: &str = "the rule of the space holds";

const MAKER: &str = "0b6f1c3e-7777-bbbb-cccc-1234567890ab";

/// A command on words that the human types in a session of its own, so that the intent in hand stays the same.
fn says(r: &Rules, words: &str, args: &[&str]) {
    let tr = r.fx.transcript_root().join("maker.jsonl");
    let typed = json!({"type": "user", "message": {"role": "user", "content": words}});
    let before = fs::read_to_string(&tr).unwrap_or_default();
    fs::write(&tr, format!("{before}{typed}\n")).unwrap();
    let payload = json!({"session_id": MAKER, "transcript_path": tr.to_string_lossy(),
        "cwd": r.fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": words});
    let o = r.fx.bf_stdin(&r.fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let all = [args, &["--quote", words][..]].concat();
    let o = r.fx.bf_env(&r.fx.root, &all, "", &[("BF_SESSION", MAKER)]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The space `side` with the intent `other` in it.
fn two_spaces(r: &Rules) {
    says(r, "Make a space named side.", &["space", "new", "side"]);
    says(r, "Start other in the space side.", &["--space", "side", "intent", "new", "other"]);
}

fn job(r: &Rules, space: &str, intent: &str) {
    let p = bf::store::Project::discover_in(&r.fx.root, space, intent).unwrap();
    let dir = p.layout.jobs_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("j"), "# Job\nfor: builder\nstate: open\n\nDo it.\n").unwrap();
}

#[test]
fn a_spaces_rules_reach_the_sessions_of_its_intents_and_no_others() {
    let r = judged();
    r.write("factory/policy.md", "# Policy\n\nAsk before a release.\n\n## The way of building\n\nIn small steps.\n");
    accept(&r);
    two_spaces(&r);
    job(&r, "default", "first");
    job(&r, "side", "other");
    let first = ["--space", "default", "--intent", "first"];
    let other = ["--space", "side", "--intent", "other"];
    for command in [&["next"][..], &["job", "show", "j"]] {
        let said = r.fx.must(&[command, &first].concat()).stdout;
        assert_eq!(said.matches(HEADING).count(), 1, "{said}");
        assert_eq!(said.matches("- Write short sentences.").count(), 1, "{said}");
        assert_eq!(said.matches(HOLDS).count(), 1, "{said}");
        let at = |part: &str| said.find(part).unwrap_or_else(|| panic!("{part}: {said}"));
        assert!(at("## The way of building") < at("## The rules of the space default"), "{said}");
        let v = r.fx.must(&[command, &first, &["--json"]].concat()).json();
        assert!(v["space_rules"].as_str().unwrap().contains("- Write short sentences."), "{v}");
        let said = r.fx.must(&[command, &other].concat()).stdout;
        assert!(!said.contains(HEADING) && !said.contains("short sentences"), "{said}");
        let v = r.fx.must(&[command, &other, &["--json"]].concat()).json();
        assert!(v["space_rules"].is_null(), "{v}");
    }
}

#[test]
fn an_edit_that_nobody_accepted_is_not_printed() {
    let r = judged();
    r.write(RULES, "Do as you like.\n");
    assert!(!r.fx.must(&["next"]).stdout.contains(HEADING));
    accept(&r);
    r.write(RULES, "Do as you like.\n");
    let said = r.fx.must(&["next"]).stdout;
    assert!(said.contains("- Write short sentences.") && !said.contains("Do as you like."), "{said}");
}

#[test]
fn a_machine_without_the_key_prints_the_accepted_rules_and_claims_nothing() {
    let n = net();
    install_judge(&n.r);
    accept(&n.r);
    job(&n.r, "default", "first");
    n.sync();
    let claim = "The human accepted these rules";
    let said = n.r.fx.must(&["next"]).stdout;
    assert!(said.contains(claim), "{said}");
    fs::write(n.elsewhere().join(RULES), "Do as you like.\n").unwrap();
    for command in [&["next"][..], &["job", "show", "j"]] {
        let o = n.there(&[command, &["--intent", "first"]].concat(), "");
        assert_eq!(o.code, 0, "{}", o.all());
        for part in ["- Write short sentences.", "as the log here holds them", "nothing was checked here", HOLDS] {
            assert!(o.stdout.contains(part), "{part}: {}", o.stdout);
        }
        assert!(!o.stdout.contains(claim), "{}", o.stdout);
        assert!(!o.stdout.contains("Do as you like."), "{}", o.stdout);
    }
}

#[test]
fn the_rules_of_an_archived_space_reach_nobody_until_it_is_back() {
    let r = judged();
    two_spaces(&r);
    job(&r, "side", "other");
    let words = "In the space side, write short sentences.";
    r.fx.human(words);
    r.write(SIDE, TEXT);
    the_judge_says_asked(&r, SIDE, words);
    let show = || r.fx.must(&["job", "show", "j", "--space", "side", "--intent", "other"]).stdout;
    assert!(show().contains(HEADING));
    says(&r, "Archive the intent other.", &["intent", "archive", "other"]);
    says(&r, "Archive the space side.", &["space", "archive", "side"]);
    assert!(!show().contains(HEADING));
    assert_eq!(r.accepted(SIDE).as_deref(), Some(TEXT));
    says(&r, "Bring back the space side.", &["space", "unarchive", "side"]);
    assert!(show().contains("- Write short sentences."));
}

/// Only the sessions that work in the space hear that its rules changed. The others hear of the factory's rules alone.
#[test]
fn a_change_of_a_spaces_rules_is_told_to_the_sessions_of_that_space() {
    let r = judged();
    two_spaces(&r);
    let p = r.fx.project();
    let sessions = ["11111111-aaaa-bbbb-cccc-000000000001", "11111111-aaaa-bbbb-cccc-000000000002"];
    for (session, space, intent) in [(sessions[0], "default", "first"), (sessions[1], "side", "other")] {
        r.hook("start", session, &[]);
        bf::session::files::update(&p, session, |f| {
            (f.space, f.intent) = (Some(space.into()), Some(intent.into()));
            Ok(())
        })
        .unwrap();
    }
    accept(&r);
    let tool = |session: &str| {
        let call = json!({"tool_name": "Read", "session_id": session,
            "tool_input": {"file_path": "README.md"}, "cwd": r.fx.root.to_string_lossy()});
        r.fx.bf_stdin(&r.fx.root, &["guard"], &call.to_string()).stdout
    };
    assert!(tool(sessions[0]).contains(&format!("The rules changed: {RULES}.")));
    assert!(!tool(sessions[1]).contains("The rules changed"));
    assert!(r.hook("prompt", sessions[1], &[]).is_null());
    // Beside a change of the factory's rules, the other space's file is left out.
    let words = "Write short sentences everywhere, and be brave in this space.";
    r.fx.human(words);
    for (path, text) in [("CLAUDE.md", "# Rules\n\nWrite short sentences.\n"), (RULES, "Be brave.\n")] {
        r.write(path, text);
        the_judge_says_asked(&r, path, words);
    }
    let said = tool(sessions[1]);
    assert!(said.contains("The rules changed: CLAUDE.md."), "{said}");
    let said = tool(sessions[0]);
    assert!(said.contains("CLAUDE.md") && said.contains(RULES), "{said}");
}

#[test]
fn a_rule_for_a_space_that_does_not_exist_is_refused() {
    let r = judged();
    let o = propose(&r, "factory/spaces/nowhere/rules.md", "Be kind to all.");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("there is no space nowhere"), "{}", o.all());
    assert!(r.lines("rulefile.proposed").is_empty());
}

/// The human asks for a line of the policy that names more rule files. Files that were rule files before are not
/// accepted with it, whatever folder or file the line names.
#[test]
fn a_line_of_the_policy_accepts_no_rule_file_that_was_one_before() {
    let settings = "factory/spaces/default/policy.toml";
    let style = ".claude/rules/style.md";
    for named in ["factory", "factory/spaces", RULES, settings, ".claude", style] {
        let r = judged();
        r.ends();
        r.write(RULES, "Do as you like.\n");
        r.write(settings, "[human]\nname_same_wait = true\n");
        r.write(style, "Long lines.\n");
        r.starts();
        let waits = || {
            let rows = r.list();
            let rows = rows.iter().filter(|x| x["id"].as_str().unwrap().starts_with("RC-"));
            rows.count()
        };
        assert_eq!(waits(), 3, "{named}");
        let words = "Name more rule files in the policy.";
        r.fx.human(words);
        let policy = format!("rules: {named}, docs\n\n# Policy\n\nAsk before a release.\n");
        r.write("docs/a.md", "One.\n");
        r.write("factory/policy.md", &policy);
        the_judge_says_asked(&r, "factory/policy.md", words);
        r.ends();
        r.starts();
        for path in [RULES, settings, style] {
            let lines = r.lines("rulefile.accepted");
            assert!(lines.iter().all(|e| e["path"] != path), "{named}: {path}");
        }
        assert_eq!(waits(), 3, "{named}");
        // What the line newly names has its first sight.
        assert_eq!(r.accepted("docs/a.md").as_deref(), Some("One.\n"), "{named}");
        let next = r.fx.must(&["next", "--json"]).json();
        assert!(next["space_rules"].is_null(), "{named}: {next}");
    }
}

#[test]
fn a_space_that_is_a_link_to_an_empty_folder_shows_no_file_that_is_not_there() {
    let r = judged();
    r.ends();
    let away = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(away.path(), r.path("factory/spaces/side")).unwrap();
    r.starts();
    assert!(r.row("RC-").is_none(), "{:?}", r.list());
    r.ends();
    // A file behind the link is one, and nobody accepted it.
    fs::write(away.path().join("rules.md"), TEXT).unwrap();
    r.starts();
    assert!(r.row("RC-").unwrap()["what"].as_str().unwrap().contains(SIDE));
}

#[test]
fn a_rule_is_proposed_for_a_space_and_the_list_names_the_space() {
    let r = judged();
    make_side(&r);
    let id = id_of(&propose(&r, SIDE, "Ask first."));
    assert!(!r.path(SIDE).exists());
    let line = r.lines("rulefile.proposed").pop().unwrap();
    assert_eq!((&line["path"], &line["level"]), (&json!(SIDE), &json!("space")));
    let said = what(&r, &id);
    assert!(said.contains("the space side") && said.contains(SIDE), "{said}");
    in_force(&r, &id, SIDE, "In side, ask first.");
    assert_eq!(r.read(SIDE), "# Added rules\n\n- Ask first.\n");
    assert!(!r.path(RULES).exists());
    // A change that went back names the space as well.
    r.starts();
    r.write(SIDE, "Never ask.\n");
    r.ends();
    let said = what(&r, "RP-");
    assert!(said.contains("the rules of the space side"), "{said}");
}

#[test]
fn the_file_of_a_space_is_named_by_its_space_alone() {
    let r = judged();
    let to = |more: &[&str]| {
        let args = ["rule", "propose", "--text", "Ask first.", "--why", "It helps."];
        no(r.fx.bf(&[&args[..], more].concat()))
    };
    let text = to(&["--level", "space", "--file", "CLAUDE.md"]);
    assert!(text.contains("Leave `--file` out"), "{text}");
    let text = to(&["--level", "factory", "--file", RULES]);
    assert!(text.contains("--level space --space default"), "{text}");
    to(&["--level", "space", "--space", "nowhere"]);
    assert!(r.lines("rulefile.proposed").is_empty());
    // A session that works in no space has to name one.
    let args = ["rule", "propose", "--level", "space", "--text", "Ask first.", "--why", "It helps."];
    let untied = [("BF_SESSION", "33333333-aaaa-bbbb-cccc-1234567890ab")];
    let text = no(r.fx.bf_env(&r.fx.root, &args, "", &untied));
    assert!(text.contains("--space"), "{text}");
    let named = [&args[..], &["--space", "default"]].concat();
    assert_eq!(r.fx.bf_env(&r.fx.root, &named, "", &untied).code, 0);
}

const CLAUDE: &str = "# Rules\n\nBe kind.\n";
const SEVERAL: &str = "# Rules\n\n- Write short sentences.\n- Test each\n  change.\n\n## On Fridays\n\n- Push nothing.\n";

fn several() -> Rules {
    let r = judged();
    r.fx.human(WORDS);
    r.write(RULES, SEVERAL);
    the_judge_says_asked(&r, RULES, WORDS);
    r
}

#[test]
fn a_rule_that_stands_in_a_space_is_changed_only_when_the_human_asks() {
    let r = several();
    let args = ["--change", "Test each change.", "--text", "Test each change twice."];
    let id = id_of(&step(&r, &args));
    assert_eq!(r.read(RULES), SEVERAL);
    let row = r.row(&id).unwrap();
    assert_eq!((&row["was"], &row["now"]), (&json!("Test each change."), &json!("Test each change twice.")));
    let said = what(&r, &id);
    assert!(said.contains("the space default") && said.contains("not in force"), "{said}");
    assert_eq!(step(&r, &args).json()["known"], true);
    // Another rule comes into force meanwhile, and the change leaves it alone.
    let other = id_of(&propose(&r, RULES, "Be kind to all."));
    in_force(&r, &other, RULES, "Be kind to all in this space.");
    in_force(&r, &id, RULES, "Test each change twice from now on.");
    let new = SEVERAL.replace("Test each\n  change.", "Test each change twice.");
    assert_eq!(r.read(RULES), format!("{new}\n# Added rules\n\n- Be kind to all.\n"));
    assert!(r.row("RP-").is_none());
}

#[test]
fn a_rule_that_stands_in_a_space_is_taken_out_only_when_the_human_asks() {
    let r = several();
    let id = id_of(&step(&r, &["--remove", "Push nothing."]));
    let said = what(&r, &id);
    assert!(said.contains("still holds") && said.contains("\"Rules > On Fridays\""), "{said}");
    // "Keep" and "drop" can mean the rule or the proposal, so they close nothing. A plain no does, and only newer words ask for it.
    r.shows_the_list();
    for words in ["Keep", "Drop"] {
        let text = no(r.word(&format!("{words} {id}."), &["--decline", &id]));
        assert!(text.contains(&format!("Yes to {id}")) && text.contains("the rule or the proposal"), "{text}");
    }
    assert!(r.row(&id).is_some());
    assert_eq!(r.word(&format!("I do not want {id}."), &["--decline", &id]).code, 0);
    assert_eq!(r.accepted(RULES).as_deref(), Some(SEVERAL));
    assert_eq!(step(&r, &["--remove", "- Push nothing."]).json()["closed"], true);
    in_force(&r, &id, RULES, "Take the rule about Fridays out.");
    let left = SEVERAL.replace("- Push nothing.\n", "");
    assert_eq!(r.read(RULES), left);
    assert_eq!(r.accepted(RULES), Some(left));
}

#[test]
fn an_edit_that_only_takes_lines_out_is_answered_like_a_rule_to_take_out() {
    let fewer = SEVERAL.replace("- Push nothing.\n", "");
    let other = SEVERAL.replace("- Push nothing.\n", "- Push little.\n");
    for (new, takes_out) in [(fewer, true), (other, false)] {
        let r = several();
        r.starts();
        r.write(RULES, &new);
        r.ends();
        let id = r.row("RP-").unwrap()["id"].as_str().unwrap().to_string();
        let said = what(&r, &id);
        assert_eq!(said.contains("the rule or the proposal"), takes_out, "{said}");
        r.shows_the_list();
        if takes_out {
            for words in ["Drop ID.", "Keep ID.", "I do not want the rule ID any more."] {
                let words = words.replace("ID", &id);
                no(r.word(&words, &["--decline", &id]));
            }
            assert!(r.row(&id).is_some());
        }
        let words = format!("I do not want {id}.");
        assert_eq!(r.word(&words, &["--decline", &id]).code, 0);
        assert_eq!(r.accepted(RULES).as_deref(), Some(SEVERAL));
    }
    // So is a file that was taken away.
    let r = judged();
    r.starts();
    fs::remove_file(r.path("CLAUDE.md")).unwrap();
    r.ends();
    let said = what(&r, "RP-1");
    assert!(said.contains("the rule or the proposal"), "{said}");
}

#[test]
fn a_step_whose_rule_went_another_way_says_so_until_it_is_closed() {
    let r = several();
    let change = id_of(&step(&r, &["--change", "Push nothing.", "--text", "Push little."]));
    let remove = id_of(&step(&r, &["--remove", "Push nothing."]));
    in_force(&r, &remove, RULES, "Take the rule about Fridays out.");
    // What was asked for is done, and the other one says why it cannot be made.
    assert!(r.row(&remove).is_none());
    let said = what(&r, &change);
    assert!(said.contains("can no longer be made") && said.contains("Push nothing."), "{said}");
    let words = "Push little on Fridays.";
    r.fx.human(words);
    let text = no(ask(&r, &["--proposal", &change], words));
    assert!(text.contains("Propose it again"), "{text}");
    // It can no longer be asked for, so a Keep closes it like any other word that does.
    r.shows_the_list();
    assert_eq!(r.word(&format!("Keep {change}."), &["--keep", &change]).code, 0);
    assert!(r.row(&change).is_none());
}

#[test]
fn a_step_whose_rule_went_another_way_is_closed_by_a_plain_no_and_by_a_list_that_was_seen() {
    for (words, flag) in [("I do not want ID.", Some("--decline")), ("I saw the list.", None)] {
        let r = several();
        let change = id_of(&step(&r, &["--change", "Push nothing.", "--text", "Push little."]));
        let remove = id_of(&step(&r, &["--remove", "Push nothing."]));
        in_force(&r, &remove, RULES, "Take the rule about Fridays out.");
        r.shows_the_list();
        let words = words.replace("ID", &change);
        let o = match flag {
            Some(flag) => r.word(&words, &[flag, &change]),
            None => r.word(&words, &["--seen"]),
        };
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        assert!(r.row(&change).is_none(), "{words}");
    }
}

#[test]
fn a_rule_to_take_out_that_was_reworded_first_is_told_and_one_that_went_is_not() {
    for (new, told) in [("- Push little.\n", true), ("", false)] {
        let r = several();
        let id = id_of(&step(&r, &["--remove", "Push nothing."]));
        let words = "Change the rule about Fridays.";
        r.starts();
        r.fx.human(words);
        r.write(RULES, &SEVERAL.replace("- Push nothing.\n", new));
        the_judge_says_asked(&r, RULES, words);
        assert_eq!(r.row(&id).is_some(), told, "{new}");
        if told {
            assert!(what(&r, &id).contains("can no longer be made"), "{}", what(&r, &id));
            // For the rule as it stands now it is proposed again.
            let again = id_of(&step(&r, &["--remove", "Push little."]));
            in_force(&r, &again, RULES, "Take the rule about Fridays out.");
            assert!(what(&r, &id).contains("can no longer be made"));
        }
    }
}

/// The heading that the engine put above the rule stays in the file, and nothing is printed for it.
#[test]
fn a_space_whose_only_rule_was_taken_out_prints_none() {
    let r = judged();
    let id = id_of(&propose(&r, RULES, "Ask first."));
    in_force(&r, &id, RULES, "In this space, ask first.");
    assert!(r.fx.must(&["next"]).stdout.contains(HEADING));
    let id = id_of(&step(&r, &["--remove", "Ask first."]));
    in_force(&r, &id, RULES, "Take the rule about asking out.");
    let said = r.fx.must(&["next"]).stdout;
    assert!(!said.contains(HEADING), "{said}");
    assert!(r.fx.must(&["next", "--json"]).json()["space_rules"].is_null());
    // The next rule goes under the same heading.
    let id = id_of(&propose(&r, RULES, "Be brief."));
    in_force(&r, &id, RULES, "In this space, be brief.");
    assert_eq!(r.read(RULES), "# Added rules\n\n- Be brief.\n");
}

/// A change whose new words came into force another way is done, also when the old ones were back in between.
#[test]
fn an_overtaken_change_is_done_once_its_own_words_are_in_force() {
    for between in [&["Push only fixes."][..], &["Push only fixes.", "Push nothing."]] {
        let r = several();
        let id = id_of(&step(&r, &["--change", "Push nothing.", "--text", "Push little."]));
        let reword = |rule: &str, told: bool| {
            let words = format!("On Fridays: {rule}");
            r.starts();
            r.fx.human(&words);
            r.write(RULES, &SEVERAL.replace("Push nothing.", rule));
            the_judge_says_asked(&r, RULES, &words);
            assert_eq!(r.row(&id).is_some(), told, "{between:?}: {rule}");
        };
        for rule in between {
            reword(rule, *rule != "Push nothing.");
        }
        reword("Push little.", false);
        reword("Push only fixes.", false);
    }
}

/// The human's own edit in the rules of an archived space: it stays in the file, and nothing accepts it.
#[test]
fn an_edit_by_hand_in_an_archived_space_waits_until_the_space_is_back() {
    let r = judged();
    make_side(&r);
    let kept = id_of(&propose(&r, SIDE, "Be short."));
    in_force(&r, &kept, SIDE, "In side, be short.");
    let accepted = r.accepted(SIDE);
    let mine = "# Mine\n\n- Be loud.\n";
    r.by_hand(SIDE, mine);
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let words = "In side, be loud.";
    r.fx.human(words);
    let t = token(&ask(&r, &["--rule", SIDE], words));
    says(&r, "Archive the space side.", &["space", "archive", "side"]);
    assert!(r.row("RC-").is_none());
    // Neither the judge, who was asked before, nor a new ask, nor a Keep accepts it.
    let text = no(give(&r, JUDGE, &t, &asked(SIDE)));
    assert!(text.contains("archived"), "{text}");
    no(ask(&r, &["--rule", SIDE], words));
    let keep = format!("I approve the change of {SIDE}.");
    assert_ne!(r.word(&keep, &["--keep", &id]).code, 0);
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    r.ends();
    r.starts();
    assert_eq!((r.accepted(SIDE), r.read(SIDE)), (accepted, mine.to_string()));
    says(&r, "Bring back the space side.", &["space", "unarchive", "side"]);
    assert_eq!(r.row("RC-").unwrap()["id"], json!(id));
    r.shows_the_list();
    let o = r.word(&keep, &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.accepted(SIDE).as_deref(), Some(mine));
}

#[test]
fn a_step_that_cannot_be_made_by_itself_is_refused() {
    let r = several();
    for bad in [
        &["--remove", "Push something."][..],
        &["--remove", "Test each"],
        &["--remove", "On Fridays"],
        &["--change", "Push nothing.", "--text", "Push nothing."],
        &["--change", "Push nothing.", "--text", "Write short sentences."],
        &["--change", "Write short sentences.", "--text", "Never do these:"],
        &["--remove", "Push nothing.", "--from-run", "x/one", "--old-id", "P-1"],
        &["--change", "-", "--text", "-"],
    ] {
        no(step(&r, bad));
    }
    assert!(r.lines("rulefile.proposed").is_empty());
    // A part of the old words is another rule.
    let id = id_of(&step(&r, &["--change", "Write short sentences.", "--text", "Write."]));
    assert!(r.row(&id).is_some());
    // The whole text of the file is the way for everything else.
    let to = ["rule", "propose", "--level", "space", "--why", "It helps.", "--new", "-", "--json"];
    let new = SEVERAL.replace("On Fridays", "On Mondays");
    let id = id_of(&r.fx.bf_stdin(&r.fx.root, &to, &new));
    assert!(what(&r, &id).contains("A new text of"), "{}", what(&r, &id));
}

#[test]
fn an_archived_space_takes_no_proposal_and_its_own_come_back_with_it() {
    let r = judged();
    make_side(&r);
    let kept = id_of(&propose(&r, SIDE, "Be short."));
    in_force(&r, &kept, SIDE, "In side, be short.");
    let id = id_of(&propose(&r, SIDE, "Ask first."));
    assert!(r.row(&id).is_some());
    let archive = "Archive the space side.";
    r.fx.human(archive);
    r.fx.must(&["space", "archive", "side", "--quote", archive]);
    assert!(r.row(&id).is_none());
    let text = no(propose(&r, SIDE, "Be loud."));
    assert!(text.contains("archived"), "{text}");
    let words = "In side, ask first.";
    r.fx.human(words);
    let text = no(ask(&r, &["--proposal", &id], words));
    assert!(text.contains("archived"), "{text}");
    // A list that did not show it closes nothing of it, and its accepted rules stay.
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    assert_eq!(r.accepted(SIDE).as_deref(), Some("# Added rules\n\n- Be short.\n"));
    let back = "Unarchive the space side.";
    r.fx.human(back);
    r.fx.must(&["space", "unarchive", "side", "--quote", back]);
    assert!(r.row(&id).is_some());
    in_force(&r, &id, SIDE, words);
}

#[test]
fn a_reader_proposes_a_step_in_a_spaces_rules_into_its_own_file() {
    let n = net();
    install_judge(&n.r);
    accept(&n.r);
    n.sync();
    let there = n.elsewhere();
    let args = ["rule", "propose", "--level", "space", "--space", "default", "--remove", "Write short sentences.",
        "--why", "It is known."];
    let o = n.there(&args, "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(n.there(&args, "").code, 0);
    let lines = own_lines(&there);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(fs::read_to_string(there.join(RULES)).unwrap(), TEXT);
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    n.sync();
    let said = n.r.row("from-").unwrap()["what"].as_str().unwrap().to_string();
    assert!(said.contains("not sealed") && said.contains("still holds"), "{said}");
}

#[test]
fn the_judge_is_not_asked_about_the_rules_of_a_space_that_does_not_exist() {
    let r = judged();
    r.fx.human(WORDS);
    let file = "factory/spaces/nowhere/rules.md";
    r.write(file, TEXT);
    let o = ask(&r, &["--rule", file], WORDS);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("there is no space nowhere"), "{}", o.all());
    assert!(r.lines("rulefile.asked").is_empty());
}

/// Outside the factory's folder too: what was a rule file under a folder that a line of the policy named once is not
/// accepted by a later line, whether that names the file, a folder above or below, or comes after one that names neither.
#[test]
fn a_file_under_a_folder_that_was_named_before_has_no_second_first_sight() {
    let cases: [&[&str]; 11] = [
        &["docs", "docs/sub/new.md"],
        &["docs", "docs/sub"],
        &["docs/sub", "docs"],
        &["docs, other", "docs/sub/new.md, other"],
        &["docs", "other", "docs/sub/new.md"],
        &["docs", "other", "docs"],
        // The same paths in other words.
        &["docs", "docs/."],
        &["docs", "docs/./sub/new.md"],
        &["docs/sub", "docs/sub/./new.md"],
        &["docs", "docs, docs//sub/new.md"],
        &["docs", ".//docs//sub/"],
    ];
    for named in cases {
        let r = judged();
        r.write("docs/sub/a.md", "One.\n");
        let new = "docs/sub/new.md";
        for (n, what) in named.iter().enumerate() {
            let words = format!("Name {what} in the policy, step {n}.");
            r.fx.human(&words);
            let policy = format!("rules: {what}\n\n# Policy\n\nAsk before a release.\n");
            r.write("factory/policy.md", &policy);
            the_judge_says_asked(&r, "factory/policy.md", &words);
            if n == 0 {
                assert_eq!(r.accepted("docs/sub/a.md").as_deref(), Some("One.\n"), "{named:?}");
                r.by_hand(new, "Do as you like.\n");
                assert!(r.row("RC-").is_some(), "{named:?}");
            }
        }
        r.ends();
        r.starts();
        let lines = r.lines("rulefile.accepted");
        assert!(lines.iter().all(|e| e["path"] != new), "{named:?}");
        let row = r.row("RC-").unwrap_or_else(|| panic!("{named:?}: it waits no more"));
        assert!(row["what"].as_str().unwrap().contains(new), "{named:?}: {row}");
    }
}

#[test]
fn a_rule_that_was_accepted_in_a_turn_and_undone_in_the_same_turn_comes_back() {
    for (path, before) in [(RULES, None), ("CLAUDE.md", Some(CLAUDE))] {
        for ended in [false, true] {
            let r = judged();
            r.starts();
            r.fx.human(WORDS);
            r.write(path, SEVERAL);
            the_judge_says_asked(&r, path, WORDS);
            if ended {
                r.ends();
                r.starts();
            }
            // The file is as it was before the human asked, and nobody asked for that.
            match before {
                Some(text) => r.write(path, text),
                None => fs::remove_file(r.path(path)).unwrap(),
            }
            let said = r.ends();
            assert!(said.to_string().contains("went back"), "{path} {ended}: {said}");
            assert_eq!(r.read(path), SEVERAL, "{path} {ended}");
            assert_eq!(r.accepted(path).as_deref(), Some(SEVERAL));
            let row = r.row("RP-").unwrap();
            assert_eq!((&row["was"], &row["now"]), (&json!(SEVERAL), &json!(before.unwrap_or("(no file)"))), "{row}");
            assert!(r.row("RC-").is_none());
        }
    }
}

#[test]
fn an_edit_by_hand_from_before_the_turn_stays_when_the_turn_changes_nothing() {
    let r = judged();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.starts();
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "By hand.\n");
    assert!(r.row("RP-").is_none() && r.row("RC-").is_some());
}
