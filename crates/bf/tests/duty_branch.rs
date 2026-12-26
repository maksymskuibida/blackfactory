//! A check of a duty counts for the commit it ran on, and a hand-back holds that commit against the branch of its job.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const WORKER: &str = "worker";

/// A project with a job on the branch `door`, which holds a commit that the main checkout lacks, and a firm check.
struct Work {
    fx: Fx,
    main: String,
}

impl Work {
    fn new(job: &str, strength: &[&str]) -> Work {
        let fx = Fx::light_intent();
        let brief = json!({"session_id": WORKER, "cwd": fx.root.to_string_lossy(),
            "prompt": "Task (from the session that started this one):\n\nBuild the door."});
        let o = fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        let check = check_of(&fx.project(), "test -d factory");
        let base = ["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"];
        fx.must(&[&base[..], &["--check", &check], strength].concat());
        let main = git(&fx.root, &["branch", "--show-current"]).trim().to_string();
        let old = git(&fx.root, &["rev-parse", "HEAD"]).trim().to_string();
        // The work is one commit beyond the code that the main checkout holds.
        let made = fx.root.parent().unwrap().join("made");
        git(&fx.root, &["worktree", "add", "-q", "-b", "door", &made.to_string_lossy(), &old]);
        commit(&made, "door.txt");
        git(&fx.root, &["worktree", "remove", &made.to_string_lossy()]);
        let w = Work { fx, main };
        w.job(job);
        w
    }

    fn firm(job: &str) -> Work {
        Work::new(job, &["--firm"])
    }

    fn job(&self, text: &str) {
        let dir = self.fx.project().layout.jobs_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("j"), text).unwrap();
    }

    fn at(&self, rev: &str) -> String {
        git(&self.fx.root, &["rev-parse", rev]).trim()[..12].to_string()
    }

    fn tree(&self, branch: &str) -> PathBuf {
        let dir = self.fx.root.parent().unwrap().join("tree");
        git(&self.fx.root, &["worktree", "add", "-q", &dir.to_string_lossy(), branch]);
        dir
    }

    fn bf(&self, dir: &Path, args: &[&str]) -> Out {
        self.fx.bf_env(dir, args, "", &[("CLAUDE_CODE_SESSION_ID", WORKER)])
    }

    fn run(&self, dir: &Path) -> String {
        let o = self.bf(dir, &["duty", "run", "tests"]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    }

    fn back(&self) -> Out {
        self.bf(&self.fx.root, &["job", "handback", "j"])
    }

    fn taken(&self) -> String {
        let o = self.back();
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    }

    fn held(&self) -> String {
        let o = self.back();
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        assert!(!self.fx.project().layout.handbacks_dir().join("j").exists());
        o.stderr
    }

    /// Runs the way to the checkout as a refusal prints it, and gives the folder in which its `bf duty run` stands.
    fn follow(&self, refusal: &str) -> PathBuf {
        let (way, _) = refusal.split_once(" && bf duty run tests`").expect(refusal);
        let way = way.rsplit_once('`').unwrap().1;
        shell(&self.fx.root, &format!("{way} && pwd"))
    }
}

fn shell(dir: &Path, line: &str) -> PathBuf {
    let o = Command::new("sh").args(["-c", line]).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{line}: {}", String::from_utf8_lossy(&o.stderr));
    // Git may say something of its own first.
    PathBuf::from(String::from_utf8(o.stdout).unwrap().lines().last().unwrap())
}

