//! Which commit a final gate is about: an old one is refused, one beside the trunk is said, and the jobs whose work it does
//! not hold are named.

use crate::common;
use bf::context::caller::Caller;
use bf::flowcmd::gate;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

/// A project with an approved design, and a job on the branch `door` with one commit of its own.
struct Build {
    fx: Fx,
    /// The commit from before the work.
    old: String,
}

fn commit(dir: &Path, file: &str) {
    fs::write(dir.join(file), "x\n").unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

impl Build {
    fn new() -> Build {
        let fx = Fx::light_intent();
        let p = fx.project();
        fs::create_dir_all(p.records_dir()).unwrap();
        let design = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
        fs::write(p.records_dir().join("design.md"), design).unwrap();
        gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
        bf::run::page_set(&p, "gate-plan", "https://example.com/pages/plan").unwrap();
        assert_eq!(fx.human("Yes, I approve the plan.").code, 0);
        let word = bf::flowcmd::word::WordIn {
            quote: "I approve the plan".into(),
            gate: Some(("plan".into(), vec![])),
            ..Default::default()
        };
        bf::flowcmd::word::record(&mut Cx::new(&p), &word).unwrap();
        fx.commit_all("records");
        let old = git(&fx.root, &["rev-parse", "HEAD"]).trim().to_string();
        let b = Build { fx, old };
        let made = b.beside("made");
        let made_dir = made.to_string_lossy().to_string();
        git(&b.fx.root, &["worktree", "add", "-q", "-b", "door", &made_dir]);
        commit(&made, "door.txt");
        git(&b.fx.root, &["worktree", "remove", &made_dir]);
        b.job("j", "branch: door\nstate: open\n");
        b
    }

    fn beside(&self, name: &str) -> PathBuf {
        self.fx.root.parent().unwrap().join(name)
    }

    fn job(&self, name: &str, text: &str) {
        let dir = self.fx.project().layout.jobs_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), text).unwrap();
    }

    fn at(&self, rev: &str) -> String {
        git(&self.fx.root, &["rev-parse", rev]).trim()[..12].to_string()
    }

    fn checkout(&self, name: &str, rev: &str) -> PathBuf {
        let dir = self.beside(name);
        let d = dir.to_string_lossy().to_string();
        git(&self.fx.root, &["worktree", "add", "-q", "--detach", &d, rev]);
        dir
    }

    /// Verifies in a folder, and gives what the start says of an old commit.
    fn verify(&self, dir: &Path) {
        let p = self.fx.project();
        let dirs = [dir.display().to_string()];
        let s = start(&mut Cx::new(&p), &who("asker"), &dirs).unwrap();
        let file = self.beside("results.md");
        fs::write(&file, "- N-1 | pass | It loads.\n  steps: Opened it.\n").unwrap();
        let handed = Handed {
            token: &s.token,
            file: &file,
            dirs: &dirs,
        };
        let done = record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
        assert!(done.passing, "{done:?}");
        assert_eq!(done.commits.len(), 1);
    }

    /// What `bf verify start` prints.
    fn starts(&self, dir: Option<&Path>) -> String {
        let key = self.fx.project().read_key().unwrap();
        let asker = who("asker");
        let state = self.fx.state_dir();
        bf::context::caller::write_pass_in(&key, &state, "verify start ", &asker).unwrap();
        let dir = dir.map(|d| d.display().to_string());
        let mut args = vec!["verify", "start"];
        args.extend(dir.iter().flat_map(|d| ["--dir", d]));
        self.fx.must(&args).stdout
    }

    fn open(&self, dir: Option<&Path>) -> Out {
        let dir = dir.map(|d| d.display().to_string());
        let mut args = vec!["gate", "open", "done", "--kind", "final"];
        args.extend(dir.iter().flat_map(|d| ["--dir", d]));
        self.fx.bf(&args)
    }

    fn page(&self) -> String {
        crate::final_article::own_page(&gate::data_path(&self.fx.project(), "done"))
    }
}

const LACKS: &str = "does not hold the branch door of the job j. A squash or rebase merge reads the same";

/// What became of the work of the job, and whether the trunk holds its commit.
const ENDS: [(&str, bool); 4] = [("merged", true), ("squashed", false), ("never", false), ("dropped", false)];

