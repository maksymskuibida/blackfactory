//! Which branch carries the factory's state. Nobody names one: `bf sync` finds it, says which one it took and why, and asks
//! one yes or no before the first push to a remote that holds nothing of the factory yet. Each remote is a bare repository
//! in a temporary folder.

use crate::common;
use crate::sync_no_branch::{put, rev};
use crate::sync_remote::{printed, run_printed};
use bf::key::VARIABLE;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "c6666666-6666-4666-8666-666666666666";
const YES: &str = "Yes, the records may go there.";

/// The words of a human who typed the answer.
fn yes_to(address: &str) -> String {
    format!("Yes, send the records to {address}.")
}

/// A remote with two commits of the code on `main`, and the first machine, whose factory is in no commit yet.
struct Net {
    fx: Fx,
    tmp: tempfile::TempDir,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

/// A machine with a state folder of its own, and the key in its environment or none.
struct Machine<'a> {
    net: &'a Net,
    root: PathBuf,
    state: Option<PathBuf>,
    key: Option<String>,
}

fn net() -> Net {
    of_start("sync_state_branch::net", new_net)
}

fn of_start(name: &str, build: fn() -> Net) -> Net {
    let (fx, tmp) = kept_start(name, &|| {
        let n = build();
        (n.fx, Some(n.tmp))
    });
    Net { _place: fx.place(), fx, tmp: tmp.unwrap() }
}

/// The same, built through every call.
fn new_net() -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    for n in ["one", "two"] {
        put(&fx.root, "app.txt", &format!("{n}\n"));
        git(&fx.root, &["add", "app.txt"]);
        git(&fx.root, &["commit", "-q", "-m", n]);
    }
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    Net { fx, tmp, _place: None }
}

/// The same with the factory committed and pushed by hand, so that `main` holds its log and nothing names a branch.
fn by_hand() -> Net {
    of_start("sync_state_branch::by_hand", new_by_hand)
}

/// The same, built through every call.
fn new_by_hand() -> Net {
    let n = new_net();
    n.fx.commit_all("the factory");
    git(&n.fx.root, &["push", "-q"]);
    n
}

/// The first machine and its remote, after the one question of a first sync.
pub(crate) fn asked() -> (Fx, tempfile::TempDir, &'static str) {
    let n = new_net();
    n.first().asked();
    let words = yes_to(n.bare().to_str().unwrap()).leak();
    (n.fx, n.tmp, words)
}

