//! In a workspace with several code repositories a "no" names all of those that stand in the way, and a printed command
//! holds the folder of each repository, so that the next try needs no second "no".

use crate::common;
use bf::context::caller::Caller;
use bf::flowcmd::gate;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use crate::rule_files::SESSION;
use crate::sync_no_branch::Kept;
use common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPOS: [&str; 3] = ["api", "app", "web"];

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

fn commit(dir: &Path, file: &str) {
    fs::write(dir.join(file), "x\n").unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

/// A workspace with three code repositories and an approved design.
struct Build {
    fx: Fx,
}

impl Build {
    fn new() -> Build {
        let fx = Fx::workspace(&REPOS).light();
        assert_eq!(fx.human("a first word").code, 0);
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
        Build { fx }
    }

    fn repo(&self, name: &str) -> PathBuf {
        self.fx.repo_dir(name)
    }

    fn at(&self, repo: &str, rev: &str) -> String {
        git(&self.repo(repo), &["rev-parse", rev]).trim()[..12].to_string()
    }

    /// A folder at the commit that the repository stands on now, as its `--dir`.
    fn folder(&self, repo: &str) -> String {
        let dir = self.repo(repo).with_file_name(format!("{repo}-verified"));
        let dir = dir.display().to_string();
        git(&self.repo(repo), &["worktree", "add", "-q", "--detach", &dir, "HEAD"]);
        format!("{repo}={dir}")
    }

    fn main(&self, repo: &str) -> String {
        format!("{repo}={}", self.repo(repo).display())
    }

    fn verify(&self, dirs: &[String]) {
        let p = self.fx.project();
        let s = start(&mut Cx::new(&p), &who("asker"), dirs).unwrap();
        self.record(&s.token, dirs);
    }

    fn record(&self, token: &str, dirs: &[String]) {
        let p = self.fx.project();
        let file = self.fx.root.with_file_name("results.md");
        fs::write(&file, "- N-1 | pass | It loads.\n  steps: Opened it.\n").unwrap();
        let handed = Handed {
            token,
            file: &file,
            dirs,
        };
        let done = record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
        assert!(done.passing, "{done:?}");
    }

    fn open(&self, dirs: &[String]) -> Out {
        let mut args = vec!["gate", "open", "done", "--kind", "final"];
        args.extend(dirs.iter().flat_map(|d| ["--dir", d]));
        self.fx.bf(&args)
    }

    fn refused(&self, dirs: &[String]) -> Out {
        let o = self.open(dirs);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        o
    }

    /// Runs a printed command as the main session does, as a call of its own that the guard sees first.
    fn run(&self, command: &str) -> Out {
        let call = json!({"tool_name": "Bash", "session_id": SESSION, "cwd": self.fx.root,
            "tool_input": {"command": command}});
        let said = self.fx.bf_stdin(&self.fx.root, &["guard"], &call.to_string());
        assert!(said.code == 0 && !said.stdout.contains("\"deny\""), "{command}: {}", said.all());
        match command.strip_prefix("bf ") {
            Some(args) => {
                let args: Vec<&str> = args.split(' ').collect();
                self.fx.bf_env(&self.fx.root, &args, "", &[("BF_SESSION", SESSION)])
            }
            None => {
                let o = Command::new("sh").args(["-c", command]).current_dir(&self.fx.root).output().unwrap();
                let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
                Out { code: o.status.code().unwrap(), stdout: text(&o.stdout), stderr: text(&o.stderr) }
            }
        }
    }

    /// Runs every command of these steps in their order. The start of a verification hands its token to the verifier, who
    /// records on the folders that the command names. The gate is open at the end.
    fn follow(&self, steps: &[&str]) {
        let mut opened = false;
        for command in steps.iter().flat_map(|s| s.split('`').skip(1).step_by(2)) {
            let o = self.run(command);
            assert_eq!(o.code, 0, "{command}: {}", o.all());
            opened = command.starts_with("bf gate open");
            if let Some(dirs) = command.strip_prefix("bf verify start ") {
                let dirs: Vec<String> = dirs.split("--dir ").skip(1).map(|d| d.trim().to_string()).collect();
                assert_eq!(dirs.len(), REPOS.len(), "{command}");
                let token = o.stdout.split("--token ").nth(1).unwrap().split_whitespace().next().unwrap();
                self.record(token.trim_matches('`'), &dirs);
            }
        }
        assert!(opened, "{steps:?}");
    }
}

/// The steps of a "no", each on one line behind its number.
fn steps(o: &Out) -> Vec<&str> {
    let lines = o.stderr.lines().skip_while(|l| !l.starts_with("do this:")).skip(1);
    lines.take_while(|l| !l.starts_with("it worked when:")).collect()
}

/// The step that begins like this, behind its number.
fn at(steps: &[&str], begins: &str) -> usize {
    let is_it = |s: &&str| s.split_once(". ").is_some_and(|(_, text)| text.starts_with(begins));
    steps.iter().position(is_it).unwrap_or_else(|| panic!("{begins}: {steps:?}"))
}

/// A build verified in these folders, and the way back to that state: all of it lies in the folder above the workspace,
/// so a table builds it once and puts it back before each row.
fn verified(folders: impl Fn(&Build) -> [String; 3]) -> (Build, [String; 3], Kept) {
    let b = Build::new();
    let dirs = folders(&b);
    b.verify(&dirs);
    let start = Kept::folders(vec![b.fx.root.parent().unwrap().to_path_buf()]);
    (b, dirs, start)
}

/// Two trunks went on, and the third repository was verified in a folder of its own.
#[test]
fn a_gate_on_old_commits_prints_one_command_for_all_repositories() {
    let (b, dirs, start) = verified(|b| REPOS.map(|r| b.folder(r)));
    for is_away in [false, true] {
        start.put_back();
        for repo in ["api", "app"] {
            commit(&b.repo(repo), "later.txt");
            if is_away {
                // Nothing stands at the trunk, so its checkout has to be made.
                git(&b.repo(repo), &["checkout", "-q", "-b", "other"]);
                commit(&b.repo(repo), "other.txt");
            }
        }
        let o = b.refused(&dirs);
        assert_eq!(o.stderr.matches("worktree add --detach").count(), if is_away { 2 } else { 0 }, "{}", o.all());
        assert!(o.stderr.contains("the trunk of api and the trunk of app"), "{}", o.all());
        assert!(o.stderr.contains(&dirs[2]), "{}", o.all());
        b.follow(&steps(&o));
    }
}

/// A checkout at the right commit that holds open changes is no place to verify.
#[test]
fn a_checkout_with_open_changes_is_not_the_one_a_step_names() {
    let b = Build::new();
    let dirs = REPOS.map(|r| b.folder(r));
    b.verify(&dirs);
    commit(&b.repo("api"), "later.txt");
    fs::write(b.repo("api").join("open.txt"), "x\n").unwrap();
    let o = b.refused(&dirs);
    assert!(!o.stderr.contains(&format!("{} ", b.main("api"))), "{}", o.all());
    b.follow(&steps(&o));
}

/// What was changed since the verification in the first two repositories. The third was verified in a folder of its own.
/// `is_behind`: its trunk went on from there.
fn change(b: &Build, api: &[&str], app: &[&str], is_behind: bool) {
    if is_behind {
        commit(&b.repo("web"), "beside.txt");
    }
    for (repo, how) in [("api", api), ("app", app)] {
        for how in how {
            match *how {
                "commit" => commit(&b.repo(repo), "later.txt"),
                _ => fs::write(b.repo(repo).join("open.txt"), "x\n").unwrap(),
            }
        }
    }
}

/// Every mix of open changes and other commits. The steps for the verified content open the gate, and so do the ones for
/// what the folders hold now, each with the commands as they are printed.
fn each_way_out_settles_all_repositories(is_behind: bool) {
    let mixes: [(&[&str], &[&str]); 5] = [
        (&["commit"], &["commit"]),
        (&["open"], &["open"]),
        (&["open"], &["commit"]),
        (&["commit", "open"], &["commit"]),
        (&["commit", "open"], &[]),
    ];
    let (b, dirs, start) = verified(|b| [b.main("api"), b.main("app"), b.folder("web")]);
    for (api, app) in mixes {
        for is_verified in [true, false] {
            start.put_back();
            change(&b, api, app, is_behind);
            let was = [b.at("api", "main"), b.at("app", "main")];
            let o = b.refused(&dirs);
            let case = format!("{api:?} {app:?}: {}", o.all());
            for (repo, how) in [("api", api), ("app", app)] {
                let open = format!("the folder {} of {repo} holds changes that no commit has", b.repo(repo).display());
                assert_eq!(o.stderr.contains(&open), how.contains(&"open"), "{case}");
                let moved = format!("of {repo}, and the gate would be opened on commit");
                assert_eq!(o.stderr.contains(&moved), how.contains(&"commit"), "{case}");
            }
            assert!(!o.stderr.contains("of web, and") && !o.stderr.contains("FOLDER"), "{case}");
            assert_eq!(o.stderr.contains(&dirs[2]), !is_behind, "{case}");
            assert_eq!(o.stderr.contains("the folder of web stands on commit"), is_behind, "{case}");
            assert_eq!(o.stderr.contains("with the trunk of web in place of an older commit"), is_behind, "{case}");
            let all = steps(&o);
            let here = at(&all, "To approve what the folders hold now");
            assert_eq!(here, all.len() - 1, "{case}");
            if is_verified {
                // The trunk went on where there is a commit, so the way back to the verified one is not offered.
                let is_old = is_behind || [api, app].concat().contains(&"commit");
                assert_eq!(o.stderr.contains("To approve what was verified"), !is_old, "{case}");
                if !is_old {
                    assert!(o.stderr.contains(&format!("add --detach {}-{}", b.repo("api").display(), was[0])), "{case}");
                    b.follow(&all[..here]);
                }
                continue;
            }
            let named = ["api", "app"].into_iter().zip([api, app]).filter(|(_, how)| how.contains(&"open"));
            let named: Vec<&str> = named.map(|(repo, _)| repo).collect();
            let commits = format!("commit what is open in {} and verify it", named.join(" and "));
            assert_eq!(all[here].contains(&commits), !named.is_empty(), "{case}");
            for repo in named {
                git(&b.repo(repo), &["add", "-A"]);
                git(&b.repo(repo), &["commit", "-q", "-m", "open"]);
            }
            let command = all[here].split('`').nth(1).unwrap();
            let open = format!("`bf gate open done --kind final {}`", command.strip_prefix("bf verify start ").unwrap());
            b.follow(&[all[here], &open]);
        }
    }
}

#[test]
fn each_way_out_of_other_files_settles_all_repositories() {
    each_way_out_settles_all_repositories(false);
}

#[test]
fn each_way_out_settles_a_repository_whose_trunk_went_on_too() {
    each_way_out_settles_all_repositories(true);
}

/// Other work on a branch of its own: the trunk stays, so the verified commits can still be approved.
#[test]
fn the_verified_commits_are_opened_on_checkouts_of_all_repositories() {
    let b = Build::new();
    let dirs = [b.main("api"), b.main("app"), b.folder("web")];
    b.verify(&dirs);
    let was = [b.at("api", "HEAD"), b.at("app", "HEAD")];
    for repo in ["api", "app"] {
        git(&b.repo(repo), &["checkout", "-q", "-b", "other"]);
        commit(&b.repo(repo), "later.txt");
    }
    fs::write(b.repo("api").join("open.txt"), "x\n").unwrap();
    let o = b.refused(&dirs);
    let said = format!("To approve what was verified, commit {} of api and commit {} of app", was[0], was[1]);
    assert!(o.stderr.contains(&said), "{}", o.all());
    let all = steps(&o);
    b.follow(&all[..at(&all, "To approve what the folders hold now")]);
}

/// `bf repo sync` tries every repository, and says of each one why it could not be brought in.
#[test]
fn a_sync_of_all_repositories_names_each_one_that_stopped() {
    let b = Build::new();
    let o = b.fx.refused(&["repo", "sync"]);
    assert_four_parts(&o.stderr);
    for repo in REPOS {
        assert!(o.stderr.contains(&format!("the repository `{repo}` at")), "{}", o.all());
    }
    // A step that is the same for all stands there once, behind the names of all.
    assert!(o.stderr.contains("`api`, `app`, `web`: Leave the repository as it is"), "{}", o.all());
    assert_eq!(o.stderr.matches("the engine never adds a remote").count(), 1, "{}", o.all());
}

impl Build {
    /// Gives each of these repositories a remote that holds what it holds.
    fn with_remotes(&self, repos: &[&str]) {
        for repo in repos {
            let bare = self.repo(repo).with_file_name(format!("{repo}.git"));
            git(&self.repo(repo), &["clone", "-q", "--bare", ".", &bare.display().to_string()]);
            git(&self.repo(repo), &["remote", "add", "origin", &bare.display().to_string()]);
        }
    }

    fn sync(&self, args: &[&str]) -> Out {
        let args = [&["repo", "sync"], args].concat();
        self.fx.bf_env(&self.fx.root, &args, "", &[("BF_SESSION", SESSION)])
    }
}

/// The human is asked about the repositories that need the word, and a printed command moves only one of those.
#[test]
fn the_word_is_asked_for_the_repositories_that_the_commands_move() {
    let b = Build::new();
    b.with_remotes(&["api", "app"]);
    crate::rule_files::policy_kept_by_the_human(&b.fx, "sync = \"auto\"", "sync = \"ask\"");
    let o = b.sync(&[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("`api`, `app`: Ask the human, in plain words"), "{}", o.all());
    for repo in ["api", "app"] {
        assert!(o.stderr.contains(&format!("`bf repo sync {repo} --quote \"<their words>\"`")), "{}", o.all());
    }
    assert!(!o.stderr.contains("bf repo sync --quote") && !o.stderr.contains("bf repo sync web --quote"), "{}", o.all());
}

/// A "no" at the end says what the call did all the same.
#[test]
fn a_sync_that_stops_for_one_says_what_it_did_for_the_others() {
    let b = Build::new();
    b.with_remotes(&["api", "app"]);
    crate::rule_files::policy_kept_by_the_human(&b.fx, "sync = \"auto\"", "sync = \"ask\"");
    let words = "Yes, the engine may bring main in from the remote by itself in default.";
    assert_eq!(b.fx.human(words).code, 0);
    let o = b.sync(&["--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("the repository `web` at"), "{}", o.all());
    for part in [
        "the human's word for the space default was taken",
        "the others are done: `api`: `main` is up to date with `origin`",
        "`app`: `main` is up to date with `origin`",
    ] {
        assert!(o.stderr.contains(part), "{part}: {}", o.all());
    }
    // The word is taken once, so the next call says nothing of it.
    let o = b.sync(&[]);
    assert!(o.stderr.contains("the others are done") && !o.stderr.contains("was taken"), "{}", o.all());
}
