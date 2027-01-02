//! `bf sync` in a clone where no branch is checked out, as a session finds it that starts from a kept setup. The remote is
//! a bare repository in a temporary folder.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::sync_remote::{printed, run_printed};
use bf::key::VARIABLE;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "c5555555-5555-4555-8555-555555555555";

pub(crate) struct Net {
    pub(crate) fx: Fx,
    pub(crate) tmp: tempfile::TempDir,
    /// The commit from before the factory.
    pub(crate) before: String,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

/// A clone with a state folder of its own, and the key in its environment or none.
pub(crate) struct Clone<'a> {
    pub(crate) net: &'a Net,
    pub(crate) root: PathBuf,
    key: Option<String>,
}

/// What a sync may not change when it says "no": every branch, the head, the files and what is staged.
#[derive(Debug, PartialEq)]
struct Stands {
    head: String,
    on: String,
    branches: String,
    status: String,
    files: Vec<(String, String)>,
}

/// A remote whose history begins before the factory, with two syncs of a key machine at its end.
pub(crate) fn net() -> Net {
    let (fx, tmp) = kept_start("sync_no_branch::net", &|| {
        let n = new_net();
        (n.fx, Some(n.tmp))
    });
    // The first commit of all is the one from before the factory.
    let before = git(&fx.root, &["rev-list", "--max-parents=0", "HEAD"]);
    Net { _place: fx.place(), fx, tmp: tmp.unwrap(), before }
}

/// The same, built through every call.
fn new_net() -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    no_auto_maintenance(&tmp.path().join("bare.git"));
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    no_auto_maintenance(&fx.root);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    put(&fx.root, "app.txt", "app\n");
    git(&fx.root, &["add", "app.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "before the factory"]);
    let before = rev(&fx.root, "HEAD");
    fx.commit_all("the factory");
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    let n = Net { fx, tmp, before, _place: None };
    n.first_writes("one.md");
    n.first_writes("two.md");
    n
}

pub(crate) fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub(crate) fn rev(root: &Path, name: &str) -> String {
    git(root, &["rev-parse", name]).trim().to_string()
}

impl Net {
    pub(crate) fn first_writes(&self, name: &str) {
        put(&self.fx.root, &self.record(name), "# There\n");
        self.fx.must(&["sync"]);
    }
    pub(crate) fn record(&self, name: &str) -> String {
        let p = self.fx.project();
        let file = p.records_dir().join(name);
        file.strip_prefix(&p.root).unwrap().to_str().unwrap().into()
    }
    pub(crate) fn bare(&self) -> PathBuf {
        self.tmp.path().join("bare.git")
    }
    pub(crate) fn tip(&self) -> String {
        rev(&self.bare(), "main")
    }
    pub(crate) fn clone(&self, name: &str, key: bool, args: &[&str]) -> Clone<'_> {
        let from = format!("file://{}", self.bare().display());
        let clone = ["clone", "-q", "-c", "maintenance.auto=false"];
        git(self.tmp.path(), &[&clone[..], args, &[&from, name]].concat());
        let project = self.fx.project();
        Clone {
            net: self,
            root: fs::canonicalize(self.tmp.path().join(name)).unwrap(),
            key: key.then(|| project.read_key().unwrap()),
        }
    }
}

