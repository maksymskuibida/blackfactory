//! The built-in notices before a command: the leak audit before a push to a public
//! repository, and cleanup before a command that makes a worktree, a clone, a copy or a build in a new
//! place. A notice is a text. It never blocks, and nothing here can make the call it speaks of stop.
//!
//! The functions are pure over the command line and a `Facts`; the caller supplies the facts of the
//! machine. A hook call starts no process and makes no network call: a repository is public or not by a
//! flag the project holds, and "a new place" is one `stat`.

use crate::around::hooktable::command_words;
use crate::shellparse::{self, Parsed};
use crate::strings::t;
use std::path::{Path, PathBuf};

/// Whether a repository is public.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Public {
    Yes,
    No,
    Unknown,
}

/// What the notices need to know of the machine and the session.
pub trait Facts {
    fn is_dir(&self, path: &Path) -> bool;
    /// Whether the repository that holds `dir` is public, by the flag of the project.
    fn repo_public(&self, dir: &Path) -> Public;
    /// Whether the session is tied to an intent, so a cleanup list exists to add to.
    fn has_intent(&self) -> bool;
}

/// A notice that a command calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The built-in it came from: `leak-audit` or `cleanup`.
    pub id: &'static str,
    /// What it speaks of, so it is told once: a repository folder or a place.
    pub target: String,
    /// Told at every call, not once in a session.
    pub every_time: bool,
    pub text: String,
}

/// Words whose presence makes a command line worth parsing. A line with none of them is no trigger.
const TRIGGER_WORDS: &[&str] = &[
    "git", "gh", "cp", "rsync", "cargo", "npm", "pnpm", "yarn", "python", "python3", "uv",
    "docker", "mvn", "gradle",
];

/// The cheap test before any parsing: does the raw line hold a word that could start a notice.
pub fn could_trigger(line: &str) -> bool {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .any(|w| TRIGGER_WORDS.contains(&w))
}

/// The notices a command line calls for, in the order of its commands. `cwd` is the folder the call runs in.
pub fn for_command(line: &str, cwd: &Path, facts: &dyn Facts) -> Vec<Notice> {
    if !could_trigger(line) {
        return Vec::new();
    }
    let mut out: Vec<Notice> = Vec::new();
    let mut at = cwd.to_path_buf();
    for p in shellparse::commands(line) {
        let w = command_words(&p.words);
        let prog = w.first().map(String::as_str).unwrap_or("");
        if prog == "cd" {
            if let Some(d) = w.get(1) {
                at = join(&at, d);
            }
            continue;
        }
        let dir = target_dir(&p, &at);
        let mut got: Vec<Notice> = Vec::new();
        if let Some(n) = leak_audit(&w, &dir, facts) {
            got.push(n);
        }
        if facts.has_intent() {
            // `git -C dir` makes its worktree or clone from `dir`.
            let from = if prog == "git" { &dir } else { &at };
            if let Some(n) = cleanup(&w, &p, line, from, facts) {
                got.push(n);
            }
        }
        for n in got {
            match out
                .iter()
                .position(|o| o.id == n.id && o.target == n.target)
            {
                None => out.push(n),
                // The push of `git commit && git push` is the one that is told every time.
                Some(i) if n.every_time && !out[i].every_time => out[i] = n,
                Some(_) => {}
            }
        }
    }
    out
}

fn join(base: &Path, d: &str) -> PathBuf {
    let d = d.trim_matches('"');
    if d == "~" || d.starts_with("~/") {
        // The account's home comes from the one resolver; with none, the word stays as written.
        if let Some(p) = crate::session::home::resolve_tilde(d) {
            return p;
        }
    }
    if d.starts_with('/') {
        PathBuf::from(d)
    } else {
        base.join(d)
    }
}

