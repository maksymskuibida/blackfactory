//! The first sync as somebody meets it who follows the README, with a remote whose first branch holds code. In a workspace
//! the records get a branch without that code, in a project folder they are offered the first branch and no step leaves the code, and every command that
//! is printed on the way is followed as it stands. Each remote is a bare repository in a temporary folder.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::sync_no_branch::{put, rev};
use crate::sync_remote::{printed, run_printed};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SESSION: &str = "c7777777-7777-4777-8777-777777777777";

/// A folder with a factory in it, and its remote, whose first branch `trunk` holds code.
struct Place {
    fx: Fx,
    bare: PathBuf,
    root: PathBuf,
}

/// The remote, with two commits of code on `trunk`. The folder of the factory is still to be made.
fn remote() -> Place {
    let fx = Fx::new();
    let base = fx.root.parent().unwrap().to_path_buf();
    let (bare, code) = (base.join("shop.git"), base.join("code"));
    git(&base, &["init", "-q", "--bare", "-b", "trunk", "shop.git"]);
    no_auto_maintenance(&bare);
    fs::create_dir_all(&code).unwrap();
    git(&code, &["init", "-q", "-b", "trunk"]);
    no_auto_maintenance(&code);
    for n in ["one", "two"] {
        put(&code, "app.txt", &format!("{n}\n"));
        put(&code, "src/lib.txt", n);
        git(&code, &["add", "-A"]);
        git(&code, &["commit", "-q", "-m", n]);
    }
    git(&code, &["push", "-q", bare.to_str().unwrap(), "trunk"]);
    let root = base.join("shop-factory");
    Place { fx, bare, root }
}

/// The policy of the fixture says where the transcripts of these tests lie.
fn with_policy(place: &Place) {
    let from = place.fx.root.join("factory/policy.toml");
    fs::create_dir_all(place.root.join("factory")).unwrap();
    fs::copy(from, place.root.join("factory/policy.toml")).unwrap();
}

/// The steps of the README for a workspace, in their order, on the branch `main`.
fn workspace() -> Place {
    Place::kept("sync_first::workspace", new_workspace)
}

/// The same, built through every call.
fn new_workspace() -> Place {
    let place = remote();
    let (root, bare) = (place.root.clone(), place.bare.to_str().unwrap().to_string());
    with_policy(&place);
    git(&root, &["init", "-q", "-b", "main"]);
    no_auto_maintenance(&root);
    place.ok(&["init", "--workspace", "--name", "shop"]);
    git(&root, &["clone", "-q", &bare, "app"]);
    no_auto_maintenance(&root.join("app"));
    place.ok(&["repo", "add", "app", "./app"]);
    place.installs(&["--workspace"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "Add Black Factory"]);
    git(&root, &["remote", "add", "origin", &bare]);
    place
}

/// The same for a project folder: a clone of the code.
fn project_folder() -> Place {
    Place::kept("sync_first::project_folder", new_project_folder)
}

/// The same, built through every call.
fn new_project_folder() -> Place {
    let place = remote();
    let root = place.root.clone();
    git(root.parent().unwrap(), &["clone", "-q", place.bare.to_str().unwrap(), "shop-factory"]);
    no_auto_maintenance(&root);
    with_policy(&place);
    place.installs(&[]);
    place.ok(&["init", "--name", "shop"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "Add Black Factory"]);
    place
}