impl Clone<'_> {
    pub(crate) fn run(&self, args: &[&str], stdin: &str) -> Out {
        let state = format!("{}-state", self.root.display());
        fs::create_dir_all(&state).unwrap();
        let mut env = vec![("BF_STATE_HOME", state.as_str()), ("BF_SESSION", SESSION)];
        if let Some(key) = &self.key {
            env.push((VARIABLE, key));
        }
        self.net.fx.bf_env(&self.root, args, stdin, &env)
    }
    pub(crate) fn git(&self, args: &[&str]) -> String {
        git(&self.root, args)
    }
    pub(crate) fn stop(&self) -> Value {
        let payload = json!({"session_id": SESSION, "cwd": self.root, "hook_event_name": "Stop"});
        let o = self.run(&["hook", "stop"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    /// The remote holds nothing of the factory, so a sync asks once. The human says yes, and the answer is noted.
    pub(crate) fn yes_to_the_first_push(&self) {
        let no = self.run(&["sync"], "");
        assert!(no.code == 2 && no.stderr.contains("yes or no"), "{}", no.all());
        let address = self.git(&["remote", "get-url", "--push", "origin"]);
        let address = address.trim();
        let words = &format!("Yes, it may go to {address}.");
        let payload = json!({"session_id": SESSION, "cwd": self.root,
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        assert_eq!(self.run(&["human-turn"], &payload.to_string()).code, 0);
        let o = self.run(&["sync", "--send", "yes", "--quote", words], "");
        assert!(!o.all().contains("yes or no"), "{}", o.all());
    }
    pub(crate) fn commit(&self, rel: &str, text: &str, subject: &str) -> String {
        put(&self.root, rel, text);
        self.git(&["add", rel]);
        self.git(&["commit", "-q", "-m", subject]);
        rev(&self.root, "HEAD")
    }
    pub(crate) fn on(&self) -> String {
        self.git(&["branch", "--show-current"]).trim().to_string()
    }
    /// Every file of the clone with its text.
    pub(crate) fn files(&self) -> Vec<(String, String)> {
        let mut files = Vec::new();
        walk(&self.root, &mut files);
        files.sort();
        files
    }
    fn stands(&self) -> Stands {
        let files = self.files();
        Stands {
            head: rev(&self.root, "HEAD"),
            on: self.on(),
            branches: self.git(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"]),
            status: self.git(&["status", "--porcelain", "--", ".", ":!.bf"]),
            files,
        }
    }
    /// No branch is checked out any more, the state branch holds all that the remote had, and the next sync works.
    fn uses_the_branch(&self, tip: &str, what: &str) {
        assert_eq!(self.on(), "main", "{what}");
        self.git(&["merge-base", "--is-ancestor", tip, "main"]);
        let o = self.run(&["sync", "--waiting"], "");
        assert_eq!(o.code, 0, "{what}: {}", o.all());
    }
    /// A "no" of a sync: it has its four parts, and changed nothing.
    pub(crate) fn no(&self, args: &[&str]) -> Out {
        let was = self.stands();
        let o = self.run(args, "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert_eq!(self.stands(), was, "{}", o.all());
        o
    }
    /// What the guard says of a shell command of a session. A clone that never ran the engine has no table of the guard yet,
    /// so the first machine is asked, about the same command on its own files.
    fn guards(&self, command: &str) -> (bool, String) {
        let fx = &self.net.fx;
        let (here, there) = (self.root.display().to_string(), fx.root.display().to_string());
        let command = command.replace(&here, &there);
        let call = json!({"session_id": SESSION, "cwd": there, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_input": {"command": command}});
        let o = fx.bf_stdin(&fx.root, &["guard", "--root", &there], &call.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        (!o.stdout.contains("\"deny\""), o.all())
    }
    /// A session may run a printed command: the guard refuses a step that writes a log, and not this one.
    pub(crate) fn the_guard_lets_it(&self, command: &str) {
        let log = self.net.fx.project().log_path();
        let log = log.strip_prefix(&self.net.fx.root).unwrap().display().to_string();
        let restore = format!("git -C {} restore --source=HEAD -- {log}", self.root.display());
        let (may, said) = self.guards(&restore);
        assert!(!may, "the guard is not at work: {said}");
        let (may, said) = self.guards(command);
        assert!(may, "{command}: {said}");
    }
    /// The "no" to these words, its command as printed, and the sync that is printed behind it.
    fn no_and_on(&self, args: &[&str], part: &str) -> Out {
        let check = self.no(&[args, &["--check"]].concat());
        let no = self.no(args);
        assert_eq!(no.stderr, check.stderr, "the check says what the sync says");
        assert!(no.stderr.contains(part), "{part}: {}", no.all());
        let command = printed(&no.stderr, "git -C");
        assert!(!command[0].contains("force") && !command[0].contains("reset"), "{}", no.all());
        self.the_guard_lets_it(&command[0]);
        run_printed(&self.root, &command[0]);
        let again = format!("`bf {}` again", args.join(" "));
        assert!(no.stderr.contains(&again), "{again}: {}", no.all());
        let o = self.run(args, "");
        assert_eq!(o.code, 0, "{}: {}", no.all(), o.all());
        o
    }
}

/// The files of a clone outside git's own folder and the engine's quick copies.
fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.is_dir() {
            if e.file_name() != ".git" && e.file_name() != ".bf" {
                walk(&path, out);
            }
        } else {
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            out.push((path.display().to_string(), text));
        }
    }
}

const HEADS: &[&str] = &["attached", "tip", "ancestor", "elsewhere", "stale", "ahead"];
const CALLS: &[&str] = &["sync", "waiting", "check", "check waiting", "turn end"];

/// Put a clone into one of the states of the table. Gives a commit that only this clone has, if any.
fn put_into(c: &Clone, head: &str) -> Option<String> {
    let detach = |at: &str| drop(c.git(&["checkout", "-q", "--detach", at]));
    match head {
        "attached" => {}
        "tip" => detach("main"),
        "ancestor" => {
            detach("main~1");
            c.git(&["branch", "-f", "main", "main~2"]);
        }
        "elsewhere" => {
            detach("main");
            return Some(c.commit("private.txt", &format!("{}\n", c.root.display()), "Private work"));
        }
        "stale" => {
            detach("main");
            c.git(&["branch", "-f", "main", &c.net.before]);
        }
        "ahead" => {
            // Another row may have sent the same change before.
            let own = c.commit("app.txt", &format!("better in {}\n", c.root.display()), "Better app");
            detach("main~1");
            return Some(own);
        }
        other => panic!("{other}"),
    }
    None
}

in_parts! {
    every_call_in_every_state [a b c d e f] => check_the_table;
}

fn check_the_table(part: Part) {
    let n = net();
    let mut rows = Vec::new();
    for key in [false, true] {
        for call in CALLS {
            rows.extend(HEADS.iter().map(|head| (key, *call, *head)));
        }
    }
    for (i, (key, call, head)) in part.cells(rows.into_iter().enumerate()) {
        let what = format!("key {key}, {call}, {head}");
        let c = n.clone(&format!("c{i}"), key, &[]);
        let own = put_into(&c, head);
        let tip = n.tip();
        let was = c.stands();
        let args: &[&str] = match call {
            "sync" => &["sync"],
            "waiting" => &["sync", "--waiting"],
            "check" => &["sync", "--check"],
            "check waiting" => &["sync", "--waiting", "--check"],
            _ => {
                // Nothing is new here, so the end of a turn has nothing to send, and it moves nothing.
                c.stop();
                assert_eq!(c.stands(), was, "{what}");
                continue;
            }
        };
        let blocked = matches!(head, "elsewhere" | "ahead");
        let moves = matches!(head, "tip" | "ancestor" | "stale");
        let looks = call.starts_with("check");
        if blocked {
            let part = if head == "ahead" { "Better app" } else { "Private work" };
            if looks {
                assert!(c.no(args).stderr.contains(part), "{what}");
                continue;
            }
            c.no_and_on(args, part);
            c.uses_the_branch(&tip, &what);
            // The commit is set aside on a branch, and nothing published it.
            let holds = c.git(&["branch", "--all", "--contains", &own.unwrap()]);
            assert!(holds.contains("kept-") && !holds.contains("main"), "{what}: {holds}");
            continue;
        }
        let o = c.run(args, "");
        assert_eq!(o.code, 0, "{what}: {}", o.all());
        assert_eq!(o.stdout.contains("No branch is checked out. A sync moves"), looks && moves, "{what}: {}", o.all());
        assert_eq!(o.stdout.contains("No branch was checked out. The state branch main"), !looks && moves, "{what}: {}", o.all());
        if looks {
            assert_eq!(c.stands(), was, "{what}");
        } else {
            c.uses_the_branch(&tip, &what);
        }
    }
}

/// The end of a turn on a cloud key machine with a new line in its log and a new record: both go when the branch can be
/// used here, and else the "no" is handed over and nothing moves.
#[test]
fn a_turn_end_with_something_to_send_syncs_or_says_why_not() {
    for head in &HEADS[1..] {
        let n = net();
        let c = n.clone("c", true, &[]);
        put_into(&c, head);
        let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
        let o = c.run(&line, "");
        assert_eq!(o.code, 0, "{}", o.all());
        let mine = n.record("mine.md");
        put(&c.root, &mine, "# Mine\n");
        let was = c.stands();
        let tip = n.tip();
        let said = c.stop();
        if matches!(*head, "elsewhere" | "ahead") {
            assert_eq!(said["decision"], "block", "{head}: {said}");
            assert!(said["reason"].as_str().unwrap().contains("cannot use the state branch main here"), "{said}");
            assert_eq!((c.stands(), n.tip()), (was, tip), "{head}");
            assert!(c.stop()["decision"].is_null(), "{head}: handed once");
            continue;
        }
        assert!(said["decision"].is_null(), "{head}: {said}");
        assert!(said["systemMessage"].as_str().unwrap().contains("The state branch main was moved forward"), "{said}");
        assert_eq!((c.on(), rev(&c.root, "HEAD")), ("main".to_string(), n.tip()), "{head}");
        assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine");
        assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"), "{head}: {said}");
    }
}

/// The clone of a kept setup: the head at the remote's tip, its state branch from before the factory, and a file of its
/// own that no commit holds. What was changed here goes along with the sync.
#[test]
fn a_change_here_goes_along_from_a_kept_setup() {
    for key in [false, true] {
        for head in ["main", "main~1"] {
            for args in [&["sync"][..], &["sync", "--waiting"]] {
                let n = net();
                let c = n.clone("c", key, &[]);
                c.git(&["checkout", "-q", "--detach", head]);
                c.git(&["branch", "-f", "main", &n.before]);
                let own = n.fx.project().records_dir().with_file_name("from").join("me.0011.jsonl");
                let own = own.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
                let changed = n.record("one.md");
                put(&c.root, &own, "{\"v\":1}\n");
                put(&c.root, &changed, "# Changed\n");
                let check = c.run(&["sync", "--check"], "");
                assert!(check.code == 0 && check.stdout.contains(&own), "{}", check.all());
                let o = c.run(args, "");
                assert_eq!(o.code, 0, "{}", o.all());
                assert!(o.stdout.contains("The state branch main was moved forward"), "{}", o.all());
                assert_eq!(c.on(), "main");
                for (file, text) in [(&own, "{\"v\":1}\n"), (&changed, "# Changed\n")] {
                    assert_eq!(fs::read_to_string(c.root.join(file)).unwrap(), text);
                    assert_eq!(c.git(&["show", &format!("main:{file}")]), text.trim_end());
                }
                // A machine whose state folder is new writes lines of its own into the workspace log afterwards.
                let left = c.git(&["diff", "--name-only"]);
                assert!(left.lines().all(|f| key && f.ends_with(".jsonl")), "{left}");
                let waits = git(&n.bare(), &["for-each-ref", "refs/heads/bf-waiting"]);
                assert_eq!(waits.is_empty(), args.len() == 1, "{waits}");
                if !waits.is_empty() {
                    let check = c.run(&["sync", "--check"], "");
                    assert!(check.stdout.contains("waits on the remote"), "{}", check.all());
                }
            }
        }
    }
}

/// The state branch here is ahead of the commit that is checked out, and has nothing that the remote lacks. What was
/// changed here goes along, also when the branch holds another text of the file.
#[test]
fn a_branch_ahead_of_the_head_gives_way_to_what_was_changed_here() {
    for args in [&["sync"][..], &["sync", "--waiting"]] {
        for key in [false, true] {
            let n = net();
            let c = n.clone("c", key, &[]);
            c.git(&["checkout", "-q", "--detach", "main~1"]);
            let mine = n.record("mine.md");
            put(&c.root, &mine, "# Mine\n");
            c.no_and_on(args, "Factory state");
            assert_eq!(c.git(&["show", &format!("main:{mine}")]), "# Mine");
            let n = net();
            let c = n.clone("c", key, &[]);
            c.git(&["checkout", "-q", "--detach", "main~1"]);
            put(&c.root, &n.record("two.md"), "# There\n\nMore.\n");
            let no = c.no(args);
            run_printed(&c.root, &printed(&no.stderr, "git -C")[0]);
            // Both sides wrote the file: the sync names it, and the one here stays.
            let o = c.run(args, "");
            assert!(o.code == 2 && o.stderr.contains("two.md"), "{}", o.all());
            assert!(fs::read_to_string(c.root.join(n.record("two.md"))).unwrap().contains("More."));
        }
    }
}

/// A product file that no commit holds is in the way of what the remote brings. A key machine still sends the lines of its
/// logs and says what is in the way. Once the file is gone, the branch is used and the record goes too.
#[test]
fn a_product_file_in_the_way_holds_up_no_line_of_a_log() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.git(&["checkout", "-q", "--detach"]);
    let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
    assert_eq!(c.run(&line, "").code, 0);
    let mine = n.record("mine.md");
    put(&c.root, &mine, "# Mine\n");
    put(&c.root, "app.txt", "half done\n");
    n.first_writes("three.md");
    c.git(&["fetch", "-q"]);
    let check = c.run(&["sync", "--check"], "");
    assert!(check.code == 0 && check.stdout.contains("in the way of a full sync: app.txt"), "{}", check.all());
    let was = (rev(&c.root, "HEAD"), c.on());
    let said = c.stop();
    let text = said["systemMessage"].as_str().unwrap();
    for part in ["in the way of a full sync: app.txt", "They were not carried", &mine] {
        assert!(text.contains(part), "{part}: {said}");
    }
    assert_eq!((rev(&c.root, "HEAD"), c.on()), was);
    assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"));
    // With nothing new the end of a turn is quiet.
    assert!(c.stop()["systemMessage"].is_null());
    c.git(&["checkout", "-q", "--", "app.txt"]);
    let o = c.run(&["sync"], "");
    assert_eq!((o.code, c.on()), (0, "main".to_string()), "{}", o.all());
    assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine");
}

/// A key machine stands on a private commit, which its state branch may hold too, and has a new line in a log. As printed,
/// the line goes to the remote and the commit does not.
#[test]
fn a_private_commit_is_never_published_by_the_printed_way() {
    for both in [false, true] {
        for lines in [false, true] {
            for key in [false, true] {
                let n = net();
                let c = n.clone("c", key, &[]);
                if !both {
                    c.git(&["checkout", "-q", "--detach"]);
                }
                let own = c.commit("private.txt", "mine\n", "Private work");
                c.git(&["checkout", "-q", "--detach"]);
                if lines && key {
                    let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
                    assert_eq!(c.run(&line, "").code, 0);
                }
                c.no_and_on(&["sync"], "Private work");
                let files = git(&n.bare(), &["ls-tree", "-r", "--name-only", "main"]);
                assert!(!files.contains("private.txt"), "both {both}, lines {lines}, key {key}: {files}");
                assert!(c.git(&["branch", "--contains", &own]).contains("kept-"));
                if lines && key {
                    assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"));
                }
            }
        }
    }
}

/// The head is on a commit of its own, and the branch brings a file that is here with another text: untracked, ignored or
/// changed, the one here is kept in a commit.
#[test]
fn a_file_that_a_switch_would_write_over_is_kept() {
    for how in ["untracked", "ignored", "changed"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        let at = if how == "changed" { "main~2" } else { "main~1" };
        c.git(&["checkout", "-q", "--detach", at]);
        c.commit("private.txt", "mine\n", "Private work");
        let file = match how {
            "changed" => "factory/config.toml".to_string(),
            _ => n.record("two.md"),
        };
        if how == "ignored" {
            put(&c.root, ".git/info/exclude", "two.md\n");
        }
        let text = match how {
            "changed" => fs::read_to_string(c.root.join(&file)).unwrap() + "state_branch = \"main\"\n# Mine\n",
            _ => "# Mine\n".to_string(),
        };
        put(&c.root, &file, &text);
        let no = c.no_and_on(&["sync"], &file);
        let kept = c.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]);
        assert_eq!(c.git(&["show", &format!("{}:{file}", kept.trim())]), text.trim_end(), "{how}: {}", no.all());
        assert!(!fs::read_to_string(c.root.join(&file)).unwrap().contains("# Mine"), "{how}");
    }
}

/// A commit with nothing but the factory's files goes along: the branch takes it and the sync sends it, also when the
/// remote moved meanwhile. A log in it does not, on a machine without the key.
#[test]
fn a_commit_of_the_factorys_files_goes_along() {
    for (moved, local) in [(false, true), (true, true), (false, false)] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach"]);
        if !local {
            c.git(&["branch", "-D", "main"]);
        }
        let mine = n.record("mine.md");
        c.commit(&mine, "# Mine\n", "My record");
        if moved {
            n.first_writes("three.md");
        }
        c.no_and_on(&["sync"], "the next sync sends them");
        assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine");
        assert_eq!(c.on(), "main");
    }
    let n = net();
    let c = n.clone("c", false, &[]);
    c.git(&["checkout", "-q", "--detach"]);
    let log = n.fx.project().log_path();
    let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
    let text = fs::read_to_string(c.root.join(&log)).unwrap();
    c.commit(&log, &format!("{text}{{}}\n"), "A line by hand");
    let tip = n.tip();
    c.no_and_on(&["sync"], "They are set aside on kept-");
    assert_eq!(n.tip(), tip);
}

/// The branch here has commits of its own and is from before the factory: a switch to it would leave no factory to sync.
#[test]
fn a_branch_from_before_the_factory_with_own_commits_is_set_aside() {
    for args in [&["sync"][..], &["sync", "--waiting"]] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach", &n.before]);
        let own = c.commit("old.txt", "old\n", "Old work");
        c.git(&["checkout", "-q", "--detach", "origin/main"]);
        c.git(&["branch", "-f", "main", &own]);
        let o = c.no_and_on(args, "Old work");
        assert!(o.stdout.contains("went") || o.stdout.contains("Went"), "{}", o.all());
        assert!(c.git(&["branch", "--contains", &own]).contains("kept-"));
        c.uses_the_branch(&n.tip(), "after it");
    }
}

/// The state branch is checked out in another working copy, which is there, or gone, or gone and locked.
#[test]
fn a_branch_that_another_working_copy_uses_is_left_there() {
    for how in ["there", "gone", "locked"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach"]);
        let other = n.tmp.path().join("other copy");
        c.git(&["worktree", "add", "-q", other.to_str().unwrap(), "main"]);
        if how == "locked" {
            c.git(&["worktree", "lock", "--reason", "a far disk", other.to_str().unwrap()]);
        }
        if how != "there" {
            fs::remove_dir_all(&other).unwrap();
        }
        c.no_and_on(&["sync"], "is checked out in the working copy");
        assert_eq!(c.on(), "main", "{how}");
    }
}

/// Another working copy is in the middle of a rebase or a bisect of the state branch. git shows it on no branch.
#[test]
fn a_branch_that_another_working_copy_rebases_is_left_alone() {
    for how in ["rebase", "bisect"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach"]);
        let other = n.tmp.path().join("other");
        c.git(&["worktree", "add", "-q", other.to_str().unwrap(), "main"]);
        let ends = match how {
            "rebase" => {
                // It stops at its first step.
                let mut sh = std::process::Command::new("git");
                sh.args(["rebase", "-q", "--exec", "false", "main~1"]).current_dir(&other);
                assert!(!hermetic(sh).output().unwrap().status.success());
                ["rebase", "--abort"]
            }
            _ => {
                git(&other, &["bisect", "start", "main", "main~2"]);
                ["bisect", "reset"]
            }
        };
        let no = c.no(&["sync", "--waiting"]);
        assert!(no.stderr.contains("is under way in"), "{how}: {}", no.all());
        assert_eq!(no.stderr, c.no(&["sync", "--waiting", "--check"]).stderr);
        git(&other, &ends);
        run_printed(&c.root, &printed(&no.stderr, "git -C")[1]);
        assert_eq!(c.run(&["sync", "--waiting"], "").code, 0, "{how}");
        assert_eq!(c.on(), "main");
    }
}

in_parts! {
    /// The state branch tracks a branch of another name or of another remote than `origin`. The printed way keeps that.
    the_printed_way_keeps_what_the_state_branch_tracks [a b c d e f g h i j k l] => check_what_is_tracked;
}

fn check_what_is_tracked(part: Part) {
    let mut rows = Vec::new();
    for (remote, there) in [("upstream", "main"), ("origin", "trunk"), ("upstream", "trunk")] {
        for head in ["ahead", "elsewhere"] {
            rows.extend([false, true].map(|key| (remote, there, head, key)));
        }
    }
    for (remote, there, head, key) in part.cells(rows) {
        let n = net();
        if there == "trunk" {
            git(&n.bare(), &["branch", "-m", "main", "trunk"]);
        }
        let c = n.clone("c", key, &["--origin", remote, "--branch", there]);
        if there == "trunk" {
            c.git(&["branch", "-m", "trunk", "main"]);
        }
        if remote == "upstream" {
            let fork = n.tmp.path().join("fork.git");
            clone_bare(n.tmp.path(), "fork.git");
            c.git(&["remote", "add", "origin", fork.to_str().unwrap()]);
            c.git(&["fetch", "-q", "origin"]);
        }
        let what = format!("{remote}/{there}, {head}, key {key}");
        c.commit("private.txt", "mine\n", "Private work");
        let at = if head == "ahead" { "main~1" } else { "main" };
        c.git(&["checkout", "-q", "--detach", at]);
        let mine = n.record("mine.md");
        put(&c.root, &mine, "# Mine\n");
        c.no_and_on(&["sync"], "Private work");
        let files = git(&n.bare(), &["ls-tree", "-r", "--name-only", there]);
        assert!(files.contains(&mine) && !files.contains("private.txt"), "{what}: {files}");
        assert_eq!(c.git(&["config", "branch.main.remote"]).trim(), remote, "{what}");
        assert_eq!(c.git(&["config", "branch.main.merge"]).trim(), format!("refs/heads/{there}"));
        if remote == "upstream" {
            let fork = n.tmp.path().join("fork.git");
            assert!(!git(&fork, &["ls-tree", "-r", "--name-only", there]).contains(&mine), "{what}");
        }
    }
}

/// The state branch here has a commit that the remote lacks, and the head is elsewhere, on no branch or on another one. One
/// with only what a sync carries goes, and the way says so. One with a product file beside it is set aside.
#[test]
fn a_commit_of_the_state_branch_goes_only_with_what_a_sync_carries() {
    for other in [false, true] {
        for product in [false, true] {
            let n = net();
            let c = n.clone("c", false, &[]);
            put(&c.root, "CLAUDE.md", "# Rules\n");
            if product {
                put(&c.root, "private.txt", "mine\n");
            }
            c.git(&["add", "-A"]);
            c.git(&["commit", "-q", "-m", "Rules"]);
            match other {
                true => c.git(&["checkout", "-q", "-b", "work", "main~1"]),
                false => c.git(&["checkout", "-q", "--detach", "main~1"]),
            };
            c.no_and_on(&["sync"], if product { "no sync sends them" } else { "the next sync sends them" });
            let files = git(&n.bare(), &["ls-tree", "-r", "--name-only", "main"]);
            assert_eq!(files.contains("CLAUDE.md"), !product, "other {other}: {files}");
            assert!(!files.contains("private.txt"), "other {other}: {files}");
        }
    }
}

/// A second remote beside the first, with the same branches.
fn clone_bare(dir: &Path, name: &str) {
    let clone = ["clone", "-q", "--bare", "-c", "maintenance.auto=false"];
    git(dir, &[&clone[..], &["bare.git", name]].concat());
}

/// The remote's branches in `bare`, all of them: none holds this file.
fn is_nowhere(bare: &Path, file: &str) -> bool {
    let refs = git(bare, &["for-each-ref", "--format=%(refname)", "refs/heads"]);
    refs.lines().all(|r| !git(bare, &["ls-tree", "-r", "--name-only", r]).lines().any(|f| f == file))
}

/// Another branch is checked out, or none, and the clone does not hold the remote's state branch. The way fetches it first,
/// and only then says what becomes of the private commit on the branch here.
#[test]
fn a_private_commit_waits_until_the_remotes_branch_is_known() {
    for on in ["work", ""] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "-b", "work"]);
        c.git(&["checkout", "-q", "main"]);
        c.commit("private.txt", "mine\n", "Private work");
        match on {
            "" => c.git(&["checkout", "-q", "--detach", "work"]),
            _ => c.git(&["checkout", "-q", on]),
        };
        c.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
        for _ in 0..2 {
            let o = c.run(&["sync"], "");
            if o.code == 0 {
                break;
            }
            run_printed(&c.root, &printed(&o.stderr, "git -C")[0]);
        }
        let o = c.run(&["sync"], "");
        assert_eq!((o.code, c.on()), (0, "main".to_string()), "{on}: {}", o.all());
        assert!(is_nowhere(&n.bare(), "private.txt"), "{on}");
    }
}