/// The folder a git or gh command acts in: its `-C dir` if it has one, else where the call is.
fn target_dir(p: &Parsed, at: &Path) -> PathBuf {
    let i = shellparse::program_index(&p.words).unwrap_or(0);
    let rest = &p.words[i.min(p.words.len())..];
    if rest.first().map(|w| w.rsplit('/').next().unwrap_or(w)) == Some("git") {
        let mut j = 1;
        while j + 1 < rest.len() {
            if rest[j] == "-C" {
                return join(at, &rest[j + 1]);
            }
            if !rest[j].starts_with('-') {
                break;
            }
            j += 1;
        }
    }
    at.to_path_buf()
}

fn leak_audit(w: &[String], dir: &Path, facts: &dyn Facts) -> Option<Notice> {
    let prog = w.first()?.as_str();
    let sub = w.get(1).map(String::as_str).unwrap_or("");
    let sub2 = w.get(2).map(String::as_str).unwrap_or("");
    // `commit` is a step before the push: the notice rides with its result, so it is the one that lands
    // before the push can happen.
    let (is_push, is_commit) = match (prog, sub, sub2) {
        ("git", "push", _) => (true, false),
        ("git", "commit", _) => (false, true),
        ("gh", "pr", "create") | ("gh", "pr", "merge") | ("gh", "release", "create") => {
            (true, false)
        }
        ("gh", "repo", "create") if w.iter().any(|a| a == "--push") => (true, false),
        _ => return None,
    };
    let key = dir.to_string_lossy().to_string();
    match facts.repo_public(dir) {
        Public::No => None,
        Public::Yes => Some(Notice {
            id: "leak-audit",
            every_time: is_push,
            target: key,
            text: t("around.notice.leak.public", &[]),
        }),
        Public::Unknown if is_push && !is_commit => Some(Notice {
            id: "leak-audit",
            every_time: true,
            target: key,
            text: t("around.notice.leak.unknown", &[]),
        }),
        Public::Unknown => None,
    }
}

/// The value-taking options of the commands whose positional words are read.
const WORKTREE_VALUE_OPTS: &[&str] = &["-b", "-B", "--reason", "--orphan"];
const CLONE_VALUE_OPTS: &[&str] = &[
    "-b",
    "--branch",
    "--depth",
    "-o",
    "--origin",
    "--reference",
    "-c",
    "--config",
    "--separate-git-dir",
    "-j",
    "--jobs",
    "--filter",
    "--template",
    "--shallow-since",
    "--shallow-exclude",
];

fn positionals<'a>(words: &'a [String], value_opts: &[&str]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if w == "--" {
            out.extend(words[i + 1..].iter().map(String::as_str));
            break;
        }
        if value_opts.contains(&w) {
            i += 2;
            continue;
        }
        if w.starts_with('-') && w.len() > 1 {
            i += 1;
            continue;
        }
        out.push(w);
        i += 1;
    }
    out
}