fn commit(dir: &Path, file: &str) {
    fs::write(dir.join(file), "x").unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

#[test]
fn a_check_that_ran_on_other_code_does_not_meet_the_duty_of_a_job() {
    let w = Work::firm("branch: door\n\nDo it.\n");
    let (old, new) = (w.at("HEAD"), w.at("door"));
    assert_ne!(old, new);
    // The run says on the terminal where it was made.
    let said = w.run(&w.fx.root);
    let place = format!("on {}, commit {old}", w.main);
    assert!(said.contains(&place) && said.contains(&*w.fx.root.to_string_lossy()), "{said}");
    let no = w.held();
    let why = format!("it ran on commit {old}, and the branch door of the job stands at commit {new}");
    assert!(no.contains(&place) && no.contains(&why), "{no}");
    // The step works as it is printed, and then the duty is met.
    let there = w.follow(&no);
    let said = w.run(&there);
    assert!(said.contains(&format!("on no branch, commit {new}")), "{said}");
    let back = w.taken();
    assert!(back.contains(&format!("commit {new}")) && !back.contains(&old), "{back}");
    let file = w.fx.project().layout.handbacks_dir().join("j");
    assert!(fs::read_to_string(file).unwrap().contains(&format!("commit {new}")));
}

#[test]
fn the_step_leads_to_the_checkout_of_the_branch() {
    let w = Work::firm("branch: `door` from the trunk\n");
    let tree = w.tree("door");
    // With no run at all the way leads there too.
    let there = fs::canonicalize(w.follow(&w.held())).unwrap();
    assert_eq!(there, fs::canonicalize(&tree).unwrap());
    // Who stands there is told the command alone.
    let o = w.bf(&tree, &["job", "handback", "j"]);
    assert!(o.stderr.contains("Run `bf duty run tests`"), "{}", o.all());
    let said = w.run(&tree);
    assert!(said.contains(&format!("on door, commit {}", w.at("door"))), "{said}");
    assert!(w.taken().contains("on door, commit "));
}

#[test]
fn a_run_counts_for_the_files_that_the_branch_holds() {
    let w = Work::firm("branch: door\n");
    let tree = w.tree("door");
    // Changes that are in no commit are said.
    fs::write(tree.join("more.txt"), "x").unwrap();
    assert!(w.run(&tree).contains("with changes that it does not hold"));
    let no = w.held();
    assert!(no.contains("does not hold") && no.contains("Commit what belongs to the work"), "{no}");
    // Committed as they were when the check ran, they need no second run.
    let before = w.at("door");
    commit(&tree, "more.txt");
    // The line names the commit that holds the changes now, and so does the list, which knows no job.
    let held = format!("commit {before} with changes that it does not hold and commit {} does", w.at("door"));
    for said in [w.taken(), w.fx.must(&["duty", "list"]).stdout] {
        assert!(said.contains("receipt rc-") && said.contains(&held), "{said}");
    }
    fs::remove_file(w.fx.project().layout.handbacks_dir().join("j")).unwrap();
    // Another change does.
    commit(&tree, "other.txt");
    assert!(w.held().contains("it ran on commit"));
    assert!(!w.run(&tree).contains("changes"));
    // The factory's own files are no code of the job.
    commit(&tree, "factory/note.md");
    assert!(w.taken().contains("receipt rc-"));
}

#[test]
fn a_branch_that_is_not_known_here_is_fetched_first() {
    let w = Work::firm("branch: far\n");
    w.run(&w.fx.root);
    let no = w.held();
    assert!(no.contains("no branch of that name is known") && no.contains("has no remote"), "{no}");
    let remote = w.fx.root.parent().unwrap().join("remote.git");
    let remote = remote.to_string_lossy().to_string();
    git(&w.fx.root, &["init", "-q", "--bare", &remote]);
    git(&w.fx.root, &["push", "-q", &remote, "door:refs/heads/far"]);
    git(&w.fx.root, &["remote", "add", "origin", &remote]);
    // A clone of one branch, as a cloud session has it, maps no other.
    let one = format!("+refs/heads/{0}:refs/remotes/origin/{0}", w.main);
    git(&w.fx.root, &["config", "remote.origin.fetch", &one]);
    let no = w.held();
    let (_, fetch) = no.split_once("here: `").expect(&no);
    shell(&w.fx.root, &format!("{} && pwd", fetch.split_once('`').unwrap().0));
    let no = w.held();
    assert!(no.contains(&format!("the branch far of the job stands at commit {}", w.at("door"))), "{no}");
    w.run(&w.follow(&no));
    w.taken();
}

#[test]
fn only_the_branch_of_the_job_is_held_against_a_run() {
    let w = Work::firm("Do it.\n");
    w.run(&w.fx.root);
    let file = w.fx.project().layout.handbacks_dir().join("j");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let back = |job: &str, own: &str| {
        w.job(job);
        fs::write(&file, own).unwrap();
        w.back().code
    };
    // With no branch in the job there is nothing to hold the run against.
    for own in ["Done.\n", "branch: door\n", "branch: elsewhere\n"] {
        assert_eq!(back("Do it.\n", own), 0, "{own}");
    }
    let main = format!("branch: {}\n", w.main);
    assert_eq!(back("branch: door\n", &main), 2);
    assert_eq!(back(&main, "branch: door\n"), 0);
    // A remark after the branch names no other one.
    assert_eq!(back(&format!("branch: door from {}\n", w.main), ""), 2);
    for remark in ["door, MAIN is the base", "(door)", "(door), MAIN", "door, MAIN", "far, MAIN", "`door`; off MAIN"] {
        let line = format!("branch: {}\n", remark.replace("MAIN", &w.main));
        assert_eq!(back(&line, ""), 2, "{line}");
    }
    // The first branch of the line is the one that counts.
    assert_eq!(back(&format!("branch: {}, door\n", w.main), ""), 0);
}

#[test]
fn a_hand_back_names_the_version_of_the_job_it_answers() {
    let w = Work::firm("Do it.\n");
    w.run(&w.fx.root);
    let version = |text: &str| format!("sha256 {}", bf::util::sha256_hex(text.as_bytes()));
    let file = w.fx.project().layout.handbacks_dir().join("j");
    for text in ["Do it.\n", "Do it well.\n"] {
        w.job(text);
        assert!(w.taken().contains(&version(text)));
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains(&format!("answers: {}\n", version(text))), "{written}");
        assert_eq!(written.matches("answers:").count(), 1, "{written}");
        let sealed = w.fx.intent_log_lines().pop().unwrap();
        assert_eq!(sealed["answers"], json!(version(text)));
    }
}