/// Two remotes and nothing that says which one holds the state: no head, no branch and no key makes the sync guess.
#[test]
fn with_two_remotes_the_no_asks_which_one() {
    for on in ["", "work"] {
        for local in [false, true] {
            for key in [false, true] {
                let n = net();
                let c = n.clone("c", key, &["--origin", "upstream"]);
                let fork = n.tmp.path().join("fork.git");
                clone_bare(n.tmp.path(), "fork.git");
                c.git(&["remote", "add", "origin", fork.to_str().unwrap()]);
                c.git(&["fetch", "-q", "origin"]);
                match on {
                    "" => c.git(&["checkout", "-q", "--detach"]),
                    _ => c.git(&["checkout", "-q", "-b", on]),
                };
                match local {
                    true => c.git(&["branch", "--unset-upstream", "main"]),
                    false => c.git(&["branch", "-q", "-D", "main"]),
                };
                let what = format!("on {on:?}, local {local}, key {key}");
                let no = c.no(&["sync"]);
                assert_eq!(no.stderr, c.no(&["sync", "--check"]).stderr, "{what}");
                assert!(no.stderr.contains("remotes holds the factory's state on main: origin, upstream."), "{}", no.all());
                assert!(!c.run(&["sync"], "").all().contains("Went to"), "{what}");
                let ways = printed(&no.stderr, "git -C");
                run_printed(&c.root, ways.iter().find(|w| w.contains("branch.main.remote upstream")).unwrap());
                let mut o = c.run(&["sync"], "");
                if o.code == 2 {
                    // Another branch without the key: the way makes the branch of the remote that was named.
                    run_printed(&c.root, &printed(&o.stderr, "git -C")[0]);
                    o = c.run(&["sync"], "");
                }
                assert_eq!(o.code, 0, "{what}: {}", o.all());
                assert_eq!(c.git(&["config", "branch.main.remote"]), "upstream", "{what}");
                if on.is_empty() || !key {
                    assert_eq!(c.on(), "main", "{what}");
                }
            }
        }
    }
}

