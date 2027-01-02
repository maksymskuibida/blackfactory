//! The rule files and the sync: no rule change without a verdict goes to the remote, one that comes from there waits
//! as a proposal, and an accepted one travels. The other machine is a clone that holds no key.

use crate::common;
use crate::rule_files::{install, rules, shipped, Rules, OTHER, SESSION};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CLAUDE: &str = "# Rules\n\nBe kind.\n";
const BRAVE: &str = "# Rules\n\nBe brave.\n";

pub struct Net {
    pub r: Rules,
    tmp: tempfile::TempDir,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

/// A key machine whose rule files had their first sight, synced with a bare repository.
pub fn net() -> Net {
    let (fx, tmp) = kept_start("rule_sync::net", &|| {
        let n = net_of(rules());
        (n.r.fx, Some(n.tmp))
    });
    Net { _place: fx.place(), r: Rules { fx }, tmp: tmp.unwrap() }
}

fn net_of(r: Rules) -> Net {
    r.starts();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "bare.git"]);
    let bare = tmp.path().join("bare.git");
    let root = &r.fx.root;
    git(root, &["branch", "-M", "main"]);
    git(root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    r.fx.commit_all("all");
    git(root, &["push", "-q", "-u", "origin", "main"]);
    let n = Net { r, tmp, _place: None };
    n.sync();
    n
}