impl Net {
    fn bare(&self) -> PathBuf {
        self.tmp.path().join("bare.git")
    }
    fn first(&self) -> Machine<'_> {
        Machine { net: self, root: self.fx.root.clone(), state: None, key: None }
    }
    /// Another machine: a clone made with these words.
    fn clone(&self, name: &str, key: bool, args: &[&str]) -> Machine<'_> {
        let from = format!("file://{}", self.bare().display());
        git(self.tmp.path(), &[&["clone", "-q"], args, &[&from, name]].concat());
        let key = key.then(|| self.fx.project().read_key().unwrap());
        let state = Some(self.tmp.path().join(format!("{name}-state")));
        let root = fs::canonicalize(self.tmp.path().join(name)).unwrap();
        Machine { net: self, root, state, key }
    }
    /// The remote takes a push to these refs alone, or to all but these.
    fn takes(&self, only: bool, refs: &str) {
        let shut = "echo 'this door is shut' >&2; exit 1";
        let (hit, miss) = if only { ("exit 0", shut) } else { (shut, "exit 0") };
        let text = format!("#!/bin/sh\ncase \"$1\" in\n{refs}) {hit};;\nesac\n{miss}\n");
        let hook = self.bare().join("hooks/update");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, text).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    /// The first commit, from before the factory.
    fn oldest(&self) -> String {
        git(&self.fx.root, &["rev-list", "--max-parents=0", "HEAD"]).trim().to_string()
    }
    /// The question as the main session puts it.
    fn question(&self, branch: &str) -> String {
        let to = self.bare();
        format!("May I send this factory's records to the branch {branch} of {}? The log there quotes your words.", to.display())
    }
    fn heads(&self) -> Vec<String> {
        let all = git(&self.bare(), &["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
        all.lines().map(str::to_string).collect()
    }
    fn files(&self, branch: &str) -> String {
        git(&self.bare(), &["ls-tree", "-r", "--name-only", branch])
    }
    fn at(&self, branch: &str, path: &str) -> String {
        git(&self.bare(), &["show", &format!("{branch}:{path}")])
    }
    fn subjects(&self, branch: &str) -> String {
        git(&self.bare(), &["log", "--format=%s", branch])
    }
    fn all_refs(&self) -> String {
        git(&self.bare(), &["for-each-ref"])
    }
}

impl Machine<'_> {
    fn run(&self, args: &[&str], stdin: &str) -> Out {
        let mut env = vec![("BF_SESSION", SESSION)];
        let state = self.state.as_ref().map(|s| s.to_string_lossy().into_owned());
        if let Some(state) = &state {
            fs::create_dir_all(state).unwrap();
            env.push(("BF_STATE_HOME", state));
        }
        if let Some(key) = &self.key {
            env.push((VARIABLE, key));
        }
        self.net.fx.bf_env(&self.root, args, stdin, &env)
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
    fn says(&self, words: &str) {
        let payload = json!({"session_id": SESSION, "cwd": self.root,
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        let o = self.run(&["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }
    /// A line in the log of the first intent.
    fn writes(&self, path: &str) {
        let line = ["cleanup", "add", "copy", path, "--why", "x", "--space", "default", "--intent", "first"];
        self.ok(&line);
    }
    fn stop(&self) -> Value {
        let payload = json!({"session_id": SESSION, "cwd": self.root, "hook_event_name": "Stop"});
        let o = self.run(&["hook", "stop"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    fn git(&self, args: &[&str]) -> String {
        git(&self.root, args)
    }
    fn on(&self) -> String {
        self.git(&["branch", "--show-current"]).trim().to_string()
    }
    /// The folder beside the code that a "no" leads to, made with the command that it prints. The code stays checked out here.
    fn beside_the_code(&self, said: &str) -> Machine<'_> {
        assert!(!said.contains(" switch "), "{said}");
        let was = (self.on(), rev(&self.root, "HEAD"));
        run_printed(&self.root, &printed(said, "git clone")[0]);
        assert_eq!((self.on(), rev(&self.root, "HEAD")), was);
        let root = PathBuf::from(format!("{}-records", self.root.display()));
        Machine { net: self.net, root, state: self.state.clone(), key: self.key.clone() }
    }
    /// On no branch, with no branch of the clone left, as a cloud session begins.
    fn detach(&self, at: &str) {
        self.git(&["checkout", "-q", "--detach", at]);
        for b in self.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads"]).lines() {
            self.git(&["branch", "-q", "-D", b]);
        }
    }
    fn private(&self) {
        put(&self.root, "private.txt", "mine\n");
        self.git(&["add", "private.txt"]);
        self.git(&["commit", "-q", "-m", "Private work"]);
    }
    fn config(&self) -> String {
        fs::read_to_string(self.root.join("factory/config.toml")).unwrap()
    }
    /// The branch that the newest line of the log here names.
    fn sealed(&self) -> Option<String> {
        let log = self.root.join("factory/spaces/log/events.jsonl");
        let text = fs::read_to_string(log).unwrap_or_default();
        let mut lines = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let named = lines.rfind(|l| l["kind"] == "state.branch");
        named.map(|l| l["branch"].as_str().unwrap().to_string())
    }
    /// The one question of a first sync, and the yes to it.
    fn asked_and_yes(&self) -> Out {
        self.asked();
        self.yes()
    }
    /// The human types a yes with the address of the remote in it.
    fn yes(&self) -> Out {
        self.yes_at(&[])
    }
    fn yes_at(&self, more: &[&str]) -> Out {
        let words = yes_to(self.git(&["remote", "get-url", "--push", "origin"]).trim());
        self.says(&words);
        self.run(&[&["sync", "--send", "yes", "--quote", &words], more].concat(), "")
    }
    /// A sync to a branch that somebody named, with the human's yes to that branch where it is asked for.
    fn moves(&self, to: &str) -> Out {
        let words = ["sync", "--state-branch", to];
        let o = self.run(&words, "");
        if o.code == 0 {
            return o;
        }
        assert!(o.stderr.contains("yes or no"), "{}", o.all());
        self.yes_on(to)
    }
    /// The human types a yes that names the branch too.
    fn yes_on(&self, to: &str) -> Out {
        let address = self.git(&["remote", "get-url", "--push", "origin"]);
        let yes = format!("Yes, send it to the branch {to} of {}.", address.trim());
        self.says(&yes);
        self.run(&["sync", "--state-branch", to, "--send", "yes", "--quote", &yes], "")
    }
    /// The yes to `main`, which takes no push: the next branch has a question of its own, and nothing went.
    fn asked_and_shut(&self) -> Out {
        let before = self.net.all_refs();
        let o = self.asked_and_yes();
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert!(o.stderr.contains("this door is shut"), "why: {}", o.all());
        assert!(o.stderr.contains("yes or no") && o.stderr.contains("branch factory-state of"), "{}", o.all());
        assert_eq!((self.net.all_refs(), self.sealed()), (before, None));
        o
    }
    /// The human picks an answer in a question box.
    fn picks(&self, question: &str, answer: &str) {
        let payload = json!({"session_id": SESSION, "cwd": self.root, "permission_mode": "default",
            "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": format!("box-{}", question.len()),
            "tool_input": {"questions": [{"question": question}]},
            "tool_response": {"questions": [{"question": question}], "answers": {question: answer}}});
        let o = self.run(&["hook", "ask-answer"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fn asked(&self) -> String {
        let before = self.net.all_refs();
        let (config, head) = (self.config(), self.git(&["rev-parse", "HEAD"]));
        let said = self.no(&["sync"]);
        let address = self.net.bare();
        assert!(said.contains(address.to_str().unwrap()), "the address: {said}");
        assert!(said.contains("the human's words"), "{said}");
        assert!(said.contains("yes or no"), "{said}");
        assert!(!said.contains("which branch"), "no name is asked for: {said}");
        assert_eq!(self.net.all_refs(), before, "nothing went: {said}");
        assert_eq!((self.config(), self.git(&["rev-parse", "HEAD"])), (config, head));
        assert_eq!(self.sealed(), None);
        said
    }
    fn went(&self, o: &Out, branch: &str) {
        assert_eq!(o.code, 0, "{}", o.all());
        let said = &o.stdout;
        assert!(said.contains(&format!("state branch is {branch}")), "{said}");
        assert!(said.contains("bf sync --state-branch"), "how to change it: {said}");
        let line = format!("state_branch = \"{branch}\"");
        assert!(self.config().contains(&line), "{said}");
        assert!(self.net.at(branch, "factory/config.toml").contains(&line), "{said}");
        assert!(self.net.at(branch, "factory/spaces/log/events.jsonl").contains("state.branch"));
        assert_eq!(self.sealed().as_deref(), Some(branch), "{said}");
        // On a branch the engine writes down the rule files that it sees for the first time. After that nothing is left.
        self.ok(&["sync"]);
        let tip = rev(&self.net.bare(), branch);
        let again = self.ok(&["sync"]);
        assert!(!again.stdout.contains("state branch is"), "said once: {}", again.stdout);
        assert_eq!(rev(&self.net.bare(), branch), tip, "{}", again.stdout);
    }
}

// ---- nothing holds the state yet ----

#[test]
fn a_detached_tip_goes_to_the_first_branch_of_the_remote() {
    let n = net();
    let m = n.first();
    m.detach("HEAD");
    let o = m.asked_and_yes();
    m.went(&o, "main");
    assert_eq!(m.on(), "main");
    assert_eq!(n.heads(), ["main"]);
    assert_eq!(n.at("main", "app.txt"), "two", "the code stays");
}

#[test]
fn a_detached_commit_that_is_no_tip_goes_there_too() {
    let n = net();
    let m = n.first();
    m.detach("HEAD~1");
    let o = m.asked_and_yes();
    m.went(&o, "main");
    assert_eq!(n.heads(), ["main"]);
    assert_eq!(n.at("main", "app.txt"), "two", "the newer commit stays");
}

/// Private commits on a detached head stay here, on a branch of their own.
#[test]
fn private_commits_of_a_detached_head_never_go() {
    for shut in [false, true] {
        let n = net();
        let m = n.first();
        if shut {
            n.takes(false, "refs/heads/main");
        }
        m.detach("HEAD");
        m.private();
        let mine = rev(&m.root, "HEAD");
        let branch = if shut { "factory-state" } else { "main" };
        let o = match shut {
            true => {
                m.asked_and_shut();
                m.yes_on(branch)
            }
            false => m.asked_and_yes(),
        };
        m.went(&o, branch);
        for b in n.heads() {
            assert!(!n.subjects(&b).contains("Private work"), "{b}: {}", o.all());
            assert!(!n.files(&b).contains("private.txt"), "{b}");
        }
        let kept = m.on();
        assert!(kept.starts_with("kept-"), "{kept}: {}", o.all());
        assert!(o.stdout.contains(&kept), "it is said: {}", o.stdout);
        assert_eq!(rev(&m.root, "HEAD"), mine);
    }
}

/// The branch that is checked out for one piece of work is not taken, and its commits stay where they are.
#[test]
fn a_work_branch_does_not_become_the_state_branch() {
    let n = net();
    let m = n.first();
    m.git(&["switch", "-q", "-c", "work"]);
    m.private();
    let o = m.asked_and_yes();
    m.went(&o, "main");
    assert_eq!((m.on().as_str(), n.heads().join(" ").as_str()), ("work", "main"));
    assert!(!n.subjects("main").contains("Private work"));
    let clone = n.clone("c", true, &[]);
    clone.ok(&["status"]);
    assert!(clone.config().contains("state_branch = \"main\""), "a new machine has the whole factory");
}

/// On the first branch with nothing in the way it is the ordinary sync, after the one question.
#[test]
fn on_the_first_branch_the_sync_stays_there() {
    let n = net();
    let m = n.first();
    let o = m.asked_and_yes();
    m.went(&o, "main");
    assert_eq!((m.on(), rev(&m.root, "HEAD")), ("main".to_string(), rev(&n.bare(), "main")));
}

#[test]
fn a_product_commit_on_the_first_branch_still_does_not_go() {
    let n = net();
    let m = n.first();
    m.private();
    let o = m.asked_and_yes();
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("Private work") && o.stderr.contains("publishes no product files"), "{}", o.all());
    assert!(!n.files("main").contains("private.txt"));
}

/// A first branch that takes no push: the state goes to a new branch, which begins at a commit that the remote has.
#[test]
fn a_shut_first_branch_leads_to_a_new_one() {
    for detached in [false, true] {
        let n = net();
        let m = n.first();
        n.takes(false, "refs/heads/main");
        let tip = rev(&n.bare(), "main");
        if detached {
            m.detach("HEAD");
        }
        m.asked_and_shut();
        let o = m.yes_on("factory-state");
        m.went(&o, "factory-state");
        assert_eq!(n.heads(), ["factory-state", "main"]);
        assert_eq!(rev(&n.bare(), "main"), tip);
        let own = git(&n.bare(), &["log", "--format=%s", "main..factory-state"]);
        assert!(own.lines().all(|l| l == "Factory state"), "{own}");
        // The branch that is checked out has no commit that its remote would refuse.
        assert_eq!(rev(&m.root, "refs/remotes/origin/main"), tip);
        if !detached {
            assert_eq!((m.on().as_str(), rev(&m.root, "main")), ("main", tip));
        }
    }
}

/// A branch with that name that holds nothing of this factory is somebody's own.
#[test]
fn a_taken_name_is_left_alone() {
    let n = net();
    let m = n.first();
    m.git(&["push", "-q", "origin", "main~1:refs/heads/factory-state"]);
    let was = rev(&n.bare(), "factory-state");
    n.takes(false, "refs/heads/main");
    let o = m.asked_and_yes();
    assert_eq!(rev(&n.bare(), "factory-state"), was, "{}", o.all());
    // The records wait where a machine that may push takes them in.
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(n.heads().iter().any(|b| b.starts_with("bf-waiting/main/")), "{:?}", n.heads());
    assert!(o.stdout.contains("state branch is main"), "{}", o.stdout);
}

/// The remote of some cloud sessions takes only the branch of the session. It is offered, and not taken unasked.
#[test]
fn a_remote_that_takes_one_branch_alone_gets_a_pick() {
    for detached in [false, true] {
        let n = net();
        let m = n.first();
        m.git(&["switch", "-q", "-c", "claude/door"]);
        m.git(&["push", "-q", "-u", "origin", "claude/door"]);
        n.takes(true, "refs/heads/claude/door");
        if detached {
            m.detach("HEAD");
        }
        let (refs, head, config) = (n.all_refs(), rev(&m.root, "HEAD"), m.config());
        let first = m.asked_and_shut();
        assert!(printed(&first.stderr, "bf sync --state-branch").is_empty(), "one yes or no: {}", first.all());
        let o = m.yes_on("factory-state");
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert_eq!(printed(&o.stderr, "bf sync --state-branch"), ["bf sync --state-branch claude/door"], "{}", o.all());
        assert!(o.stderr.contains("one of these branches of origin: factory-state."), "{}", o.all());
        // Nothing is named or sealed before a push went through.
        assert_eq!((n.all_refs(), rev(&m.root, "HEAD"), m.config()), (refs, head, config));
        assert_eq!(m.sealed(), None);
        let o = m.moves("claude/door");
        m.went(&o, "claude/door");
        assert_eq!(m.on(), "claude/door");
    }
}

// ---- the one question ----

#[test]
fn a_no_is_remembered_and_ends_the_question() {
    let n = net();
    let m = n.first();
    m.asked();
    let refs = n.all_refs();
    m.ok(&["sync", "--send", "no"]);
    let said = m.no(&["sync"]);
    assert!(said.contains("said no"), "{said}");
    assert!(m.no(&["sync", "--waiting"]).contains("said no"));
    assert_eq!(n.all_refs(), refs);
    // A later yes takes it back.
    let o = m.yes();
    m.went(&o, "main");
}

#[test]
fn a_yes_needs_words_of_the_human_from_after_the_question() {
    let n = net();
    let m = n.first();
    let bare = n.bare().to_str().unwrap().to_string();
    let early = yes_to(&bare);
    m.says(&early);
    let refs = n.all_refs();
    let refuses = |words: &str| {
        let said = m.no(&["sync", "--send", "yes", "--quote", words]);
        assert_eq!(n.all_refs(), refs, "{words}: {said}");
    };
    refuses(&early);
    m.asked();
    refuses(&early);
    refuses("");
    // A yes to something else, to another place, a question, and a no with the address in it.
    for words in [
        YES.to_string(),
        "Yes, make the button blue.".to_string(),
        format!("Yes, make the button blue. What lies at {bare}?"),
        yes_to(&format!("{bare}.old")),
        format!("Is it okay to send them to {bare}?"),
        format!("No, not to {bare}."),
        format!("Yes, but do not send them to {bare} yet."),
        format!("Look at {bare}."),
        format!("Yes, I know {bare} is public, so keep the records here."),
        format!("Yes. Send it to {bare} tomorrow."),
        format!("Yes, send everything but the records to {bare}."),
    ] {
        m.says(&words);
        refuses(&words);
    }
    m.no(&["sync", "--send", "maybe"]);
    let o = m.yes();
    m.went(&o, "main");
}

#[test]
fn a_picked_yes_counts_for_the_address_that_its_question_shows() {
    let n = net();
    let m = n.first();
    m.asked();
    let refs = n.all_refs();
    m.picks("Shall the button be blue?", "Yes, blue");
    m.no(&["sync", "--send", "yes", "--quote", "Yes, blue"]);
    let question = n.question("main");
    m.picks(&question, "No, keep them");
    m.no(&["sync", "--send", "yes", "--quote", "No, keep them"]);
    assert_eq!(n.all_refs(), refs);
    let turned = format!("May I keep this factory's records away from {}?", n.bare().display());
    m.picks(&turned, "Yes");
    m.no(&["sync", "--send", "yes", "--quote", "Yes"]);
    m.picks(&question, "Yes, but only the log");
    m.no(&["sync", "--send", "yes", "--quote", "Yes, but only the log"]);
    assert_eq!(n.all_refs(), refs);
    m.picks(&question, "Yes, send them");
    let o = m.run(&["sync", "--send", "yes", "--quote", "Yes, send them"], "");
    m.went(&o, "main");
}

/// The question names the branch and says what a yes to it costs. The answer is yes or no.
#[test]
fn the_question_names_the_branch_and_its_cost() {
    let n = net();
    let m = n.first();
    let said = m.asked();
    let question = n.question("main");
    let question = question.split_once('?').unwrap().0;
    assert!(said.contains(question), "{said}");
    assert!(said.contains("each sync is a commit on main") && said.contains("starts a deploy"), "{said}");
    let commands = printed(&said, "bf sync ");
    assert_eq!(commands, ["bf sync --send yes --quote \"<their words>\"", "bf sync --send no", "bf sync --state-branch factory-state"], "{said}");
    // The box marks the answer that is recommended.
    m.picks(&n.question("main"), "Yes (Recommended)");
    let o = m.run(&["sync", "--send", "yes", "--quote", "Yes (Recommended)"], "");
    m.went(&o, "main");
}

/// A no says how the records go to a branch of their own, and that branch has a question of its own.
#[test]
fn after_a_no_an_own_branch_is_asked_about() {
    let n = net();
    let m = n.first();
    m.asked();
    let refs = n.all_refs();
    let o = m.ok(&["sync", "--send", "no"]);
    let way = "bf sync --state-branch factory-state";
    assert_eq!(printed(&o.stdout, "bf sync"), [way], "{}", o.stdout);
    assert!(printed(&m.no(&["sync"]), way).contains(&way.to_string()));
    let said = m.no(&["sync", "--state-branch", "factory-state"]);
    assert!(said.contains("yes or no") && said.contains("to the branch factory-state of"), "{said}");
    assert_eq!(n.all_refs(), refs);
    // The branch that had the no is not asked about again.
    assert!(m.no(&["sync", "--state-branch", "main"]).contains("said no"));
    let main = rev(&n.bare(), "main");
    let o = m.yes_on("factory-state");
    m.went(&o, "factory-state");
    assert_eq!(rev(&n.bare(), "main"), main);
}

/// The records lie on the branch already. After a no to the address nothing goes there, by whatever name it is asked for.
#[test]
fn after_a_no_nothing_goes_to_a_branch_that_holds_the_records() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    m.writes("/tmp/after-the-no");
    let refs = n.all_refs();
    let said = m.no(&["sync", "--state-branch", "main"]);
    assert!(said.contains("yes or no") && said.contains("said no to"), "{said}");
    assert!(!said.contains("Nothing of this factory is on"), "{said}");
    for more in [&["sync"][..], &["sync", "--waiting"]] {
        assert!(m.no(more).contains("said no"));
    }
    assert_eq!(n.all_refs(), refs);
    // The same once this machine had pushed there, and a yes opens the branch again.
    let o = m.yes_on("main");
    assert_eq!(o.code, 0, "{}", o.all());
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    m.writes("/tmp/after-the-second");
    let refs = n.all_refs();
    for more in [&["sync"][..], &["sync", "--state-branch", "main"]] {
        assert!(m.no(more).contains("said no"));
    }
    assert_eq!(n.all_refs(), refs);
}

/// The same where the records lie on the branch already, so that no question would come.
#[test]
fn another_state_folder_sends_nothing_where_the_records_lie() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync"]);
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    put(&m.root, "factory/records/new.md", "# New\n");
    let refs = n.all_refs();
    let home = n.tmp.path().join("home");
    let usual = home.join(".local/state/blackfactory");
    fs::create_dir_all(usual.parent().unwrap()).unwrap();
    copy_tree(&n.fx.state_base, &usual);
    let state = n.tmp.path().join("blank").to_str().unwrap().to_string();
    fs::create_dir(&state).unwrap();
    let env = [("BF_STATE_HOME", &*state), ("BF_TEST_ACCOUNT_HOME", home.to_str().unwrap()), ("BF_SESSION", SESSION)];
    for words in [&["sync"][..], &["sync", "--waiting"]] {
        let o = n.fx.bf_env(&m.root, words, "", &env);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("another state folder"), "{}", o.all());
    }
    assert_eq!(n.all_refs(), refs);
}

/// A no is about the place. Another way to write its address takes it back neither for a sync nor for the end of a turn.
#[test]
fn a_no_holds_for_every_way_to_write_the_address() {
    let n = by_hand();
    let first = n.first();
    let bare = n.bare().to_str().unwrap().to_string();
    let link = n.tmp.path().join("link.git");
    std::os::unix::fs::symlink(&bare, &link).unwrap();
    // The folder above is reached by a link too.
    let above = tempfile::tempdir().unwrap();
    let below = above.path().join("below");
    std::os::unix::fs::symlink(n.tmp.path(), &below).unwrap();
    let below = below.join("bare.git").to_str().unwrap().to_string();
    let short = |path: &str| path.trim_end_matches(".git").to_string();
    first.git(&["remote", "set-url", "origin", &format!("file://{bare}")]);
    first.ok(&["sync"]);
    // A cloud machine with the key syncs at the end of a turn.
    let state = Some(n.tmp.path().join("cloud"));
    let m = Machine { net: &n, root: n.fx.root.clone(), state, key: n.fx.project().read_key() };
    m.ok(&["sync"]);
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    m.writes("/tmp/after-the-no");
    let refs = n.all_refs();
    let link = link.to_str().unwrap().to_string();
    for way in [&bare, &format!("{bare}/"), &short(&bare), &link, &short(&link), &below, &short(&below)] {
        m.git(&["remote", "set-url", "origin", way]);
        assert!(m.no(&["sync"]).contains("said no"), "{way}");
        let said = m.stop();
        assert!(said["decision"].is_null() && said["systemMessage"].is_null(), "{way}: {said}");
        assert_eq!(n.all_refs(), refs, "{way}");
    }
}

/// A no that was noted while the folder of the remote was away holds when it is back, also below a link.
#[test]
fn a_no_to_a_folder_that_is_away_holds_when_it_is_back() {
    let n = by_hand();
    let m = n.first();
    let above = tempfile::tempdir().unwrap();
    let below = above.path().join("below");
    std::os::unix::fs::symlink(n.tmp.path(), &below).unwrap();
    m.git(&["remote", "set-url", "origin", below.join("bare").to_str().unwrap()]);
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    m.ok(&["sync", "--send", "no"]);
    fs::rename(&away, n.bare()).unwrap();
    let refs = n.all_refs();
    assert!(m.no(&["sync"]).contains("said no"));
    assert_eq!(n.all_refs(), refs);
}

/// The records lie on another branch since the no, so a no to the next one is about that one, and it is noted.
#[test]
fn a_no_to_a_move_is_noted_after_an_earlier_no() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    m.no(&["sync", "--state-branch", "factory-state"]);
    assert_eq!(m.yes_on("factory-state").code, 0);
    assert!(m.no(&["sync", "--state-branch", "records"]).contains("yes or no"));
    let o = m.ok(&["sync", "--send", "no", "--state-branch", "records"]);
    assert!(o.stdout.contains("do not move to the branch records"), "{}", o.stdout);
    assert!(m.no(&["sync", "--state-branch", "records"]).contains("said no to the branch records"));
    m.ok(&["sync"]);
    let words = format!("Yes, you may send it to the branch records of {}.", n.bare().display());
    m.says(&words);
    m.ok(&["sync", "--state-branch", "records", "--send", "yes", "--quote", &words]);
}

/// A yes from after the no opens its branch and no other one, so the branch before is not told either.
#[test]
fn a_yes_after_a_no_opens_its_branch_alone() {
    for pushed in [false, true] {
        let n = by_hand();
        let m = n.first();
        if pushed {
            m.ok(&["sync"]);
        }
        m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
        m.writes("/tmp/after-the-no");
        let main = rev(&n.bare(), "main");
        assert!(m.no(&["sync", "--state-branch", "factory-state"]).contains("yes or no"));
        let o = m.yes_on("factory-state");
        assert_eq!(o.code, 0, "{pushed}: {}", o.all());
        assert!(o.stdout.contains("The branch main still names itself"), "{}", o.stdout);
        assert!(n.at("factory-state", "factory/log/events.jsonl").contains("/tmp/after-the-no"));
        m.writes("/tmp/later");
        m.ok(&["sync"]);
        assert!(m.no(&["sync", "--state-branch", "main"]).contains("said no"));
        assert_eq!(rev(&n.bare(), "main"), main, "{pushed}");
    }
}

/// A no to both branches prints no way that leads to one of them.
#[test]
fn after_two_noes_no_way_is_printed() {
    let n = net();
    let m = n.first();
    m.asked();
    m.ok(&["sync", "--send", "no"]);
    m.no(&["sync", "--state-branch", "factory-state"]);
    let o = m.ok(&["sync", "--send", "no", "--state-branch", "factory-state"]);
    assert!(printed(&o.stdout, "bf sync").is_empty(), "{}", o.stdout);
    for more in [&["sync"][..], &["sync", "--state-branch", "factory-state"]] {
        let said = m.no(more);
        assert!(said.contains("said no") && printed(&said, "bf sync --state-branch factory-state").is_empty(), "{said}");
    }
}

/// A yes to one branch of an address is none to another one there.
#[test]
fn a_yes_counts_for_its_branch_alone() {
    let n = net();
    let m = n.first();
    m.asked();
    let refs = n.all_refs();
    let plain = yes_to(n.bare().to_str().unwrap());
    m.picks(&n.question("main"), "Yes");
    m.says(&plain);
    // One of the names is also a usual word of an answer.
    for branch in ["factory-state", "records", "release"] {
        for words in ["Yes", &plain] {
            let said = m.no(&["sync", "--state-branch", branch, "--send", "yes", "--quote", words]);
            assert!(!said.contains("--send yes"), "no push is printed ready: {branch}, {words}: {said}");
        }
    }
    // Words that name a branch which nobody asked about, or two of them.
    for name in ["the branch release", "the branch records", "records", "records,", "the branch", "main or factory-state", "main and on factory-state", "a branch"] {
        let words = format!("Yes, send it to {name} of {}.", n.bare().display());
        m.says(&words);
        m.no(&["sync", "--send", "yes", "--quote", &words]);
    }
    assert_eq!(n.all_refs(), refs);
    let o = m.run(&["sync", "--send", "yes", "--quote", &plain], "");
    m.went(&o, "main");
    let refs = n.all_refs();
    let said = m.no(&["sync", "--state-branch", "release"]);
    assert!(said.contains("yes or no") && said.contains("to the branch release of"), "{said}");
    m.no(&["sync", "--state-branch", "release", "--send", "yes", "--quote", &plain]);
    assert_eq!(n.all_refs(), refs);
}

/// While two branches are asked about, a typed yes has to say which one it means.
#[test]
fn a_typed_yes_names_the_branch_while_two_are_open() {
    let n = net();
    let m = n.first();
    m.asked();
    assert!(m.no(&["sync", "--state-branch", "release"]).contains("to the branch release of"));
    let refs = n.all_refs();
    let plain = yes_to(n.bare().to_str().unwrap());
    m.says(&plain);
    m.no(&["sync", "--send", "yes", "--quote", &plain]);
    m.no(&["sync", "--state-branch", "release", "--send", "yes", "--quote", &plain]);
    assert_eq!(n.all_refs(), refs);
    let o = m.yes_on("release");
    m.went(&o, "release");
}

/// The state lies there already: a no to its move leaves it where it is, and the syncs go on.
#[test]
fn a_no_to_a_move_is_about_that_branch() {
    let n = by_hand();
    let m = n.first();
    // Asked before this machine ever pushed, and after it.
    for branch in ["release", "trial"] {
        let said = m.no(&["sync", "--state-branch", branch]);
        assert_eq!(printed(&said, "bf sync --send no"), [format!("bf sync --send no --state-branch {branch}")], "{said}");
        // A no that names nothing can be about the whole address, so it is asked what it is about.
        assert!(m.no(&["sync", "--send", "no"]).contains("what the no is about"));
        let o = m.ok(&["sync", "--state-branch", branch, "--send", "no"]);
        assert!(o.stdout.contains(&format!("do not move to the branch {branch}")), "{}", o.stdout);
        assert!(m.no(&["sync", "--state-branch", branch]).contains("said no to the branch"));
        m.ok(&["sync"]);
    }
    assert_eq!(n.heads(), ["main"]);
    assert!(m.no(&["sync", "--send", "no"]).contains("what the no is about"), "both are answered");
    let o = m.yes_on("trial");
    m.went(&o, "trial");
}

/// The branch that had the yes takes no push, and the human wants no other one.
#[test]
fn a_no_to_the_second_branch_ends_the_question() {
    let n = net();
    let m = n.first();
    n.takes(false, "refs/heads/main");
    let said = m.asked_and_shut();
    assert_eq!(printed(&said.stderr, "bf sync --send no").len(), 1, "{}", said.all());
    let refs = n.all_refs();
    m.ok(&["sync", "--send", "no"]);
    assert!(m.no(&["sync"]).contains("said no"));
    assert_eq!(n.all_refs(), refs);
}

/// Where only typed words count, the sentence is printed, and it never sends to another branch.
#[test]
fn without_the_key_the_printed_sentence_is_a_yes_to_its_branch() {
    let n = net();
    fs::rename(n.fx.state_dir().join("key"), n.tmp.path().join("key")).unwrap();
    let m = n.first();
    let refs = n.all_refs();
    let mut both = Vec::new();
    for more in [&["sync"][..], &["sync", "--state-branch", "factory-state"]] {
        let said = m.no(more);
        let typed = printed(&said, "Yes, send it to the branch ");
        assert_eq!(typed.len(), 1, "{said}");
        both.push((more, typed[0].clone()));
    }
    let answer = |more: &[&str], words: &str| m.run(&[more, &["--send", "yes", "--quote", words]].concat(), "");
    m.says(&both[1].1);
    let o = answer(both[0].0, &both[1].1);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("--send yes"), "no push is printed ready: {}", o.all());
    assert_eq!(n.all_refs(), refs);
    // It goes there. This clone stands on another branch, and without the key the sync stops there after the first push.
    let o = answer(both[1].0, &both[1].1);
    assert!(o.all().contains("state branch is factory-state"), "{}", o.all());
    assert!(n.files("factory-state").contains("factory/config.toml") && !n.files("main").contains("factory/config.toml"));
}

/// The name of a branch that was asked about hides no word that turns the yes.
#[test]
fn a_branch_named_like_a_refusal_hides_none() {
    let n = net();
    let m = n.first();
    m.asked();
    let refs = n.all_refs();
    assert!(m.no(&["sync", "--state-branch", "don't"]).contains("yes or no"));
    let words = format!("Yes, send it to {}, don't.", n.bare().display());
    m.says(&words);
    for more in [&[][..], &["--state-branch", "don't"]] {
        m.no(&[&["sync", "--send", "yes", "--quote", &words], more].concat());
    }
    assert_eq!(n.all_refs(), refs);
}

// ---- a push that goes elsewhere than a fetch ----

/// A second place that a push goes to, with all that the remote has now.
fn mirrored(n: &Net, name: &str) -> PathBuf {
    let dir = n.tmp.path().join(format!("{name}.git"));
    git(n.tmp.path(), &["clone", "-q", "--mirror", "bare.git", dir.to_str().unwrap()]);
    dir
}

/// The branch before is told only where somebody said yes to it.
#[test]
fn the_old_branch_is_told_at_no_address_without_a_yes() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync"]);
    let second = mirrored(&n, "second");
    for dir in [&n.bare(), &second] {
        m.git(&["remote", "set-url", "--push", "--add", "origin", dir.to_str().unwrap()]);
    }
    let was = (rev(&n.bare(), "main"), rev(&second, "main"));
    let mut o = m.run(&["sync", "--state-branch", "records"], "");
    for dir in [&n.bare(), &second] {
        assert!(o.stderr.contains(&format!("to the branch records of {}", dir.display())), "{}", o.all());
        let words = format!("Yes, send it to the branch records of {}.", dir.display());
        m.says(&words);
        o = m.run(&["sync", "--state-branch", "records", "--send", "yes", "--quote", &words], "");
    }
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("The branch main still names itself") && o.stdout.contains("was never asked"), "{}", o.stdout);
    assert_eq!((rev(&n.bare(), "main"), rev(&second, "main")), was);
}

/// A state folder from before 0.1.5 knows the addresses it pushed to and no branch.
#[test]
fn an_address_of_an_older_version_is_not_asked_about_again() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync"]);
    let second = mirrored(&n, "second");
    m.git(&["remote", "set-url", "--push", "origin", second.to_str().unwrap()]);
    let known = n.fx.state_dir().join("sync-remotes.json");
    let hash = bf::util::sha256_hex(second.to_str().unwrap().as_bytes());
    fs::write(&known, json!({"pushed": [hash]}).to_string()).unwrap();
    m.writes("/tmp/after");
    let o = m.run(&["sync"], "");
    assert!(!o.all().contains("yes or no"), "{}", o.all());
    assert!(git(&second, &["show", "main:factory/log/events.jsonl"]).contains("/tmp/after"), "{}", o.all());
    // A no is one to the address, and a later yes leads on.
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    assert!(m.no(&["sync"]).contains("said no to sending"));
    let words = yes_to(second.to_str().unwrap());
    m.says(&words);
    let o = m.run(&["sync", "--send", "yes", "--quote", &words], "");
    assert!(!o.all().contains("said no") && !o.all().contains("yes or no"), "{}", o.all());
}

/// The factory of an older version lies only where the push goes. The sync asks once and goes on there.
#[test]
fn an_older_factory_behind_a_push_address_goes_on() {
    for branch in ["main", "records"] {
        let n = net();
        let m = n.first();
        let second = mirrored(&n, "second");
        m.git(&["remote", "set-url", "--push", "origin", second.to_str().unwrap()]);
        if branch != "main" {
            m.git(&["switch", "-q", "-c", branch]);
        }
        put(&m.root, "factory/config.toml", &format!("state_branch = \"{branch}\"\n{}", m.config()));
        m.git(&["add", "factory"]);
        m.git(&["commit", "-q", "-m", "Factory state"]);
        m.git(&["push", "-q", "-u", "origin", branch]);
        let known = n.fx.state_dir().join("sync-remotes.json");
        let hash = bf::util::sha256_hex(second.to_str().unwrap().as_bytes());
        fs::write(&known, json!({"pushed": [hash]}).to_string()).unwrap();
        m.writes("/tmp/after");
        let said = m.no(&["sync"]);
        assert!(said.contains("yes or no") && said.contains(&format!("to the branch {branch} of")), "{said}");
        assert!(said.contains("was not looked at") && !said.contains("Nothing of this factory"), "{said}");
        let words = yes_to(second.to_str().unwrap());
        m.says(&words);
        let o = m.run(&["sync", "--send", "yes", "--quote", &words], "");
        assert_eq!(o.code, 0, "{branch}: {}", o.all());
        assert!(git(&second, &["show", &format!("{branch}:factory/log/events.jsonl")]).contains("/tmp/after"));
        m.writes("/tmp/later");
        m.ok(&["sync"]);
        assert!(git(&second, &["show", &format!("{branch}:factory/log/events.jsonl")]).contains("/tmp/later"));
    }
}

/// A branch that only the push address would get is seen by no sync again, so none is offered and none is made.
#[test]
fn no_new_branch_is_made_where_no_fetch_sees_it() {
    let n = net();
    let m = n.first();
    let second = mirrored(&n, "second");
    m.git(&["remote", "set-url", "--push", "origin", second.to_str().unwrap()]);
    let said = m.no(&["sync"]);
    assert!(said.contains("yes or no") && !said.contains("factory-state"), "{said}");
    let refs = git(&second, &["for-each-ref"]);
    for branch in ["records", "factory-state"] {
        let said = m.no(&["sync", "--state-branch", branch]);
        assert!(said.contains("where no sync sees it again") && !said.contains("yes or no"), "{said}");
    }
    assert_eq!(git(&second, &["for-each-ref"]), refs);
}

/// A machine without the key moves nothing off the branch that a line names, so no other one is offered to it.
#[test]
fn without_the_key_no_branch_is_offered_beside_a_named_one() {
    let n = by_hand();
    n.first().ok(&["sync"]);
    let c = n.clone("c", false, &[]);
    let other = n.tmp.path().join("other.git");
    git(n.tmp.path(), &["init", "--bare", "-q", "-b", "main", "other.git"]);
    git(&n.bare(), &["push", "-q", other.to_str().unwrap(), &format!("{}:refs/heads/main", n.oldest())]);
    c.git(&["remote", "set-url", "origin", other.to_str().unwrap()]);
    let said = c.no(&["sync"]);
    assert!(said.contains("to the branch main of") && !said.contains("factory-state"), "{said}");
}

/// A machine without the key keeps no message. Its yes is held against the transcript of the session.
#[test]
fn a_yes_without_the_key_needs_typed_words_too() {
    let n = net();
    let key = n.fx.state_dir().join("key");
    let kept = n.tmp.path().join("key");
    fs::rename(&key, &kept).unwrap();
    let m = n.first();
    let refs = n.all_refs();
    let words = yes_to(n.bare().to_str().unwrap());
    let yes = ["sync", "--send", "yes", "--quote", &words];
    m.says(&words);
    m.no(&yes);
    let said = m.no(&["sync"]);
    assert!(said.contains("yes or no"), "{said}");
    for words in ["x", "yes", "Yes, this was never typed."] {
        m.no(&["sync", "--send", "yes", "--quote", words]);
    }
    assert_eq!(n.all_refs(), refs);
    m.says(&words);
    let o = m.run(&yes, "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(n.files("main").contains("factory/config.toml"));
    assert!(!n.files("main").contains("events.jsonl"), "it sends no log");
}

/// The machine has the key and a no. Another state folder for one command makes it no other machine.
#[test]
fn another_state_folder_gives_no_way_past_a_no() {
    let n = net();
    let m = n.first();
    m.asked();
    m.ok(&["sync", "--send", "no"]);
    let refs = n.all_refs();
    // The key lies where this machine keeps it when no variable says otherwise.
    let home = n.tmp.path().join("home");
    let usual = home.join(".local/state/blackfactory");
    fs::create_dir_all(usual.parent().unwrap()).unwrap();
    copy_tree(&n.fx.state_base, &usual);
    let state = n.tmp.path().join("blank").to_str().unwrap().to_string();
    fs::create_dir(&state).unwrap();
    let words = yes_to(n.bare().to_str().unwrap());
    let env = [("BF_STATE_HOME", &*state), ("BF_TEST_ACCOUNT_HOME", home.to_str().unwrap()), ("BF_SESSION", SESSION)];
    let run = |args: &[&str]| n.fx.bf_env(&m.root, args, "", &env);
    for words in [&["sync"][..], &["sync", "--check"], &["sync", "--state-branch", "main"]] {
        assert!(run(words).stderr.contains("another state folder"), "{words:?}");
    }
    m.says(&words);
    let o = run(&["sync", "--send", "yes", "--quote", &words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("another state folder"), "{}", o.all());
    assert_eq!(n.all_refs(), refs);
}

/// A push can go to other places than a fetch asks. Each has its own question, also where the fetched one holds the state.
#[test]
fn each_address_of_a_push_is_asked_about() {
    let n = by_hand();
    let m = n.first();
    let mut places = Vec::new();
    for name in ["first", "second"] {
        let dir = n.tmp.path().join(format!("{name}.git"));
        git(n.tmp.path(), &["clone", "-q", "--bare", "bare.git", dir.to_str().unwrap()]);
        m.git(&["remote", "set-url", "--push", "--add", "origin", dir.to_str().unwrap()]);
        places.push(dir);
    }
    let was: Vec<String> = places.iter().map(|dir| rev(dir, "main")).collect();
    let now = || places.iter().map(|dir| rev(dir, "main")).collect::<Vec<_>>();
    for dir in &places {
        let address = dir.to_str().unwrap();
        let said = m.no(&["sync"]);
        assert!(said.contains("yes or no") && said.contains(address), "{said}");
        assert_eq!(now(), was);
        let words = yes_to(address);
        m.says(&words);
        m.run(&["sync", "--send", "yes", "--quote", &words], "");
    }
    assert_ne!(now(), was);
}

#[test]
fn the_question_hides_a_password_and_says_what_is_known_of_the_place() {
    let n = net();
    let m = n.first();
    m.git(&["remote", "set-url", "--push", "origin", "https://door:hunter2@code.example/x/shop.git"]);
    let said = m.no(&["sync"]);
    assert!(said.contains("https://code.example/x/shop.git") && !said.contains("hunter2"), "{said}");
    assert!(said.contains("cannot tell whether"), "{said}");
    let config = m.config();
    for (public, words) in [("true", "is public"), ("false", "is private")] {
        put(&m.root, "factory/config.toml", &format!("public = {public}\n{config}"));
        let said = m.no(&["sync"]);
        assert!(said.contains(words), "{said}");
    }
}

/// Until the question is answered no end of a turn sends anything, and none picks a branch.
#[test]
fn the_end_of_a_turn_neither_picks_nor_sends() {
    let n = net();
    n.first().asked();
    // A cloud machine with the key: the folder of the first one, with a state folder of its own.
    let key = n.fx.project().read_key();
    let m = Machine { net: &n, root: n.fx.root.clone(), state: Some(n.tmp.path().join("cloud")), key };
    let refs = n.all_refs();
    let config = m.config();
    let said = m.stop();
    assert!(said["reason"].as_str().unwrap().contains("no state branch is named yet"), "{said}");
    assert!(said["reason"].as_str().unwrap().contains("run `bf sync` once"), "{said}");
    assert_eq!((n.all_refs(), m.config()), (refs.clone(), config.clone()));
    assert!(m.stop()["decision"].is_null(), "said once");
    // With a name that somebody wrote the question still comes first.
    put(&m.root, "factory/config.toml", &format!("state_branch = \"main\"\n{config}"));
    let said = m.stop();
    assert!(said["reason"].as_str().unwrap().contains("yes or no"), "{said}");
    assert_eq!(n.all_refs(), refs);
    m.ok(&["sync", "--send", "no"]);
    let said = m.stop();
    assert!(said["decision"].is_null() && said["systemMessage"].is_null(), "after a no: {said}");
    assert_eq!(n.all_refs(), refs);
}

// ---- a branch holds the state already ----

/// A new machine stands on no branch, and its configuration names none.
#[test]
fn a_new_machine_finds_the_log_on_the_remote() {
    let n = by_hand();
    let m = n.clone("new", true, &[]);
    m.detach("HEAD");
    let o = m.ok(&["sync"]);
    assert!(!o.all().contains("yes or no"), "the remote has the log already");
    m.went(&o, "main");
    assert_eq!(m.on(), "main");
}

#[test]
fn a_machine_without_the_key_finds_it_too() {
    let n = by_hand();
    let m = n.clone("new", false, &[]);
    m.detach("HEAD");
    let o = m.ok(&["sync"]);
    assert!(o.stdout.contains("state branch is main"), "{}", o.stdout);
    assert!(m.config().contains("state_branch = \"main\""));
    assert_eq!(m.sealed(), None, "it seals nothing");
}

/// The state moved, and the first branch still has the older log. The one that holds all of it counts.
#[test]
fn of_two_logs_the_one_that_holds_the_other_is_taken() {
    let n = by_hand();
    let o = n.first().moves("factory-state");
    n.first().went(&o, "factory-state");
    // As when the first branch took no push: it was never told.
    git(&n.bare(), &["update-ref", "refs/heads/main", "main~2"]);
    assert!(!n.at("main", "factory/config.toml").contains("state_branch"));
    let m = n.clone("new", true, &["--branch", "main"]);
    m.detach("HEAD");
    let o = m.ok(&["sync"]);
    assert!(o.stdout.contains("state branch is factory-state"), "{}", o.stdout);
    assert_eq!(m.on(), "factory-state");
    // From another branch a machine whose state folder is not made yet is led there, with no name to fill in.
    let m = n.clone("work", true, &["--branch", "main"]);
    m.git(&["switch", "-q", "-c", "work"]);
    let said = m.no(&["sync"]);
    let m = m.beside_the_code(&said);
    m.ok(&["sync"]);
    assert_eq!(m.on(), "factory-state");
}

/// Two machines wrote each on a branch of its own.
fn parted() -> Net {
    let n = by_hand();
    let m = n.clone("other", true, &[]);
    m.git(&["switch", "-q", "-c", "factory-state"]);
    m.writes("/tmp/other");
    m.git(&["add", "factory"]);
    m.git(&["commit", "-q", "-m", "Lines of the other"]);
    m.git(&["push", "-q", "-u", "origin", "factory-state"]);
    n.first().writes("/tmp/first");
    n.fx.commit_all("Lines of the first");
    git(&n.fx.root, &["push", "-q"]);
    n
}

#[test]
fn parted_logs_are_a_pick_in_plain_words() {
    for branch in ["main", "factory-state"] {
        let n = parted();
        let mut m = n.clone("new", true, &[]);
        m.detach("HEAD");
        let refs = n.all_refs();
        let said = m.no(&["sync"]);
        for part in ["main", "factory-state", "Lines of the first", "Lines of the other", " line(s)", "default/first"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert_eq!(m.no(&["sync", "--check"]), said, "the look says the same");
        assert_eq!(n.all_refs(), refs);
        let commands = printed(&said, "bf sync --state-branch");
        assert_eq!(commands.len(), 2, "{said}");
        let command = commands.iter().find(|c| c.ends_with(&format!(" {branch}"))).unwrap();
        let words: Vec<&str> = command.split(' ').skip(1).collect();
        let mut o = m.run(&words, "");
        // The clone may have to go on elsewhere first, as the "no" prints.
        if o.code == 2 {
            m = leads(&m, &o.stderr);
            o = m.run(&words, "");
        }
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(m.config().contains(&format!("state_branch = \"{branch}\"")), "{}", o.all());
    }
}

/// A clone of one branch at depth 1 holds nothing of the others, so the remote is asked.
#[test]
fn a_clone_of_one_branch_asks_the_remote() {
    for detached in [false, true] {
        let n = by_hand();
        let m = n.first();
        m.git(&["push", "-q", "origin", "main:refs/heads/claude/door"]);
        m.ok(&["sync"]);
        let c = n.clone("one", true, &["--depth", "1", "--single-branch", "--branch", "claude/door"]);
        assert!(!c.config().contains("state_branch"));
        if detached {
            c.detach("HEAD");
        }
        let o = c.ok(&["sync"]);
        assert!(o.stdout.contains("state branch is main"), "{}", o.all());
        assert!(!n.files("claude/door").contains("state.branch"));
        assert!(!n.at("claude/door", "factory/config.toml").contains("state_branch"));
    }
}

/// The remote has the branch, and the one here tracks nothing: with no commit of its own it is only made to track it.
#[test]
fn a_branch_that_tracks_nothing_is_made_to_track() {
    let n = by_hand();
    let m = n.first();
    m.git(&["branch", "--unset-upstream"]);
    let o = m.ok(&["sync"]);
    m.went(&o, "main");
    assert_eq!(m.git(&["config", "branch.main.remote"]).trim(), "origin");
    assert_eq!(m.git(&["config", "branch.main.merge"]).trim(), "refs/heads/main");
}

/// The newest sealed line names the branch where the configuration names none.
#[test]
fn a_sealed_line_comes_before_what_the_remote_says() {
    let n = by_hand();
    let m = n.first();
    m.moves("factory-state");
    let config = m.config().replace("state_branch = \"factory-state\"\n", "");
    put(&m.root, "factory/config.toml", &config);
    let o = m.ok(&["sync"]);
    assert!(o.stdout.contains("state branch is factory-state") && o.stdout.contains("sealed line"), "{}", o.stdout);
}

/// The log names a branch, and the remote was changed for one that holds nothing: the question comes first all the same.
#[test]
fn a_sealed_name_does_not_pass_the_question_over() {
    let n = by_hand();
    let m = n.first();
    m.moves("records");
    let other = n.tmp.path().join("other.git");
    git(n.tmp.path(), &["init", "--bare", "-q", "-b", "main", "other.git"]);
    git(&n.bare(), &["push", "-q", other.to_str().unwrap(), &format!("{}:refs/heads/main", n.oldest())]);
    m.git(&["remote", "set-url", "origin", other.to_str().unwrap()]);
    let config = m.config().replace("state_branch = \"records\"\n", "");
    put(&m.root, "factory/config.toml", &config);
    let was = git(&other, &["for-each-ref"]);
    // The branch of the log is not there, so there is nothing to track either.
    m.git(&["switch", "-q", "-c", "work"]);
    let said = m.no(&["sync"]);
    assert!(said.contains("yes or no") && said.contains("other.git"), "{said}");
    assert_eq!(git(&other, &["for-each-ref"]), was);
}

// ---- several remotes ----

fn with_a_second(n: &Net, name: &str) -> PathBuf {
    let dir = n.tmp.path().join(format!("{name}.git"));
    git(n.tmp.path(), &["init", "--bare", "-q", "-b", "main", dir.to_str().unwrap()]);
    git(&n.fx.root, &["remote", "add", name, dir.to_str().unwrap()]);
    dir
}

#[test]
fn of_two_remotes_the_only_one_with_the_log_is_taken() {
    let n = by_hand();
    let fork = with_a_second(&n, "fork");
    git(&n.fx.root, &["push", "-q", "fork", "main~1:refs/heads/main"]);
    let m = n.first();
    m.detach("HEAD");
    let was = rev(&fork, "main");
    let o = m.ok(&["sync"]);
    m.went(&o, "main");
    assert_eq!(rev(&fork, "main"), was);
    assert_eq!(m.git(&["config", "branch.main.remote"]).trim(), "origin");
}

#[test]
fn of_two_remotes_with_the_log_or_none_the_human_picks() {
    for hold in [false, true] {
        let n = if hold { by_hand() } else { net() };
        let fork = with_a_second(&n, "fork");
        git(&n.fx.root, &["push", "-q", "fork", "main"]);
        let m = n.first();
        m.detach("HEAD");
        let (refs, at_fork) = (n.all_refs(), rev(&fork, "main"));
        let said = m.no(&["sync"]);
        assert!(said.contains("origin") && said.contains("fork"), "{said}");
        let commands = printed(&said, "bf sync --on-remote");
        assert_eq!(commands.len(), 2, "{said}");
        assert_eq!((n.all_refs(), rev(&fork, "main")), (refs, at_fork.clone()));
        let mut o = m.run(&["sync", "--on-remote", "origin"], "");
        if !hold {
            assert_eq!(o.code, 2, "{}", o.all());
            assert!(o.stderr.contains("yes or no") && o.stderr.contains("--on-remote origin"), "{}", o.all());
            o = m.yes_at(&["--on-remote", "origin"]);
        }
        m.went(&o, "main");
        assert_eq!(rev(&fork, "main"), at_fork);
    }
}

#[test]
fn a_remote_out_of_reach_is_not_passed_over() {
    let n = by_hand();
    let fork = with_a_second(&n, "fork");
    fs::remove_dir_all(&fork).unwrap();
    let m = n.first();
    m.detach("HEAD");
    let said = m.no(&["sync"]);
    assert!(said.contains("could not reach fork"), "{said}");
    let o = m.ok(&["sync", "--on-remote", "origin"]);
    m.went(&o, "main");
}

// ---- the command that changes it, and the look ----

#[test]
fn a_name_that_cannot_be_is_a_no() {
    let n = by_hand();
    let m = n.first();
    let refs = n.all_refs();
    for name in ["a..b", "-x", "a b"] {
        m.no(&["sync", &format!("--state-branch={name}")]);
    }
    // A branch with the engine's own name that holds files of somebody is asked about, and the question says that.
    m.git(&["push", "-q", "origin", "main~2:refs/heads/factory-state"]);
    let said = m.no(&["sync", "--state-branch", "factory-state"]);
    assert!(said.contains("yes or no") && said.contains("holds files that are not the factory's"), "{said}");
    // The branch of another factory.
    let other = n.clone("foreign", false, &[]);
    other.git(&["switch", "-q", "-c", "foreign"]);
    let config = other.config();
    let id = n.fx.project().config.project_id;
    put(&other.root, "factory/config.toml", &config.replace(&id, "0123456789abcdef"));
    other.git(&["commit", "-q", "-am", "another factory"]);
    other.git(&["push", "-q", "origin", "foreign"]);
    let said = m.no(&["sync", "--state-branch", "foreign"]);
    assert!(said.contains("another factory"), "{said}");
    assert_eq!(n.all_refs().lines().count(), refs.lines().count() + 2);
    assert_eq!(m.sealed(), None);
    assert!(!m.config().contains("state_branch"));
}

/// Somebody else made a factory and pushed it first.
#[test]
fn another_factory_on_the_first_branch_is_left_alone() {
    let n = net();
    let dir = n.tmp.path().join("theirs");
    git(n.tmp.path(), &["clone", "-q", "bare.git", "theirs"]);
    let other = Machine { net: &n, root: dir, state: Some(n.tmp.path().join("theirs-state")), key: None };
    other.ok(&["init", "--name", "shop"]);
    other.git(&["add", "-A"]);
    other.git(&["commit", "-q", "-m", "their factory"]);
    other.git(&["push", "-q"]);
    let refs = n.all_refs();
    let m = n.first();
    let said = m.no(&["sync"]);
    assert!(said.contains("another factory"), "{said}");
    m.no(&["sync", "--state-branch", "factory-state"]);
    assert_eq!(n.all_refs(), refs);
}

/// The process ended right after the first push, so the remote has the name and this machine wrote nothing.
#[test]
fn a_sync_that_ended_after_the_first_push_is_gone_on_with() {
    let n = net();
    let m = n.first();
    let main = rev(&m.root, "main");
    m.git(&["switch", "-q", "-c", "work"]);
    m.asked();
    // What this machine has before the push: its state folder and the factory's files.
    let kept = n.tmp.path().join("kept");
    fs::create_dir(&kept).unwrap();
    let folders = [(m.root.join("factory"), kept.join("factory")), (n.fx.state_base.clone(), kept.join("state"))];
    for (here, there) in &folders {
        copy_tree(here, there);
    }
    assert_eq!(m.yes().code, 0);
    for (here, there) in &folders {
        fs::remove_dir_all(here).unwrap();
        copy_tree(there, here);
    }
    git(&n.bare(), &["update-ref", "refs/heads/main", "main~1"]);
    m.git(&["update-ref", "refs/remotes/origin/main", "refs/remotes/origin/main~1"]);
    m.git(&["update-ref", "refs/heads/main", &main]);
    assert!(n.at("main", "factory/config.toml").contains("state_branch"));
    assert!(!n.at("main", "factory/spaces/log/events.jsonl").contains("state.branch"));
    assert!(!m.config().contains("state_branch"));
    m.git(&["switch", "-q", "main"]);
    let o = m.ok(&["sync"]);
    m.went(&o, "main");
}

/// A move takes along only what lies here, so a machine that lacks lines of the branch before says so.
#[test]
fn the_state_moves_only_with_all_its_lines() {
    let n = by_hand();
    n.first().ok(&["sync"]);
    let m = n.clone("two", true, &[]);
    m.ok(&["sync"]);
    n.first().writes("/tmp/before-the-move");
    n.first().ok(&["sync"]);
    let said = m.no(&["sync", "--state-branch", "factory-state"]);
    assert!(said.contains("Run `bf sync`"), "{said}");
    assert_eq!(n.heads(), ["main"]);
    m.ok(&["sync"]);
    let o = m.moves("factory-state");
    m.went(&o, "factory-state");
    assert!(o.stdout.contains("The branch main got a commit that names factory-state"), "{}", o.stdout);
    assert!(n.at("factory-state", "factory/log/events.jsonl").contains("/tmp/before-the-move"));
}

/// Every other machine, and a clone that begins on the old branch, is led to the new one.
#[test]
fn a_move_leads_the_other_machines_along() {
    let n = by_hand();
    n.first().ok(&["sync"]);
    let b = n.clone("two", true, &[]);
    b.ok(&["sync"]);
    b.writes("/tmp/not-sent-yet");
    n.first().writes("/tmp/before-the-move");
    n.first().ok(&["sync"]);
    n.first().moves("factory-state");
    let told = rev(&n.bare(), "main");
    assert!(n.at("main", "factory/config.toml").contains("state_branch = \"factory-state\""));
    let said = b.no(&["sync"]);
    assert!(said.contains("The factory's state moved"), "{said}");
    assert_eq!(rev(&n.bare(), "main"), told, "nothing goes to the old one");
    let command = &printed(&said, "bf sync --state-branch")[0];
    let words: Vec<&str> = command.split(' ').skip(1).collect();
    b.ok(&words);
    b.ok(&["sync"]);
    let log = n.at("factory-state", "factory/log/events.jsonl");
    assert!(log.contains("/tmp/not-sent-yet") && log.contains("/tmp/before-the-move"));
    assert_eq!(rev(&n.bare(), "main"), told);
    let c = n.clone("three", true, &[]);
    let said = c.no(&["sync"]);
    let c = c.beside_the_code(&said);
    c.ok(&["sync"]);
    c.writes("/tmp/of-a-new-clone");
    c.ok(&["sync"]);
    assert!(n.at("factory-state", "factory/log/events.jsonl").contains("/tmp/of-a-new-clone"));
    assert_eq!(rev(&n.bare(), "main"), told);
}

#[test]
fn an_old_branch_that_takes_no_push_is_said() {
    let n = by_hand();
    n.first().ok(&["sync"]);
    n.takes(false, "refs/heads/main");
    let o = n.first().moves("factory-state");
    assert!(o.stdout.contains("The branch main still names itself") && o.stdout.contains("this door is shut"), "{}", o.stdout);
    n.first().went(&n.first().moves("factory-state"), "factory-state");
}

/// The state lies on a branch that nothing here names and that no sync looks at by itself.
#[test]
fn a_state_on_any_branch_is_not_passed_over() {
    let n = net();
    let m = n.first();
    m.git(&["switch", "-q", "-c", "trial"]);
    n.fx.commit_all("the factory");
    m.git(&["push", "-q", "origin", "trial"]);
    let c = n.clone("c", true, &["--branch", "trial"]);
    c.detach("HEAD");
    let refs = n.all_refs();
    let said = c.no(&["sync"]);
    assert!(said.contains("trial") && said.contains("begin the state anew on main"), "{said}");
    assert_eq!(n.all_refs(), refs);
    let commands = printed(&said, "bf sync --state-branch");
    assert_eq!(commands, ["bf sync --state-branch trial", "bf sync --state-branch main"], "{said}");
    let o = c.ok(&["sync", "--state-branch", "trial"]);
    c.went(&o, "trial");
    assert_eq!(n.heads(), ["main", "trial"]);
}

#[test]
fn another_factory_on_any_branch_is_said() {
    let n = net();
    let dir = n.tmp.path().join("theirs");
    git(n.tmp.path(), &["clone", "-q", "bare.git", "theirs"]);
    let other = Machine { net: &n, root: dir, state: Some(n.tmp.path().join("theirs-state")), key: None };
    other.git(&["switch", "-q", "-c", "trial"]);
    other.ok(&["init", "--name", "shop"]);
    other.git(&["add", "-A"]);
    other.git(&["commit", "-q", "-m", "their factory"]);
    other.git(&["push", "-q", "origin", "trial"]);
    let m = n.first();
    // No branch of them is a choice, so the sync goes straight to the one question.
    let said = m.asked();
    assert!(said.contains("On its branch trial origin has another factory"), "{said}");
    for name in ["two", "three", "four"] {
        other.git(&["push", "-q", "origin", &format!("trial:refs/heads/{name}")]);
    }
    let said = m.asked();
    assert!(said.contains("On 4 other branches") && !said.contains("three"), "{said}");
    assert!(said.contains("to the branch main of"), "{said}");
    let o = m.yes();
    m.went(&o, "main");
}

/// The configuration names a branch that the remote lacks, and the factory lies on another one.
#[test]
fn a_pick_beside_a_named_branch_says_that_it_is_named() {
    let n = net();
    let m = n.first();
    m.git(&["switch", "-q", "-c", "trial"]);
    n.fx.commit_all("the factory");
    m.git(&["push", "-q", "origin", "trial"]);
    put(&m.root, "factory/config.toml", &format!("state_branch = \"records\"\n{}", m.config()));
    let said = m.no(&["sync"]);
    assert!(said.contains("records is named for the factory's state"), "{said}");
    assert!(!said.contains("Nothing names"), "{said}");
    let commands = printed(&said, "bf sync --state-branch");
    assert_eq!(commands, ["bf sync --state-branch trial", "bf sync --state-branch records"], "{said}");
}

/// The look says what the sync does: it asks first, or finds out on the remote, or it is off.
#[test]
fn the_look_and_the_sync_agree_before_the_first_push() {
    for (branch, on) in [("main", "main"), ("main", "work"), ("main", ""), ("records", "main"), ("records", "work"), ("records", "")] {
        let n = net();
        let m = n.first();
        put(&m.root, "factory/config.toml", &format!("state_branch = \"{branch}\"\n{}", m.config()));
        match on {
            "" => m.detach("HEAD"),
            "work" => drop(m.git(&["switch", "-q", "-c", "work"])),
            _ => {}
        }
        let o = m.ok(&["sync", "--check"]);
        assert!(o.stdout.contains("asks the human for one yes or no"), "{branch}, {on}: {}", o.stdout);
        assert!(!o.stdout.contains("names no branch"), "{}", o.stdout);
        assert_eq!(o.stdout.contains("knows no such branch"), branch == "records", "{}", o.stdout);
        assert!(printed(&o.stdout, "git ").is_empty(), "{branch}, {on}: {}", o.stdout);
        let v = m.ok(&["sync", "--check", "--json"]).json();
        assert_eq!(v["asks_first"], if branch == "main" { json!(true) } else { Value::Null });
        let said = m.no(&["sync"]);
        assert!(said.contains("yes or no") && said.contains(&format!("to the branch {branch} of")), "{branch}, {on}: {said}");
        m.ok(&["sync", "--send", "no"]);
        assert!(m.no(&["sync", "--check"]).contains("said no"));
        assert!(m.no(&["sync"]).contains("said no"));
    }
}

/// The commits wait for a branch that the remote lacks. Every later sync goes on, and one that may push makes it.
#[test]
fn a_state_that_waits_for_a_missing_branch_is_gone_on_with() {
    let n = by_hand();
    let m = n.first();
    n.takes(true, "refs/heads/bf-waiting/*");
    let o = m.moves("records");
    assert!(o.stdout.contains("bf-waiting/records/"), "{}", o.stdout);
    m.writes("/tmp/second");
    m.ok(&["sync"]);
    assert!(!n.heads().contains(&"records".to_string()));
    fs::remove_file(n.bare().join("hooks/update")).unwrap();
    m.ok(&["sync"]);
    assert!(n.at("records", "factory/log/events.jsonl").contains("/tmp/second"));
    m.ok(&["sync"]);
}

// ---- an empty remote ----

/// A remote with no branch, and a history here that holds the factory alone or the code too.
fn with_an_empty_remote(alone: bool) -> Net {
    let n = net();
    git(&n.bare(), &["update-ref", "-d", "refs/heads/main"]);
    let root = &n.fx.root;
    if alone {
        git(root, &["checkout", "-q", "--orphan", "new"]);
        git(root, &["rm", "-q", "-r", "-f", "--cached", "."]);
        for code in ["app.txt", "README.md"] {
            fs::remove_file(root.join(code)).unwrap();
        }
        n.fx.commit_all("the factory alone");
        git(root, &["branch", "-q", "-M", "main"]);
    }
    git(root, &["branch", "--unset-upstream"]);
    git(root, &["update-ref", "-d", "refs/remotes/origin/main"]);
    n
}

#[test]
fn an_empty_remote_gets_the_factory_from_wherever_one_stands() {
    for on in ["main", "work", "nothing"] {
        let n = with_an_empty_remote(true);
        let m = n.first();
        match on {
            "work" => drop(m.git(&["switch", "-q", "-c", "work"])),
            "nothing" => m.detach("HEAD"),
            _ => {}
        }
        let o = m.asked_and_yes();
        m.went(&o, "main");
        assert_eq!(n.heads(), ["main"], "{on}");
    }
}

/// A yes about the records is none about the history here.
#[test]
fn the_code_never_goes_to_an_empty_remote_with_the_records() {
    for on in ["main", "work", "nothing"] {
        for workspace in [false, true] {
            let n = with_an_empty_remote(false);
            let m = n.first();
            m.private();
            if workspace {
                put(&m.root, "factory/workspace.toml", "");
            }
            match on {
                "work" => drop(m.git(&["switch", "-q", "-c", "work"])),
                "nothing" => m.detach("HEAD"),
                _ => {}
            }
            let first = m.asked();
            assert!(!first.contains("git -C") && !first.contains("push -u"), "no push before the yes: {first}");
            let o = m.yes();
            assert_eq!(o.code, 2, "{on}, {workspace}: {}", o.all());
            assert!(o.stderr.contains("Private work"), "{}", o.all());
            assert!(n.heads().is_empty(), "{on}, {workspace}: {}", o.all());
            assert_eq!(m.sealed(), None);
            // On purpose it goes, and then the records do.
            run_printed(&m.root, &printed(&o.stderr, "git -C")[0]);
            assert_eq!(n.heads(), ["main"]);
        }
    }
}

/// The remote was changed for one that lacks the branch, and another branch is checked out.
#[test]
fn a_yes_to_a_new_remote_makes_the_branch_there() {
    for detached in [false, true] {
        let n = by_hand();
        let m = n.first();
        m.ok(&["sync"]);
        let other = n.tmp.path().join("other.git");
        git(n.tmp.path(), &["init", "--bare", "-q", "-b", "trunk", "other.git"]);
        git(&n.bare(), &["push", "-q", other.to_str().unwrap(), &format!("{}:refs/heads/trunk", n.oldest())]);
        m.git(&["remote", "set-url", "origin", other.to_str().unwrap()]);
        match detached {
            true => m.detach("HEAD"),
            false => drop(m.git(&["switch", "-q", "-c", "work"])),
        }
        assert!(m.no(&["sync"]).contains("yes or no"));
        let o = m.yes();
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(git(&other, &["show", "main:factory/log/events.jsonl"]).contains("a first word"));
    }
}

// ---- the branch of the session ----

/// The branch of a session was picked, and it has commits that nobody agreed to publish.
#[test]
fn the_pick_of_an_own_branch_publishes_none_of_its_commits() {
    for detached in [false, true] {
        let n = net();
        let m = n.first();
        m.git(&["switch", "-q", "-c", "claude/door"]);
        m.git(&["push", "-q", "-u", "origin", "claude/door"]);
        n.takes(true, "refs/heads/claude/door");
        m.private();
        if detached {
            m.detach("HEAD");
        }
        m.asked_and_shut();
        let o = m.yes_on("factory-state");
        let step = o.stderr.lines().find(|l| l.contains("--state-branch claude/door")).unwrap();
        assert!(step.contains("none of these") && step.contains("Private work"), "{step}");
        m.no(&["sync", "--state-branch", "claude/door"]);
        let o = m.yes_on("claude/door");
        assert!(n.files("claude/door").contains("factory/config.toml"), "{}", o.all());
        for _ in 0..2 {
            assert!(!n.subjects("claude/door").contains("Private work"), "{}", o.all());
            assert_eq!(o.code, if detached { 0 } else { 2 }, "{}", o.all());
            m.run(&["sync"], "");
        }
        if !detached {
            assert!(o.stderr.contains("was picked for the factory's state") && o.stderr.contains("Private work"), "{}", o.all());
            run_printed(&m.root, &printed(&o.stderr, "test ")[0]);
            m.ok(&["sync"]);
            assert!(!n.subjects("claude/door").contains("Private work"));
        }
    }
}

/// A new container that begins on the picked branch holds nothing of the machine that picked it but what the branch says.
#[test]
fn a_new_machine_on_a_picked_branch_publishes_no_code_either() {
    for key in [false, true] {
        let n = net();
        let m = n.first();
        m.git(&["switch", "-q", "-c", "claude/door"]);
        m.git(&["push", "-q", "-u", "origin", "claude/door"]);
        n.takes(true, "refs/heads/claude/door");
        m.asked_and_shut();
        m.moves("claude/door");
        let c = n.clone("c", key, &["--branch", "claude/door"]);
        c.ok(&["sync"]);
        c.private();
        put(&c.root, "factory/records/new.md", "# New\n");
        c.stop();
        let said = c.no(&["sync"]);
        assert!(said.contains("was picked for the factory's state") && said.contains("Private work"), "{said}");
        assert!(!n.subjects("claude/door").contains("Private work"), "{said}");
        // The waiting branch is on the same remote, so the commit does not go there either.
        fs::remove_file(n.bare().join("hooks/update")).unwrap();
        assert!(c.run(&["sync", "--check", "--waiting"], "").stdout.contains("Private work"));
        let said = c.no(&["sync", "--waiting"]);
        assert!(said.contains("Private work") && said.contains("`bf sync --waiting`"), "{said}");
        assert_eq!(n.heads(), ["claude/door", "main"]);
    }
}

/// Follow the command of a "no": where the next sync runs.
fn leads<'a>(m: &Machine<'a>, said: &str) -> Machine<'a> {
    let mut root = m.root.clone();
    match printed(said, "git clone").is_empty() {
        true => run_printed(&m.root, &printed(said, "git -C")[0]),
        false => root = m.beside_the_code(said).root,
    }
    Machine { net: m.net, root, state: m.state.clone(), key: m.key.clone() }
}

/// The state moves to a branch and back. A second machine follows each printed command, and no line is lost.
#[test]
fn a_move_there_and_back_takes_the_other_machine_along() {
    for key in [false, true] {
        let n = by_hand();
        let a = n.first();
        a.ok(&["sync"]);
        let mut b = n.clone("two", key, &[]);
        b.ok(&["sync"]);
        for (at, (from, to)) in [("main", "records"), ("records", "main"), ("main", "records")].iter().enumerate() {
            a.writes(&format!("/tmp/of-a-{at}"));
            a.ok(&["sync"]);
            a.moves(to);
            if key {
                b.writes(&format!("/tmp/of-b-{at}"));
            }
            let mine = format!("factory/records/b{at}.md");
            put(&b.root, &mine, "# Mine\n");
            let old = rev(&n.bare(), from);
            let mut said = Vec::new();
            loop {
                let o = b.run(&["sync"], "");
                if o.code == 0 {
                    break;
                }
                assert!(said.len() < 5, "{key}, {at}: it goes round: {}", said.join("\n"));
                said.push(o.stderr.clone());
                match printed(&o.stderr, "bf sync --state-branch").first() {
                    Some(command) => {
                        let words: Vec<&str> = command.split(' ').skip(1).collect();
                        let o = b.run(&words, "");
                        said.push(o.all());
                        if o.code == 2 {
                            b = leads(&b, &o.stderr);
                        }
                    }
                    None => b = leads(&b, &o.stderr),
                }
            }
            assert_eq!(rev(&n.bare(), from), old, "{key}, {at}: {}", said.join("\n"));
            assert!(b.config().contains(&format!("state_branch = \"{to}\"")), "{key}, {at}");
            a.ok(&["sync"]);
            let log = n.at(to, "factory/log/events.jsonl");
            assert!(log.contains(&format!("/tmp/of-a-{at}")));
            assert!(!key || log.contains(&format!("/tmp/of-b-{at}")), "{at}: {}", said.join("\n"));
        }
    }
}

// ---- answers and names that cannot be ----

/// A no that names no remote is about those that are open. One that had a yes keeps it.
#[test]
fn a_no_takes_a_yes_back_only_by_name() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync"]);
    let fork = with_a_second(&n, "fork");
    let config = m.config();
    git(&n.fx.root, &["config", "--unset", "branch.main.remote"]);
    let o = m.ok(&["sync", "--send", "no"]);
    assert!(o.stdout.contains(fork.to_str().unwrap()) && !o.stdout.contains("bare.git"), "{}", o.stdout);
    assert!(m.no(&["sync", "--send", "no", "--on-remote", "nowhere"]).contains("no remote nowhere"));
    git(&n.fx.root, &["config", "branch.main.remote", "origin"]);
    m.ok(&["sync"]);
    assert!(m.no(&["sync", "--send", "no"]).contains("what the no is about"));
    m.ok(&["sync", "--send", "no", "--on-remote", "origin"]);
    assert!(m.no(&["sync"]).contains("said no"));
    assert_eq!(m.config(), config);
}

/// On the remote before nothing is changed, and the sync says so.
#[test]
fn a_move_to_another_remote_says_who_was_not_told() {
    let n = by_hand();
    let m = n.first();
    m.ok(&["sync"]);
    let other = with_a_second(&n, "other");
    git(&n.bare(), &["push", "-q", other.to_str().unwrap(), &format!("{}:refs/heads/main", n.oldest())]);
    let was = n.all_refs();
    let there = ["sync", "--state-branch", "records", "--on-remote", "other"];
    assert!(m.no(&there).contains("to the branch records of"));
    let words = yes_to(other.to_str().unwrap());
    m.says(&words);
    let o = m.ok(&[&there[..], &["--send", "yes", "--quote", &words]].concat());
    assert!(o.stdout.contains("The branch origin/main still names itself"), "{}", o.stdout);
    assert_eq!(n.all_refs(), was);
    assert!(git(&other, &["show", "records:factory/log/events.jsonl"]).contains("a first word"));
}

/// A branch that is gone from the remote stands where git has to make a folder.
#[test]
fn a_stale_ref_in_the_way_is_said() {
    let n = by_hand();
    let m = n.clone("c", true, &[]);
    m.git(&["update-ref", "refs/remotes/origin/factory-state/old", "HEAD"]);
    n.first().moves("factory-state");
    m.detach("HEAD");
    let said = m.no(&["sync"]);
    assert!(said.contains("git remote prune origin"), "{said}");
    m.git(&["remote", "prune", "origin"]);
    m.ok(&["sync"]);
}

#[test]
fn a_no_is_noted_while_the_remote_is_away_or_open() {
    for away in [false, true] {
        let n = net();
        let m = n.first();
        let fork = with_a_second(&n, "fork");
        if away {
            m.git(&["remote", "remove", "fork"]);
            fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
        }
        let o = m.ok(&["sync", "--send", "no"]);
        assert_eq!(o.stdout.contains(fork.to_str().unwrap()), !away, "{}", o.stdout);
        if away {
            fs::rename(n.tmp.path().join("away.git"), n.bare()).unwrap();
        }
        let more: &[&str] = if away { &["sync"] } else { &["sync", "--on-remote", "origin"] };
        assert!(m.no(more).contains("said no"));
    }
}

#[test]
fn a_flag_with_nothing_behind_it_is_a_no() {
    let n = by_hand();
    let m = n.first();
    let refs = n.all_refs();
    for flag in ["--state-branch", "--on-remote", "--send", "--state-branch="] {
        let said = m.no(&["sync", flag]);
        assert!(said.contains("nothing behind it"), "{flag}: {said}");
    }
    assert_eq!(n.all_refs(), refs);
}

/// A sync that has nothing to send but the name writes it down only once the remote took it.
#[test]
fn a_name_is_written_only_after_a_push_took_it() {
    let n = by_hand();
    let m = n.first();
    m.detach("HEAD");
    n.takes(true, "refs/heads/nothing");
    let config = m.config();
    let said = m.no(&["sync"]);
    assert!(said.contains("this door is shut"), "{said}");
    assert_eq!((m.config(), m.sealed()), (config, None));
    fs::remove_file(n.bare().join("hooks/update")).unwrap();
    let o = m.ok(&["sync"]);
    m.went(&o, "main");
}

/// The look opens no connection and changes nothing.
#[test]
fn the_look_says_what_a_sync_would_take() {
    let n = by_hand();
    let m = n.clone("new", true, &[]);
    m.detach("HEAD");
    let o = m.ok(&["sync", "--check"]);
    assert!(o.stdout.contains("would take main, as this clone knows it"), "{}", o.stdout);
    m.git(&["fetch", "-q"]);
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    let config = m.config();
    let o = m.ok(&["sync", "--check"]);
    assert!(o.stdout.contains("would take main") && o.stdout.contains("last fetch"), "{}", o.stdout);
    let v = m.ok(&["sync", "--check", "--json"]).json();
    assert_eq!(v["would_name"], "main", "{v}");
    assert_eq!((m.config(), m.on().as_str()), (config, ""));
    // A clone that knows nothing of the remote says so.
    m.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    m.git(&["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
    let o = m.ok(&["sync", "--check"]);
    assert!(o.stdout.contains("asks origin"), "{}", o.stdout);
}

/// What a kept setup leaves behind: the settings were written on a detached head, and nobody was asked for a branch.
#[test]
fn a_factory_made_on_a_detached_head_syncs() {
    let n = net();
    let dir = n.tmp.path().join("made");
    git(n.tmp.path(), &["clone", "-q", "bare.git", "made"]);
    git(&dir, &["checkout", "-q", "--detach"]);
    git(&dir, &["branch", "-q", "-D", "main"]);
    let m = Machine { net: &n, root: dir, state: Some(n.tmp.path().join("made-state")), key: None };
    let made = m.ok(&["init", "--name", "shop"]);
    assert!(made.stdout.contains("the first `bf sync` finds the branch"), "{}", made.stdout);
    let o = m.ok(&["sync", "--check"]);
    assert!(o.stdout.contains("would take main"), "{}", o.stdout);
    let said = m.no(&["sync"]);
    assert!(said.contains("yes or no"), "{said}");
    let o = m.yes();
    m.went(&o, "main");
}

/// The same in a clone of depth 1 whose one branch has a commit of the code that `main` lacks.
#[test]
fn a_shallow_clone_of_a_work_branch_can_begin_the_state() {
    let n = net();
    let first = n.first();
    first.git(&["switch", "-q", "-c", "claude/door"]);
    first.git(&["commit", "-q", "--allow-empty", "-m", "Work under way"]);
    first.git(&["push", "-q", "-u", "origin", "claude/door"]);
    let mut m = n.clone("made", false, &["--depth", "1", "--single-branch", "--branch", "claude/door"]);
    m.key = None;
    m.detach("HEAD");
    m.ok(&["init", "--name", "shop"]);
    m.asked();
    let mut o = m.yes();
    assert!(n.at("main", "factory/config.toml").contains("state_branch = \"main\""), "{}", o.all());
    // The clone lacks the commit that both share, and the command that brings it is printed.
    if o.code == 2 {
        assert!(o.stderr.contains("state branch is main"), "{}", o.all());
        run_printed(&m.root, &printed(&o.stderr, "git -C")[0]);
        o = m.run(&["sync"], "");
    }
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!n.subjects("main").contains("Work under way"));
    assert!(n.at("main", "factory/spaces/log/events.jsonl").contains("state.branch"));
}

/// A run of printed commands is one that a session can take as it stands.
#[test]
fn the_printed_words_hold_no_open_name() {
    let n = net();
    n.takes(true, "refs/heads/nothing");
    let m = n.first();
    m.detach("HEAD");
    let o = m.asked_and_yes();
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.stderr.contains("<name>") && !o.stderr.contains("NAME"), "{}", o.all());
    let _: &Path = n.tmp.path();
}