/// What the index and the disk can hold of a product file: its state, the text that is staged, and the text on the disk.
/// None for a text that is not there.
const STATES: &[(&str, Option<&str>, Option<&str>)] = &[
    ("staged", Some("staged"), Some("staged")),
    ("staged and changed again", Some("staged"), Some("on disk")),
    ("only staged", Some("staged"), Some("app")),
    ("staged and removed", Some("staged"), None),
    ("out of the index", None, Some("app")),
    ("out of the index and changed", None, Some("on disk")),
    ("removed with git", None, None),
];

/// Bring `file`, which the last commit holds as `app`, into a state. Another file is staged beside it when `beside`.
fn put_in_the_index(c: &Clone, file: &str, state: (&str, Option<&str>, Option<&str>), beside: bool) {
    match state.1 {
        Some(text) => {
            put(&c.root, file, &format!("{text}\n"));
            c.git(&["add", file]);
        }
        None => drop(c.git(&["rm", "-q", "--cached", file])),
    }
    match state.2 {
        Some(text) => put(&c.root, file, &format!("{text}\n")),
        None => fs::remove_file(c.root.join(file)).unwrap(),
    }
    if beside {
        put(&c.root, &c.net.record("mine.md"), "# Mine\n");
        c.git(&["add", &c.net.record("mine.md")]);
        // Changes that only the index holds, of a product file and of a factory file, and one of two texts.
        for (file, text) in only_staged(c.net) {
            let was = fs::read_to_string(c.root.join(&file)).unwrap();
            put(&c.root, &file, &format!("{text}\n"));
            c.git(&["add", &file]);
            let now = if text == "two texts" { "on disk too\n" } else { &was };
            put(&c.root, &file, now);
        }
    }
}

