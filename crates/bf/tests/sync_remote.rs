//! `bf sync` against a bare repository in a temporary folder. The other machine is a clone of it, driven
//! with git, or with `bf` and a state folder that holds no key.

use crate::common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

struct Net {
    fx: Fx,
    tmp: tempfile::TempDir,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

fn hermetic_git(dir: &Path, args: &[&str]) -> (bool, String) {
    let mut c = std::process::Command::new("git");
    c.arg("-C").arg(dir).args(args);
    let o = hermetic(c).output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o.status.success(), text)
}

/// A key machine whose repository tracks a bare one, before any sync.
fn bare_net() -> Net {
    of_start("sync_remote::bare_net", new_bare_net)
}

fn of_start(name: &str, build: fn() -> Net) -> Net {
    let (fx, tmp) = kept_start(name, &|| {
        let n = build();
        (n.fx, Some(n.tmp))
    });
    Net { _place: fx.place(), fx, tmp: tmp.unwrap() }
}

/// The same, built through every call.
fn new_bare_net() -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "bare.git"]);
    fs::write(fx.root.join("app.txt"), "app\n").unwrap();
    fs::write(fx.root.join("other.txt"), "other\n").unwrap();
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "all"]);
    git(&fx.root, &["branch", "-M", "main"]);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    Net { fx, tmp, _place: None }
}

/// The same after its first sync, with the state branch named.
fn net() -> Net {
    of_start("sync_remote::net", new_net)
}

/// The same, built through every call.
fn new_net() -> Net {
    let n = new_bare_net();
    git(&n.fx.root, &["push", "-q", "-u", "origin", "main"]);
    n.sync();
    n
}