fn ended(end: &str) -> Build {
    let b = Build::new();
    let root = b.fx.root.clone();
    match end {
        "merged" => {
            git(&root, &["merge", "-q", "--no-ff", "-m", "merge", "door"]);
        }
        "squashed" => {
            git(&root, &["merge", "-q", "--squash", "door"]);
            git(&root, &["commit", "-q", "-m", "the door"]);
        }
        "dropped" => b.job("j", "branch: door\nstate: closed\n"),
        _ => {}
    }
    // Other work landed meanwhile, so the trunk is ahead of the old commit in each case.
    commit(&root, "other.txt");
    b
}

fn names_the_job(b: &Build, o: &Out, holds: bool, case: &str) {
    assert_eq!(o.code, 0, "{case}: {}", o.all());
    let shown = [
        o.stdout.clone(),
        b.page(),
        b.fx.must(&["status"]).stdout,
        b.fx.must(&["next"]).stdout,
    ];
    for text in shown {
        assert_eq!(text.contains(LACKS), !holds, "{case}: {text}");
    }
    assert!(!o.stdout.contains("is not the main branch"), "{case}: {}", o.all());
}

#[test]
fn a_gate_in_the_project_names_the_jobs_that_the_verified_commit_lacks() {
    for (end, holds) in ENDS {
        let b = ended(end);
        b.verify(&b.fx.root);
        b.fx.commit_all("records");
        names_the_job(&b, &b.open(None), holds, end);
    }
}

#[test]
fn a_gate_on_a_folder_at_the_trunk_says_the_same() {
    for (end, holds) in ENDS {
        let b = ended(end);
        let dir = b.checkout("right", "main");
        b.verify(&dir);
        names_the_job(&b, &b.open(Some(&dir)), holds, end);
    }
}

#[test]
fn a_gate_on_an_old_commit_is_refused_and_the_steps_lead_to_the_trunk() {
    for (end, _) in ENDS {
        let b = ended(end);
        let dir = b.checkout("old", &b.old);
        b.verify(&dir);
        let o = b.open(Some(&dir));
        assert_eq!(o.code, 2, "{end}: {}", o.all());
        assert_four_parts(&o.stderr);
        let why = format!("ran on commit {} of code, and the trunk main has gone on from there to commit {}", b.at(&b.old), b.at("main"));
        assert!(o.stderr.contains(&why), "{end}: {}", o.all());
        let step = format!("bf verify start --dir code={}", b.fx.root.display());
        assert!(o.stderr.contains(&step), "{end}: {}", o.all());
        // In the project itself the files are other ones than the verified, and both commits are named.
        b.fx.commit_all("records");
        let o = b.open(None);
        assert_eq!(o.code, 2, "{end}: {}", o.all());
        let both = format!("ran on commit {} of code, and the gate would be opened on commit {}", b.at(&b.old), b.at("HEAD"));
        assert!(o.stderr.contains(&both), "{end}: {}", o.all());
    }
}

#[test]
fn the_start_of_a_verification_says_that_its_commit_is_old() {
    let b = ended("merged");
    let dir = b.checkout("old", &b.old);
    let old = "No final gate opens on it";
    assert!(b.starts(Some(&dir)).contains(old));
    assert!(!b.starts(None).contains(old));
}