/// The other files that are staged beside, with the text that only the index holds.
fn only_staged(n: &Net) -> [(String, &'static str); 3] {
    [
        ("README.md".to_string(), "read me staged"),
        (n.record("one.md"), "one staged"),
        (n.record("two.md"), "two texts"),
    ]
}

/// What was staged of the other files is still staged, or a commit has it.
fn keeps_the_others(c: &Clone, what: &str) {
    for (file, text) in only_staged(c.net) {
        let commits = c.git(&["log", "--all", "--format=%H"]);
        let mut texts = commits.lines().map(|commit| {
            let at = format!("{commit}:{file}");
            let is_there = !c.git(&["ls-tree", "--name-only", commit, "--", &file]).is_empty();
            if is_there { c.git(&["show", &at]) } else { String::new() }
        });
        let is_staged = c.git(&["show", &format!(":{file}")]) == text;
        assert!(is_staged || texts.any(|t| t == text), "{what}: {file}: {text} is nowhere");
    }
    let sent = git(&c.net.bare(), &["log", "--format=%s", "--all"]);
    assert!(!sent.contains("Keep what was"), "{what}: {sent}");
}

/// Every text that no commit held before is in the history of the branch that keeps it.
fn keeps_both(c: &Clone, file: &str, state: (&str, Option<&str>, Option<&str>)) {
    let commits = c.git(&["log", "--format=%H", "--branches=kept-*", "--not", "--remotes"]);
    let texts: Vec<String> = commits
        .lines()
        .filter(|commit| !git(&c.root, &["ls-tree", "--name-only", commit, "--", file]).is_empty())
        .map(|commit| c.git(&["show", &format!("{commit}:{file}")]))
        .collect();
    for text in [state.1, state.2].into_iter().flatten().filter(|t| *t != "app") {
        assert!(texts.iter().any(|t| t == text), "{}: {text}: {texts:?}", state.0);
    }
    let is_out = |commit: &str| git(&c.root, &["ls-tree", "--name-only", commit, "--", file]).is_empty();
    if state.1.is_none() {
        assert!(commits.lines().any(is_out), "{}: a commit holds the removal", state.0);
    }
}

in_parts! {
    /// A product file in the way without the key, in every state that the index and the disk can have.
    a_product_file_is_set_aside_with_what_is_staged_and_what_is_on_the_disk [a b c d e f g h i j k l m n] => check_a_product_file;
}

fn check_a_product_file(part: Part) {
    let rows = [false, true].into_iter().flat_map(|beside| STATES.iter().map(move |state| (beside, state)));
    for (beside, state) in part.cells(rows) {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach"]);
        n.first_writes("three.md");
        c.git(&["fetch", "-q"]);
        put_in_the_index(&c, "app.txt", *state, beside);
        c.no_and_on(&["sync"], "app.txt");
        assert_eq!(c.on(), "main", "{}", state.0);
        assert_eq!(fs::read_to_string(c.root.join("app.txt")).unwrap(), "app\n", "{}", state.0);
        keeps_both(&c, "app.txt", *state);
        if beside {
            keeps_the_others(&c, state.0);
            assert_eq!(git(&n.bare(), &["show", &format!("main:{}", n.record("mine.md"))]), "# Mine", "{}", state.0);
        }
    }
}

/// The folders of a remote and its clones as they are now, to put back at the same paths, which they name in full.
pub(crate) struct Kept {
    copy: tempfile::TempDir,
    of: Vec<PathBuf>,
}

impl Kept {
    pub(crate) fn of(n: &Net) -> Kept {
        Kept::folders(vec![n.fx.root.parent().unwrap().to_path_buf(), n.tmp.path().to_path_buf()])
    }
    /// The same of any folders.
    pub(crate) fn folders(of: Vec<PathBuf>) -> Kept {
        let copy = tempfile::tempdir().unwrap();
        for (i, dir) in of.iter().enumerate() {
            copy_tree(dir, &copy.path().join(i.to_string()));
        }
        Kept { copy, of }
    }
    pub(crate) fn put_back(&self) {
        for (i, dir) in self.of.iter().enumerate() {
            fs::remove_dir_all(dir).unwrap();
            copy_tree(&self.copy.path().join(i.to_string()), dir);
        }
    }
}

/// The same where the way switches to the state branch, which has another text of the file: from another branch, and from a
/// commit of its own. The remote and the clone are made once for every state, and put back between two of them.
mod a_switch_keeps_what_is_staged_and_what_is_on_the_disk {
    use super::*;

    #[test]
    fn from_another_branch() {
        check("work", false);
    }
    #[test]
    fn from_another_branch_with_more_staged() {
        check("work", true);
    }
    #[test]
    fn from_a_commit_of_its_own() {
        check("", false);
    }
    #[test]
    fn from_a_commit_of_its_own_with_more_staged() {
        check("", true);
    }

    fn check(on: &str, beside: bool) {
        let n = net();
        let c = n.clone("c", false, &[]);
        match on {
            "" => {
                c.git(&["checkout", "-q", "--detach"]);
                c.commit("private.txt", "mine\n", "Private work");
            }
            _ => drop(c.git(&["checkout", "-q", "-b", on])),
        }
        put(&n.fx.root, "app.txt", "there\n");
        n.fx.push_all("the app");
        n.fx.must(&["sync"]);
        c.git(&["fetch", "-q"]);
        c.git(&["branch", "-f", "main", "origin/main"]);
        let kept = Kept::of(&n);
        for (i, state) in STATES.iter().enumerate() {
            if i > 0 {
                kept.put_back();
            }
            put_in_the_index(&c, "app.txt", *state, beside);
            let what = format!("{on:?}, beside {beside}, {}", state.0);
            c.no_and_on(&["sync"], "app.txt");
            assert_eq!(c.on(), "main", "{what}");
            assert_eq!(fs::read_to_string(c.root.join("app.txt")).unwrap(), "there\n", "{what}");
            if on == "work" {
                c.git(&["branch", "-m", "work", "kept-work"]);
            }
            keeps_both(&c, "app.txt", *state);
            if beside {
                keeps_the_others(&c, &what);
                assert_eq!(git(&n.bare(), &["show", &format!("main:{}", n.record("mine.md"))]), "# Mine", "{what}");
            }
        }
    }
}

/// With the key the lines go past a factory file that is only staged, and its text stays in the index.
#[test]
fn a_factory_file_that_is_only_staged_is_named_with_the_key() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.git(&["checkout", "-q", "--detach"]);
    let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
    assert_eq!(c.run(&line, "").code, 0);
    let file = n.record("one.md");
    put(&c.root, &file, "one staged\n");
    c.git(&["add", &file]);
    put(&c.root, &file, "# There\n");
    n.first_writes("three.md");
    let o = c.run(&["sync"], "");
    assert!(o.code == 0 && o.stdout.contains(&format!("in the way of a full sync: {file}")), "{}", o.all());
    assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"));
    assert_eq!(c.git(&["show", &format!(":{file}")]), "one staged");
}