impl Net {
    pub fn sync(&self) -> Value {
        self.r.fx.must(&["sync", "--json"]).json()
    }
    fn at_remote(&self, rel: &str) -> String {
        let bare = self.tmp.path().join("bare.git");
        format!("{}\n", git(&bare, &["show", &format!("main:{rel}")]).trim_end())
    }
    /// A clone on another machine, brought up to date.
    pub fn elsewhere(&self) -> PathBuf {
        let dir = self.tmp.path().join("elsewhere");
        if !dir.exists() {
            git(self.tmp.path(), &["clone", "-q", "bare.git", "elsewhere"]);
        }
        git(&dir, &["pull", "-q", "--ff-only"]);
        dir
    }
    pub fn pushed_elsewhere(&self, rel: &str, text: &str) {
        let dir = self.elsewhere();
        fs::write(dir.join(rel), text).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "from elsewhere"]);
        git(&dir, &["push", "-q", "origin", "main"]);
    }
    /// A command of the clone, whose state folder holds no key.
    pub fn there(&self, args: &[&str], stdin: &str) -> Out {
        let state = self.tmp.path().join("no-key");
        fs::create_dir_all(&state).unwrap();
        let env = [("BF_STATE_HOME", state.to_str().unwrap())];
        self.r
            .fx
            .bf_env(&self.tmp.path().join("elsewhere"), args, stdin, &env)
    }
    pub fn hook_there(&self, event: &str, session: &str) -> Value {
        let dir = self.tmp.path().join("elsewhere");
        let payload = json!({"session_id": session, "cwd": dir.to_string_lossy()}).to_string();
        let o = self.there(&["hook", event], &payload);
        assert_eq!(o.code, 0, "{}", o.all());
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    /// The human keeps a change that was made outside a turn, which accepts it.
    fn accept(&self, rel: &str, text: &str) {
        self.r.by_hand(rel, text);
        let id = self.r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
        self.r.shows_the_list();
        let o = self.r.word(&format!("Keep {id}."), &["--keep", &id]);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

fn texts(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().filter_map(Value::as_str).collect()
}

#[test]
fn sync_carries_no_rule_change_without_a_verdict() {
    let n = net();
    // In the working tree: the file is left out and named, and the rest goes.
    n.r.write("CLAUDE.md", BRAVE);
    let records = n.r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n").unwrap();
    let said = n.sync();
    assert_eq!(texts(&said["rules_held"]), ["CLAUDE.md"]);
    assert_eq!(said["went"]["records"], 1);
    assert_eq!(n.at_remote("CLAUDE.md"), CLAUDE);
    assert_eq!(n.r.read("CLAUDE.md"), BRAVE);
    let shown = n.r.fx.must(&["sync"]).stdout;
    assert!(shown.contains("bf verdict ask --rule CLAUDE.md"), "{shown}");
    let check = n.r.fx.must(&["sync", "--check", "--json"]).json();
    assert!(texts(&check["uncommitted"]).is_empty(), "{check}");
    // A remote that moved stands in the way of nothing.
    n.pushed_elsewhere("app.txt", "app\n");
    assert_eq!(texts(&n.sync()["rules_held"]), ["CLAUDE.md"]);
    // In a commit of Claude's: a "no" before the push, with both ways on.
    git(&n.r.fx.root, &["commit", "-q", "-m", "Be brave", "--", "CLAUDE.md"]);
    let no = n.r.fx.bf(&["sync"]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert_four_parts(&no.all());
    for part in ["Be brave", "bf verdict ask --rule CLAUDE.md", "restore --source="] {
        assert!(no.all().contains(part), "{part}: {}", no.all());
    }
    assert_eq!(n.at_remote("CLAUDE.md"), CLAUDE);
    // The git command that the "no" names puts the accepted text back, and the next sync goes on.
    let all = no.all();
    let at = all.find("`git -C").unwrap() + 1;
    let command = &all[at..at + all[at..].find('`').unwrap()];
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c").arg(command);
    for who in ["AUTHOR", "COMMITTER"] {
        sh.env(format!("GIT_{who}_NAME"), "T");
        sh.env(format!("GIT_{who}_EMAIL"), "t@t");
    }
    let done = hermetic(sh).output().unwrap();
    let why = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{command}: {why}");
    n.sync();
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(n.at_remote("CLAUDE.md"), CLAUDE);
    // An accepted change goes.
    n.accept("CLAUDE.md", BRAVE);
    n.sync();
    assert_eq!(n.at_remote("CLAUDE.md"), BRAVE);
}

#[test]
fn an_update_of_the_harness_that_is_left_out_asks_for_nobody() {
    let at = ".claude/rules/factory.md";
    let r = rules();
    install(&r, "# The rules of an older engine\n");
    let n = net_of(r);
    install(&n.r, &shipped());
    let shown = n.r.fx.must(&["sync"]).stdout;
    assert!(shown.contains(&format!("Left out: {at}.")), "{shown}");
    assert!(shown.contains("takes it up by itself, and nobody has to do anything"), "{shown}");
    assert!(!shown.contains("bf verdict ask"), "{shown}");
    // What the line says is true: the next session takes it up, and the file goes.
    n.r.starts();
    n.r.ends();
    assert!(texts(&n.sync()["rules_held"]).is_empty());
    assert_eq!(n.at_remote(at), format!("{}\n", shipped().trim_end()));
    // The same file changed by hand asks for the human's words, as before.
    install(&n.r, &shipped());
    n.r.write(at, "# The human's own rules\n");
    let shown = n.r.fx.must(&["sync"]).stdout;
    assert!(shown.contains("bf verdict ask --rule"), "{shown}");
    assert!(!shown.contains("takes it up by itself"), "{shown}");
}

#[test]
fn the_way_of_building_is_not_held_by_the_sync() {
    let n = net();
    let text = "# Policy\n\nAsk before a release.\n\n## The way of building\n\nIn small steps.\n";
    n.r.write("factory/policy.md", text);
    assert!(texts(&n.sync()["rules_held"]).is_empty());
    assert_eq!(n.at_remote("factory/policy.md"), text);
}

#[test]
fn the_way_of_building_travels_beside_a_change_that_is_held() {
    let way = "## The way of building\n\nIn small steps.\n";
    let at = "factory/policy.md";
    // A project that has no policy yet.
    let r = rules();
    let _ = fs::remove_file(r.path(at));
    let n = net_of(r);
    let root = &n.r.fx.root;
    let held = |said: &Value| assert_eq!(texts(&said["rules_held"]), [at], "{said}");
    // A title and the section in one turn. Nothing of the title is accepted.
    let both = format!("# Policy\n\n{way}");
    n.r.write(at, &both);
    fs::write(root.join("note.txt"), "mine\n").unwrap();
    git(root, &["add", "note.txt"]);
    let check = n.r.fx.must(&["sync", "--check", "--json"]).json();
    assert_eq!(texts(&check["uncommitted"]), [at]);
    let said = n.sync();
    held(&said);
    assert_eq!(said["rules_part"], at);
    assert_eq!(n.at_remote(at), way);
    // The file here stays as it is, and what somebody staged was not taken along.
    assert_eq!(n.r.read(at), both);
    assert_eq!(git(root, &["diff", "--cached", "--name-only"]), "note.txt");
    git(root, &["rm", "-q", "-f", "note.txt"]);
    // A second sync has nothing more to carry.
    let before = git(root, &["rev-parse", "HEAD"]);
    let said = n.sync();
    held(&said);
    assert!(said["rules_part"].is_null(), "{said}");
    assert_eq!(git(root, &["rev-parse", "HEAD"]), before);
    let check = n.r.fx.must(&["sync", "--check", "--json"]).json();
    assert!(texts(&check["uncommitted"]).is_empty(), "{check}");

    // The end of the turn leaves here what the sync carried.
    n.r.ends();
    assert_eq!(n.r.read(at), way);

    // With an accepted text around it, and a remote that moved.
    let text = format!("# Policy\n\nAsk before a release.\n\n{way}");
    n.accept(at, &text);
    n.sync();
    assert_eq!(n.at_remote(at), text);
    n.pushed_elsewhere("app.txt", "app\n");
    n.r.write(at, &text.replace("Ask before", "Never ask before").replace("small", "big"));
    let said = n.sync();
    held(&said);
    assert_eq!(n.at_remote(at), text.replace("small", "big"));
    assert!(n.r.read(at).contains("Never ask before"));
    assert_eq!(n.at_remote("app.txt"), "app\n");
    let shown = n.r.fx.must(&["sync"]).stdout;
    assert!(shown.contains("Left out: factory/policy.md"), "{shown}");
}

#[test]
fn a_change_that_a_sync_brings_becomes_a_proposal() {
    let n = net();
    n.pushed_elsewhere("CLAUDE.md", BRAVE);
    let said = n.sync();
    assert_eq!(texts(&said["rules_back"]), ["CLAUDE.md"]);
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(n.r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    let row = n.r.row("RP-1").unwrap();
    assert_eq!((&row["was"], &row["now"]), (&json!(CLAUDE), &json!(BRAVE)));
    // The accepted text went back to the remote in the same sync, with the proposal in the log.
    assert_eq!(n.at_remote("CLAUDE.md"), CLAUDE);
    assert!(n
        .at_remote("factory/spaces/log/events.jsonl")
        .contains("rulefile.proposed"));
    // A plain pull goes the same way, at the start of the next turn.
    n.pushed_elsewhere("CLAUDE.md", "# Rules\n\nBe loud.\n");
    git(&n.r.fx.root, &["pull", "-q", "--ff-only"]);
    n.r.starts();
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
    assert!(n.r.row("RP-2").is_some());
    n.sync();
    // So does a builder's commit from a waiting branch, and the rest of that branch is taken in.
    let there = n.elsewhere();
    fs::write(there.join("CLAUDE.md"), "# Rules\n\nBe quick.\n").unwrap();
    let built = n.r.fx.project().records_dir().join("built.md");
    let built = built.strip_prefix(&n.r.fx.root).unwrap().to_str().unwrap();
    fs::create_dir_all(there.join(built).parent().unwrap()).unwrap();
    fs::write(there.join(built), "built\n").unwrap();
    git(&there, &["add", "-A"]);
    git(&there, &["commit", "-q", "-m", "a builder's work"]);
    let waits = "HEAD:refs/heads/bf-waiting/main/builder";
    git(&there, &["push", "-q", "origin", waits]);
    let said = n.sync();
    assert_eq!(texts(&said["rules_back"]), ["CLAUDE.md"], "{said}");
    let row = n.r.row("RP-3").unwrap();
    assert_eq!(row["now"], "# Rules\n\nBe quick.\n");
    for text in [n.r.read("CLAUDE.md"), n.at_remote("CLAUDE.md")] {
        assert_eq!(text, CLAUDE);
    }
    assert_eq!(n.at_remote(built), "built\n");
    assert_eq!(n.r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
}

#[test]
fn a_commit_made_here_between_turns_is_an_edit_by_hand() {
    let n = net();
    n.r.ends();
    n.r.write("CLAUDE.md", BRAVE);
    git(&n.r.fx.root, &["commit", "-q", "-m", "By hand", "--", "CLAUDE.md"]);
    // The remote moved, so the sync puts this commit on top before it says "no" to the push.
    n.pushed_elsewhere("app.txt", "app\n");
    assert_eq!(n.r.fx.bf(&["sync"]).code, 2);
    n.r.starts();
    n.r.ends();
    assert_eq!(n.r.read("CLAUDE.md"), BRAVE);
    assert!(n.r.row("RC-").is_some() && n.r.row("RP-").is_none());
}

#[test]
fn an_asked_change_is_accepted_and_travels() {
    let n = net();
    let there = n.elsewhere();
    n.hook_there("start", OTHER);
    crate::rule_judge::install_judge(&n.r);
    n.r.fx.human("Tell them to be brave, not kind.");
    n.r.write("CLAUDE.md", BRAVE);
    crate::rule_judge::the_judge_says_asked(&n.r, "CLAUDE.md", "be brave, not kind");
    n.sync();
    let tool = json!({"tool_name": "Read", "session_id": OTHER,
        "tool_input": {"file_path": "README.md"}, "cwd": there.to_string_lossy()});
    let hears = || n.there(&["guard"], &tool.to_string()).stdout;
    // Before the sync of that machine the session there hears nothing.
    assert!(!hears().contains("The rules changed"));
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(there.join("CLAUDE.md")).unwrap(), BRAVE);
    assert!(hears().contains("The rules changed: CLAUDE.md."));
    assert!(!hears().contains("The rules changed"));
}

#[test]
fn a_reader_takes_back_and_proposes() {
    let n = net();
    let there = n.elsewhere();
    let file = there.join("CLAUDE.md");
    n.hook_there("prompt", OTHER);
    fs::write(&file, BRAVE).unwrap();
    let said = n.hook_there("stop", OTHER);
    assert_eq!(fs::read_to_string(&file).unwrap(), CLAUDE);
    assert!(said["reason"].as_str().unwrap().contains("hand-back"), "{said}");
    // The same change again makes no second line.
    n.hook_there("prompt", OTHER);
    fs::write(&file, BRAVE).unwrap();
    n.hook_there("stop", OTHER);
    assert_eq!(own_lines(&there).len(), 1);
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    n.sync();
    let row = n.r.row("from-").unwrap();
    assert!(row["what"].as_str().unwrap().contains("not sealed"), "{row}");
    let keeps = "\nA no leaves the accepted text in CLAUDE.md.";
    assert!(row["what"].as_str().unwrap().ends_with(keeps), "{row}");
    assert_eq!((&row["was"], &row["now"]), (&json!(CLAUDE), &json!(BRAVE)));
    // The human's plain no closes it, and the accepted text stays.
    n.r.shows_the_list();
    let id = row["id"].as_str().unwrap();
    let o = n.r.word(&format!("I do not want {id}."), &["--decline", id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(n.r.row("from-").is_none());
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
}

#[test]
fn a_clone_whose_log_accepts_nothing_takes_nothing_back() {
    let r = rules();
    let tmp = tempfile::tempdir().unwrap();
    let from = r.fx.root.to_string_lossy().to_string();
    git(tmp.path(), &["clone", "-q", &from, "elsewhere"]);
    let n = Net { r, tmp, _place: None };
    n.hook_there("prompt", SESSION);
    let file = n.tmp.path().join("elsewhere/CLAUDE.md");
    fs::write(&file, BRAVE).unwrap();
    assert!(n.hook_there("stop", SESSION).is_null());
    assert_eq!(fs::read_to_string(&file).unwrap(), BRAVE);
}

pub fn own_lines(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut dirs = vec![root.join("factory")];
    while let Some(d) = dirs.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() {
                dirs.push(e.path());
            } else if d.ends_with("from") {
                let text = fs::read_to_string(e.path()).unwrap();
                out.extend(text.lines().map(str::to_string));
            }
        }
    }
    out
}

#[test]
fn the_sync_lets_no_link_and_no_file_without_a_text_go() {
    let n = net();
    n.r.write("more/rule.md", "Hidden.\n");
    n.r.write(".claude/rules/big.md", &"x".repeat(256 * 1024 + 1));
    std::os::unix::fs::symlink("../../more", n.r.path(".claude/rules/more")).unwrap();
    let said = n.sync();
    let held = [".claude/rules/big.md", ".claude/rules/more"];
    assert_eq!(texts(&said["rules_held"]), held);
    git(&n.r.fx.root, &["add", "-A"]);
    git(&n.r.fx.root, &["commit", "-q", "-m", "By git"]);
    let no = n.r.fx.bf(&["sync"]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(held.iter().all(|h| no.all().contains(h)), "{}", no.all());
}

#[test]
fn the_way_back_that_the_sync_names_keeps_the_way_of_building() {
    let n = net();
    let way = "## The way of building\n\nIn small steps.\n";
    n.r.write("factory/policy.md", &format!("# Policy\n\nRelease freely.\n\n{way}"));
    git(&n.r.fx.root, &["commit", "-q", "-m", "By git", "--", "factory/policy.md"]);
    let no = n.r.fx.bf(&["sync"]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(!n.at_remote("factory/policy.md").contains("freely"));
    assert!(!no.all().contains("restore --source"), "{}", no.all());
    assert!(no.all().contains("way of building"), "{}", no.all());
}

#[test]
fn a_change_that_two_readers_make_is_one_entry_and_closes_once() {
    let n = net();
    let there = n.elsewhere();
    for (session, clone) in [(OTHER, "a"), (SESSION, "b")] {
        fs::write(there.join(".bf/machine-id"), format!("{clone}\n")).unwrap_or_else(|_| {
            fs::create_dir_all(there.join(".bf")).unwrap();
            fs::write(there.join(".bf/machine-id"), format!("{clone}\n")).unwrap();
        });
        n.hook_there("prompt", session);
        fs::write(there.join("CLAUDE.md"), BRAVE).unwrap();
        n.hook_there("stop", session);
    }
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    n.sync();
    // The second reader saw no line of the first one: its line is copied under another name here.
    let own = n.r.fx.project().layout.workspace_git().join("from");
    let first = fs::read_dir(&own).unwrap().flatten().next().unwrap().path();
    fs::copy(&first, own.join("someone.else.jsonl")).unwrap();
    let rows = n.r.list().into_iter();
    let rows: Vec<Value> = rows
        .filter(|r| r["id"].as_str().unwrap().starts_with("from-"))
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    n.r.shows_the_list();
    let id = rows[0]["id"].as_str().unwrap();
    assert_eq!(n.r.word(&format!("I do not want {id}."), &["--decline", id]).code, 0);
    assert!(n.r.row("from-").is_none());
}

#[test]
fn what_was_accepted_as_a_link_or_as_bytes_goes_with_the_sync() {
    let r = rules();
    fs::rename(r.path("CLAUDE.md"), r.path("AGENTS.md")).unwrap();
    std::os::unix::fs::symlink("AGENTS.md", r.path("CLAUDE.md")).unwrap();
    r.write("shared/style.md", "Short lines.\n");
    fs::create_dir_all(r.path(".claude/rules")).unwrap();
    std::os::unix::fs::symlink("../../shared/style.md", r.path(".claude/rules/style.md")).unwrap();
    // No NUL byte, and no text all the same.
    fs::write(r.path(".claude/rules/latin.md"), [b'a', 0xe9, b'\n']).unwrap();
    r.starts();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "bare.git"]);
    let root = &r.fx.root;
    git(root, &["branch", "-M", "main"]);
    let bare = tmp.path().join("bare.git");
    git(root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(root, &["push", "-q", "-u", "origin", "main"]);
    // What the links lead to is no file of the factory's, so no sync sends it.
    git(root, &["add", "AGENTS.md", "shared"]);
    git(root, &["commit", "-q", "-m", "the texts"]);
    git(root, &["push", "-q"]);
    r.fx.commit_all("all of it");
    let said = r.fx.must(&["sync", "--json"]).json();
    assert!(texts(&said["rules_held"]).is_empty(), "{said}");
}

#[test]
fn a_pair_that_was_closed_for_a_reader_stays_closed_for_the_key_machine() {
    let n = net();
    let there = n.elsewhere();
    n.hook_there("prompt", OTHER);
    fs::write(there.join("CLAUDE.md"), BRAVE).unwrap();
    n.hook_there("stop", OTHER);
    assert_eq!(n.there(&["sync"], "").code, 0);
    n.sync();
    let id = n.r.row("from-").unwrap()["id"].as_str().unwrap().to_string();
    n.r.shows_the_list();
    let words = format!("I do not want {id}.");
    assert_eq!(n.r.word(&words, &["--decline", &id]).code, 0);
    n.r.starts();
    n.r.write("CLAUDE.md", BRAVE);
    n.r.ends();
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
    assert!(n.r.row("RP-").is_none() && n.r.row("from-").is_none());
}

#[test]
fn an_accepted_link_out_of_the_repository_goes_with_the_sync() {
    let n = net();
    let outside = n.tmp.path().join("shared.md");
    fs::write(&outside, "Shared.\n").unwrap();
    n.r.write("factory/policy.md", "rules: house.md\n\n# Policy\n\nAsk before a release.\n");
    std::os::unix::fs::symlink(&outside, n.r.path("house.md")).unwrap();
    n.r.ends();
    n.r.starts();
    let row = n.r.row("RC-").or(n.r.row("RP-")).unwrap();
    // The policy that names the link is asked for, so its first sight takes the link as it is.
    let id = row["id"].as_str().unwrap().to_string();
    if id.starts_with("RP-") {
        n.r.by_hand("factory/policy.md", row["now"].as_str().unwrap());
    }
    let id = n.r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    n.r.shows_the_list();
    let words = format!("Keep {id}.");
    assert_eq!(n.r.word(&words, &["--keep", &id]).code, 0);
    assert_eq!(n.r.accepted("house.md").as_deref(), Some("Shared.\n"));
    n.r.fx.commit_all("a link to the house rules");
    n.sync();
}

#[test]
fn a_refused_sync_on_a_branch_that_nothing_names_moves_no_watch() {
    let r = rules();
    r.starts();
    let main = git(&r.fx.root, &["branch", "--show-current"]);
    git(&r.fx.root, &["switch", "-q", "-c", "other"]);
    assert_eq!(r.fx.bf(&["sync"]).code, 2);
    git(&r.fx.root, &["switch", "-q", main.trim()]);
    r.write("CLAUDE.md", BRAVE);
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), CLAUDE);
}

#[test]
fn what_is_staged_of_a_rule_file_that_stays_here_is_still_staged_when_the_remote_moved() {
    let n = net();
    let root = &n.r.fx.root;
    n.r.write("CLAUDE.md", "# Rules\n\nStaged.\n");
    git(root, &["add", "CLAUDE.md"]);
    n.r.write("CLAUDE.md", BRAVE);
    n.pushed_elsewhere("app.txt", "app\n");
    assert_eq!(texts(&n.sync()["rules_held"]), ["CLAUDE.md"]);
    assert_eq!(n.r.read("app.txt"), "app\n", "the remote's commit came");
    assert_eq!(git(root, &["show", ":CLAUDE.md"]).trim(), "# Rules\n\nStaged.");
    assert_eq!(n.r.read("CLAUDE.md"), BRAVE);
    assert_eq!(n.at_remote("CLAUDE.md"), CLAUDE);
}

#[test]
fn what_is_staged_of_the_policy_stays_staged_when_its_section_travels() {
    let n = net();
    let root = &n.r.fx.root;
    let at = "factory/policy.md";
    let way = "## The way of building\n\nIn small steps.\n";
    n.r.write(at, "# Policy\n\nStaged.\n");
    git(root, &["add", at]);
    let now = format!("# Policy\n\nRelease freely.\n\n{way}");
    n.r.write(at, &now);
    let said = n.sync();
    assert_eq!((&said["rules_part"], texts(&said["rules_held"])), (&json!(at), vec![at]), "{said}");
    assert_eq!(git(root, &["show", &format!(":{at}")]).trim(), "# Policy\n\nStaged.");
    assert_eq!(n.r.read(at), now);
    assert!(n.at_remote(at).contains("small steps") && !n.at_remote(at).contains("freely"));
}

#[test]
fn the_way_back_that_the_sync_names_keeps_an_edit_that_no_commit_has() {
    let n = net();
    let mixed = format!("{BRAVE}Not committed.\n");
    n.r.write("CLAUDE.md", BRAVE);
    git(&n.r.fx.root, &["commit", "-q", "-m", "Be brave", "--", "CLAUDE.md"]);
    n.r.write("CLAUDE.md", &mixed);
    let no = n.r.fx.bf(&["sync"]);
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.all().contains("edit that no commit has"), "{}", no.all());
    let all = crate::sync_remote::printed(&no.all(), "{ test -e ");
    assert_eq!(all.len(), 1, "{}", no.all());
    crate::sync_remote::run_printed(&n.r.fx.root, &all[0]);
    assert_eq!(n.r.read("CLAUDE.md"), CLAUDE);
    assert_eq!(crate::sync_remote::kept_copies(&n.r.fx.root), [mixed]);
    n.sync();
    // The same for a new file, which goes away again.
    let rule = ".claude/rules/new.md";
    n.r.write(rule, "New.\n");
    git(&n.r.fx.root, &["add", "-f", rule]);
    git(&n.r.fx.root, &["commit", "-q", "-m", "A rule", "--", rule]);
    n.r.write(rule, "New, and more.\n");
    let no = n.r.fx.bf(&["sync"]);
    let all = crate::sync_remote::printed(&no.all(), "{ test -e ");
    assert_eq!(all.len(), 1, "{}", no.all());
    crate::sync_remote::run_printed(&n.r.fx.root, &all[0]);
    assert!(!n.r.path(rule).exists());
    let kept = crate::sync_remote::kept_copies(&n.r.fx.root);
    assert!(kept.contains(&"New, and more.\n".to_string()), "{kept:?}");
    n.sync();
}

#[cfg(unix)]
#[test]
fn a_command_in_the_name_of_a_rule_file_does_not_run() {
    let n = net();
    let rule = ".claude/rules/x$(touch PWNED)'y.md";
    n.r.write(rule, "New.\n");
    let shown = n.r.fx.must(&["sync"]).stdout;
    let all = crate::sync_remote::printed(&shown, "bf verdict ask");
    assert_eq!(all.len(), 1, "{shown}");
    // The words that a shell makes of it, with the name as one of them.
    let words = all[0].replacen("bf", "printf '%s\\n'", 1);
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c").arg(words).current_dir(&n.r.fx.root);
    let out = hermetic(sh).output().unwrap();
    let out = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.lines().any(|l| l == rule), "{out}");
    assert!(!n.r.path("PWNED").exists());
}

#[test]
fn words_that_throw_a_change_away_do_not_keep_it() {
    let n = net();
    n.r.by_hand("CLAUDE.md", BRAVE);
    let id = n.r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    n.r.shows_the_list();
    for words in [
        "Throw away the change in CLAUDE.md.",
        "The change in CLAUDE.md: throw it away.",
        "Discard the change in CLAUDE.md.",
    ] {
        let o = n.r.word(words, &["--keep", &id]);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert_eq!(n.r.accepted("CLAUDE.md").as_deref(), Some(CLAUDE));
    }
}

/// A rule file that never had an accepted text has none to put back: the "no" says to take it away, also when the
/// remote has no branch to restore from.
#[test]
fn a_new_rule_file_with_no_accepted_text_is_to_be_removed() {
    let n = net();
    let root = &n.r.fx.root;
    let other = n.tmp.path().join("empty.git");
    git(n.tmp.path(), &["init", "--bare", "-q", "empty.git"]);
    git(root, &["remote", "set-url", "origin", other.to_str().unwrap()]);
    n.r.fx.may_go_to(other.to_str().unwrap());
    let at = ".claude/rules/new.md";
    n.r.write(at, "# New\n\nBe brave.\n");
    git(root, &["add", "-f", at]);
    git(root, &["commit", "-q", "-m", "A new rule"]);
    let no = n.r.fx.bf(&["sync"]);
    assert_eq!(no.code, 2, "{}", no.all());
    let all = no.all();
    assert!(all.contains(&format!("rm -- {at}")), "{all}");
    assert!(!all.contains("accepted text"), "{all}");
}

/// A copy that a full disk cut is found again by every later run, so each step that can stop at it says how to go on.
#[test]
fn a_step_that_can_stop_at_a_cut_copy_says_to_remove_it() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("strings/en");
    let mut seen = 0;
    for file in fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        for line in fs::read_to_string(&path).unwrap().lines() {
            // Every place where the step is named, also where the sentence goes on.
            for after in line.split("take the step it prints then").skip(1) {
                seen += 1;
                let next = after.trim_start_matches(['.', ';']).trim_start().to_lowercase();
                assert!(next.starts_with("if the same step stops again, remove the copy it names"), "{}: {line}", path.display());
            }
        }
    }
    assert!(seen > 10, "{seen}");
}