impl Place {
    fn kept(name: &str, build: fn() -> Place) -> Place {
        let fx = kept_start(name, &|| (build().fx, None)).0;
        let base = fx.root.parent().unwrap();
        Place { bare: base.join("shop.git"), root: base.join("shop-factory"), fx }
    }
    fn run(&self, args: &[&str], stdin: &str) -> Out {
        self.fx.bf_env(&self.root, args, stdin, &[("BF_SESSION", SESSION), ("BF_TEST_UNTIED", "1")])
    }
    fn ok(&self, args: &[&str]) -> Out {
        let o = self.run(args, "");
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o
    }
    fn no(&self, args: &[&str]) -> String {
        let o = self.run(args, "");
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert_four_parts(&o.all());
        o.stderr
    }
    fn key(&self) -> String {
        let mut p = bf::store::Project::discover_workspace(&self.root).unwrap();
        p.state_base = Some(self.fx.state_base.clone());
        p.read_key().unwrap()
    }
    fn installs(&self, more: &[&str]) {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/install.sh");
        let o = hermetic(Command::new("bash"))
            .arg(script)
            .args(more)
            .arg(&self.root)
            .env("BF_STATE_HOME", &self.fx.state_base)
            .env("BF_INSTALL_BUILD_COMMAND", "true")
            .env("BF_INSTALL_BIN", fixture("standin_bf_release.sh"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
    fn git(&self, args: &[&str]) -> String {
        git(&self.root, args)
    }
    fn at_remote(&self, args: &[&str]) -> String {
        git(&self.bare, args)
    }
    fn heads(&self) -> Vec<String> {
        let all = self.at_remote(&["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
        all.lines().map(str::to_string).collect()
    }
    fn on(&self) -> String {
        self.git(&["branch", "--show-current"])
    }
    fn says(&self, words: &str) {
        let payload = json!({"session_id": SESSION, "cwd": self.root, "permission_mode": "default",
            "transcript_path": self.fx.transcript_root().join("first.jsonl"),
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        let o = self.run(&["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }
    /// Follow a question as it is printed: the human types the sentence that it gives, and the command for a yes runs.
    fn yes(&self, question: &str, branch: &str) -> Out {
        let of = format!("branch {branch} of {}", self.bare.display());
        assert!(question.contains(&format!("to the {of}?")), "the question names both: {question}");
        let words = printed(question, "Yes, send it").remove(0);
        assert!(words.contains(&of), "{words}");
        self.says(&words);
        let command = printed(question, "bf sync --send yes").remove(0);
        self.follow(&command, &words)
    }
    /// Run a printed `bf` command as it stands.
    fn follow(&self, command: &str, words: &str) -> Out {
        let line = command.replace("\"<their words>\"", "WORDS");
        let line: Vec<&str> = line.split(' ').skip(1).map(|w| if w == "WORDS" { words } else { w }).collect();
        self.run(&line, "")
    }
    /// The state lies on this branch, whose history holds no code and shares no commit with the code.
    fn is_apart(&self, branch: &str) {
        let files = self.at_remote(&["ls-tree", "-r", "--name-only", branch]);
        let is_own = |path: &str| path.starts_with("factory/") || path.starts_with(".claude/") || path == ".gitignore";
        assert!(files.lines().all(is_own), "{files}");
        assert!(files.contains("factory/config.toml") && files.contains("factory/spaces/log/events.jsonl"), "{files}");
        let all = self.at_remote(&["log", "--format=", "--name-only", branch]);
        assert!(!all.contains("app.txt"), "{all}");
        let both = Command::new("git").arg("-C").arg(&self.bare).args(["merge-base", branch, "trunk"]).output().unwrap();
        assert!(!both.status.success(), "{branch} shares a commit with the code");
    }
    /// A sync goes on with this branch, carries a new record there, and asks nothing.
    fn goes_on(&self, branch: &str) {
        put(&self.root, "factory/jobs/later.md", "# Later\n");
        let o = self.ok(&["sync"]);
        assert!(!o.stdout.contains("state branch is"), "{}", o.stdout);
        assert_eq!(self.at_remote(&["show", &format!("{branch}:factory/jobs/later.md")]), "# Later");
        let o = self.ok(&["sync"]);
        assert!(o.stdout.contains(&format!("Went to origin/{branch}: nothing")), "{}", o.stdout);
    }
    fn trunk_is_untouched(&self) {
        assert_eq!(self.at_remote(&["log", "--format=%s", "trunk"]), "two\none");
    }
}

/// A seed of `factory-state` with these files, made by hand.
fn seed(place: &Place, files: &[(&str, &str)]) {
    let at = place.root.parent().unwrap().join("seed");
    fs::create_dir_all(&at).unwrap();
    git(&at, &["init", "-q", "-b", "factory-state"]);
    no_auto_maintenance(&at);
    for (path, text) in files {
        put(&at, path, text);
    }
    git(&at, &["add", "-A"]);
    git(&at, &["commit", "-q", "--allow-empty", "-m", "Seed"]);
    git(&at, &["push", "-q", place.bare.to_str().unwrap(), "factory-state"]);
}

/// The README's order: the branch that is checked out, `main`, holds the factory alone and is not the first one of the code.
#[test]
fn a_workspace_takes_the_branch_that_is_checked_out_and_never_the_code() {
    let place = workspace();
    let question = place.no(&["sync"]);
    assert!(!question.contains("branch trunk of"), "{question}");
    // The person's own commits go along when they hold the factory alone, and the question names them.
    let subject = place.git(&["log", "-1", "--format=%h %s"]);
    assert!(question.contains(&format!("These commits are pushed too: {subject}.")), "{question}");
    let o = place.yes(&question, "main");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("state branch is main"), "{}", o.stdout);
    place.is_apart("main");
    place.trunk_is_untouched();
    assert_eq!((place.on().as_str(), place.git(&["status", "--porcelain"]).as_str()), ("main", ""));
    place.goes_on("main");
}

/// The branch that is checked out has the name of the code's first one, so the records get one of their own.
#[test]
fn a_workspace_on_the_name_of_the_code_gets_a_branch_of_its_own() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    let question = place.no(&["sync"]);
    assert!(!question.contains("branch trunk of"), "{question}");
    let o = place.yes(&question, "factory-state");
    assert_eq!(o.code, 0, "{}", o.all());
    place.is_apart("factory-state");
    place.trunk_is_untouched();
    // The records go too from now on, and not the lines of the logs alone.
    assert_eq!((place.on().as_str(), place.git(&["status", "--porcelain"]).as_str()), ("factory-state", ""));
    assert!(o.stdout.contains("factory-state is checked out now"), "{}", o.stdout);
    place.goes_on("factory-state");
}

/// Files of the person beside the factory: they are not sent, and nothing here is lost.
#[test]
fn what_is_not_the_factorys_stays_out_of_the_new_branch() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    put(&place.root, "notes.md", "mine\n");
    place.git(&["add", "notes.md"]);
    place.git(&["commit", "-q", "-m", "My notes"]);
    let mine = rev(&place.root, "HEAD");
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "factory-state");
    assert_eq!(o.code, 0, "{}", o.all());
    place.is_apart("factory-state");
    assert_eq!((place.on().as_str(), rev(&place.root, "trunk")), ("factory-state", mine));
    assert_eq!(fs::read_to_string(place.root.join("notes.md")).unwrap(), "mine\n");
    assert!(o.stdout.contains("stay here on trunk"), "{}", o.stdout);
    place.goes_on("factory-state");
}

in_parts! {
    /// A seed that holds no log is no circle: it is taken by itself where it is the pick, when somebody names it, and when the
    /// configuration does.
    a_seeded_branch_is_taken [a b c d e f g h] => check_a_seeded_branch;
}

fn check_a_seeded_branch(part: Part) {
    let plain: &[(&str, &str)] = &[("README.md", "The records.\n")];
    let rows = [&[][..], plain].into_iter().flat_map(|files| ["itself", "name", "config", "tracked"].map(|by| (files, by)));
    for (files, by) in part.cells(rows) {
        let place = workspace();
        seed(&place, files);
        let mut words = vec!["sync"];
        match by {
            "itself" => drop(place.git(&["branch", "-q", "-m", "main", "trunk"])),
            "name" => words.extend(["--state-branch", "factory-state"]),
            "config" => {
                let file = place.root.join("factory/config.toml");
                let text = fs::read_to_string(&file).unwrap();
                fs::write(&file, format!("state_branch = \"factory-state\"\n{text}")).unwrap();
            }
            _ => {
                // The workspace was committed on the seed itself.
                place.git(&["fetch", "-q", "origin", "factory-state:refs/remotes/origin/factory-state"]);
                place.git(&["rebase", "-q", "origin/factory-state"]);
                place.git(&["branch", "-q", "-m", "main", "factory-state"]);
                place.git(&["branch", "-q", "-u", "origin/factory-state"]);
            }
        }
        let question = place.no(&words);
        let o = place.yes(&question, "factory-state");
        assert_eq!(o.code, 0, "{by}: {}", o.all());
        assert_eq!(place.heads(), ["factory-state", "trunk"], "{by}");
        place.trunk_is_untouched();
        assert_eq!(place.on(), "factory-state", "{by}: {}", o.all());
        assert_eq!(place.git(&["status", "--porcelain"]), "", "{by}: {}", o.all());
        assert_eq!(place.root.join("README.md").exists(), !files.is_empty(), "{by}");
        place.goes_on("factory-state");
    }
}

/// A new private repository as a host makes it, with a text about it and a licence on `main`: that is no code, so the records
/// go there, though the two histories begin apart.
#[test]
fn a_workspace_with_a_fresh_remote_of_its_own_goes_to_its_first_branch() {
    let mut place = workspace();
    let base = place.root.parent().unwrap().to_path_buf();
    git(&base, &["init", "-q", "--bare", "-b", "main", "own.git"]);
    let made = base.join("made");
    fs::create_dir_all(&made).unwrap();
    git(&made, &["init", "-q", "-b", "main"]);
    put(&made, "README.md", "Records.\n");
    put(&made, "LICENSE", "None.\n");
    git(&made, &["add", "-A"]);
    git(&made, &["commit", "-q", "-m", "Initial commit"]);
    place.bare = base.join("own.git");
    git(&made, &["push", "-q", place.bare.to_str().unwrap(), "main"]);
    place.git(&["remote", "set-url", "origin", place.bare.to_str().unwrap()]);
    let was = rev(&place.root, "HEAD");
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "main");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!((place.on().as_str(), place.git(&["status", "--porcelain"]).as_str()), ("main", ""), "{}", o.all());
    assert_eq!(fs::read_to_string(place.root.join("README.md")).unwrap(), "Records.\n");
    let kept = printed(&o.stdout.replace("here on kept-", "`kept-").replace(", which no sync", "`"), "kept-").remove(0);
    assert_eq!(rev(&place.root, &kept), was, "{}", o.stdout);
    place.goes_on("main");
}

/// In a project folder the first branch stays the default, and the question names it.
#[test]
fn a_project_folder_is_asked_about_the_first_branch() {
    let place = project_folder();
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "trunk");
    // The person's own commit holds files of the factory alone.
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(place.heads(), ["trunk"]);
    assert_eq!(place.at_remote(&["show", "trunk:app.txt"]), "two");
    place.goes_on("trunk");
}

/// The way of a project folder to `factory-state`, after a no to the first branch.
fn on_a_second_branch(place: &Place) {
    place.no(&["sync"]);
    let said = place.ok(&["sync", "--send", "no"]).stdout;
    let question = place.follow(&printed(&said, "bf sync --state-branch").remove(0), "");
    assert_eq!(question.code, 2, "{}", question.all());
    let o = place.yes(&question.stderr, "factory-state");
    assert_eq!(o.code, 0, "{}", o.all());
}

/// There the branch goes on from the code, as it did before, and the code stays checked out here. The lines of the logs go
/// from it.
#[test]
fn a_project_folder_stays_on_its_code_beside_a_second_branch() {
    let place = project_folder();
    let was = rev(&place.root, "HEAD");
    on_a_second_branch(&place);
    place.trunk_is_untouched();
    assert_eq!(place.at_remote(&["show", "factory-state:app.txt"]), "two");
    place.says("One more word.");
    place.ok(&["sync"]);
    assert!(place.at_remote(&["show", "factory-state:factory/spaces/log/events.jsonl"]).contains("One more word."));
    assert_eq!((place.on().as_str(), rev(&place.root, "HEAD")), ("trunk", was));
}

in_parts! {
    /// A machine without the key that stands on the code is not led away from it, whatever the state branch holds: the printed
    /// step makes a folder of its own for the records, and a sync there brings what is new.
    without_the_key_no_step_leaves_the_code [a b] => check_without_the_key;
}

fn check_without_the_key(part: Part) {
    for seeded in part.cells([false, true]) {
        let place = project_folder();
        if seeded {
            seed(&place, &[]);
        }
        on_a_second_branch(&place);
        // The code has the factory too, as when somebody pushed it by hand, and names the branch.
        place.git(&["add", "factory/config.toml"]);
        place.git(&["commit", "-q", "-m", "Name the branch"]);
        place.git(&["push", "-q", "origin", "trunk"]);
        let base = place.root.parent().unwrap().to_path_buf();
        git(&base, &["clone", "-q", place.bare.to_str().unwrap(), "second"]);
        let (second, state) = (base.join("second"), base.join("second-state"));
        fs::create_dir_all(&state).unwrap();
        let sync = |dir: &Path| place.fx.bf_env(dir, &["sync"], "", &[("BF_STATE_HOME", state.to_str().unwrap())]);
        for detached in [false, true] {
            if detached {
                git(&second, &["checkout", "-q", "--detach"]);
            }
            let was = rev(&second, "HEAD");
            let o = sync(&second);
            assert_eq!(o.code, 2, "{}", o.all());
            assert_four_parts(&o.all());
            assert!(!o.stderr.contains(" switch "), "{}", o.stderr);
            let clone = printed(&o.stderr, "git clone");
            match detached {
                false => run_printed(&second, &clone[0]),
                // The folder is there already.
                true => assert!(clone.is_empty() && o.stderr.contains("second-records && bf sync"), "{}", o.stderr),
            }
            assert_eq!((rev(&second, "HEAD"), second.join("app.txt").exists()), (was, true));
            place.says("A word for the other machine.");
            place.ok(&["sync"]);
            let records = base.join("second-records");
            assert_eq!(sync(&records).code, 0);
            let log = fs::read_to_string(records.join("factory/spaces/log/events.jsonl")).unwrap();
            assert!(log.contains("A word for the other machine."));
        }
    }
}

/// A push went through and then something stopped the sync: the text says what is on the remote, and that the rest is open.
#[test]
fn a_no_after_a_push_says_what_went() {
    let place = project_folder();
    put(&place.root, "private.txt", "mine\n");
    place.git(&["add", "private.txt"]);
    place.git(&["commit", "-q", "-m", "Private work"]);
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "trunk");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(place.at_remote(&["show", "trunk:factory/config.toml"]).contains("state_branch"), "{}", o.all());
    assert!(!o.stderr.contains("Nothing was pushed"), "{}", o.all());
    assert!(o.stderr.contains("had pushed the factory's state to origin/trunk"), "{}", o.all());
    assert!(o.stderr.contains("Private work"), "{}", o.all());
    // The next one pushes nothing, and says so.
    assert!(place.no(&["sync"]).contains("Nothing was pushed"));
    // The way that keeps the commit back leads on.
    let said = place.no(&["sync"]);
    let keep = printed(&said, "test ").remove(0);
    run_printed(&place.root, &keep);
    place.ok(&["sync"]);
}

/// A folder whose history has nothing to do with the remote's: nothing goes, and the first printed step leads on.
#[test]
fn a_folder_that_shares_no_commit_with_its_branch_is_told_before_a_push() {
    let place = project_folder();
    let before = place.at_remote(&["for-each-ref"]);
    place.git(&["checkout", "-q", "--orphan", "new"]);
    place.git(&["commit", "-q", "-m", "All anew"]);
    place.git(&["branch", "-q", "-M", "trunk"]);
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "trunk");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("share no commit"), "{}", o.all());
    assert_eq!(place.at_remote(&["for-each-ref"]), before);
    assert!(!o.stderr.contains("rebase"), "{}", o.stderr);
    let question = place.follow(&printed(&o.stderr, "bf sync --state-branch").remove(0), "");
    let o = place.yes(&question.stderr, "factory-state");
    assert_eq!(o.code, 0, "{}", o.all());
    place.trunk_is_untouched();
    assert_eq!(place.on(), "trunk");
}

/// The same where the branch in hand is `factory-state` itself: another name is printed, and it leads on.
#[test]
fn the_step_past_two_histories_never_names_the_branch_in_hand() {
    let place = project_folder();
    seed(&place, &[]);
    place.git(&["branch", "-q", "-m", "trunk", "factory-state"]);
    place.git(&["branch", "-q", "--unset-upstream"]);
    let question = place.no(&["sync", "--state-branch", "factory-state"]);
    let o = place.yes(&question, "factory-state");
    assert_eq!(o.code, 2, "{}", o.all());
    let command = printed(&o.stderr, "bf sync --state-branch").remove(0);
    assert_eq!(command, "bf sync --state-branch factory-state-2", "{}", o.stderr);
    let question = place.follow(&command, "");
    let o = place.yes(&question.stderr, "factory-state-2");
    assert_eq!(o.code, 0, "{}", o.all());
    place.says("After it.");
    place.ok(&["sync"]);
    assert!(place.at_remote(&["show", "factory-state-2:factory/spaces/log/events.jsonl"]).contains("After it."));
}

/// The branch here has the records' name and shares no commit with it, and the records are at the remote already. In a project
/// folder the printed step makes a folder that goes on with them.
#[test]
fn records_with_another_history_are_reached_in_a_folder_of_their_own() {
    let place = project_folder();
    let question = place.no(&["sync"]);
    assert_eq!(place.yes(&question, "trunk").code, 0);
    let config = place.git(&["config", "--get", "branch.trunk.remote"]);
    assert_eq!(config, "origin");
    place.git(&["checkout", "-q", "--orphan", "new"]);
    place.git(&["commit", "-q", "-m", "All anew"]);
    place.git(&["branch", "-q", "-M", "trunk"]);
    place.git(&["branch", "-q", "-u", "origin/trunk"]);
    let before = place.at_remote(&["for-each-ref"]);
    let said = place.no(&["sync"]);
    assert!(said.contains("share no commit") && !said.contains("rebase"), "{said}");
    assert_eq!(place.at_remote(&["for-each-ref"]), before);
    run_printed(&place.root, &printed(&said, "git clone")[0]);
    let mut beside = place.root.clone().into_os_string();
    beside.push("-records");
    let beside = Place { root: beside.into(), bare: place.bare.clone(), fx: place.fx };
    beside.goes_on("trunk");
}

/// A second machine works on the same branch, with this file.
fn from_elsewhere(place: &Place, branch: &str, path: &str, text: &str) {
    let at = place.root.parent().unwrap().join("elsewhere");
    if !at.exists() {
        git(at.parent().unwrap(), &["clone", "-q", "-b", branch, place.bare.to_str().unwrap(), "elsewhere"]);
    }
    git(&at, &["pull", "-q"]);
    put(&at, path, text);
    git(&at, &["add", "-A"]);
    git(&at, &["commit", "-q", "-m", "From elsewhere"]);
    git(&at, &["push", "-q", "origin", branch]);
}

in_parts! {
    /// A workspace needs no step: the engine goes on with the records itself, with each file as the side has it that wrote it
    /// last. Where nothing tells which side that is, nothing is written over, and both texts are there after the printed step.
    a_workspace_takes_up_records_with_another_history [a b] => check_another_history;
}

fn check_another_history(part: Part) {
    for parted in part.cells([false, true]) {
        let place = workspace();
        place.git(&["branch", "-q", "-m", "main", "trunk"]);
        let question = place.no(&["sync"]);
        assert_eq!(place.yes(&question, "factory-state").code, 0);
        for name in ["theirs", "mine"] {
            put(&place.root, &format!("factory/jobs/{name}.md"), "# One\n");
        }
        place.ok(&["sync"]);
        place.git(&["checkout", "-q", "--orphan", "new"]);
        place.git(&["commit", "-q", "-m", "All anew"]);
        place.git(&["branch", "-q", "-M", "factory-state"]);
        place.git(&["branch", "-q", "-u", "origin/factory-state"]);
        from_elsewhere(&place, "factory-state", "factory/jobs/theirs.md", "# Two\n");
        from_elsewhere(&place, "factory-state", "factory/jobs/new.md", "# New\n");
        put(&place.root, "factory/jobs/mine.md", "# Mine\n");
        if parted {
            put(&place.root, "factory/jobs/theirs.md", "# Mine too\n");
        }
        place.says("A word in between.");
        let o = place.ok(&["sync"]);
        assert!(place.at_remote(&["show", "factory-state:factory/spaces/log/events.jsonl"]).contains("A word in between."));
        let here = |name: &str| fs::read_to_string(place.root.join(format!("factory/jobs/{name}.md"))).unwrap_or_default();
        let there = |name: &str| place.at_remote(&["show", &format!("factory-state:factory/jobs/{name}.md")]);
        if parted {
            assert!(o.stdout.contains("stand in the way") && o.stdout.contains("factory/jobs/theirs.md"), "{}", o.stdout);
            assert_eq!((here("theirs").as_str(), there("theirs").as_str()), ("# Mine too\n", "# Two"));
            run_printed(&place.root, &printed(&o.stdout, "git clone")[0]);
            // The person settles it, and then the workspace goes on.
            put(&place.root, "factory/jobs/theirs.md", "# Two\n");
            place.ok(&["sync"]);
        } else {
            assert!(o.stdout.contains("goes on with factory-state now"), "{}", o.stdout);
        }
        assert_eq!((here("theirs").as_str(), here("new").as_str(), here("mine").as_str()), ("# Two\n", "# New\n", "# Mine\n"));
        assert_eq!((there("theirs").as_str(), there("mine").as_str()), ("# Two", "# Mine"));
        assert_eq!(place.git(&["status", "--porcelain"]), "");
        place.is_apart("factory-state");
        place.goes_on("factory-state");
        place.ok(&["log", "--verify", "--all"]);
    }
}

/// What 0.1.5 left behind: the records on a branch that stands on the code, and a workspace with a history of its own. Its
/// lines go, no code comes into the workspace, and the printed step gives the records a branch without code.
#[test]
fn a_workspace_whose_records_lie_on_the_code_is_led_off_it() {
    let place = workspace();
    let config = place.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("state_branch = \"factory-state\"\n{text}")).unwrap();
    let at = place.root.parent().unwrap().join("stuck");
    git(at.parent().unwrap(), &["clone", "-q", place.bare.to_str().unwrap(), "stuck"]);
    git(&at, &["checkout", "-q", "-b", "factory-state"]);
    copy_tree(&place.root.join("factory"), &at.join("factory"));
    git(&at, &["add", "-A"]);
    git(&at, &["commit", "-q", "-m", "Factory state"]);
    git(&at, &["push", "-q", "origin", "factory-state"]);
    let o = place.ok(&["sync"]);
    assert!(!place.root.join("app.txt").exists(), "{}", o.stdout);
    let command = printed(&o.stdout, "bf sync --state-branch").remove(0);
    let question = place.follow(&command, "");
    let o = place.yes(&question.stderr, "factory-state-2");
    assert_eq!(o.code, 0, "{}", o.all());
    place.is_apart("factory-state-2");
    assert_eq!(place.git(&["status", "--porcelain"]), "", "{}", o.all());
    place.goes_on("factory-state-2");
}