/// The command stops before it changes a file when git cannot keep what is staged.
#[test]
fn nothing_goes_on_when_what_is_staged_cannot_be_kept() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.git(&["checkout", "-q", "--detach"]);
    n.first_writes("three.md");
    c.git(&["fetch", "-q"]);
    put_in_the_index(&c, "app.txt", STATES[1], false);
    let no = c.no(&["sync"]);
    let command = &printed(&no.stderr, "git -C")[0];
    // Without a name git makes no commit.
    let mut sh = std::process::Command::new("sh");
    sh.args(["-c", command]).current_dir(&c.root);
    let mut sh = hermetic(sh);
    sh.envs([("GIT_AUTHOR_NAME", ""), ("GIT_COMMITTER_NAME", "")]);
    assert!(!sh.output().unwrap().status.success(), "{command}");
    assert_eq!(c.git(&["show", ":app.txt"]), "staged");
    assert_eq!(fs::read_to_string(c.root.join("app.txt")).unwrap(), "on disk\n");
}

/// A commit without a file is no commit of the factory's.
#[test]
fn an_empty_private_commit_is_set_aside_too() {
    for ahead in [false, true] {
        let n = net();
        let c = n.clone("c", false, &[]);
        if !ahead {
            c.git(&["checkout", "-q", "--detach"]);
        }
        c.git(&["commit", "-q", "--allow-empty", "-m", "Private note"]);
        c.commit(&n.record("mine.md"), "# Mine\n", "My record");
        if ahead {
            c.git(&["checkout", "-q", "--detach", "main~2"]);
        }
        c.no_and_on(&["sync"], "Private note");
        assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("Private note"), "ahead {ahead}");
    }
}