#[test]
fn a_commit_ahead_of_the_trunk_or_beside_it_opens_the_gate_and_is_said() {
    for lands in [false, true] {
        let b = Build::new();
        if lands {
            commit(&b.fx.root, "other.txt");
        }
        let dir = b.beside("tree");
        git(&b.fx.root, &["worktree", "add", "-q", &dir.to_string_lossy(), "door"]);
        b.verify(&dir);
        let o = b.open(Some(&dir));
        assert_eq!(o.code, 0, "{}", o.all());
        let said = format!("What was checked is not the main branch main of code. It is commit {} on the branch door, and main stands at commit {}", b.at("door"), b.at("main"));
        assert!(o.stdout.contains(&said) && b.page().contains(&said), "{}", o.all());
        assert!(!o.stdout.contains(LACKS), "{}", o.all());
        // On the page the warning stands in words and in the open, and its commits in the field of the fold under it.
        let data = fs::read_to_string(gate::data_path(&b.fx.project(), "done")).unwrap();
        let data: serde_json::Value = serde_json::from_str(&data).unwrap();
        let words = "What was checked is on the branch door, not on the main branch main of code. A yes accepts what was checked. It does not say that main holds this work.";
        for top in [&data["intro"], &data["final"]["lines"].as_array().unwrap().iter().map(|l| [l.as_str().unwrap(), "\n"].concat()).collect::<String>().into()] {
            let top = top.as_str().unwrap();
            assert!(top.lines().any(|l| l == words) && !top.contains(&b.at("door")) && !top.contains(&b.at("main")), "{top}");
        }
        for which in [&data["which"], &data["final"]["which"]] {
            assert_eq!(which[0]["under"], words, "{which}");
            assert!(which[0]["lines"].as_str().unwrap().starts_with(&said), "{which}");
        }
    }
}

#[test]
fn a_later_commit_of_records_makes_no_commit_old() {
    let b = ended("merged");
    let dir = b.checkout("right", "main");
    b.verify(&dir);
    b.fx.commit_all("records");
    assert_ne!(git(&dir, &["rev-parse", "HEAD"]).trim(), git(&b.fx.root, &["rev-parse", "main"]).trim());
    let o = b.open(Some(&dir));
    assert!(o.code == 0 && !o.stdout.contains("is not the main branch"), "{}", o.all());
}