/// A shared remote takes no push to `factory-state` or to a waiting branch: the way of a workspace never leads to the code.
#[test]
fn a_shut_remote_offers_a_workspace_no_branch_with_code() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    let hook = place.bare.join("hooks/update");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho shut >&2\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let question = place.no(&["sync"]);
    let o = place.yes(&question, "factory-state");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.stderr.contains("--state-branch trunk"), "{}", o.stderr);
    assert_eq!(place.heads(), ["trunk"]);
}

in_parts! {
    /// A file that a person once committed below `factory/`, or beside it, is in no commit that a shared remote gets, also when
    /// a later commit took it out. A seed that the workspace was committed on changes nothing in that.
    a_commit_with_a_file_of_the_person_stays_here [a b] => check_a_commit_with_a_file;
}

fn check_a_commit_with_a_file(part: Part) {
    for seeded in part.cells([false, true]) {
        let place = workspace();
        if seeded {
            seed(&place, &[]);
            place.git(&["fetch", "-q", "origin", "factory-state:refs/remotes/origin/factory-state"]);
            place.git(&["rebase", "-q", "origin/factory-state"]);
            place.git(&["branch", "-q", "-m", "main", "factory-state"]);
            place.git(&["branch", "-q", "-u", "origin/factory-state"]);
        } else {
            place.git(&["branch", "-q", "-m", "main", "trunk"]);
        }
        put(&place.root, "factory/.env", "TOKEN=x\n");
        place.git(&["add", "-f", "factory/.env"]);
        place.git(&["commit", "-q", "-m", "By mistake"]);
        place.git(&["rm", "-q", "factory/.env"]);
        place.git(&["commit", "-q", "-m", "Taken out"]);
        let was = rev(&place.root, "HEAD");
        let question = place.no(&["sync"]);
        assert!(!question.contains("By mistake"), "{question}");
        let o = place.yes(&question, "factory-state");
        assert_eq!(o.code, 0, "{}", o.all());
        place.goes_on("factory-state");
        let all = place.at_remote(&["log", "--all", "--format=%s", "--name-only"]);
        assert!(!all.contains(".env") && !all.contains("By mistake") && !all.contains("Add Black"), "{all}");
        let kept = place.git(&["branch", "--format=%(refname:short)", "--contains", &was]);
        assert!(!kept.is_empty() && kept != "factory-state", "{kept}");
    }
}