/// A key machine with a new line, a changed product file and a remote that moved. By the printed way the line arrives.
#[test]
fn the_printed_way_brings_the_lines_past_a_product_file() {
    for head in ["behind", "factory files"] {
        let n = net();
        let c = n.clone("c", true, &[]);
        match head {
            "behind" => drop(c.git(&["checkout", "-q", "--detach", "main~1"])),
            _ => {
                c.git(&["checkout", "-q", "--detach"]);
                c.commit(&n.record("mine.md"), "# Mine\n", "My record");
            }
        }
        let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
        assert_eq!(c.run(&line, "").code, 0);
        put(&c.root, "app.txt", "half done\n");
        n.first_writes("three.md");
        c.git(&["fetch", "-q"]);
        c.no_and_on(&["sync"], "");
        assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"), "{head}");
        assert_eq!(fs::read_to_string(c.root.join("app.txt")).unwrap(), "half done\n");
    }
}

/// Without the key a product file in the way is a "no" before the branch is used, and the printed way keeps the file.
#[test]
fn a_product_file_in_the_way_without_the_key_is_set_aside() {
    for how in ["changed", "staged", "only staged", "new", "removed"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "--detach"]);
        put(&n.fx.root, "new.txt", "there\n");
        n.fx.push_all("a new file");
        n.fx.must(&["sync"]);
        c.git(&["fetch", "-q"]);
        let file = if how == "new" { "new.txt" } else { "app.txt" };
        match how {
            "removed" => fs::remove_file(c.root.join(file)).unwrap(),
            _ => put(&c.root, file, "half done\n"),
        }
        if how.ends_with("staged") {
            c.git(&["add", file]);
        }
        if how == "only staged" {
            put(&c.root, file, "app\n");
        }
        let mine = n.record("mine.md");
        put(&c.root, &mine, "# Mine\n");
        let o = c.no_and_on(&["sync"], file);
        assert!(o.stdout.contains("The state branch main was moved forward"), "{how}: {}", o.all());
        assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine");
        let kept = c.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]);
        let held = c.git(&["ls-tree", "--name-only", kept.trim()]);
        assert_eq!(held.lines().any(|l| l == file), how != "removed", "{how}: {held}");
        if how != "removed" {
            assert_eq!(c.git(&["show", &format!("{}:{file}", kept.trim())]), "half done", "{how}");
        }
    }
}