#[test]
fn the_printed_command_makes_a_checkout_of_the_trunk_where_there_is_none() {
    let b = ended("merged");
    let dir = b.checkout("old", &b.old);
    // The main checkout is on other work, so nothing here stands at the trunk.
    git(&b.fx.root, &["checkout", "-q", "-b", "later"]);
    commit(&b.fx.root, "later.txt");
    b.verify(&dir);
    let o = b.open(Some(&dir));
    assert_eq!(o.code, 2, "{}", o.all());
    let printed: Vec<&str> = o.stderr.split('`').skip(1).step_by(2).collect();
    let made = printed.iter().find(|c| c.starts_with("git -C ")).unwrap_or_else(|| panic!("{}", o.all()));
    let made = Command::new("sh").args(["-c", made]).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let folder = printed.iter().find_map(|c| c.strip_prefix("bf verify start --dir code="));
    let folder = PathBuf::from(folder.unwrap_or_else(|| panic!("{}", o.all())));
    b.verify(&folder);
    let o = b.open(Some(&folder));
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_fetched_trunk_refuses_nothing_while_there_is_a_local_one() {
    let b = ended("merged");
    b.verify(&b.fx.root);
    b.fx.commit_all("records");
    let remote = b.beside("remote.git").to_string_lossy().to_string();
    git(&b.fx.root, &["clone", "-q", "--bare", ".", &remote]);
    let dir = b.checkout("theirs", "main");
    commit(&dir, "theirs.txt");
    git(&dir, &["push", "-q", &remote, "HEAD:main"]);
    git(&b.fx.root, &["remote", "add", "origin", &remote]);
    git(&b.fx.root, &["fetch", "-q", "origin"]);
    let (local, theirs) = (b.at("main"), b.at("origin/main"));
    let newer = format!("As fetched last it stands at commit {theirs}, the local branch at commit {local}, and the code here is commit ");
    let o = b.open(None);
    assert_eq!(o.code, 0, "{}", o.all());
    for text in [o.stdout.clone(), b.page(), b.starts(None)] {
        assert!(text.contains(&newer) && text.contains("not all of them are in the code here"), "{text}");
        assert!(!text.contains("is not the main branch"), "{text}");
    }
    // The newer commit is called what it is.
    let is_it = format!("The code here is the main branch main of code as this machine fetched it last, at commit {theirs}. The local branch main lacks commits of it and stands at commit {local}");
    b.verify(&dir);
    let o = b.open(Some(&dir));
    assert_eq!(o.code, 0, "{}", o.all());
    for text in [o.stdout.clone(), b.page(), b.starts(Some(&dir))] {
        assert!(text.contains(&is_it) && !text.contains("is not the main branch"), "{text}");
    }
    // Work on top of it has what the local trunk lacks.
    commit(&dir, "on-top.txt");
    b.verify(&dir);
    let o = b.open(Some(&dir));
    assert!(o.stdout.contains("is not the main branch") && o.stdout.contains(&newer) && o.stdout.contains("has them"), "{}", o.all());
}

/// A build whose main checkout is on no branch, with a folder at the tip of the trunk and one behind it.
fn on_no_branch() -> (Build, PathBuf, PathBuf) {
    let b = ended("merged");
    b.fx.commit_all("records");
    let (tip, old) = (b.checkout("tip", "main"), b.checkout("old", &b.old));
    git(&b.fx.root, &["checkout", "-q", "--detach"]);
    (b, tip, old)
}

/// Makes the trunk the fetched one alone.
fn only_fetched(b: &Build, remote: &str) {
    let of_remote = format!("refs/remotes/{remote}/main");
    git(&b.fx.root, &["remote", "add", remote, "/nowhere"]);
    git(&b.fx.root, &["update-ref", &of_remote, "main"]);
    git(&b.fx.root, &["branch", "-q", "-D", "main"]);
}

/// Cuts the history at a commit, as a shallow clone does.
fn cut(b: &Build, at: &str) {
    let id = git(&b.fx.root, &["rev-parse", at]);
    fs::write(b.fx.root.join(".git/shallow"), id).unwrap();
}

const UNKNOWN: &str = "could not check that commit";

/// The gate opens, and its answer, its page and the start of a verification say one line and no other of the trunk.
fn opens_unknown(b: &Build, dir: &Path, why: &str) {
    let line = format!("{UNKNOWN} {} of code, which is checked here, is the newest of the main branch main: {why}", &git(dir, &["rev-parse", "HEAD"])[..12]);
    let starts = b.starts(Some(dir));
    b.verify(dir);
    let o = b.open(Some(dir));
    assert_eq!(o.code, 0, "{}", o.all());
    for text in [o.stdout.clone(), b.page(), starts] {
        assert!(text.contains(&line), "{line}: {text}");
        for other in ["is not the main branch", "has gone on", "was compared with", "has newer commits"] {
            assert!(!text.contains(other), "{other}: {text}");
        }
    }
}

#[test]
fn a_local_trunk_is_compared_with_while_the_main_checkout_is_on_no_branch() {
    let (b, tip, old) = on_no_branch();
    let starts = b.starts(Some(&tip));
    b.verify(&tip);
    let o = b.open(Some(&tip));
    assert_eq!(o.code, 0, "{}", o.all());
    for text in [o.stdout.clone(), b.page(), starts] {
        assert!(!text.contains(UNKNOWN) && !text.contains("compared with the"), "{text}");
    }
    b.verify(&old);
    let o = b.open(Some(&old));
    assert!(o.code == 2 && o.stderr.contains("the trunk main has gone on from there"), "{}", o.all());
}

#[test]
fn a_fetched_trunk_is_compared_with_where_there_is_no_local_one() {
    // A single remote counts whatever its name is. Of two without an `origin`, the one that has the trunk does.
    for remotes in [&["origin"][..], &["there"], &["there", "other"]] {
        let (b, tip, old) = on_no_branch();
        let at = b.at("main");
        only_fetched(&b, remotes[0]);
        for more in &remotes[1..] {
            git(&b.fx.root, &["remote", "add", more, "/nowhere"]);
        }
        let used = format!("was compared with the main branch main as this machine fetched it last, at commit {at}");
        let starts = b.starts(Some(&tip));
        b.verify(&tip);
        let o = b.open(Some(&tip));
        assert_eq!(o.code, 0, "{}", o.all());
        for text in [o.stdout.clone(), b.page(), starts] {
            assert_eq!(text.matches(&used).count(), 1, "{text}");
            assert!(!text.contains(UNKNOWN) && !text.contains("is not the main branch"), "{text}");
        }
        let starts = b.starts(Some(&old));
        assert!(starts.contains("No final gate opens on it") && starts.contains(&used), "{starts}");
        b.verify(&old);
        let o = b.open(Some(&old));
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        let why = format!("has gone on from there to commit {at} with other files; that is the fetched trunk");
        assert!(o.stderr.contains(&why), "{}", o.all());
    }
}

#[test]
fn a_gate_without_any_trunk_opens_and_says_that_nothing_was_checked() {
    let (b, tip, old) = on_no_branch();
    git(&b.fx.root, &["branch", "-q", "-D", "main"]);
    for dir in [&tip, &old] {
        opens_unknown(&b, dir, "this machine has no branch of that name");
    }
}

#[test]
fn the_main_checkout_stands_for_a_missing_trunk_only_to_refuse() {
    let (b, tip, old) = on_no_branch();
    git(&b.fx.root, &["checkout", "-q", "-B", "session"]);
    git(&b.fx.root, &["branch", "-q", "-D", "main"]);
    opens_unknown(&b, &tip, "this machine has no branch of that name");
    let gone_on = format!("the branch of the main checkout has gone on from there to commit {}", b.at("session"));
    let starts = b.starts(Some(&old));
    assert!(starts.contains(&gone_on) && starts.contains("No final gate opens on it"), "{starts}");
    b.verify(&old);
    let o = b.open(Some(&old));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains(&gone_on) && o.stderr.contains("Verify the commit of the main checkout of code"), "{}", o.all());
    for text in [&starts, &o.stderr] {
        assert!(!text.contains("the trunk"), "{text}");
    }
}