fn cleanup(w: &[String], p: &Parsed, line: &str, at: &Path, facts: &dyn Facts) -> Option<Notice> {
    let prog = w.first()?.as_str();
    // `npm --prefix dir install` installs in `dir`.
    if matches!(prog, "npm" | "pnpm") && w.get(1).map(String::as_str) == Some("--prefix") {
        let dir = join(at, w.get(2)?);
        let mut rest = vec![prog.to_string()];
        rest.extend(w.iter().skip(3).cloned());
        return cleanup(&rest, p, line, &dir, facts);
    }
    let sub = w.get(1).map(String::as_str).unwrap_or("");
    let rest: &[String] = if w.len() > 2 { &w[2..] } else { &[] };
    let make = |kind: &str, target: Option<PathBuf>| -> Notice {
        let (text, key) = match &target {
            Some(t) => (
                t_cleanup(kind, &t.to_string_lossy()),
                t.to_string_lossy().to_string(),
            ),
            None => (t_cleanup_nowhere(kind), kind.to_string()),
        };
        Notice {
            id: "cleanup",
            target: key,
            every_time: false,
            text,
        }
    };
    match (prog, sub) {
        ("git", "worktree") if rest.first().map(String::as_str) == Some("add") => {
            let pos = positionals(&rest[1..], WORKTREE_VALUE_OPTS);
            Some(make("worktree", pos.first().map(|d| join(at, d))))
        }
        ("git", "clone") => {
            let pos = positionals(&w[2..], CLONE_VALUE_OPTS);
            let url = pos.first()?;
            let dir = pos.get(1).map(|d| join(at, d)).or_else(|| {
                let base = url.trim_end_matches('/').rsplit(['/', ':']).next()?;
                let base = base.strip_suffix(".git").unwrap_or(base);
                (!base.is_empty()).then(|| at.join(base))
            });
            Some(make("clone", dir))
        }
        ("cp", _) | ("rsync", _) => {
            let recursive = w[1..].iter().any(|a| {
                a == "-r"
                    || a == "-R"
                    || a == "--recursive"
                    || a == "--archive"
                    || (a.starts_with('-')
                        && !a.starts_with("--")
                        && a.chars().skip(1).any(|c| matches!(c, 'r' | 'R' | 'a')))
            });
            if !recursive {
                return None;
            }
            let pos = positionals(&w[1..], &["-t", "--target-directory", "-S", "--suffix"]);
            let dest = pos.last().filter(|_| pos.len() >= 2)?;
            Some(make("copy", Some(join(at, dest))))
        }
        ("cargo", "build" | "test" | "check" | "run" | "nextest" | "clippy" | "doc" | "bench") => {
            match named_target(p, line) {
                Named::Nowhere => new_place(facts, at, "target", "build"),
                // A value only the shell can read: nothing true can be said of the place.
                Named::Unread => None,
                Named::At(value) => {
                    let place = join(at, &value);
                    (!facts.is_dir(&place)).then(|| make("build", Some(place)))
                }
            }
        }
        ("npm" | "pnpm" | "yarn", "install" | "i" | "ci" | "add") => {
            new_place(facts, at, "node_modules", "build")
        }
        ("mvn", _) => new_place(facts, at, "target", "build"),
        ("gradle", _) => new_place(facts, at, "build", "build"),
        ("python" | "python3", "-m") if w.get(2).map(String::as_str) == Some("venv") => {
            let pos = positionals(&w[3..], &[]);
            Some(make("build", pos.first().map(|d| join(at, d))))
        }
        ("uv", "venv") => {
            let pos = positionals(&w[2..], &["--python", "-p"]);
            Some(make(
                "build",
                Some(join(at, pos.first().copied().unwrap_or(".venv"))),
            ))
        }
        ("docker", "build") => Some(make("other", None)),
        ("docker", "compose") if rest.first().map(String::as_str) == Some("up") => {
            Some(make("other", None))
        }
        _ => None,
    }
}

/// Where a cargo command was told to build.
enum Named {
    Nowhere,
    At(String),
    Unread,
}

/// The target folder the command names, or the line set for it before it.
fn named_target(p: &Parsed, line: &str) -> Named {
    const ENV: &str = "CARGO_TARGET_DIR=";
    let mut value = None;
    let mut words = p.words.iter();
    while let Some(w) = words.next() {
        if let Some(v) = w.strip_prefix("--target-dir=") {
            value = Some(v.to_string());
        } else if w == "--target-dir" {
            value = words.next().cloned();
        } else if let Some(v) = w.strip_prefix(ENV) {
            value.get_or_insert_with(|| v.to_string());
        }
    }
    if value.is_none() && line.contains(ENV) {
        value = shellparse::commands(line)
            .iter()
            .flat_map(|c| c.words.iter())
            .filter_map(|w| w.strip_prefix(ENV))
            .next_back()
            .map(str::to_string);
    }
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return Named::Nowhere;
    };
    let v = v
        .strip_prefix("$HOME/")
        .or_else(|| v.strip_prefix("${HOME}/"))
        .map(|rest| format!("~/{rest}"))
        .unwrap_or(v);
    if v.contains(['$', '`']) {
        return Named::Unread;
    }
    Named::At(v)
}

/// A build whose output place does not exist yet: the first build in a place, so the second one is silent.
fn new_place(facts: &dyn Facts, at: &Path, name: &str, kind: &str) -> Option<Notice> {
    for dir in at.ancestors().take(6) {
        if facts.is_dir(&dir.join(name)) {
            return None;
        }
    }
    let place = at.join(name);
    Some(Notice {
        id: "cleanup",
        every_time: false,
        target: place.to_string_lossy().to_string(),
        text: t_cleanup(kind, &place.to_string_lossy()),
    })
}