impl Net {
    fn root(&self) -> &Path {
        &self.fx.root
    }
    fn bare(&self) -> PathBuf {
        self.tmp.path().join("bare.git")
    }
    fn sync(&self) -> Out {
        let o = self.fx.bf(&["sync"]);
        assert_eq!(o.code, 0, "{}", o.all());
        o
    }
    fn no(&self) -> String {
        let o = self.fx.bf(&["sync"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        o.all()
    }
    fn check(&self) -> serde_json::Value {
        let o = self.fx.bf(&["sync", "--check", "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.json()
    }
    /// The records folder below the top of the repository.
    fn records(&self) -> String {
        self.rel(&self.fx.project().layout.records_dir())
    }
    fn log(&self) -> String {
        self.rel(&self.fx.project().layout.log_file())
    }
    fn rel(&self, path: &Path) -> String {
        let root = self.fx.project().root;
        path.strip_prefix(root).unwrap().to_str().unwrap().into()
    }
    fn write(&self, rel: &str, text: &str) {
        put(self.root(), rel, text);
    }
    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn git(&self, args: &[&str]) -> String {
        git(self.root(), args)
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn tip(&self) -> String {
        git(&self.bare(), &["rev-parse", "main"]).trim().to_string()
    }
    fn at_remote(&self, rel: &str) -> String {
        git(&self.bare(), &["show", &format!("main:{rel}")])
    }
    /// The files of the last commit.
    fn in_head(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect()
    }
    fn elsewhere(&self) -> PathBuf {
        let dir = self.tmp.path().join("elsewhere");
        if !dir.exists() {
            git(self.tmp.path(), &["clone", "-q", "bare.git", "elsewhere"]);
        }
        git(&dir, &["pull", "-q", "--ff-only"]);
        dir
    }
    /// A commit pushed from another machine.
    fn pushed_elsewhere(&self, rel: &str, text: &str) {
        let dir = self.elsewhere();
        put(&dir, rel, text);
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "from elsewhere"]);
        git(&dir, &["push", "-q", "origin", "main"]);
    }
    /// Take the last commit made elsewhere back, there and on the remote.
    fn reverted_elsewhere(&self) {
        let dir = self.elsewhere();
        git(&dir, &["revert", "--no-edit", "HEAD"]);
        git(&dir, &["push", "-q", "origin", "main"]);
    }
    /// Have git run `script` when it merges a record both sides changed, which then is a conflict.
    fn during_the_rebase(&self, script: &str) {
        let file = self.tmp.path().join("driver.sh");
        fs::write(&file, format!("{script}\nexit 1\n")).unwrap();
        let driver = format!("sh '{}'", file.display());
        self.git(&["config", "merge.stop.driver", &driver]);
        put(self.root(), ".git/info/attributes", "*.md merge=stop\n");
    }
    /// Have the prompt hook record `words` while the rebase runs, which waits for it. The file it gives is there once
    /// it ran. The hook is no child of git, as in a session: git's own sandbox would close the state folder to it.
    fn speaks_during_the_rebase(&self, words: &str) -> PathBuf {
        let payload = serde_json::json!({
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
            "cwd": self.root().to_string_lossy(),
            "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit",
            "prompt": words,
        });
        let file = self.tmp.path().join("payload.json");
        fs::write(&file, payload.to_string()).unwrap();
        let ran = self.tmp.path().join("ran");
        let asked = self.tmp.path().join("asked");
        // Each side gives up after a while, and then the file is not there.
        let wait = |for_file: &Path| {
            let file = for_file.display();
            format!("i=0; while [ ! -e '{file}' ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done")
        };
        self.during_the_rebase(&format!("touch '{}'; {}", asked.display(), wait(&ran)));
        let mut hook = std::process::Command::new("sh");
        hook.arg("-c").arg(format!(
            "{}; [ -e '{}' ] && cd '{}' && '{}' human-turn < '{}' > /dev/null 2>&1; [ $? -eq 0 ] && touch '{}'",
            wait(&asked),
            asked.display(),
            self.root().display(),
            bin(),
            file.display(),
            ran.display()
        ));
        let mut hook = hermetic(hook);
        hook.env("BF_STATE_HOME", &self.fx.state_base);
        std::thread::spawn(move || hook.status());
        ran
    }
    /// A record that both sides changed, the change here not committed.
    fn a_conflict(&self) -> String {
        let file = format!("{}/a.md", self.records());
        self.write(&file, "# A\n");
        self.sync();
        self.pushed_elsewhere(&file, "# There\n");
        self.write(&file, "# Here\n");
        file
    }
    /// A clone that holds no key, at its own folder, with its own state folder.
    fn keyless(&self) -> Keyless<'_> {
        Keyless {
            net: self,
            root: self.elsewhere(),
            state: self.tmp.path().join("no-key"),
        }
    }
}

struct Keyless<'a> {
    net: &'a Net,
    root: PathBuf,
    state: PathBuf,
}

impl Keyless<'_> {
    fn bf(&self, args: &[&str]) -> Out {
        fs::create_dir_all(&self.state).unwrap();
        let state = self.state.to_string_lossy().to_string();
        let intent = self.net.fx.project().layout.intent.clone().unwrap();
        let mut all = args.to_vec();
        let at = all.iter().position(|a| *a == "--").unwrap_or(all.len());
        all.splice(at..at, ["--intent", intent.as_str()]);
        self.net
            .fx
            .bf_env(&self.root, &all, "", &[("BF_STATE_HOME", &state)])
    }
    fn ok(&self, args: &[&str]) -> Out {
        let o = self.bf(args);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        o
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn the_first_sync_names_the_state_branch_and_the_next_has_nothing_to_do() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    let first = n.sync().stdout;
    assert!(first.contains("state branch is main"), "{first}");
    assert!(first.contains("should be private"), "{first}");
    assert!(n.at_remote("factory/config.toml").contains("state_branch = \"main\""));
    let (head, tip) = (n.head(), n.tip());
    assert_eq!(head, tip);

    let again = n.sync().stdout;
    assert_eq!((n.head(), n.tip()), (head, tip), "no commit without a change");
    assert!(again.contains("Went to origin/main: nothing."), "{again}");
    assert!(again.contains("Came from origin/main: nothing."), "{again}");
    assert!(!again.contains("should be private"), "said once: {again}");
}

#[test]
fn a_local_change_goes_and_is_counted_by_kind() {
    let n = net();
    let dir = n.records();
    n.write(&format!("{dir}/a.md"), "# A\n");
    n.write(&format!("{dir}/b.md"), "# B\n");
    let p = n.fx.project();
    n.write(&n.rel(&p.layout.jobs_dir().join("door")), "for: builder\n");
    n.write(&n.rel(&p.layout.handbacks_dir().join("door")), "state: done\n");
    n.write(&n.rel(&p.layout.states_dir().join("roof")), "now: Measuring.\n");
    let text = n.sync().stdout;
    for part in ["records 2", "jobs 1", "hand-backs 1", "states 1", "main"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(n.head(), n.tip());
    assert_eq!(n.at_remote(&format!("{dir}/a.md")).trim(), "# A");
    assert!(n.at_remote(&n.rel(&p.layout.states_dir().join("roof"))).contains("Measuring."));

    // A file taken away is carried too.
    fs::remove_file(n.root().join(&dir).join("a.md")).unwrap();
    n.sync();
    assert_eq!(n.in_head(), [format!("{dir}/a.md")]);
}

#[test]
fn a_remote_change_comes_and_the_rule_files_that_came_are_named() {
    let n = net();
    let file = format!("{}/a.md", n.records());
    n.pushed_elsewhere(&file, "# A\n");
    n.pushed_elsewhere("CLAUDE.md", "Knock first.\n");
    let text = n.sync().stdout;
    assert_eq!(n.read(&file), "# A\n");
    assert!(text.contains("records 1"), "{text}");
    assert!(text.contains("Rule files that came: CLAUDE.md"), "{text}");
    assert_eq!(n.head(), n.tip());
}

#[test]
fn changes_of_different_files_on_both_sides_end_in_one_line_without_a_merge() {
    let n = net();
    let dir = n.records();
    n.pushed_elsewhere(&format!("{dir}/there.md"), "# There\n");
    n.write(&format!("{dir}/here.md"), "# Here\n");
    n.sync();
    assert_eq!(n.read(&format!("{dir}/there.md")), "# There\n");
    assert_eq!(n.at_remote(&format!("{dir}/here.md")).trim(), "# Here");
    assert_eq!(n.git(&["rev-list", "--merges", "HEAD"]).trim(), "");
    assert_eq!(n.head(), n.tip());
}

#[test]
fn a_record_changed_on_both_sides_is_named_and_the_rebase_is_taken_back() {
    let n = net();
    let file = format!("{}/a.md", n.records());
    n.write(&file, "# A\n");
    n.sync();
    n.pushed_elsewhere(&file, "# There\n");
    let tip = n.tip();
    n.write(&file, "# Here\n");
    let said = n.no();
    assert!(said.contains(&file), "{said}");
    assert!(said.contains("taken back"), "{said}");
    assert_eq!(n.read(&file), "# Here\n");
    assert_eq!(n.in_head().join(" "), file, "the commit made here stays");
    assert_eq!(n.git(&["status", "--porcelain"]).trim(), "");
    assert!(!n.root().join(".git/rebase-merge").exists());
    assert_eq!(n.tip(), tip, "nothing was pushed");
}

#[test]
fn a_changed_product_file_is_left_alone_while_the_remote_stands_still() {
    let n = net();
    n.write("app.txt", "changed\n");
    n.write("new.txt", "new\n");
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    n.sync();
    assert_eq!(n.in_head(), [format!("{}/a.md", n.records())]);
    assert_eq!(n.read("app.txt"), "changed\n");
    let left = n.git(&["status", "--porcelain"]);
    assert_eq!(left.trim(), "M app.txt\n?? new.txt", "{left}");
}

#[test]
fn a_changed_product_file_stops_the_sync_when_the_remote_moved() {
    let n = net();
    n.pushed_elsewhere("other.txt", "moved\n");
    n.write("app.txt", "changed\n");
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    let said = n.no();
    assert!(said.contains("app.txt"), "{said}");
    assert_eq!(n.in_head(), [mine], "the commit made here stays");
    assert_eq!(n.read("app.txt"), "changed\n");
    assert_eq!(n.git(&["stash", "list"]).trim(), "");
    // The way out as printed keeps the file on a branch of its own, and nothing sends it.
    run_printed(n.root(), &printed(&said, "git -C")[0]);
    let text = n.sync().stdout;
    assert!(!text.contains("Keep what was written here"), "{text}");
    assert_eq!(n.at_remote("app.txt").trim(), "app");
    let kept = n.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]);
    assert_eq!(n.git(&["show", &format!("{}:app.txt", kept.trim())]).trim(), "changed");
    assert_eq!(n.read("other.txt"), "moved\n");
    assert_eq!(n.head(), n.tip());
}

#[test]
fn another_staged_file_stays_staged_and_out_of_the_commit() {
    let n = net();
    n.write("app.txt", "staged\n");
    n.git(&["add", "app.txt"]);
    n.write("app.txt", "and changed again\n");
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    n.sync();
    assert_eq!(n.in_head(), [mine]);
    assert_eq!(n.git(&["show", ":app.txt"]).trim(), "staged");
    assert_eq!(n.read("app.txt"), "and changed again\n");
}

#[test]
fn a_branch_with_no_upstream_is_a_no_with_the_command_that_sets_it() {
    let n = bare_net();
    // The human is asked before any push is printed.
    let said = n.no();
    assert!(said.contains("yes or no") && printed(&said, "git").is_empty(), "{said}");
    n.fx.may_go_to(n.bare().to_str().unwrap());
    let said = n.no();
    assert!(said.contains("sends the whole history"), "{said}");
    run_printed(n.root(), &printed(&said, "git -C")[0]);
    n.sync();
    assert_eq!(n.git(&["config", "branch.main.remote"]).trim(), "origin");
}

#[test]
fn from_another_branch_a_record_is_named_and_not_carried_and_from_a_detached_head_it_goes() {
    let n = net();
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    let (head, tip) = (n.head(), n.tip());
    n.git(&["switch", "-q", "-c", "side"]);
    let said = n.sync().stdout;
    assert!(said.contains("is checked out, so only the lines of the logs went to main"), "{said}");
    assert!(said.contains(&format!("They were not carried: {mine}.")), "{said}");
    assert_eq!((n.head(), n.tip()), (head, tip));
    // On no branch the state branch is checked out at the same commit, and the record goes.
    n.git(&["switch", "-q", "--detach"]);
    let said = n.sync().stdout;
    assert!(said.contains("The state branch main was moved forward"), "{said}");
    assert_eq!((n.git(&["branch", "--show-current"]).trim(), n.head()), ("main", n.tip()));
    assert_eq!(n.at_remote(&mine).trim(), "# A");
}