#[test]
fn a_commit_with_the_files_of_the_trunk_is_not_old_where_the_history_is_cut() {
    for is_fetched in [false, true] {
        let b = ended("merged");
        let dir = b.checkout("right", "main");
        b.fx.commit_all("records");
        assert_ne!(git(&dir, &["rev-parse", "HEAD"]).trim(), git(&b.fx.root, &["rev-parse", "main"]).trim());
        git(&b.fx.root, &["checkout", "-q", "--detach"]);
        cut(&b, "main");
        if is_fetched {
            only_fetched(&b, "origin");
        }
        let starts = b.starts(Some(&dir));
        b.verify(&dir);
        let o = b.open(Some(&dir));
        assert_eq!(o.code, 0, "{}", o.all());
        for text in [o.stdout.clone(), b.page(), starts] {
            assert!(!text.contains(UNKNOWN) && !text.contains("is not the main branch"), "{text}");
            assert_eq!(text.contains("There is no local branch main here that git can compare with"), is_fetched, "{text}");
        }
    }
}

#[test]
fn a_shallow_clone_refuses_only_what_it_can_see() {
    for is_fetched in [false, true] {
        let (b, tip, old) = on_no_branch();
        cut(&b, "main");
        if is_fetched {
            only_fetched(&b, "origin");
        }
        // The tip is the tip, whatever lies before it.
        b.verify(&tip);
        let o = b.open(Some(&tip));
        assert!(o.code == 0 && !o.all().contains(UNKNOWN), "{}", o.all());
        opens_unknown(&b, &old, "git could not compare it");
        // Work on top of the trunk is ahead of it, however little of the history is here.
        commit(&tip, "ahead.txt");
        b.verify(&tip);
        let o = b.open(Some(&tip));
        assert!(o.code == 0 && o.stdout.contains("is not the main branch main") && !o.stdout.contains(UNKNOWN), "{}", o.all());
    }
    // A cut that lies before both hides nothing between them.
    let (b, _, old) = on_no_branch();
    cut(&b, &b.old);
    b.verify(&old);
    let o = b.open(Some(&old));
    assert!(o.code == 2 && o.stderr.contains("the trunk main has gone on from there"), "{}", o.all());
}

#[test]
fn a_fetched_trunk_answers_where_the_local_one_cannot_be_compared() {
    let (b, _, old) = on_no_branch();
    let next = b.beside("tip");
    let tip = git(&next, &["rev-parse", "HEAD"]).trim().to_string();
    // The fetched trunk holds the old commit in sight, and the history of the local one is cut.
    let tree = format!("{tip}^{{tree}}");
    let theirs = git(&b.fx.root, &["commit-tree", &tree, "-p", &b.old, "-m", "theirs"]).trim().to_string();
    git(&b.fx.root, &["remote", "add", "origin", "/nowhere"]);
    git(&b.fx.root, &["update-ref", "refs/remotes/origin/main", &theirs]);
    cut(&b, "main");
    b.verify(&old);
    let o = b.open(Some(&old));
    assert!(o.code == 2 && o.stderr.contains(&format!("to commit {}", &theirs[..12])), "{}", o.all());
}