/// A clone of one other branch holds no copy of the state branch. The sync fetches it, and the check cannot tell.
#[test]
fn a_clone_that_holds_no_copy_of_the_state_branch_can_sync() {
    let n = net();
    git(&n.bare(), &["branch", "work", "main"]);
    let c = n.clone("c", false, &["--branch", "work", "--single-branch", "--depth", "1"]);
    c.git(&["checkout", "-q", "--detach"]);
    // The sync goes through, so the check is no "no". It says what is open, and prints no fetch of what may not be there.
    let look = c.run(&["sync", "--check"], "");
    assert_eq!(look.code, 0, "{}", look.all());
    assert!(look.stdout.contains("knows no such branch of origin, so `bf sync` asks origin"), "{}", look.all());
    assert!(printed(&look.stdout, "git").is_empty(), "{}", look.all());
    let o = c.run(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    c.uses_the_branch(&n.tip(), "one branch");
    let look = c.run(&["sync", "--check"], "");
    assert!(look.code == 0 && !look.stdout.contains("no such branch"), "{}", look.all());
}

/// The remote moved since the last fetch, and it is out of reach: nothing here is changed by the try.
#[test]
fn what_the_remote_has_now_counts() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.git(&["checkout", "-q", "--detach"]);
    n.first_writes("three.md");
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    let no = c.no(&["sync", "--waiting"]);
    assert!(no.stderr.contains("Run `bf sync --waiting` again."), "{}", no.all());
    fs::rename(&away, n.bare()).unwrap();
    let o = c.run(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(rev(&c.root, "main"), n.tip());
    assert!(c.root.join(n.record("three.md")).exists());
    // The remote's history was written anew: what this clone stands on is not on it any more.
    c.git(&["checkout", "-q", "--detach"]);
    git(&n.bare(), &["update-ref", "refs/heads/main", "main~1"]);
    c.no(&["sync"]);
}