#[test]
fn a_commit_of_claudes_is_listed_and_then_pushed() {
    let n = net();
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    n.git(&["add", &mine]);
    n.git(&["commit", "-q", "-m", "A better record"]);
    let text = n.sync().stdout;
    assert!(text.contains("A better record"), "{text}");
    assert!(!text.contains("Factory state\n"), "only the others: {text}");
    assert_eq!(n.at_remote(&mine).trim(), "# A");
}

#[cfg(unix)]
fn hook(n: &Net, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = n.bare().join("hooks").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_push_the_remote_refuses_is_told_in_its_words_and_the_commit_stays() {
    let n = net();
    hook(&n, "pre-receive", "echo the door is shut >&2; exit 1");
    let tip = n.tip();
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    let said = n.no();
    assert!(said.contains("the door is shut"), "{said}");
    assert_eq!(n.tip(), tip);
    assert_eq!(n.in_head(), [mine]);
    fs::remove_file(n.bare().join("hooks/pre-receive")).unwrap();
    n.sync();
    assert_eq!(n.head(), n.tip());
}

#[test]
fn a_log_shortened_here_is_not_carried() {
    let n = net();
    n.fx.human("a second word");
    n.sync();
    let log = n.log();
    let text = n.read(&log);
    let short: Vec<&str> = text.lines().collect();
    n.write(&log, &format!("{}\n", short[..short.len() - 1].join("\n")));
    let (head, tip) = (n.head(), n.tip());
    let said = n.no();
    assert!(said.contains(&log), "{said}");
    assert!(said.contains("only grows"), "{said}");
    assert!(said.contains(&format!("diff HEAD -- {log}")), "{said}");
    assert!(!said.contains("restore"), "the log is the human's to mend: {said}");
    assert_eq!((n.head(), n.tip()), (head, tip));
}

#[test]
fn a_log_cut_or_edited_on_the_remote_is_not_brought_in_on_any_machine() {
    let n = net();
    n.fx.human("a second word");
    n.sync();
    let log = n.log();
    let whole = n.read(&log);
    let lines: Vec<&str> = whole.lines().collect();
    let cut = format!("{}\n", lines[..lines.len() - 1].join("\n"));
    let edited = whole.replacen("\"seq\":1", "\"seq\":7", 1);
    assert_ne!(edited, whole);

    let other = n.tmp.path().join("other");
    git(n.tmp.path(), &["clone", "-q", "bare.git", "other"]);
    let k = Keyless { net: &n, root: other.clone(), state: n.tmp.path().join("no-key") };
    for text in [cut, edited] {
        n.pushed_elsewhere(&log, &text);
        let (head, tip) = (n.head(), n.tip());
        let said = n.no();
        assert!(said.contains(&log) && said.contains("no longer begins"), "{said}");
        assert_eq!(n.read(&log), whole);
        assert_eq!((n.head(), n.tip()), (head, tip));
        let o = k.bf(&["sync"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("no longer begins"), "{}", o.all());
        assert_eq!(fs::read_to_string(other.join(&log)).unwrap(), whole);

        // Put back on the remote, it goes through.
        n.reverted_elsewhere();
        n.sync();
        k.ok(&["sync"]);
        assert_eq!(n.read(&log), whole);
    }
    // So it does when the log grew here before the next sync looked at the remote.
    n.pushed_elsewhere(&log, &whole.replacen("\"seq\":1", "\"seq\":7", 1));
    n.no();
    n.reverted_elsewhere();
    n.fx.human("a third word");
    n.sync();
    assert_eq!(n.at_remote(&log).trim(), n.read(&log).trim());
    n.fx.must(&["log", "--verify"]);
}

/// A machine without the key cannot check the line of a taking, so what it names is anybody's text.
#[test]
fn a_taking_that_names_no_commit_is_a_no_and_no_error_of_git() {
    let n = net();
    n.fx.human("a second word");
    n.sync();
    let log = n.log();
    let whole = n.read(&log);
    let lines: Vec<&str> = whole.lines().collect();
    let other = n.tmp.path().join("other");
    git(n.tmp.path(), &["clone", "-q", "bare.git", "other"]);
    let k = Keyless { net: &n, root: other.clone(), state: n.tmp.path().join("no-key") };
    let word = serde_json::json!({"kind": "head.accept", "h": "1", "replaced": "2", "replaced_at": "3\0"});
    n.pushed_elsewhere(&log, &format!("{}\n{word}\n", lines[..lines.len() - 1].join("\n")));
    let o = k.bf(&["sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("no longer begins"), "{}", o.all());
    assert_eq!(fs::read_to_string(other.join(&log)).unwrap(), whole);
}

#[test]
fn a_message_that_comes_during_the_rebase_is_not_lost() {
    let n = net();
    n.a_conflict();
    // The log grew here, so the rebase takes it back to the remote's shorter one on the way.
    n.fx.human("a second word");
    let log = n.log();
    let before = n.read(&log);
    let ran = n.speaks_during_the_rebase("said during the sync");
    let said = n.no();
    assert!(said.contains("taken back"), "{said}");
    assert!(ran.exists(), "the hook ran while git had the files");
    n.fx.must(&["next"]);
    let after = n.read(&log);
    assert!(after.starts_with(&before), "the log only grows");
    assert_eq!(after.matches("said during the sync").count(), 1, "{after}");
    n.fx.must(&["log", "--verify"]);
}

#[test]
fn no_file_here_goes_back_while_the_rebase_runs() {
    let n = net();
    n.a_conflict();
    n.fx.human("a second word");
    let (log, seen) = (n.root().join(n.log()), n.tmp.path().join("seen"));
    n.during_the_rebase(&format!("cp '{}' '{}'", log.display(), seen.display()));
    let head = n.head();
    let said = n.no();
    assert!(said.contains("taken back"), "{said}");
    assert_eq!(fs::read(&seen).unwrap(), fs::read(&log).unwrap(), "the log as it was, all the time");
    // Only the commit of the sync was added, and nothing of the rebase is left.
    assert_eq!(n.git(&["rev-parse", "HEAD~"]).trim(), head);
    assert_eq!(n.git(&["worktree", "list"]).lines().count(), 1);
    assert_eq!(n.git(&["status", "--porcelain"]).trim(), "");
}

#[test]
fn a_rebase_a_killed_sync_left_behind_does_not_stop_the_next() {
    let n = net();
    n.git(&["worktree", "add", "-q", "--detach", ".git/bf-sync", "HEAD"]);
    let dir = n.records();
    n.pushed_elsewhere(&format!("{dir}/there.md"), "# There\n");
    n.write(&format!("{dir}/here.md"), "# Here\n");
    n.sync();
    assert_eq!(n.head(), n.tip());
    assert_eq!(n.git(&["worktree", "list"]).lines().count(), 1);
}

#[test]
fn an_untracked_file_in_the_way_is_named_and_kept() {
    let n = net();
    n.pushed_elsewhere("new.txt", "there\n");
    n.write("new.txt", "mine\n");
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    let said = n.no();
    assert!(said.contains("new.txt"), "{said}");
    assert_eq!(n.read("new.txt"), "mine\n");
    assert_eq!(n.in_head(), [format!("{}/a.md", n.records())], "the commit made here stays");
}

#[test]
fn a_message_during_the_first_sync_to_a_remote_without_the_factory_is_kept() {
    let n = bare_net();
    n.write("CLAUDE.md", "Knock.\n");
    n.git(&["rm", "-r", "-q", "--cached", "factory"]);
    n.git(&["add", "CLAUDE.md"]);
    n.git(&["commit", "-q", "-m", "no factory yet"]);
    n.git(&["push", "-q", "-u", "origin", "main"]);
    n.pushed_elsewhere("CLAUDE.md", "Knock twice.\n");
    n.write("CLAUDE.md", "Knock first.\n");
    // The rules here reach the rebase as a conflict, with the factory's files not on the remote yet.
    assert!(n.no().contains("yes or no"));
    let words = format!("Yes, it may go to {}.", n.bare().display());
    n.fx.human(&words);
    let ran = n.speaks_during_the_rebase("said during the first sync");
    let session = [("BF_SESSION", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab")];
    let o = n.fx.bf_env(n.root(), &["sync", "--send", "yes", "--quote", &words], "", &session);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(ran.exists(), "the hook ran during the rebase: {}", o.all());
    n.fx.must(&["next"]);
    let log = n.read(&n.log());
    assert_eq!(log.matches("said during the first sync").count(), 1, "{log}");
}

#[test]
fn a_log_that_grew_is_carried_and_its_lines_are_counted() {
    let n = net();
    let before = n.read(&n.log()).lines().count();
    n.fx.human("a second word");
    let grew = n.read(&n.log()).lines().count() - before;
    assert!(grew > 0);
    let text = n.sync().stdout;
    assert!(text.contains(&format!("log lines {grew}")), "{text}");
}

#[test]
fn a_clone_without_the_key_carries_its_files_and_leaves_an_edited_log_out() {
    let n = net();
    let k = n.keyless();
    let log = n.log();
    let was = n.read(&log);
    put(&k.root, &log, &format!("{was}{{\"seq\":99}}\n"));
    let mine = format!("{}/k.md", n.records());
    put(&k.root, &mine, "# K\n");
    let text = k.ok(&["sync"]).stdout;
    assert!(text.contains("cannot write the log"), "{text}");
    let command = format!("restore --source=HEAD --staged --worktree -- {log}");
    assert!(text.contains(&command), "{text}");
    assert_eq!(n.at_remote(&mine).trim(), "# K");
    assert_eq!(n.at_remote(&log).trim(), was.trim());

    // The printed command puts it back, and nothing is said any more.
    git(
        &k.root,
        &["restore", "--source=HEAD", "--staged", "--worktree", "--", &log],
    );
    let text = k.ok(&["sync"]).stdout;
    assert!(!text.contains("cannot write the log"), "{text}");

    // A log committed by hand there is not pushed either.
    put(&k.root, &log, &format!("{was}{{\"seq\":99}}\n"));
    git(&k.root, &["commit", "-q", "-am", "by hand"]);
    let o = k.bf(&["sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("cannot write the log"), "{}", o.all());
    assert_eq!(n.at_remote(&log).trim(), was.trim());
}

#[test]
fn a_call_from_a_worktree_carries_the_main_checkout() {
    let n = net();
    let side = n.tmp.path().join("side");
    n.git(&["worktree", "add", "-q", "-b", "side", side.to_str().unwrap()]);
    let mine = format!("{}/a.md", n.records());
    n.write(&mine, "# A\n");
    let o = n.fx.bf_in(&side, &["sync"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(n.at_remote(&mine).trim(), "# A");
    assert_eq!(git(&side, &["status", "--porcelain"]).trim(), "");
}

#[test]
fn only_what_the_installer_and_the_policy_name_goes_from_outside_the_factory() {
    let n = net();
    n.write("factory/policy.md", "# Policy\nrules: docs/rules, STYLE.md\n\nBe kind.\n");
    n.write("docs/rules/one.md", "One.\n");
    n.write("STYLE.md", "Style.\n");
    // The line adds paths. The repository's own two go without being named.
    n.write("CLAUDE.md", "Not named by the policy.\n");
    n.write(".claude/agents/builder.md", "Builder.\n");
    n.write(".claude/agents/mine.md", "The person's own.\n");
    n.write(".claude/settings.local.json", "{}\n");
    n.write(
        ".claude/.bf-harness",
        r#"{"version": "1", "files": [{"path": "agents/builder.md", "sha256": "0"},
            {"path": "settings.local.json", "sha256": "0"}]}"#,
    );
    n.write("factory/notes.txt", "Not the engine's.\n");
    n.sync();
    let mut went = n.in_head();
    went.sort();
    assert_eq!(
        went,
        [
            ".claude/.bf-harness",
            ".claude/agents/builder.md",
            "CLAUDE.md",
            "STYLE.md",
            "docs/rules/one.md",
            "factory/policy.md",
        ]
    );
}

#[test]
fn a_file_that_git_ignores_is_never_forced_in() {
    let n = net();
    let gi = n.read(".gitignore");
    let secret = format!("{}/secret.md", n.records());
    n.write(".gitignore", &format!("{gi}secret.md\n"));
    n.git(&["commit", "-q", "-am", "ignore it"]);
    n.write(&secret, "# Secret\n");
    let text = n.sync().stdout;
    assert!(text.contains(&secret) && text.contains("ignores"), "{text}");
    let (held, _) = hermetic_git(&n.bare(), &["cat-file", "-e", &format!("main:{secret}")]);
    assert!(!held, "an ignored file went to the remote");
}

#[test]
fn a_factory_that_git_ignores_as_a_whole_is_a_no() {
    let n = bare_net();
    let gi = n.read(".gitignore");
    n.write(".gitignore", &format!("{gi}factory/\n"));
    n.git(&["rm", "-r", "-q", "--cached", "factory"]);
    n.git(&["add", ".gitignore"]);
    n.git(&["commit", "-q", "-m", "keep the factory private"]);
    n.git(&["push", "-q", "-u", "origin", "main"]);
    let config = n.read("factory/config.toml");
    let said = n.no();
    assert!(said.contains("ignores"), "{said}");
    assert_eq!(n.read("factory/config.toml"), config);
    assert!(n.check()["uncommitted"].as_array().is_none_or(Vec::is_empty));
}

#[test]
fn the_check_prints_both_sides_and_changes_nothing() {
    let n = net();
    let dir = n.records();
    n.pushed_elsewhere(&format!("{dir}/there.md"), "# There\n");
    n.git(&["fetch", "-q"]);
    n.write("app.txt", "better\n");
    n.git(&["commit", "-q", "-am", "Better app"]);
    n.write(&format!("{dir}/here.md"), "# Here\n");
    n.write("other.txt", "not the factory's\n");
    // With the remote gone, a call to it would fail.
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let (head, status) = (n.head(), n.git(&["status", "--porcelain"]));
    let v = n.check();
    assert_eq!(v["uncommitted"], serde_json::json!([format!("{dir}/here.md")]));
    assert!(v["not_pushed"][0].as_str().unwrap().contains("Better app"), "{v}");
    assert_eq!(v["not_pushed"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["only_remote"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(
        v["only_remote_files"],
        serde_json::json!([format!("{dir}/there.md")])
    );
    assert!(v["fetched"].is_string(), "{v}");
    let o = n.fx.bf(&["sync", "--check"]);
    assert!(o.stdout.contains("Better app"), "{}", o.all());
    assert!(o.stdout.contains("last fetch at"), "{}", o.all());
    assert_eq!(n.fx.bf(&["sync", "--check", "now"]).code, 0, "it only looks");
    assert_eq!((n.head(), n.git(&["status", "--porcelain"])), (head, status));
}

fn checklist(n: &Net) -> String {
    let o = n.fx.bf(&["next", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["checklist"].to_string()
}

#[test]
fn the_checklist_counts_the_files_the_remote_lacks_until_a_sync() {
    let n = net();
    assert!(!checklist(&n).contains("bf sync"), "{}", checklist(&n));
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    n.write(&format!("{}/b.md", n.records()), "# B\n");
    let said = checklist(&n);
    assert!(said.contains("of 2 of the factory's files"), "{said}");
    assert!(said.contains("bf sync"), "{said}");
    n.sync();
    assert!(!checklist(&n).contains("bf sync"), "{}", checklist(&n));
}

#[test]
fn a_project_that_never_ran_a_sync_gets_no_line_and_still_the_notice() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    assert!(!checklist(&n).contains("bf sync"), "{}", checklist(&n));
    let input = serde_json::json!({"target": "cloud", "prompt": "go"});
    let said = told(&n, "s-1", "mcp__ccd_session__start_session", input);
    assert!(said.contains("Run `bf sync` first"), "{said}");
}

#[test]
fn commits_of_the_product_alone_bring_no_line_and_no_notice() {
    let quiet = |n: &Net| {
        assert!(!checklist(n).contains("bf sync"), "{}", checklist(n));
        let input = serde_json::json!({"target": "cloud", "prompt": "go"});
        assert_eq!(told(n, "s-1", "mcp__ccd_session__start_session", input), "");
        let v = n.check();
        assert!(v["not_pushed"].to_string().contains("Better app"), "{v}");
    };
    let n = net();
    n.write("app.txt", "better\n");
    n.git(&["commit", "-q", "-am", "Better app"]);
    quiet(&n);
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    let said = checklist(&n);
    assert!(said.contains("of 1 of the factory's files"), "{said}");

    // Where git ignores the factory, a sync would carry nothing at all.
    let n = bare_net();
    let gi = n.read(".gitignore");
    n.write(".gitignore", &format!("{gi}factory/\n"));
    n.write("CLAUDE.md", "Knock first.\n");
    n.git(&["rm", "-r", "-q", "--cached", "factory"]);
    n.git(&["add", ".gitignore", "CLAUDE.md"]);
    n.git(&["commit", "-q", "-m", "keep the factory private"]);
    n.git(&["push", "-q", "-u", "origin", "main"]);
    let config = n.read("factory/config.toml");
    n.write("factory/config.toml", &format!("state_branch = \"main\"\n{config}"));
    n.write("CLAUDE.md", "Knock twice.\n");
    n.git(&["commit", "-q", "-am", "Better app"]);
    quiet(&n);
}

/// What the hook before a tool call adds for Claude. The call is never refused.
fn told(n: &Net, session: &str, tool: &str, input: serde_json::Value) -> String {
    let payload = serde_json::json!({
        "session_id": session,
        "cwd": n.root().to_string_lossy(),
        "hook_event_name": "PreToolUse",
        "tool_name": tool,
        "tool_input": input,
    });
    let root = n.root().to_string_lossy().to_string();
    let o = n
        .fx
        .bf_stdin(n.root(), &["guard", "--root", &root], &payload.to_string());
    let v = o.json();
    assert_ne!(v["hookSpecificOutput"]["permissionDecision"], "deny", "{v}");
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[test]
fn a_session_started_elsewhere_is_told_what_the_remote_lacks() {
    let n = net();
    let cloud = || {
        let input = serde_json::json!({"target": "cloud", "prompt": "go"});
        told(&n, "s-1", "mcp__ccd_session__start_session", input)
    };
    assert_eq!(cloud(), "", "the remote has everything");
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    for _ in 0..2 {
        assert!(cloud().contains("Run `bf sync` first"), "each start is told");
    }
    let line = serde_json::json!({"command": "claude --remote 'do the job'"});
    assert!(told(&n, "s-1", "Bash", line).contains("Run `bf sync` first"));
    let here = serde_json::json!({"target": "local", "prompt": "go"});
    assert_eq!(told(&n, "s-1", "mcp__ccd_session__start_session", here), "");
}

#[test]
fn the_first_sync_to_a_remote_is_told_what_it_gives_away() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    let sync = |s: &str| told(&n, s, "Bash", serde_json::json!({"command": "bf sync"}));
    assert!(sync("s-1").contains("should be private"));
    assert_eq!(sync("s-1"), "", "once in a session");
    let check = serde_json::json!({"command": "bf sync --check"});
    assert_eq!(told(&n, "s-2", "Bash", check), "");
    n.sync();
    assert_eq!(sync("s-3"), "", "this machine has pushed there");
}

/// One round trip: the key machine writes a job, a clone without the key does it and hands it back.
#[test]
fn a_job_goes_out_and_comes_back_with_what_the_clone_recorded() {
    let n = net();
    let p = n.fx.project();
    let job = n.rel(&p.layout.jobs_dir().join("door"));
    let back = n.rel(&p.layout.handbacks_dir().join("door"));
    n.write(&job, "for: builder\n\nFix the door.\n");
    n.sync();

    // A cloud session starts on a branch of its own.
    let k = n.keyless();
    git(&k.root, &["switch", "-q", "-c", "mine"]);
    let o = k.bf(&["sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("switch main"), "{}", o.all());
    git(&k.root, &["switch", "-q", "main"]);

    // The one-line brief names the repository and this command, and no intent.
    let state = k.state.to_string_lossy().to_string();
    let fresh = [
        ("BF_STATE_HOME", state.as_str()),
        ("BF_TEST_NO_CURRENT", "1"),
        ("CLAUDE_CODE_SESSION_ID", "5c1d7f7e-aaaa-bbbb-cccc-1234567890ab"),
    ];
    let o = n.fx.bf_env(&k.root, &["job", "show", "door"], "", &fresh);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Fix the door."), "{}", o.all());
    k.ok(&["next"]);
    let decision = [
        "decision", "add", "--important", "--what", "A new hinge", "--why", "it was worn",
        "--undo", "put the old one back", "--redo-cost", "an hour",
    ];
    k.ok(&decision);
    k.ok(&["cleanup", "add", "build", "/tmp/hinge", "--why", "a build folder"]);
    k.ok(&["verify", "run", "builds", "--", "true"]);
    put(&k.root, &back, "state: done\n\nThe hinge is new.\n");
    let sent = k.ok(&["sync"]).stdout;
    assert!(sent.contains("hand-backs 1"), "{sent}");
    assert!(sent.contains("own files 1"), "{sent}");

    let log = n.read(&n.log());
    let came = n.sync().stdout;
    assert!(came.contains("hand-backs 1"), "{came}");
    let list = n.fx.must(&["job", "list"]).stdout;
    assert!(list.contains("door, open, for: builder, hand-back: done"), "{list}");
    assert!(checklist(&n).contains("still open: door"));
    let decisions = n.fx.must(&["decision", "list"]).stdout;
    let line = |text: &str, part: &str| {
        text.lines().find(|l| l.contains(part)).unwrap_or("").to_string()
    };
    assert!(line(&decisions, "A new hinge").contains("not sealed"), "{decisions}");
    let left = n.fx.must(&["cleanup", "list", "--no-size"]).stdout;
    assert!(line(&left, "/tmp/hinge").contains("not sealed"), "{left}");
    let receipt = fs::read_dir(p.receipts_dir())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("from-"))
        .expect("the receipt of the clone's check came");
    let receipt = fs::read_to_string(receipt.path()).unwrap();
    assert!(receipt.contains("sealed = false"), "{receipt}");
    // Nothing of it entered the log. The one new line says which ids the list has shown, so that a later word of
    // the human can cover them.
    let now = n.read(&n.log());
    let new = now.strip_prefix(&log).expect("the log only grows");
    assert!(new.lines().all(|l| l.contains("\"kind\":\"list.shown\"")), "{new}");
    assert!(!new.contains("hinge"), "{new}");
    n.fx.must(&["log", "--verify"]);
}

#[cfg(unix)]
#[test]
fn a_remote_that_moves_during_the_push_is_fetched_and_tried_once_more() {
    let n = net();
    let dir = n.records();
    let there = n.elsewhere();
    put(&there, &format!("{dir}/there.md"), "# There\n");
    git(&there, &["add", "-A"]);
    git(&there, &["commit", "-q", "-m", "from elsewhere"]);
    git(&there, &["push", "-q", "origin", "main:waiting"]);
    // Between what the push saw and what it writes, the branch moves on: at the first push only.
    let moves = "[ -e moved ] && exit 0\ntouch moved\n\
        env -u GIT_QUARANTINE_PATH git update-ref refs/heads/main refs/heads/waiting";
    hook(&n, "pre-receive", moves);
    n.write(&format!("{dir}/here.md"), "# Here\n");
    let text = n.sync().stdout;
    assert!(n.bare().join("moved").exists());
    assert!(text.contains("Came from origin/main: records 1"), "{text}");
    assert_eq!(n.at_remote(&format!("{dir}/here.md")).trim(), "# Here");
    assert_eq!(n.read(&format!("{dir}/there.md")), "# There\n");
    assert_eq!(n.head(), n.tip());

    // One that moves at every push is told after the second try.
    hook(&n, "pre-receive", "env -u GIT_QUARANTINE_PATH git update-ref refs/heads/main \
        $(git -c user.name=t -c user.email=t@example.com commit-tree -p main -m again main^{tree})");
    n.write(&format!("{dir}/more.md"), "# More\n");
    let said = n.no();
    assert!(said.contains("did not take the push"), "{said}");
}

#[test]
fn a_file_the_installer_took_out_leaves_the_remote_too() {
    let n = net();
    let old = ".claude/agents/designer.md";
    n.write(old, "Designer.\n");
    n.git(&["add", old]);
    n.git(&["commit", "-q", "-m", "an installation without a list"]);
    n.write(".claude/.bf-harness", r#"{"version": "1", "files": [{"path": "agents/designer.md"}]}"#);
    n.sync();
    assert_eq!(n.at_remote(old).trim(), "Designer.");
    fs::remove_file(n.root().join(old)).unwrap();
    n.write(
        ".claude/.bf-harness",
        r#"{"version": "1", "files": [{"path": "agents/designer.md", "removed": true}]}"#,
    );
    n.sync();
    assert!(!hermetic_git(&n.bare(), &["cat-file", "-e", &format!("main:{old}")]).0);
    // A file that stands there again is the person's own and is not carried.
    n.write(old, "Mine.\n");
    n.sync();
    assert!(!hermetic_git(&n.bare(), &["cat-file", "-e", &format!("main:{old}")]).0);
}

/// A branch `feature` with a commit of its own, merged here with `extra` added to the merge commit alone.
fn merged_here(n: &Net, feature: &str, extra: impl Fn(&Net)) {
    n.git(&["switch", "-q", "-c", "feature"]);
    n.write(feature, "feature\n");
    n.git(&["add", feature]);
    n.git(&["commit", "-q", "-m", "a feature"]);
    n.git(&["switch", "-q", "main"]);
    n.git(&["merge", "-q", "--no-ff", "--no-commit", "feature"]);
    extra(n);
    n.git(&["commit", "-q", "-m", "the merge"]);
}

#[test]
fn what_stands_only_in_a_merge_commit_is_never_dropped() {
    let n = net();
    merged_here(&n, "feature.txt", |n| {
        n.write("only.txt", "only in the merge\n");
        n.write("app.txt", "changed in the merge\n");
        n.git(&["add", "only.txt", "app.txt"]);
    });
    n.pushed_elsewhere("other.txt", "moved\n");
    let (head, tip) = (n.head(), n.tip());
    let said = n.no();
    assert!(said.contains("app.txt, only.txt"), "{said}");
    assert!(!said.contains("feature.txt"), "{said}");
    assert_eq!((n.head(), n.tip()), (head, tip), "nothing moved");
    assert_eq!(n.read("only.txt"), "only in the merge\n");
    assert_eq!(n.git(&["worktree", "list"]).lines().count(), 1);

    // The way out that the text gives keeps the merge on a branch of its own. What it held stays in the files here, and the
    // remote moved, so the next text says how those are set aside. Nothing sends them.
    run_printed(n.root(), &printed(&said, "git -C")[0]);
    let kept = n.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]);
    assert_eq!(n.read("only.txt"), "only in the merge\n");
    run_printed(n.root(), &printed(&n.no(), "git -C")[0]);
    n.sync();
    for file in ["only.txt", "feature.txt"] {
        assert!(!hermetic_git(&n.bare(), &["cat-file", "-e", &format!("main:{file}")]).0, "{file}");
    }
    assert_eq!(n.at_remote("app.txt").trim(), "app");
    for (file, text) in [("only.txt", "only in the merge"), ("app.txt", "changed in the merge"), ("feature.txt", "feature")] {
        assert_eq!(n.git(&["show", &format!("{}:{file}", kept.trim())]).trim(), text, "{file}");
    }
    assert_eq!(n.at_remote("other.txt").trim(), "moved");
}

#[test]
fn a_merge_commit_with_nothing_of_its_own_goes_as_one_line_with_a_log_that_both_sides_wrote() {
    let n = net();
    let feature = format!("{}/feature.md", n.records());
    merged_here(&n, &feature, |_| {});
    n.pushed_elsewhere("other.txt", "moved\n");
    n.fx.human("a word written here");
    n.sync();
    assert_eq!(n.at_remote(&feature).trim(), "feature");
    assert_eq!(n.read("other.txt"), "moved\n");
    assert_eq!(n.git(&["rev-list", "--merges", "HEAD"]).trim(), "");
    assert_eq!(n.head(), n.tip());
}

/// Put an ignore file into the person's own git settings, which only their home names.
fn ignores_at_home(n: &Net, rules: &str) {
    let home = n.fx.state_base.parent().unwrap().join("moved-home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("my-ignores"), rules).unwrap();
    fs::write(home.join(".gitconfig"), "[core]\n\texcludesFile = ~/my-ignores\n").unwrap();
}

#[test]
fn a_file_that_the_persons_own_settings_ignore_is_not_carried() {
    let n = net();
    ignores_at_home(&n, "secret.md\n");
    let secret = format!("{}/secret.md", n.records());
    n.write(&secret, "# Secret\n");
    n.write(&format!("{}/a.md", n.records()), "# A\n");
    let waits = n.check()["uncommitted"].to_string();
    assert!(waits.contains("a.md") && !waits.contains("secret.md"), "{waits}");
    let text = n.sync().stdout;
    assert!(text.contains(&secret) && text.contains("ignores"), "{text}");
    assert_eq!(n.in_head(), [format!("{}/a.md", n.records())]);
}

/// Another process holds the log while a sync waits for it, and meanwhile the person has git ignore a file.
#[test]
fn a_file_that_the_person_ignores_while_a_sync_waits_for_a_log_stays_here() {
    let stop = serde_json::json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "hook_event_name": "Stop"});
    for (args, input) in [(&["hook", "stop"][..], stop.to_string()), (&["sync"], String::new())] {
        let n = net();
        let (secret, plain) = (format!("{}/secret.md", n.records()), format!("{}/a.md", n.records()));
        n.write(&secret, "# Secret\n");
        n.write(&plain, "# A\n");
        // This git tells when the sync has asked what is ignored, which is its last question before it takes the logs.
        let asked = n.tmp.path().join("asked");
        let git = n.tmp.path().join("git");
        let script = format!(
            "#!/bin/sh\ngit \"$@\"\ncode=$?\ncase \"$*\" in *' --ignored '*) touch '{}' ;; esac\nexit $code\n",
            asked.display()
        );
        fs::write(&git, script).unwrap();
        fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let policy = n.read("factory/policy.toml");
        let line = policy.lines().find(|l| l.starts_with("git = ")).unwrap();
        n.fx.set_policy(line, &format!("git = \"{}\"", git.display()));
        // The end of a turn syncs where the key comes from the environment.
        let key = n.fx.project().read_key().unwrap();
        let env = [(bf::key::VARIABLE, key.as_str())];
        if args[0] == "hook" {
            fs::remove_file(n.fx.state_dir().join("key")).unwrap();
        }
        let held = fs::File::open(n.fx.project().engine_lock_file("log.lock")).unwrap();
        held.lock().unwrap();
        let o = std::thread::scope(|s| {
            let run = s.spawn(|| n.fx.bf_env(n.root(), args, &input, &env));
            while !asked.exists() && !run.is_finished() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            ignores_at_home(&n, "secret.md\n");
            held.unlock().unwrap();
            run.join().unwrap()
        });
        assert!(asked.exists() && o.code == 0, "{args:?}: {}", o.all());
        let sent = git_files(&n.bare());
        assert!(sent.contains(&plain), "{args:?}: {}", o.all());
        assert!(!sent.contains(&secret), "{args:?}: an ignored file went to the remote");
    }
}

/// The files of the main branch.
fn git_files(repo: &Path) -> Vec<String> {
    let all = git(repo, &["ls-tree", "-r", "--name-only", "main"]);
    all.lines().map(str::to_string).collect()
}

#[test]
fn a_factory_that_the_persons_own_settings_ignore_is_a_no() {
    let n = bare_net();
    n.git(&["rm", "-r", "-q", "--cached", "factory"]);
    n.git(&["commit", "-q", "-m", "keep the factory private"]);
    n.git(&["push", "-q", "-u", "origin", "main"]);
    ignores_at_home(&n, "factory/\n");
    let tip = n.tip();
    let said = n.no();
    assert!(said.contains("ignores") && said.contains("check-ignore -v"), "{said}");
    assert_eq!(n.tip(), tip, "nothing was pushed");
    // Settings that git cannot read are no leave to carry everything.
    let home = n.fx.state_base.parent().unwrap().join("moved-home");
    fs::write(home.join(".gitconfig"), "[core\n").unwrap();
    let o = n.fx.bf(&["sync"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(n.tip(), tip, "nothing was pushed");
}

#[test]
fn an_ignored_file_that_the_remote_brings_is_named_and_kept() {
    let n = net();
    let gi = n.read(".gitignore");
    n.write(".gitignore", &format!("{gi}*.env\nlocal\n"));
    n.git(&["commit", "-q", "-am", "ignore them"]);
    n.sync();
    // A file, a file where a folder has to be, and a folder where a file has to be.
    let dir = n.elsewhere();
    put(&dir, "my.env", "theirs\n");
    put(&dir, "same.env", "same\n");
    put(&dir, "local/in.txt", "theirs\n");
    put(&dir, "deep.env", "theirs\n");
    git(&dir, &["add", "-f", "-A", "."]);
    git(&dir, &["add", "-f", "my.env", "same.env", "local/in.txt", "deep.env"]);
    git(&dir, &["commit", "-q", "-m", "theirs"]);
    git(&dir, &["push", "-q", "origin", "main"]);
    n.write("my.env", "mine\n");
    n.write("same.env", "same\n");
    n.write("local", "mine\n");
    n.write("deep.env/mine.txt", "mine\n");
    let head = n.head();
    let said = n.no();
    assert!(said.contains(": deep.env/mine.txt, local, my.env."), "{said}");
    assert_eq!(n.head(), head, "nothing moved");
    for file in ["my.env", "local", "deep.env/mine.txt"] {
        assert_eq!(n.read(file), "mine\n", "{file}");
    }
    // The way out that the text gives.
    for file in ["my.env", "local", "deep.env"] {
        fs::rename(n.root().join(file), n.tmp.path().join(file)).unwrap();
    }
    n.sync();
    assert_eq!(n.read("my.env"), "theirs\n");
    assert_eq!(n.head(), n.tip());
}

#[test]
fn a_staged_change_that_the_file_itself_no_longer_has_stays_staged() {
    let n = net();
    n.write("app.txt", "staged\n");
    n.git(&["add", "app.txt"]);
    n.write("app.txt", "app\n");
    n.pushed_elsewhere("other.txt", "moved\n");
    let said = n.no();
    assert!(said.contains("app.txt"), "{said}");
    assert_eq!(n.git(&["show", ":app.txt"]).trim(), "staged");
}

#[test]
fn the_check_says_that_no_branch_is_checked_out() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    n.git(&["checkout", "-q", "--detach"]);
    // It says what the sync then does, and nobody has to name a branch.
    let o = n.fx.bf(&["sync", "--check"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("No branch is checked out"), "{}", o.all());
    assert!(o.stdout.contains("A sync would take main"), "{}", o.all());
    assert!(n.sync().stdout.contains("state branch is main"));
}

#[test]
fn a_sync_with_words_before_it_is_told_too_and_of_the_folder_it_names() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    let sync = |s: &str, line: &str| told(&n, s, "Bash", serde_json::json!({ "command": line }));
    let said = sync("s-1", "bf --root /x sync");
    assert!(said.contains("should be private") && said.contains("pre-push"), "{said}");
    assert_eq!(sync("s-2", "bf --root /x sync --check"), "");
    let other = n.elsewhere();
    git(&other, &["remote", "rename", "origin", "elsewhere"]);
    let line = format!("bf -C '{}' sync", other.display());
    assert!(sync("s-3", &line).contains("to elsewhere"), "{}", sync("s-4", &line));
}

/// The commands between back quotes in a text that begin with one of these words.
pub fn printed(text: &str, start: &str) -> Vec<String> {
    let parts = text.split('`').skip(1).step_by(2);
    parts.filter(|c| c.starts_with(start)).map(str::to_string).collect()
}

/// Run a printed command as a person would, in `dir`.
pub fn run_printed(dir: &Path, command: &str) {
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c").arg(command).current_dir(dir);
    for who in ["AUTHOR", "COMMITTER"] {
        sh.env(format!("GIT_{who}_NAME"), "T");
        sh.env(format!("GIT_{who}_EMAIL"), "t@t");
    }
    let done = hermetic(sh).output().unwrap();
    let why = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{command}: {why}");
}

/// The copies that printed commands made below git's folder.
pub fn kept_copies(root: &Path) -> Vec<String> {
    let all = fs::read_dir(root.join(".git")).unwrap().flatten().map(|e| e.path());
    let mut all: Vec<PathBuf> =
        all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("bf-kept-")).collect();
    all.sort();
    all.iter().map(|p| fs::read_to_string(p).unwrap()).collect()
}

#[test]
fn a_work_branch_is_neither_published_nor_taken_for_the_state() {
    let n = bare_net();
    n.git(&["push", "-q", "-u", "origin", "main"]);
    n.git(&["switch", "-q", "-c", "work"]);
    n.write("private.txt", "mine\n");
    n.git(&["add", "private.txt"]);
    n.git(&["commit", "-q", "-m", "Private work"]);
    // The remote holds the log on `main`, so that is the one, and the commit stays here.
    let said = n.sync().stdout;
    assert!(said.contains("state branch is main") && !said.contains("Private work"), "{said}");
    assert!(!hermetic_git(&n.bare(), &["rev-parse", "--verify", "work"]).0);
    assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("Private work"));
}

#[test]
fn a_named_state_branch_with_no_upstream_names_the_commits_too() {
    let n = net();
    n.write("private.txt", "mine\n");
    n.git(&["add", "private.txt"]);
    n.git(&["commit", "-q", "-m", "Private work"]);
    n.git(&["branch", "--unset-upstream"]);
    let said = n.no();
    assert!(said.contains("Private work") && !said.contains("push -u"), "{said}");
    assert!(!said.contains("Factory state"), "the remote holds the others: {said}");
    // The remote has the branch: as printed, it is tracked again and the commit stays here.
    run_printed(n.root(), &printed(&said, "git -C")[0]);
    n.sync();
    assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("Private work"));
    assert!(n.git(&["log", "--format=%s", "--branches=kept-*"]).contains("Private work"));
    assert_eq!(n.git(&["config", "branch.main.remote"]).trim(), "origin");
}

#[test]
fn a_sync_killed_while_git_made_its_working_copy_does_not_stop_the_next() {
    let n = net();
    let dir = n.records();
    let git_dir = n.root().join(".git");
    // The notes as git leaves them: before the commit is known, and before the place is.
    for with_place in [true, false] {
        let note = git_dir.join("worktrees/bf-sync");
        fs::create_dir_all(&note).unwrap();
        fs::write(note.join("HEAD"), format!("{}\n", "0".repeat(40))).unwrap();
        fs::write(note.join("commondir"), "../..\n").unwrap();
        fs::write(note.join("locked"), "initializing\n").unwrap();
        if with_place {
            let place = fs::canonicalize(&git_dir).unwrap().join("bf-sync/.git");
            fs::write(note.join("gitdir"), format!("{}\n", place.display())).unwrap();
        }
        n.pushed_elsewhere(&format!("{dir}/there-{with_place}.md"), "# There\n");
        n.write(&format!("{dir}/here-{with_place}.md"), "# Here\n");
        n.sync();
        assert_eq!(n.head(), n.tip());
        assert!(!note.exists());
    }
    // A working copy of the person's own with that name stays.
    let own = n.tmp.path().join("bf-sync");
    n.git(&["worktree", "add", "-q", "--detach", own.to_str().unwrap(), "HEAD"]);
    n.sync();
    assert_eq!(n.git(&["worktree", "list"]).lines().count(), 2);
}

#[test]
fn a_machine_that_lost_its_key_is_told_of_the_lines_that_only_it_has() {
    let n = net();
    let k = n.keyless();
    let log = n.log();
    let was = n.read(&log);
    let mine = format!("{was}{{\"seq\":99,\"only\":\"here\"}}\n");
    let copies = |text: &str| -> Vec<String> {
        let all = printed(text, "{ test -e ");
        assert_eq!(all.len(), 1, "{text}");
        assert!(text.contains("1 line(s) that only this clone has"), "{text}");
        assert!(text.contains("put the project's key back"), "{text}");
        run_printed(&k.root, &all[0]);
        kept_copies(&k.root)
    };
    // The remote moved, and the change here is in no commit.
    put(&k.root, &log, &mine);
    n.write("app.txt", "better\n");
    n.git(&["commit", "-q", "-am", "Better app"]);
    n.git(&["push", "-q"]);
    n.sync();
    let o = k.bf(&["sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(copies(&o.all()), std::slice::from_ref(&mine));
    assert_eq!(fs::read_to_string(k.root.join(&log)).unwrap(), was);
    k.ok(&["sync"]);
    // The same for a change that somebody committed.
    let more = mine.replace("here", "here too");
    put(&k.root, &log, &more);
    git(&k.root, &["commit", "-q", "-am", "by hand"]);
    let o = k.bf(&["sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(copies(&o.all()).contains(&more));
    assert_eq!(fs::read_to_string(k.root.join(&log)).unwrap(), was);
    k.ok(&["sync"]);
    assert_eq!(n.at_remote(&log).trim(), was.trim());
}

/// Nothing is left to commit then, which is no failure.
#[test]
fn a_file_that_was_only_taken_out_of_the_index_stops_no_sync() {
    let n = net();
    let rel = format!("{}/door.md", n.records());
    n.write(&rel, "# Door\n");
    n.sync();
    let before = n.head();
    n.git(&["rm", "-q", "--cached", &rel]);
    n.sync();
    assert_eq!(n.head(), before);
    assert_eq!(n.git(&["status", "--porcelain", "-uall", "factory"]), "");
}