#[test]
fn a_damaged_clone_refuses_nothing_that_git_cannot_compare() {
    let (b, tip, old) = on_no_branch();
    let object = |id: &str| b.fx.root.join(".git/objects").join(&id[..2]).join(&id[2..]);
    // A commit between the two is gone.
    let between = git(&b.fx.root, &["rev-parse", "main~1"]).trim().to_string();
    fs::remove_file(object(&between)).unwrap();
    opens_unknown(&b, &old, "git could not compare it");
    // So is the tip.
    fs::remove_file(object(git(&tip, &["rev-parse", "HEAD"]).trim())).unwrap();
    opens_unknown(&b, &old, "this machine has no branch of that name that git can read");
}

#[test]
fn a_fetched_trunk_that_cannot_be_compared_with_the_local_one_is_said() {
    let (b, tip, _) = on_no_branch();
    git(&b.fx.root, &["remote", "add", "origin", "/nowhere"]);
    git(&b.fx.root, &["update-ref", "refs/remotes/origin/main", &b.old]);
    cut(&b, "main");
    b.verify(&tip);
    let o = b.open(Some(&tip));
    let said = "git could not compare the local branch";
    assert!(o.code == 0 && o.stdout.contains(said) && b.page().contains(said), "{}", o.all());
    assert!(!o.stdout.contains("has newer commits"), "{}", o.all());
}

#[test]
fn an_approval_says_that_the_trunk_moved_since_the_gate_was_opened() {
    for moves in [false, true] {
        let b = ended("merged");
        let dir = b.checkout("right", "main");
        b.verify(&dir);
        assert_eq!(b.open(Some(&dir)).code, 0);
        bf::run::page_set(&b.fx.project(), "gate-done", "https://example.com/pages/done").unwrap();
        if moves {
            commit(&b.fx.root, "later.txt");
        }
        assert_eq!(b.fx.human("Yes, I approve the result.").code, 0);
        let o = b.fx.must(&["gate", "approve", "done", "--quote", "I approve the result"]);
        let said = format!("The trunk main of code has gone on to commit {} since the gate was opened", b.at("main"));
        assert_eq!(o.stdout.contains(&said), moves, "{}", o.all());
        assert_eq!(b.fx.must(&["status", "--json"]).json()["final_approved"], true);
    }
}

#[test]
fn a_branch_that_is_gone_is_named_at_the_gate_only() {
    let b = ended("merged");
    b.job("k", "branch: gone\nstate: closed\n");
    b.job("l", "Look at it.\n");
    b.verify(&b.fx.root);
    b.fx.commit_all("records");
    let o = b.open(None);
    let gone = "Nobody can tell whether the work of the job k is in the checked commit: no branch gone is here.";
    assert!(o.stdout.contains(gone) && b.page().contains(gone), "{}", o.all());
    assert!(!o.stdout.contains("job l"), "{}", o.all());
    for list in ["status", "next"] {
        assert!(!b.fx.must(&[list]).stdout.contains("branch gone"), "{list}");
    }
}

#[test]
fn what_was_pushed_after_the_merge_is_named_although_the_local_branch_is_held() {
    let b = ended("merged");
    let remote = b.beside("remote.git").to_string_lossy().to_string();
    git(&b.fx.root, &["clone", "-q", "--bare", ".", &remote]);
    let dir = b.checkout("theirs", "door");
    commit(&dir, "more.txt");
    git(&dir, &["push", "-q", &remote, "HEAD:door"]);
    b.verify(&b.fx.root);
    b.fx.commit_all("records");
    assert!(!b.open(None).stdout.contains(LACKS));
    git(&b.fx.root, &["remote", "add", "origin", &remote]);
    git(&b.fx.root, &["fetch", "-q", "origin"]);
    let o = b.open(None);
    assert!(o.code == 0 && o.stdout.contains(LACKS), "{}", o.all());
}