fn t_cleanup(kind: &str, target: &str) -> String {
    // Quoted where it needs it, so the command in the notice can be run as it stands.
    let target = crate::remote::shown_dir(target.as_ref());
    t(
        "around.notice.cleanup",
        &[("kind", kind), ("target", &target)],
    )
}

fn t_cleanup_nowhere(kind: &str) -> String {
    t("around.notice.cleanup.nowhere", &[("kind", kind)])
}

/// Notices a session was told lately, so a loop of one command is told once. The last `KEEP` keys.
pub mod told {
    use std::path::Path;

    const KEEP: usize = 20;

    fn file(state: &Path, session: &str) -> Option<std::path::PathBuf> {
        let name = crate::around::hooktable::safe_name(session)?;
        Some(state.join("notice-told").join(name))
    }

    /// The notices not told yet in this session, among `keys`.
    pub fn fresh<'a>(state: &Path, session: &str, keys: &'a [String]) -> Vec<&'a String> {
        let told = file(state, session)
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        keys.iter()
            .filter(|k| !told.lines().any(|l| l == k.as_str()))
            .collect()
    }

    /// Remembers the keys told. Writes only when there is something new.
    pub fn remember(state: &Path, session: &str, keys: &[&String]) {
        let Some(f) = file(state, session) else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        let mut lines: Vec<String> = std::fs::read_to_string(&f)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        lines.extend(keys.iter().map(|k| k.replace('\n', " ")));
        let over = lines.len().saturating_sub(KEEP);
        lines.drain(..over);
        let _ = crate::util::atomic_write(&f, lines.join("\n").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct F {
        public: Public,
        intent: bool,
        dirs: BTreeSet<PathBuf>,
    }

    impl Facts for F {
        fn is_dir(&self, p: &Path) -> bool {
            self.dirs.contains(p)
        }
        fn repo_public(&self, _: &Path) -> Public {
            self.public
        }
        fn has_intent(&self) -> bool {
            self.intent
        }
    }

    fn facts(public: Public) -> F {
        F {
            public,
            intent: true,
            dirs: BTreeSet::new(),
        }
    }

    fn ids(v: &[Notice]) -> Vec<&'static str> {
        v.iter().map(|n| n.id).collect()
    }

    #[test]
    fn a_build_into_a_new_target_folder_is_named_and_a_known_one_is_silent() {
        let mut f = facts(Public::No);
        for line in [
            "CARGO_TARGET_DIR=/other/out cargo build",
            "export CARGO_TARGET_DIR=/other/out && cargo test",
            "cargo build --target-dir /other/out",
        ] {
            let n = for_command(line, Path::new("/w"), &f);
            assert_eq!(n[0].target, "/other/out", "{line}");
        }
        f.dirs.insert("/other/out".into());
        assert!(for_command("cargo build --target-dir=/other/out", Path::new("/w"), &f).is_empty());
        assert!(for_command("CARGO_TARGET_DIR=$OUT cargo build", Path::new("/w"), &f).is_empty());
    }

    #[test]
    fn a_line_with_no_trigger_word_is_not_parsed_at_all() {
        assert!(!could_trigger("ls -la src"));
        assert!(!could_trigger("echo hello world"));
        assert!(could_trigger("cd x && git status"));
        assert!(!could_trigger("echo digit"));
        assert!(for_command("ls -la", Path::new("/w"), &facts(Public::Yes)).is_empty());
    }

    #[test]
    fn a_push_to_a_public_repository_gets_the_audit_and_a_private_one_none() {
        let n = for_command("git push origin main", Path::new("/w"), &facts(Public::Yes));
        assert_eq!(ids(&n), vec!["leak-audit"]);
        assert!(n[0].text.contains("public"));
        assert!(
            for_command("git push origin main", Path::new("/w"), &facts(Public::No)).is_empty()
        );
    }

    #[test]
    fn a_push_to_an_unknown_repository_gets_the_short_line_but_a_commit_does_not() {
        let n = for_command("git push", Path::new("/w"), &facts(Public::Unknown));
        assert_eq!(ids(&n), vec!["leak-audit"]);
        assert!(n[0].text.contains("may"));
        assert!(
            for_command("git commit -m x", Path::new("/w"), &facts(Public::Unknown)).is_empty()
        );
        assert_eq!(
            ids(&for_command(
                "gh pr create --fill",
                Path::new("/w"),
                &facts(Public::Unknown)
            )),
            vec!["leak-audit"]
        );
    }

    #[test]
    fn a_commit_to_a_public_repository_gets_the_audit_before_any_push() {
        let n = for_command("git commit -am done", Path::new("/w"), &facts(Public::Yes));
        assert_eq!(ids(&n), vec!["leak-audit"]);
        assert_eq!(
            ids(&for_command(
                "gh pr merge 5 --merge",
                Path::new("/w"),
                &facts(Public::Yes)
            )),
            vec!["leak-audit"]
        );
    }

    #[test]
    fn the_folder_of_a_push_is_the_one_the_line_names() {
        let n = for_command("git -C /repo/x push", Path::new("/w"), &facts(Public::Yes));
        assert_eq!(n[0].target, "/repo/x");
        let n = for_command(
            "cd /repo/y && git push",
            Path::new("/w"),
            &facts(Public::Yes),
        );
        assert_eq!(n[0].target, "/repo/y");
    }

    #[test]
    fn two_pushes_of_one_repository_in_a_line_give_one_notice() {
        let n = for_command(
            "git push && git push origin x",
            Path::new("/w"),
            &facts(Public::Yes),
        );
        assert_eq!(n.len(), 1);
    }

    #[test]
    fn reading_git_says_nothing() {
        for l in [
            "git status",
            "git log -3",
            "git diff",
            "git fetch",
            "git branch -a",
        ] {
            assert!(
                for_command(l, Path::new("/w"), &facts(Public::Yes)).is_empty(),
                "{l}"
            );
        }
    }

    #[test]
    fn a_worktree_and_a_clone_name_what_they_make() {
        let f = facts(Public::No);
        let n = for_command(
            "git worktree add -b feat ../wt origin/main",
            Path::new("/w/app"),
            &f,
        );
        assert_eq!(ids(&n), vec!["cleanup"]);
        assert_eq!(n[0].target, "/w/app/../wt");
        assert!(n[0].text.contains("worktree"));
        let n = for_command("git clone --depth 1 ../src/b.git", Path::new("/w"), &f);
        assert_eq!(n[0].target, "/w/b");
        let n = for_command(
            "git clone git@example.org:a/c.git /tmp/cc",
            Path::new("/w"),
            &f,
        );
        assert_eq!(n[0].target, "/tmp/cc");
        assert!(n[0].text.contains("bf cleanup add clone /tmp/cc"));
    }

    #[test]
    fn a_recursive_copy_is_noticed_and_a_plain_one_is_not() {
        let f = facts(Public::No);
        let n = for_command("cp -R src /tmp/backup", Path::new("/w"), &f);
        assert_eq!(ids(&n), vec!["cleanup"]);
        assert_eq!(n[0].target, "/tmp/backup");
        assert!(for_command("cp a.txt b.txt", Path::new("/w"), &f).is_empty());
        assert_eq!(
            ids(&for_command("rsync -av a/ /tmp/b/", Path::new("/w"), &f)),
            vec!["cleanup"]
        );
        assert_eq!(
            ids(&for_command("cp -rp a b", Path::new("/w"), &f)),
            vec!["cleanup"]
        );
    }

    #[test]
    fn a_build_is_noticed_only_where_its_place_does_not_exist_yet() {
        let mut f = facts(Public::No);
        let n = for_command("cargo test --lib x", Path::new("/w/app"), &f);
        assert_eq!(ids(&n), vec!["cleanup"]);
        assert_eq!(n[0].target, "/w/app/target");
        f.dirs.insert(PathBuf::from("/w/app/target"));
        assert!(for_command("cargo test", Path::new("/w/app"), &f).is_empty());
        // A target above the folder counts, as cargo finds it.
        let mut g = facts(Public::No);
        g.dirs.insert(PathBuf::from("/w/target"));
        assert!(for_command("cargo build", Path::new("/w/app/sub"), &g).is_empty());
    }

    #[test]
    fn a_build_that_names_its_own_folder_is_no_new_place() {
        let mut f = facts(Public::No);
        let new = for_command("CARGO_TARGET_DIR=/x/t cargo build", Path::new("/w"), &f);
        assert_eq!(ids(&new), vec!["cleanup"]);
        f.dirs.insert(PathBuf::from("/x/t"));
        assert!(for_command("CARGO_TARGET_DIR=/x/t cargo build", Path::new("/w"), &f).is_empty());
        assert!(for_command("cargo build --target-dir /x/t", Path::new("/w"), &f).is_empty());
    }

    #[test]
    fn other_builds_and_environments() {
        let f = facts(Public::No);
        assert_eq!(
            ids(&for_command("npm install", Path::new("/w"), &f)),
            vec!["cleanup"]
        );
        assert_eq!(
            ids(&for_command("python3 -m venv .venv", Path::new("/w"), &f)),
            vec!["cleanup"]
        );
        assert_eq!(
            ids(&for_command("docker build .", Path::new("/w"), &f)),
            vec!["cleanup"]
        );
        assert!(for_command("npm run test", Path::new("/w"), &f).is_empty());
        assert!(for_command("cargo fmt --check", Path::new("/w"), &f).is_empty());
    }

    #[test]
    fn a_session_with_no_intent_gets_no_cleanup_notice_but_still_the_audit() {
        let mut f = facts(Public::Yes);
        f.intent = false;
        assert!(for_command("git worktree add ../x", Path::new("/w"), &f).is_empty());
        assert_eq!(
            ids(&for_command("git push", Path::new("/w"), &f)),
            vec!["leak-audit"]
        );
    }

    #[test]
    fn a_notice_is_told_once_in_a_session() {
        let d = std::env::temp_dir().join(format!("bf-told-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let keys = vec!["cleanup:/w/target".to_string(), "leak-audit:/w".to_string()];
        assert_eq!(told::fresh(&d, "s1", &keys).len(), 2);
        let one = [&keys[0]];
        told::remember(&d, "s1", &one);
        let left = told::fresh(&d, "s1", &keys);
        assert_eq!(left, vec![&keys[1]]);
        assert_eq!(told::fresh(&d, "s2", &keys).len(), 2);
        assert_eq!(told::fresh(&d, "../s", &keys).len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_texts_have_no_dash_and_no_refusal_in_them() {
        for k in [
            "around.notice.leak.public",
            "around.notice.leak.unknown",
            "around.notice.cleanup",
            "around.notice.cleanup.nowhere",
        ] {
            let s = crate::strings::raw(k).unwrap();
            assert!(!s.contains('\u{2014}'), "{k}");
            assert!(!s.to_lowercase().contains("refus"), "{k}");
        }
    }

    #[test]
    fn a_push_is_told_every_time_and_a_quoted_path_can_be_run() {
        let f = facts(Public::Yes);
        let push = for_command("git push", Path::new("/w"), &f);
        assert!(push[0].every_time, "{push:?}");
        let commit = for_command("git commit -m x", Path::new("/w"), &f);
        assert!(!commit[0].every_time, "{commit:?}");
        let tree = for_command("git -C app worktree add '../my tree'", Path::new("/w"), &f);
        assert!(
            tree.iter().any(|n| n.text.contains("'/w/app/../my tree'")),
            "{tree:?}"
        );
    }

    #[test]
    fn a_commit_and_a_push_in_one_line_give_the_notice_of_the_push() {
        let got = for_command(
            "git commit -m x && git push",
            Path::new("/w"),
            &facts(Public::Yes),
        );
        assert!(
            got.iter().any(|n| n.id == "leak-audit" && n.every_time),
            "{got:?}"
        );
    }
}