#[test]
fn a_reminder_and_a_reason_let_the_hand_back_through_and_say_what_ran() {
    let w = Work::new("branch: door\n", &[]);
    w.run(&w.fx.root);
    let back = w.taken();
    assert!(back.contains("- tests (reminder): missing (receipt rc-"), "{back}");
    assert!(back.contains(&w.at("HEAD")) && back.contains(&w.at("door")), "{back}");
    let w = Work::firm("branch: door\n");
    w.run(&w.fx.root);
    let o = w.bf(&w.fx.root, &["job", "handback", "j", "--reason", "tests=no time"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains(&w.at("door")) && o.stdout.contains("Reason: no time"), "{}", o.all());
}

#[test]
fn a_receipt_keeps_its_commit_under_the_seal_and_one_without_a_commit_says_so() {
    let w = Work::firm("Do it.\n");
    w.run(&w.fx.root);
    w.taken();
    fs::remove_file(w.fx.project().layout.handbacks_dir().join("j")).unwrap();
    let p = w.fx.project();
    let r = bf::evidence::load_receipts(&p).unwrap().pop().unwrap();
    assert_eq!(r.v["duty_commit"].as_str().unwrap()[..12], w.at("HEAD"));
    let file = p.receipts_dir().join(format!("{}.toml", r.id()));
    let write = |v: &Value| fs::write(&file, toml::to_string_pretty(v).unwrap()).unwrap();
    let mut v = r.v.clone();
    v["duty_commit"] = json!(git(&w.fx.root, &["rev-parse", "door"]).trim());
    write(&v);
    assert!(w.held().contains("its seal does not hold"));
    // As an older engine wrote it: its files are other ones than those of the branch, and it names no commit.
    for key in ["duty_commit", "duty_commit_files", "ran_in"] {
        v.as_object_mut().unwrap().remove(key);
    }
    v["seal"] = json!(bf::evidence::seal(&p.read_key().unwrap(), &v));
    write(&v);
    w.job("branch: door\n");
    assert!(w.held().contains("it does not say which commit it ran on"));
    w.job("Do it.\n");
    w.taken();
}

#[test]
fn a_run_that_nobody_told_names_the_session_it_was_given() {
    let w = Work::firm("Do it.\n");
    let named = "run in session worker by itself or by an agent of it";
    assert!(w.run(&w.fx.root).contains(named));
    assert!(w.taken().contains(named));
    let o = w.fx.bf_env(&w.fx.root, &["duty", "run", "tests"], "", &[]);
    assert!(o.stdout.contains("run by someone the engine could not tell"), "{}", o.all());
}

#[test]
fn a_machine_without_the_key_holds_the_commit_against_the_branch_too() {
    let w = Work::firm("branch: door\n");
    let tmp = tempfile::tempdir().unwrap();
    let (root, state) = (tmp.path().join("clone"), tmp.path().join("state"));
    let copied = Command::new("cp").arg("-R").args([&w.fx.root, &root]).status().unwrap();
    assert!(copied.success());
    fs::create_dir_all(&state).unwrap();
    let intent = w.fx.project().intent().to_string();
    let there = |dir: &Path, args: &[&str]| {
        let env = [("BF_STATE_HOME", &*state.to_string_lossy()), ("CLAUDE_CODE_SESSION_ID", WORKER)];
        w.fx.bf_env(dir, args, "", &env)
    };
    let run = ["duty", "run", "tests", "--intent", &intent, "--", "test", "-d", "factory"];
    let back = ["job", "handback", "j", "--intent", &intent];
    let o = there(&root, &run);
    assert!(o.stdout.contains("run in session worker"), "{}", o.all());
    let no = there(&root, &back);
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.stderr.contains(&w.at("HEAD")) && no.stderr.contains(&w.at("door")), "{}", no.all());
    // The command is written out there, so the step holds it.
    let step = format!(" && bf duty run tests --intent {intent} -- test -d factory`");
    let (way, _) = no.stderr.split_once(&step).unwrap_or_else(|| panic!("{}", no.all()));
    let dir = shell(&root, &format!("{} && pwd", way.rsplit_once('`').unwrap().1));
    let o = there(&dir, &run);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = there(&root, &back);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains(&w.at("door")), "{}", o.all());
}