impl Build {
    /// Opens the final gate, and the human approves it.
    fn approve(&self, dir: Option<&Path>) {
        let o = self.open(dir);
        assert_eq!(o.code, 0, "{}", o.all());
        bf::run::page_set(&self.fx.project(), "gate-done", "https://example.com/pages/done").unwrap();
        assert_eq!(self.fx.human("Yes, I approve the result.").code, 0);
        self.fx.must(&["gate", "approve", "done", "--quote", "I approve the result"]);
        assert_eq!(self.fx.must(&["status", "--json"]).json()["final_approved"], true);
    }

    /// A remote whose trunk has one commit more than the one here, fetched. Gives a folder at that commit.
    fn fetch_a_newer_trunk(&self) -> PathBuf {
        let remote = self.beside("remote.git").to_string_lossy().to_string();
        git(&self.fx.root, &["clone", "-q", "--bare", ".", &remote]);
        let dir = self.checkout("theirs", "main");
        commit(&dir, "theirs.txt");
        git(&dir, &["push", "-q", &remote, "HEAD:main"]);
        git(&self.fx.root, &["remote", "add", "origin", &remote]);
        git(&self.fx.root, &["fetch", "-q", "origin"]);
        dir
    }

    /// The line of the fetched trunk in the status, which the data form holds too.
    fn status_of_the_trunk(&self) -> Option<String> {
        let text = self.fx.must(&["status"]).stdout;
        let line = text.lines().find(|l| l.contains("fetched trunk")).map(str::to_string);
        let data = self.fx.must(&["status", "--json"]).json()["trunk"].clone();
        let data: Vec<&str> = data.as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect();
        assert_eq!(data, line.iter().map(String::as_str).collect::<Vec<_>>(), "{text}");
        line
    }
}

/// The jobs are named after the approval too, until the intent is finished.
#[test]
fn the_status_names_the_jobs_after_the_approval_until_the_intent_is_finished() {
    let b = ended("never");
    b.verify(&b.fx.root);
    b.fx.commit_all("records");
    b.fx.must(&["cleanup", "add", "copy", "/tmp/a-copy", "--why", "x"]);
    b.approve(None);
    let status = || b.fx.must(&["status", "--json"]).json();
    assert_eq!(status()["finished"], false);
    assert!(b.fx.must(&["status"]).stdout.contains(LACKS));
    b.fx.must(&["cleanup", "done", "C-1"]);
    assert_eq!(status()["finished"], true);
    assert!(!b.fx.must(&["status"]).stdout.contains(LACKS));
}

#[test]
fn the_status_names_a_fetched_trunk_that_is_ahead_after_the_approval() {
    let b = ended("merged");
    b.verify(&b.fx.root);
    b.fx.commit_all("records");
    b.approve(None);
    assert_eq!(b.status_of_the_trunk(), None, "nothing was fetched");
    let approved = b.at("main");
    b.fetch_a_newer_trunk();
    let line = b.status_of_the_trunk().expect("the fetched trunk is ahead");
    let said = format!("stands at commit {} and holds commits that the local one at commit {} lacks. The approved commit {approved} does not have all of them.", b.at("origin/main"), b.at("main"));
    assert!(line.contains(&said), "{line}");
    // Once the local trunk has them there is nothing to say of the fetched one.
    git(&b.fx.root, &["add", "-A"]);
    git(&b.fx.root, &["commit", "-q", "--allow-empty", "-m", "records"]);
    git(&b.fx.root, &["merge", "-q", "--no-edit", "origin/main"]);
    assert_eq!(b.status_of_the_trunk(), None);
}

#[test]
fn the_status_says_when_the_approved_commit_is_the_fetched_trunk_or_holds_it() {
    for on_top in [false, true] {
        let b = ended("merged");
        b.fx.commit_all("records");
        let dir = b.fetch_a_newer_trunk();
        if on_top {
            commit(&dir, "on-top.txt");
        }
        b.verify(&dir);
        b.approve(Some(&dir));
        let line = b.status_of_the_trunk().expect("the local trunk is behind");
        let said = match on_top {
            true => "The approved commit",
            false => "is the fetched trunk main. The local trunk stands at commit",
        };
        assert!(line.contains(said) && !line.contains("does not have all"), "{line}");
        assert_eq!(line.contains("has them"), on_top, "{line}");
    }
}