/// Two machines that begin apart share the first commit, so what waits is taken in.
#[test]
fn what_waited_for_a_new_branch_is_taken_in() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    put(&place.root, "notes.md", "mine\n");
    place.git(&["add", "notes.md"]);
    place.git(&["commit", "-q", "-m", "My notes"]);
    let question = place.no(&["sync", "--waiting"]);
    let o = place.yes(&question, "factory-state");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(place.heads().iter().all(|b| b.starts_with("bf-waiting/") || b == "trunk"), "{:?}", place.heads());
    let o = place.ok(&["sync"]);
    assert_eq!(place.heads(), ["factory-state", "trunk"], "{}", o.all());
    place.is_apart("factory-state");
}

/// A new machine that clones the branch has the whole factory, and both go on.
#[test]
fn a_clone_of_the_new_branch_goes_on() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    let question = place.no(&["sync"]);
    assert_eq!(place.yes(&question, "factory-state").code, 0);
    let base = place.root.parent().unwrap();
    git(base, &["clone", "-q", "-b", "factory-state", place.bare.to_str().unwrap(), "second"]);
    let second = base.join("second");
    let key = place.key();
    let state = base.join("second-state");
    fs::create_dir_all(&state).unwrap();
    let env = [("BF_STATE_HOME", state.to_str().unwrap()), (bf::key::VARIABLE, key.as_str()), ("BF_SESSION", SESSION)];
    put(&second, "factory/jobs/second.md", "# Second\n");
    let o = place.fx.bf_env(&second, &["sync"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    // The code is not on this machine, and the list says how it comes back.
    let o = place.fx.bf_env(&second, &["repo", "list"], "", &env);
    assert!(o.stdout.contains("not on this machine") && o.stdout.contains("git clone -b trunk"), "{}", o.all());
    place.ok(&["sync"]);
    assert!(place.root.join("factory/jobs/second.md").is_file());
}

/// Without the key the session hears at its start that the words of the human are not recorded, and only then.
#[test]
fn a_machine_without_the_key_says_so_at_the_start() {
    let place = workspace();
    let state = place.root.parent().unwrap().join("no-state");
    fs::create_dir_all(&state).unwrap();
    let hook = |event: &str, name: &str, source: &str| -> String {
        let payload = json!({"session_id": SESSION, "cwd": place.root, "hook_event_name": name, "source": source});
        let env = [("BF_STATE_HOME", state.to_str().unwrap())];
        place.fx.bf_env(&place.root, &["hook", event], &payload.to_string(), &env).stdout
    };
    let said: Value = serde_json::from_str(&hook("start", "SessionStart", "startup")).unwrap();
    let said = said["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string();
    assert!(said.contains("is not recorded"), "{said}");
    assert!(!hook("stop", "Stop", "").contains("is not recorded"));
    assert!(!hook("start", "SessionStart", "compact").contains("is not recorded"));
    let payload = json!({"session_id": SESSION, "cwd": place.root, "hook_event_name": "SessionStart"});
    let o = place.run(&["hook", "start"], &payload.to_string());
    assert!(!o.stdout.contains("is not recorded"), "{}", o.stdout);
}

/// Factories that a real 0.1.5 engine made and synced to `main`: a project folder with code beside it, and a workspace. The
/// branch stays, nothing is asked and nothing goes that was not there to go. `synced_0.1.5` holds the state folder and the
/// history of each.
#[test]
fn a_factory_of_0_1_5_with_its_state_on_main_stays_there() {
    for kind in ["folder", "workspace"] {
        let fx = Fx::new();
        let base = fx.root.parent().unwrap().to_path_buf();
        let from = fixture("synced_0.1.5").join(kind);
        let (bare, root, state) = (base.join("shop.git"), base.join("shop"), base.join("old-state"));
        let bundle = from.join("repo.bundle");
        git(&base, &["clone", "-q", "--bare", "-b", "main", bundle.to_str().unwrap(), "shop.git"]);
        git(&base, &["clone", "-q", bare.to_str().unwrap(), "shop"]);
        copy_tree(&from.join("state"), &state);
        let run = |args: &[&str]| {
            let o = fx.bf_env(&root, args, "", &[("BF_STATE_HOME", state.to_str().unwrap())]);
            assert_eq!(o.code, 0, "{kind} {args:?}: {}", o.all());
            o.stdout
        };
        let refs = || git(&bare, &["for-each-ref"]);
        let (was, head) = (refs(), rev(&root, "HEAD"));
        assert!(!run(&["sync", "--check"]).contains("would"), "{kind}");
        let said = run(&["sync"]);
        assert!(said.contains("Went to origin/main: nothing") && !said.contains("state branch is"), "{said}");
        assert_eq!((refs(), rev(&root, "HEAD")), (was, head), "{kind}");
        put(&root, "factory/jobs/later.md", "# Later\n");
        run(&["sync"]);
        assert_eq!(git(&bare, &["show", "main:factory/jobs/later.md"]), "# Later", "{kind}");
        assert_eq!(git(&bare, &["for-each-ref", "--format=%(refname:short)"]), "main", "{kind}");
        assert_eq!(git(&root, &["branch", "--show-current"]), "main");
        run(&["log", "--verify", "--all"]);
    }
}

/// A linked folder below `factory/`, while the records come from another history with a file in a folder of that name: git would
/// replace the link, and the next sync would delete at the remote what lies behind it. Nothing goes, comes or changes.
#[cfg(unix)]
#[test]
fn a_linked_folder_stops_the_way_to_another_history_before_anything_changes() {
    let place = workspace();
    place.git(&["branch", "-q", "-m", "main", "trunk"]);
    let question = place.no(&["sync"]);
    assert_eq!(place.yes(&question, "factory-state").code, 0);
    put(&place.root, "factory/jobs/one.md", "# One\n");
    place.ok(&["sync"]);
    place.git(&["checkout", "-q", "--orphan", "new"]);
    place.git(&["commit", "-q", "-m", "All anew"]);
    place.git(&["branch", "-q", "-M", "factory-state"]);
    place.git(&["branch", "-q", "-u", "origin/factory-state"]);
    from_elsewhere(&place, "factory-state", "factory/jobs/new.md", "# New\n");
    let (jobs, away) = (place.root.join("factory/jobs"), place.root.parent().unwrap().join("away"));
    fs::rename(&jobs, &away).unwrap();
    std::os::unix::fs::symlink(&away, &jobs).unwrap();
    let (heads, status) = (place.at_remote(&["for-each-ref"]), place.git(&["status", "--porcelain"]));
    let here = place.git(&["rev-parse", "HEAD"]);
    for _ in 0..2 {
        let said = place.no(&["sync"]);
        assert!(said.contains("factory/jobs is a link") && said.contains("Put a real folder"), "{said}");
        assert!(jobs.is_symlink() && away.join("one.md").is_file());
        assert_eq!(place.at_remote(&["for-each-ref"]), heads);
        assert_eq!((place.git(&["rev-parse", "HEAD"]), place.git(&["status", "--porcelain"])), (here.clone(), status.clone()));
    }
    // The step as it is told, and then the sync brings and keeps everything.
    fs::remove_file(&jobs).unwrap();
    fs::rename(&away, &jobs).unwrap();
    let o = place.ok(&["sync"]);
    assert!(o.stdout.contains("goes on with factory-state now"), "{}", o.stdout);
    let files = place.at_remote(&["ls-tree", "-r", "--name-only", "factory-state", "factory/jobs"]);
    assert_eq!(files, "factory/jobs/new.md\nfactory/jobs/one.md");
    assert!(jobs.join("new.md").is_file() && jobs.join("one.md").is_file());
    place.goes_on("factory-state");
}