#[test]
fn a_run_in_a_repository_without_the_branch_counts_only_where_the_job_leaves_it_out() {
    let fx = Fx::workspace(&["app", "lib"]).light();
    let app = fx.repo_dir("app");
    git(&app, &["checkout", "-q", "-b", "door"]);
    commit(&app, "door.txt");
    git(&app, &["checkout", "-q", "-"]);
    let add = ["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"];
    fx.must(&add);
    let jobs = fx.project().layout.jobs_dir();
    fs::create_dir_all(&jobs).unwrap();
    let back = |job: &str| {
        fs::write(jobs.join("j"), job).unwrap();
        fx.bf(&["job", "handback", "j"])
    };
    fx.must(&["duty", "run", "tests", "--repo", "lib", "--", "true"]);
    // Nothing says that the job has no work there, so the branch may only be lacking here.
    let said = back("branch: door\n").stdout;
    assert!(said.contains("missing") && said.contains("no branch of that name is known in lib"), "{said}");
    let said = back("branch: door\nrepositories: app\n").stdout;
    assert!(!said.contains("missing"), "{said}");
    assert!(said.contains("not held against the branch door of the job, because its line `repositories:` leaves lib out"), "{said}");
    let said = back("branch: door\nrepositories: app lib\n").stdout;
    assert!(said.contains("missing"), "{said}");
    let said = back("branch: door\nrepositories: app, lib\n").stdout;
    assert!(said.contains("no branch of that name is known in lib"), "{said}");
    // In the repository of the branch the commit counts, and the way to it works in a workspace too.
    fx.must(&["duty", "drop", "tests", "--why", "x"]);
    let check = check_of(&fx.project(), "true");
    fx.must(&[&add[..], &["--firm", "--check", &check]].concat());
    fx.must(&["duty", "run", "tests"]);
    let o = back("branch: door\n");
    assert!(o.code == 2 && o.stderr.contains("it ran on commit"), "{}", o.all());
    let (way, _) = o.stderr.split_once(" && bf duty run tests`").unwrap_or_else(|| panic!("{}", o.all()));
    let dir = shell(&fx.root, &format!("{} && pwd", way.rsplit_once('`').unwrap().1));
    let o = fx.bf_in(&dir, &["duty", "run", "tests"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = back("branch: door\n");
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_local_branch_on_old_code_does_not_beat_the_pushed_one_by_its_date() {
    let w = Work::firm("branch: door\n");
    let remote = w.fx.root.parent().unwrap().join("remote.git").to_string_lossy().to_string();
    git(&w.fx.root, &["init", "-q", "--bare", &remote]);
    git(&w.fx.root, &["remote", "add", "origin", &remote]);
    git(&w.fx.root, &["push", "-q", "origin", "door"]);
    git(&w.fx.root, &["fetch", "-q", "origin"]);
    let pushed = w.at("door");
    // The local branch is behind: the fetched one is the work.
    git(&w.fx.root, &["branch", "-q", "-f", "door", "HEAD"]);
    w.run(&w.fx.root);
    assert!(w.held().contains(&format!("the branch door of the job stands at commit {pushed}")));
    // It gets a commit of its own on the old code, with a later date.
    let tree = w.tree("door");
    fs::write(tree.join("later.txt"), "x").unwrap();
    git(&tree, &["add", "later.txt"]);
    let date = "2038-01-01T00:00:00Z";
    let o = Command::new("git").arg("-C").arg(&tree)
        .args(["-c", "user.name=T", "-c", "user.email=t@t", "commit", "-q", "-m", "later"])
        .env("GIT_COMMITTER_DATE", date).env("GIT_AUTHOR_DATE", date).status().unwrap();
    assert!(o.success());
    w.run(&tree);
    let no = w.held();
    let both = format!("the local one stands at commit {} and the fetched one at commit {pushed}, and neither holds the other", w.at("door"));
    assert!(no.contains(&both) && no.contains("Bring the two sides"), "{no}");
    // Together again, the merged code is the one to check.
    git(&tree, &["merge", "-q", "-m", "together", "origin/door"]);
    assert!(w.held().contains(&w.at("door")));
    w.run(&tree);
    w.taken();
}

/// The job file changed after the branch was cut, as every note, log and sync does it, so what the state checkout holds
/// below `factory/` is neither what the branch holds nor what is committed there.
#[test]
fn a_branch_cut_before_the_job_file_changed_is_held_by_its_files() {
    for is_dirty in [false, true] {
        let w = Work::firm("branch: late\n\nDo it.\n");
        w.fx.commit_all("the job");
        git(&w.fx.root, &["branch", "late"]);
        w.job("branch: late\n\nDo it well.\n");
        w.fx.commit_all("the job changed");
        w.job("branch: late\n\nDo it very well.\n");
        let tree = w.tree("late");
        if is_dirty {
            fs::write(tree.join("more.txt"), "x").unwrap();
        }
        // Before any run a clean checkout is told the command, and only the other one hears of changes.
        let no = w.held();
        assert_eq!(no.contains("holds changes that are in no commit"), is_dirty, "{no}");
        let said = w.run(&tree);
        assert_eq!(said.contains("with changes that it does not hold"), is_dirty, "{said}");
        if !is_dirty {
            assert!(w.taken().contains(&format!("on late, commit {}", w.at("late"))));
            continue;
        }
        let no = w.held();
        assert!(no.contains(&format!("it ran on changes that commit {} of the branch late", w.at("late"))), "{no}");
        fs::remove_file(tree.join("more.txt")).unwrap();
        assert!(!w.run(&tree).contains("changes"));
        w.taken();
    }
}

#[test]
fn a_commit_whose_files_cannot_be_read_meets_no_run_by_its_name_alone() {
    let w = Work::firm("branch: door\n");
    let tree = w.tree("door");
    w.run(&tree);
    // The tree of the commit is gone, so nothing can be hashed, and the commit is still the one that ran.
    let of = git(&tree, &["rev-parse", "door^{tree}"]);
    let (dir, file) = of.trim().split_at(2);
    let object = w.fx.root.join(".git/objects").join(dir).join(file);
    let kept = w.fx.root.parent().unwrap().join("kept");
    fs::rename(&object, &kept).unwrap();
    let no = w.held();
    let why = format!("the files of its commit {} could not be read here (Git could not read", w.at("door"));
    assert!(no.contains(&why) && no.contains(" fsck` names what is missing"), "{no}");
    assert!(!no.contains("in no commit"), "{no}");
    fs::rename(&kept, &object).unwrap();
    w.taken();
}

/// A firm duty of an older engine keeps its command in itself, as a line for the shell.
#[test]
fn a_firm_duty_of_an_older_engine_is_met_without_the_key_by_the_printed_step() {
    for command in ["test -d factory", "test -d factory && test -d \"factory\""] {
        let w = Work::firm("branch: door\n");
        w.fx.must(&["duty", "drop", "tests", "--why", "x"]);
        let old = json!({"name": "tests", "scope": {"kind": "everyone"}, "proof": "check", "firm": true, "why": "x",
            "command": command, "what": "the duty tests"});
        bf::context::record::append(&w.fx.project(), "duty.added", old).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let (root, state) = (tmp.path().join("clone"), tmp.path().join("state"));
        assert!(Command::new("cp").arg("-R").args([&w.fx.root, &root]).status().unwrap().success());
        fs::create_dir_all(&state).unwrap();
        let intent = w.fx.project().intent().to_string();
        let there = |dir: &Path, args: &[&str]| {
            let env = [("BF_STATE_HOME", &*state.to_string_lossy()), ("CLAUDE_CODE_SESSION_ID", WORKER)];
            w.fx.bf_env(dir, args, "", &env)
        };
        let run = |dir: &Path, words: &[&str]| {
            let o = there(dir, &[&["duty", "run", "tests", "--intent", &intent, "--"], words].concat());
            assert_eq!(o.code, 0, "{}", o.all());
        };
        let back = || there(&root, &["job", "handback", "j", "--intent", &intent]);
        let list = || there(&root, &["duty", "list", "--intent", &intent]).stdout;
        // The step holds the command, and what follows `--` is read by a shell as the worker's own does.
        let no = back();
        assert_eq!(no.code, 2, "{}", no.all());
        let step = format!(" && bf duty run tests --intent {intent} -- ");
        let (way, rest) = no.stderr.split_once(&step).unwrap_or_else(|| panic!("{}", no.all()));
        let dir = shell(&root, &format!("{} && pwd", way.rsplit_once('`').unwrap().1));
        let words = rest.split_once('`').unwrap().0;
        assert_eq!(words, format!("sh -c '{command}'"));
        // Another command counts for nothing, and both answers say so and show what ran.
        let receipts = root.join(w.fx.project().receipts_dir().strip_prefix(&w.fx.root).unwrap());
        // Two receipts of one second have no order.
        let clear = || {
            for f in fs::read_dir(&receipts).unwrap() {
                fs::remove_file(f.unwrap().path()).unwrap();
            }
        };
        for other in [&["true"][..], &["sh", "-c", "test", "-d", "factory"], &["sh", "-c", "true", command]] {
            if other.len() == 5 {
                // `sh -c test` ends badly by itself, and it is of another command all the same.
                let o = there(&dir, &[&["duty", "run", "tests", "--intent", &intent, "--"], other].concat());
                assert!(o.stdout.contains("exit 1"), "{}", o.all());
            } else {
                run(&dir, other);
            }
            let why = format!("it is of another command than `{command}`, which proves the duty");
            let no = back();
            assert!(no.code == 2 && no.stderr.contains(&why), "{}", no.all());
            let words: Vec<String> = other.iter().map(|w| w.to_string()).collect();
            let ran = format!("`{}`", bf::state::checks::shown(&words));
            assert!(no.stderr.contains(&ran), "{}", no.all());
            assert!(list().contains(&why), "{}", list());
            clear();
        }
        run(&dir, &["sh", "-c", command]);
        let o = back();
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(!list().contains("another command"), "{}", list());
        // Written plainly it is the same command where no sign of the shell is in it.
        if !command.contains('&') {
            clear();
            assert_eq!(back().code, 2);
            run(&dir, &command.split(' ').collect::<Vec<_>>());
            let o = back();
            assert_eq!(o.code, 0, "{}", o.all());
        }
    }
}

/// A clone without the key, and a check that ends as a file outside of the code says: the same files give both ends.
struct Keyless {
    w: Work,
    _tmp: tempfile::TempDir,
    root: PathBuf,
    state: PathBuf,
    red: PathBuf,
}

impl Keyless {
    fn new() -> Keyless {
        let w = Work::firm("Do it.\n");
        let tmp = tempfile::tempdir().unwrap();
        let red = tmp.path().join("red");
        w.fx.must(&["duty", "drop", "tests", "--why", "x"]);
        let check = check_of(&w.fx.project(), &format!("test ! -e {}", red.display()));
        w.fx.must(&["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x", "--firm", "--check", &check]);
        let (root, state) = (tmp.path().join("clone"), tmp.path().join("state"));
        assert!(Command::new("cp").arg("-R").args([&w.fx.root, &root]).status().unwrap().success());
        fs::create_dir_all(&state).unwrap();
        Keyless { w, _tmp: tmp, root, state, red }
    }

    fn bf(&self, dir: &Path, now: u64, args: &[&str]) -> Out {
        let intent = self.w.fx.project().intent().to_string();
        let (head, rest) = args.split_at(args.iter().position(|a| *a == "--").unwrap_or(args.len()));
        let args = [head, &["--intent", &intent], rest].concat();
        let (state, now) = (self.state.to_string_lossy(), now.to_string());
        let env = [("BF_STATE_HOME", &*state), ("CLAUDE_CODE_SESSION_ID", WORKER), ("BF_TEST_NOW", &now)];
        self.w.fx.bf_env(dir, &args, "", &env)
    }

    fn receipts(&self) -> PathBuf {
        self.root.join(self.w.fx.project().receipts_dir().strip_prefix(&self.w.fx.root).unwrap())
    }

    /// Runs the check at a time, with the end it is to have, and gives its receipt a name.
    fn run(&self, dir: &Path, now: u64, is_red: bool, name: &str) {
        match is_red {
            true => fs::write(&self.red, "x").unwrap(),
            false => drop(fs::remove_file(&self.red)),
        }
        let file = self.red.to_string_lossy();
        let o = self.bf(dir, now, &["duty", "run", "tests", "--", "test", "!", "-e", &file]);
        assert!(o.code == 0 && o.stdout.contains(&format!("exit {}", i32::from(is_red))), "{}", o.all());
        let id = o.stdout.split_whitespace().find(|word| word.starts_with("from-")).unwrap();
        let from = self.receipts().join(format!("{id}.toml"));
        let text = fs::read_to_string(&from).unwrap().replace(id, name);
        fs::write(self.receipts().join(format!("{name}.toml")), text).unwrap();
        fs::remove_file(from).unwrap();
    }

    fn clear(&self) {
        for f in fs::read_dir(self.receipts()).unwrap() {
            fs::remove_file(f.unwrap().path()).unwrap();
        }
    }
}

const NAMES: [(&str, &str); 2] = [("from-00000001", "from-ffffffff"), ("from-ffffffff", "from-00000001")];
const AT: u64 = 1_900_000_000;

#[test]
fn a_run_that_failed_is_named_beside_one_that_passed_on_the_same_files() {
    let k = Keyless::new();
    let fx = &k.w.fx;
    // The red run is the later one, by a clock that is right, by one that is behind, and in the same second.
    for red_at in [AT + 1, AT - 900, AT] {
        for (green, red) in NAMES {
            k.run(&k.root, AT, false, green);
            k.run(&k.root, red_at, true, red);
            let back = k.bf(&k.root, AT + 5, &["job", "handback", "j"]);
            assert_eq!(back.code, 0, "{}", back.all());
            let failed = format!("the run {red} on the same files");
            let is_said = |said: &str| said.contains(&format!("receipt {green}")) && said.contains(&failed) && said.contains("ended with exit 1");
            assert!(is_said(&back.stdout), "{}", back.stdout);
            let show = k.bf(&k.root, AT + 5, &["duty", "list"]).stdout;
            let both = |said: &str| [green, red].iter().all(|id| said.contains(&format!("receipt {id}")));
            assert!(both(&show), "{show}");
            // Synced to the machine with the key, which counts neither.
            let there = fx.project().receipts_dir();
            fs::create_dir_all(&there).unwrap();
            for id in [green, red] {
                let file = format!("{id}.toml");
                fs::copy(k.receipts().join(&file), there.join(&file)).unwrap();
            }
            let lead = fx.must(&["duty", "list"]).stdout;
            assert!(both(&lead), "{lead}");
            let no = k.w.held();
            assert!([green, red].iter().all(|id| no.contains(id)), "{no}");
            for id in [green, red] {
                fs::remove_file(there.join(format!("{id}.toml"))).unwrap();
            }
            k.clear();
        }
    }
}

#[test]
fn a_refusal_names_the_run_that_was_made_last() {
    for (first, last) in NAMES {
        let k = Keyless::new();
        // The first run was on files that are older now, the last one failed on those that are there.
        k.run(&k.root, AT, false, first);
        fs::write(k.root.join("more.txt"), "x").unwrap();
        k.run(&k.root, AT + 1, true, last);
        let no = k.bf(&k.root, AT + 2, &["job", "handback", "j"]);
        assert_eq!(no.code, 2, "{}", no.all());
        assert!(no.stderr.contains(last) && !no.stderr.contains(first), "{}", no.all());
        assert!(no.stderr.contains("did not end well"), "{}", no.all());
    }
}

#[test]
fn a_sealed_run_of_another_worker_that_failed_is_named_whatever_its_clock_says() {
    let k = Keyless::new();
    let fx = &k.w.fx;
    let brief = json!({"session_id": "second", "cwd": fx.root.to_string_lossy(),
        "prompt": "Task (from the session that started this one):\n\nCheck the door."});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let run = |session: &str, now: u64| {
        let env = [("CLAUDE_CODE_SESSION_ID", session), ("BF_TEST_NOW", &now.to_string())];
        let o = fx.bf_env(&fx.root, &["duty", "run", "tests"], "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout.split_whitespace().find(|word| word.starts_with("rc-")).unwrap().to_string()
    };
    for red_at in [AT - 900, AT + 900] {
        fs::write(&k.red, "x").unwrap();
        let red = run("second", red_at);
        fs::remove_file(&k.red).unwrap();
        let green = run(WORKER, AT);
        let back = k.w.taken();
        assert!(back.contains(&format!("receipt {green}")), "{back}");
        assert!(back.contains(&format!("the run {red} on the same files")) && back.contains("run in session second"), "{back}");
        let list = fx.must(&["duty", "list"]).stdout;
        assert!(list.contains(&format!("receipt {red}")) && list.contains(&format!("receipt {green}")), "{list}");
    }
}

/// A run of a machine without the key that comes after the hand-back is told beside it, not in the list of duties alone.
#[test]
fn a_run_that_failed_after_the_hand_back_is_named_beside_it() {
    let k = Keyless::new();
    let fx = &k.w.fx;
    let env = [("CLAUDE_CODE_SESSION_ID", WORKER), ("BF_TEST_NOW", &*AT.to_string())];
    let o = fx.bf_env(&fx.root, &["duty", "run", "tests"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    k.w.taken();
    let views = || [&["job", "show", "j"][..], &["status"], &["next"]].map(|args| fx.must(args).stdout);
    let says = "The hand-back of j does not name what failed on the same files: ";
    assert!(views().iter().all(|said| !said.contains(says)), "{:?}", views());
    let there = fx.project().receipts_dir();
    let id = "from-00000001";
    let comes = || {
        fs::copy(k.receipts().join(format!("{id}.toml")), there.join(format!("{id}.toml"))).unwrap();
    };
    for red_at in [AT + 60, AT - 900] {
        k.run(&k.root, red_at, true, id);
        comes();
        for said in views() {
            let line = format!("{says}run {id} of the duty tests, exit 1.");
            assert_eq!(said.matches(&line).count(), 1, "{said}");
        }
    }
    // A run on other files says nothing of this hand-back.
    fs::write(k.root.join("more.txt"), "x").unwrap();
    k.run(&k.root, AT + 60, true, id);
    comes();
    assert!(views().iter().all(|said| !said.contains(says)), "{:?}", views());
    fs::remove_file(k.root.join("more.txt")).unwrap();
    // A new hand-back names the run itself, and then the line is gone.
    k.run(&k.root, AT + 60, true, id);
    comes();
    assert!(k.w.taken().contains(&format!("the run {id} on the same files")));
    assert!(views().iter().all(|said| !said.contains(says)), "{:?}", views());
}