#[test]
fn the_status_says_when_the_fetched_trunk_cannot_be_compared_after_the_approval() {
    let (b, tip, _) = on_no_branch();
    b.verify(&tip);
    b.approve(Some(&tip));
    assert_eq!(b.status_of_the_trunk(), None);
    git(&b.fx.root, &["remote", "add", "origin", "/nowhere"]);
    git(&b.fx.root, &["update-ref", "refs/remotes/origin/main", &b.old]);
    cut(&b, "main");
    let line = b.status_of_the_trunk().expect("git cannot compare them");
    let said = format!("Whether the fetched trunk main of code at commit {} holds commits that the local one at commit {} lacks is not known", b.at("origin/main"), b.at("main"));
    assert!(line.contains(&said) && !line.contains("approved"), "{line}");
}

impl Build {
    /// One more commit on the trunk of the remote, fetched.
    fn push_more(&self, dir: &Path, file: &str) {
        commit(dir, file);
        git(dir, &["push", "-q", "origin", "HEAD:main"]);
        git(&self.fx.root, &["fetch", "-q", "origin"]);
    }
}

/// The approved commit has the first of the two commits that the local trunk lacks.
#[test]
fn an_approved_commit_that_has_some_of_the_fetched_trunk_is_not_said_to_lack_it_all() {
    let b = ended("merged");
    b.fx.commit_all("records");
    let dir = b.fetch_a_newer_trunk();
    let approved = b.checkout("approved", "origin/main");
    b.verify(&approved);
    b.approve(Some(&approved));
    let at = b.at("origin/main");
    b.push_more(&dir, "second.txt");
    let said = format!("The approved commit {at} does not have all of them.");
    let line = b.status_of_the_trunk().expect("the fetched trunk went on");
    assert!(line.contains(&said) && !line.contains("too"), "{line}");
    let o = b.open(Some(&approved));
    assert!(o.stdout.contains("not all of them are in the code here") && !o.stdout.contains("lacks them"), "{}", o.all());
}

/// The clone lacks the approved commit, as a shallow one can. The two trunks can be compared all the same.
#[test]
fn a_missing_approved_commit_is_what_the_line_names() {
    for local in [true, false] {
        let b = ended("merged");
        b.fx.commit_all("records");
        let dir = b.checkout("approved", "main");
        commit(&dir, "ahead.txt");
        b.verify(&dir);
        b.approve(Some(&dir));
        let id = git(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        b.fetch_a_newer_trunk();
        if !local {
            git(&b.fx.root, &["checkout", "-q", "--detach"]);
            git(&b.fx.root, &["branch", "-q", "-D", "main"]);
        }
        git(&b.fx.root, &["worktree", "remove", "--force", &dir.to_string_lossy()]);
        fs::remove_file(b.fx.root.join(".git/objects").join(&id[..2]).join(&id[2..])).unwrap();
        let line = b.status_of_the_trunk().expect("the approved commit cannot be compared");
        let said = match local {
            true => format!("Whether the approved commit {} has them is not known", &id[..12]),
            false => format!("Whether the approved commit {} of code has all of the fetched trunk", &id[..12]),
        };
        assert!(line.contains(&said), "{line}");
        assert_eq!(line.contains("holds commits that the local one at commit"), local, "{line}");
    }
}

#[test]
fn a_fetched_trunk_that_went_on_is_said_where_there_is_no_local_one() {
    let b = ended("merged");
    b.fx.commit_all("records");
    let dir = b.fetch_a_newer_trunk();
    git(&b.fx.root, &["checkout", "-q", "--detach"]);
    git(&b.fx.root, &["branch", "-q", "-D", "main"]);
    let approved = b.checkout("approved", "origin/main");
    b.verify(&approved);
    b.approve(Some(&approved));
    assert_eq!(b.status_of_the_trunk(), None, "the approved commit is the fetched trunk");
    let at = b.at("origin/main");
    b.push_more(&dir, "second.txt");
    let line = b.status_of_the_trunk().expect("the fetched trunk went on");
    let said = format!("stands at commit {} and holds commits that the approved commit {at} lacks. This clone has no local branch main.", b.at("origin/main"));
    assert!(line.contains(&said), "{line}");
}
