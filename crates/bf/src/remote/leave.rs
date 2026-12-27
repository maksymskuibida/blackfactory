//! The one way off a branch. Every text that sends somebody to the state branch prints this: which lines of the logs
//! stay behind on the branch that is left, and commands that work in this clone as it is now.

use super::{any_remote, remotes, shown_dir, shown_name, witness, Factory, Upstream};
use crate::base::numbers::ranges;
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeSet;

pub(super) mod on_it;

/// How to get from here to a branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// The commands, joined with `&&`.
    pub command: String,
    /// What stays behind, or what this clone cannot tell yet, in whole sentences. Empty when nothing does.
    pub left: String,
}

impl Way {
    /// The sentences behind a reason that ends without a full stop, and then without one of their own.
    pub fn at_the_end(&self) -> String {
        match self.left.trim_end_matches('.') {
            "" => String::new(),
            text => format!(". {text}"),
        }
    }
}

/// What a branch tracks, or would track when it tracks nothing and there is one remote. With several nothing says which.
pub(super) fn upstream_of(f: &Factory, branch: &str) -> R<Option<Upstream>> {
    if let Some(up) = f.upstream(branch)? {
        return Ok(Some(up));
    }
    let mut all = remotes(f)?;
    Ok(match all.len() {
        1 => all.pop().map(|remote| on(remote, branch)),
        _ => None,
    })
}

/// The branch of that name on a remote.
pub(super) fn on(remote: String, branch: &str) -> Upstream {
    Upstream {
        merge: format!("refs/heads/{branch}"),
        tracking: format!("refs/remotes/{remote}/{branch}"),
        remote,
    }
}

/// The "no" while the state branch tracks nothing and there are several remotes: one of them may be a fork, and nothing is
/// sent to a remote that was guessed.
pub(super) fn which_remote(f: &Factory, branch: &str) -> R<Fail> {
    let all = remotes(f)?;
    let names = all.join(", ");
    let mut list = vec![t(
        "leave.which.ask",
        &[("branch", branch), ("remotes", &names)],
    )];
    list.extend(one_for_each(f, branch, all)?);
    list.push(t("leave.which.again", &[]));
    Ok(refuse_owned(
        t("leave.which.refused", &[]),
        t("leave.which.because", &[("branch", branch)]),
        list,
        t("leave.which.worked_when", &[]),
    ))
}

/// For each remote the command that has the branch track the one there.
fn one_for_each(f: &Factory, branch: &str, all: Vec<String>) -> R<Vec<String>> {
    let one = |remote: String| {
        let mut steps = Steps::new(f, branch);
        track(f, &mut steps, Some(&on(remote.clone(), branch)), true)?;
        let command = steps.all.join(" && ");
        let of = [("remote", remote.as_str()), ("command", &command)];
        Ok(t("leave.which.one", &of))
    };
    all.into_iter().map(one).collect()
}

/// The same while the branch tracks nothing and there are several remotes. Else none.
pub fn each_remote(p: &Project, branch: &str) -> R<Vec<String>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Vec::new());
    };
    let all = remotes(&f)?;
    if all.len() < 2 || f.upstream(branch)?.is_some() {
        return Ok(Vec::new());
    }
    one_for_each(&f, branch, all)
}

/// The lines in words, each log with its numbers.
fn in_words(lines: Vec<(String, Vec<usize>)>) -> String {
    let one = |(log, numbers): (String, Vec<usize>)| {
        let lines = ranges(&numbers);
        t("leave.lines", &[("lines", &lines), ("log", &log)])
    };
    lines.into_iter().map(one).collect::<Vec<_>>().join("; ")
}

/// Tells of a path whether a sync carries it. A commit with another file is set aside and never sent by what stands behind
/// a way.
pub type Carried<'a> = &'a dyn Fn(&str) -> bool;

/// Collects the steps of a way: what a command says in this clone, with its names quoted.
struct Steps<'a> {
    top: String,
    branch: &'a str,
    all: Vec<String>,
}

impl<'a> Steps<'a> {
    fn new(f: &Factory, branch: &'a str) -> Steps<'a> {
        Steps {
            top: shown_dir(&f.top),
            branch,
            all: Vec::new(),
        }
    }

    fn add(&mut self, key: &str, more: &[(&str, &str)]) {
        let name = shown_name(self.branch);
        let of = [("top", self.top.as_str()), ("branch", &name)];
        let of: Vec<(&str, &str)> = of.into_iter().chain(more.iter().copied()).collect();
        self.all.push(t(key, &of));
    }

    /// A step over files, or none without one.
    fn add_files(&mut self, key: &str, files: &[&String]) {
        // git reads these signs in a name as a pattern.
        let is_pattern = |b: &&String| b.starts_with(':') || b.contains(['*', '?', '[', '\\']);
        let plain = self.top.clone();
        if files.iter().any(is_pattern) {
            self.top += " --literal-pathspecs";
        }
        let files: Vec<String> = files.iter().map(|b| shown_dir(b.as_ref())).collect();
        if !files.is_empty() {
            self.add(key, &[("files", &files.join(" "))]);
        }
        self.top = plain;
    }

    /// The names in a sentence are not quoted.
    fn says(&self, key: &str, more: &[(&str, &str)]) -> String {
        let of = [("branch", self.branch)];
        let of: Vec<(&str, &str)> = of.into_iter().chain(more.iter().copied()).collect();
        t(key, &of)
    }

    fn way(self, left: Vec<String>) -> Way {
        Way {
            command: self.all.join(" && "),
            left: left.join(" "),
        }
    }
}

/// The way to `branch`. A sync gives `carried` with its ways, and nothing that stands behind such a way sends another file.
pub(super) fn way(f: &Factory, branch: &str, carried: Option<Carried>) -> R<Way> {
    let mut steps = Steps::new(f, branch);
    let now = f.current_branch()?;
    if now.as_deref() == Some(branch) {
        // It is checked out already. The command changes nothing then.
        steps.add("leave.command.switch", &[]);
        return Ok(steps.way(Vec::new()));
    }
    let local = format!("refs/heads/{branch}");
    let mut here = f.commit_of(&local)?;
    let known = upstream_of(f, branch)?;
    let is_guessed = known.is_none();
    if is_guessed && carried.is_some() && !remotes(f)?.is_empty() {
        return Err(which_remote(f, branch)?);
    }
    let up = match known {
        Some(up) => Some(up),
        None => any_remote(f)?.map(|remote| on(remote, branch)),
    };
    let Some(up) = up else {
        // No remote gets anything of it.
        let refs: Vec<String> = here.iter().map(|_| local.clone()).collect();
        let goal = Goal {
            now,
            target: here,
            refs,
            ..Goal::default()
        };
        return over(f, steps, Vec::new(), goal);
    };
    let there = f.commit_of(&up.tracking)?;
    if let (Some(old), None, None) = (&here, &there, carried) {
        let goal = Goal {
            now,
            target: Some(old.clone()),
            refs: vec![local],
            ..Goal::default()
        };
        return over(f, steps, Vec::new(), goal);
    }
    let Some(there) = there else {
        // Nothing here holds the remote's branch, so nothing can say yet what stays behind and what would be sent. That is
        // asked again after it.
        return Ok(fetch_first(steps, &up));
    };
    let mut left = Vec::new();
    let goes = match carried {
        Some(carried) if now.is_none() => goes_along(f, here.as_deref(), &there, carried)?,
        _ => false,
    };
    if goes {
        match here {
            Some(_) => steps.add("leave.command.bring", &[("from", "HEAD")]),
            None => steps.add("leave.command.make", &[("from", "HEAD")]),
        }
        track(f, &mut steps, Some(&up), false)?;
        steps.add("leave.command.switch", &[]);
        left.push(steps.says("leave.goes_along", &[]));
        return Ok(steps.way(left));
    }
    let mut aside = None;
    if let Some(old) = &here {
        let (name, says) = own_commits(f, &mut steps, old, &there, carried)?;
        left.extend(says);
        if name.is_some() {
            here = None;
        }
        aside = name;
    }
    let mut before = Steps::new(f, branch);
    let mut refs = vec![up.tracking.clone()];
    let mut target = there.clone();
    let from = shown_name(&up.tracking);
    match &here {
        Some(old) => {
            refs.push(local);
            let config = format!("{}factory/config.toml", f.prefix);
            let is_older = f.blob(old, &config)?.is_none();
            if is_older && *old != there && f.holds(&there, old)? {
                before.add("leave.command.bring", &[("from", &from)]);
            } else {
                target = old.clone();
            }
            track(f, &mut before, Some(&up), false)?;
        }
        None if is_guessed => {}
        // git makes a branch by itself only where a single remote has one of its name.
        None => {
            before.add("leave.command.make", &[("from", &from)]);
            track(f, &mut before, Some(&up), true)?;
        }
    }
    let goal = Goal {
        now,
        aside,
        target: Some(target),
        refs,
        before: before.all,
    };
    over(f, steps, left, goal)
}

fn fetch_first(mut steps: Steps, up: &Upstream) -> Way {
    let spec = shown_name(&format!("+{}:{}", up.merge, up.tracking));
    let of = [("remote", &*shown_name(&up.remote)), ("spec", &spec)];
    steps.add("leave.command.fetch", &of);
    let left = steps.says("leave.unknown", &[]);
    steps.way(vec![left])
}

/// Where a switch leads, and what is done right before it.
#[derive(Default)]
struct Goal {
    /// The branch that is left.
    now: Option<String>,
    /// The name that a step before gave to a branch.
    aside: Option<String>,
    target: Option<String>,
    /// The refs whose lines of the logs do not stay behind.
    refs: Vec<String>,
    before: Vec<String>,
}

/// The switch itself: what it would write over is committed first, and what no branch would hold gets one.
fn over(f: &Factory, mut steps: Steps, mut left: Vec<String>, goal: Goal) -> R<Way> {
    let lines = match goal.refs.is_empty() {
        true => Vec::new(),
        false => witness::not_on(f, &goal.refs)?,
    };
    let (mut changed, untracked) = match &goal.target {
        Some(target) => (in_the_way(f, target)?, written_over(f, target)?),
        None => Default::default(),
    };
    // A switch leaves the folder of a submodule as it is, so only a pointer that is staged is in the way of it.
    let only_there = submodules(f, &changed)?;
    let staged = names_of(f, &["--cached", "HEAD"])?;
    changed.retain(|path| !only_there.contains(path) || staged.contains(path));
    let blocked: Vec<String> = changed.iter().chain(&untracked).cloned().collect();
    // Without a branch a commit is found by nobody once another one is checked out.
    let lost = match goal.now {
        None => on_nothing(f)?,
        Some(_) => None,
    };
    let (_, work) = only_staged(f, &blocked)?;
    let mut name = goal.now.clone();
    if name.is_none() && (!lines.is_empty() || !work.is_empty() || lost.is_some()) {
        let kept = free_name(f, "HEAD", goal.aside.as_deref())?;
        steps.add("leave.command.keep", &[("name", &kept)]);
        name = Some(kept);
    }
    let staged = commit_files(f, &mut steps, &untracked, &blocked)?;
    steps.all.extend(goal.before);
    steps.add("leave.command.switch", &[]);
    let name = name.unwrap_or_default();
    if let Some(commits) = lost {
        let of = [("commits", commits.as_str()), ("now", &name)];
        left.push(steps.says("leave.commits", &of));
    }
    if !lines.is_empty() {
        let lines = in_words(lines);
        let of = [("lines", lines.as_str()), ("now", &name)];
        left.push(steps.says("leave.left", &of));
    }
    if !work.is_empty() {
        let files = work.join(", ");
        let of = [("files", files.as_str()), ("now", &name)];
        left.push(steps.says("leave.blocked", &of));
    }
    left.extend(staged);
    Ok(steps.way(left))
}

/// A name for the branch that keeps the index, which no branch has and no step before took.
fn staged_name(f: &Factory, taken: &[String]) -> R<String> {
    let base = match f.commit_of("HEAD")? {
        Some(_) => free_name(f, "HEAD", None)?,
        // The sync that prints this makes the first commit.
        None => t("leave.kept_name", &[("commit", "first")]),
    };
    let mut name = t("leave.kept_name.staged", &[("name", &base)]);
    while taken.contains(&name) || f.commit_of(&format!("refs/heads/{name}"))?.is_some() {
        name = t("leave.kept_name.staged", &[("name", &name)]);
    }
    Ok(name)
}

/// Whether the index has something else of a file than the last commit: another text or mode, a file that is only announced
/// (`git add -N`), or none where the commit has one. Before the first commit all that is there is staged.
pub(super) fn is_staged(f: &Factory, path: &str) -> R<bool> {
    let index = f.must(&["--literal-pathspecs", "ls-files", "-s", "--", path])?;
    let mut index = index.split_whitespace();
    let index = (index.next(), index.next());
    let held = f.git(&["--literal-pathspecs", "ls-tree", "HEAD", "--", path])?;
    let held = if held.ok { held.stdout } else { String::new() };
    let mut held = held.split_whitespace();
    Ok(index != (held.next(), held.nth(1)))
}

/// What goes in front of a command that puts a file back in the index and on the disk, because either can change before it
/// runs. When something is staged of the file, a branch keeps the whole index as it is then; `taken` are the names that
/// commands printed beside this one give, and this one's is put to them. Else the command stops when something is. When no
/// copy of the file is made before it (`is_copied`), it stops when the file is not what it is now.
pub(super) fn in_front(
    f: &Factory,
    path: &str,
    is_copied: bool,
    taken: &mut Vec<String>,
) -> R<Way> {
    let mut steps = Steps::new(f, "");
    let mut left = Vec::new();
    let file = f.top.join(path);
    if file.symlink_metadata().is_err() {
        let file = shown_dir(&file);
        steps.add("leave.command.still_gone", &[("file", &file)]);
    } else if !is_copied && file.is_file() {
        let id = f.must(&["hash-object", "--", path])?;
        let file = shown_dir(path.as_ref());
        steps.add("leave.command.still_same", &[("file", &file), ("id", &id)]);
    }
    if is_staged(f, path)? {
        let name = staged_name(f, taken)?;
        steps.add("leave.command.keep_staged", &[("name", &name)]);
        let of = [("name", name.as_str()), ("path", path)];
        left.push(steps.says("leave.staged.first", &of));
        taken.push(name);
    } else {
        steps.add_files("leave.command.none_staged", &[&path.to_string()]);
    }
    left.push(steps.says("leave.changed_since", &[]));
    Ok(steps.way(left))
}

impl Way {
    /// This one in front of another command. The sentence begins with a space, or there is none.
    pub(super) fn before(self, command: &str) -> Way {
        match self.command.is_empty() {
            true => Way {
                command: command.to_string(),
                left: String::new(),
            },
            false => Way {
                command: [&self.command, command].join(" && "),
                left: format!(" {}", self.left),
            },
        }
    }
}

/// Those of the files of which only the staged text is new: the file is as in the last commit, or gone while no commit has it.
/// And the others.
fn only_staged(f: &Factory, files: &[String]) -> R<(Vec<String>, Vec<String>)> {
    let staged = names_of(f, &["--cached", "HEAD"])?;
    let gone = names_of(f, &["--cached", "--diff-filter=D", "HEAD"])?;
    let here = names_of(f, &["HEAD"])?;
    let is_alone =
        |path: &String| staged.contains(path) && !here.contains(path) && !gone.contains(path);
    Ok(files.iter().cloned().partition(is_alone))
}

/// The commit of files on the branch that is checked out then. `new` are those of them that git does not hold. When any file
/// has one text staged and another on the disk, a branch of its own first keeps the whole index as it is, and the sentence
/// that comes back names it. What is staged of other files stays staged. A file that is as in the last commit is not written:
/// its staged text is on that branch too, and goes out of the index.
fn commit_files(
    f: &Factory,
    steps: &mut Steps,
    new: &[String],
    all: &[String],
) -> R<Option<String>> {
    let names = |more: &[&str]| names_of(f, more);
    let staged = names(&["--cached", "HEAD"])?;
    let gone = names(&["--cached", "--diff-filter=D", "HEAD"])?;
    let (here, apart) = (names(&["HEAD"])?, names(&[])?);
    let (alone, all) = only_staged(f, all)?;
    // Taken out of the index, and the file is still there.
    let out = |path: &String| gone.contains(path) && f.top.join(path).symlink_metadata().is_ok();
    let two = |path: &String| {
        out(path) || (staged.contains(path) && apart.contains(path) && here.contains(path))
    };
    let mut says = None;
    if !alone.is_empty() || staged.iter().any(two) {
        let name = staged_name(f, &[])?;
        steps.add("leave.command.keep_staged", &[("name", &name)]);
        says = Some(steps.says("leave.staged", &[("name", &name)]));
    }
    let of = |is: &dyn Fn(&String) -> bool| all.iter().filter(|path| is(path)).collect::<Vec<_>>();
    steps.add_files("leave.command.unstage", &alone.iter().collect::<Vec<_>>());
    steps.add_files(
        "leave.command.add",
        &of(&|path| out(path) || new.contains(path)),
    );
    // One that is back in the index as the last commit has it leaves nothing to commit.
    let mut rest = Vec::new();
    for path in &all {
        let is_same = out(path) && {
            let held = f.must(&["rev-parse", &format!("HEAD:{path}")])?;
            f.must(&["hash-object", "--", path])? == held
        };
        if !is_same {
            rest.push(path);
        }
    }
    steps.add_files("leave.command.commit", &rest);
    Ok(says)
}

/// What becomes of the commits `old` of the branch here that the remote's, `there`, lacks: the name under which the branch is
/// set aside, if so, and the sentence about it. A branch from before the factory leaves no factory to sync, and one with a
/// commit that a sync does not carry would send it with the next one. One that only has to go forward stays.
fn own_commits(
    f: &Factory,
    steps: &mut Steps,
    old: &str,
    there: &str,
    carried: Option<Carried>,
) -> R<(Option<String>, Option<String>)> {
    if f.holds(there, old)? {
        return Ok((None, None));
    }
    let config = format!("{}factory/config.toml", f.prefix);
    let is_older = f.blob(old, &config)?.is_none() && f.blob(there, &config)?.is_some();
    let goes = match carried {
        Some(carried) => only_carried(f, there, old, carried)?,
        None if !is_older => return Ok((None, None)),
        None => false,
    };
    if goes && !is_older {
        let of = [("commits", &*commits(f, there, old)?)];
        return Ok((None, Some(steps.says("leave.goes_too", &of))));
    }
    let name = free_name(f, old, None)?;
    steps.add("leave.command.rename", &[("name", &name)]);
    let says = says_aside(f, steps, &name, old, there)?;
    Ok((Some(name), Some(says)))
}

/// The step that has the branch track the remote's, when it tracks nothing or is a new one: else the next sync could not
/// push it, or would push to another remote.
fn track(f: &Factory, steps: &mut Steps, up: Option<&Upstream>, is_new: bool) -> R<()> {
    let Some(up) = up else {
        return Ok(());
    };
    if !is_new && f.upstream(steps.branch)?.is_some() {
        return Ok(());
    }
    let name = |key: &str| shown_name(&format!("branch.{}.{key}", steps.branch));
    let (for_remote, for_merge) = (name("remote"), name("merge"));
    let of = [
        ("for_remote", for_remote.as_str()),
        ("for_merge", &for_merge),
        ("remote", &shown_name(&up.remote)),
        ("merge", &shown_name(&up.merge)),
    ];
    steps.add("leave.command.track", &of);
    Ok(())
}

/// How many commits a sentence names before it counts the rest.
const NAMED_COMMITS: usize = 20;

/// The commits of `to` that `from` lacks, in words.
pub(super) fn commits(f: &Factory, from: &str, to: &str) -> R<String> {
    in_short(&f.must(&["log", "--format=%h %s", to, "--not", from, "--"])?)
}

/// The commits of a list with one in each line, the newest first, in words.
pub(super) fn in_short(all: &str) -> R<String> {
    let all: Vec<&str> = all.lines().collect();
    let named = all[..all.len().min(NAMED_COMMITS)].join("; ");
    Ok(match all.len() {
        0 => t("sync.commits.none", &[]),
        n if n > NAMED_COMMITS => {
            let more = (n - NAMED_COMMITS).to_string();
            t("sync.commits.more", &[("commits", &named), ("n", &more)])
        }
        _ => named,
    })
}

/// Whether a sync would carry the commits of a head on no branch as they are, and the branch here has nothing that the head
/// lacks.
pub(super) fn goes_along(
    f: &Factory,
    here: Option<&str>,
    there: &str,
    carried: Carried,
) -> R<bool> {
    if f.holds(there, "HEAD")? || !here.map_or(Ok(true), |here| f.holds("HEAD", here))? {
        return Ok(false);
    }
    only_carried(f, there, "HEAD", carried)
}

/// Whether `to` has a commit that `there` lacks and that no sync may send.
pub(super) fn is_private(f: &Factory, there: &str, to: &str, carried: Carried) -> R<bool> {
    Ok(!f.holds(there, to)? && !only_carried(f, there, to, carried)?)
}

/// Whether the commits of `to` that `there` lacks hold nothing but what is `carried`.
pub(super) fn only_carried(f: &Factory, there: &str, to: &str, carried: Carried) -> R<bool> {
    if !f.git(&["merge-base", to, there])?.ok {
        return Ok(false);
    }
    // Each commit by itself: what one of them took back is in the history that goes along, and one without a file is not
    // the sync's.
    let all = f.must(&["rev-list", to, "--not", there, "--"])?;
    for commit in all.lines() {
        let names = [
            "diff-tree",
            "-m",
            "-r",
            "-z",
            "--root",
            "--no-commit-id",
            "--no-renames",
            "--name-only",
            commit,
        ];
        let paths = f.list(&names)?;
        if paths.is_empty() || !paths.iter().all(|path| carried(path)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The branch here gets another name, so that nothing sends its commits, and a new one of its name begins at the head and
/// tracks what the old one tracked. `there` is the remote's.
pub(super) fn set_aside(f: &Factory, branch: &str, old: &str, there: &str) -> R<Way> {
    let mut steps = Steps::new(f, branch);
    let name = free_name(f, old, None)?;
    steps.add("leave.command.rename", &[("name", &name)]);
    steps.add("leave.command.make", &[("from", "HEAD")]);
    track(f, &mut steps, upstream_of(f, branch)?.as_ref(), true)?;
    let left = says_aside(f, &steps, &name, old, there)?;
    Ok(steps.way(vec![left]))
}

fn says_aside(f: &Factory, steps: &Steps, name: &str, old: &str, there: &str) -> R<String> {
    if f.holds(there, old)? {
        return Ok(steps.says("leave.renamed.sent", &[("name", name)]));
    }
    let commits = commits(f, there, old)?;
    let of = [("name", name), ("commits", &commits)];
    Ok(steps.says("leave.renamed", &of))
}

/// A head on no branch gets one, from which a sync with the key carries the lines of the logs and nothing else. None when
/// `there` has all the lines that are here.
pub(super) fn for_the_lines(f: &Factory, branch: &str, there: &str) -> R<Option<Way>> {
    if witness::not_on(f, &[there.to_string()])?.is_empty() {
        return Ok(None);
    }
    let mut steps = Steps::new(f, branch);
    let name = free_name(f, "HEAD", None)?;
    steps.add("leave.command.keep", &[("name", &name)]);
    let left = steps.says("leave.for_the_lines", &[("name", &name)]);
    Ok(Some(steps.way(vec![left])))
}

/// Files that no sync carries go into a commit on a branch of their own, and the head goes back to where it was.
pub(super) fn files_aside(f: &Factory, branch: &str, files: &[String]) -> R<Way> {
    let mut steps = Steps::new(f, branch);
    if only_staged(f, files)?.1.is_empty() {
        let staged = commit_files(f, &mut steps, &[], files)?;
        return Ok(steps.way(staged.into_iter().collect()));
    }
    let name = free_name(f, "HEAD", None)?;
    steps.add("leave.command.keep", &[("name", &name)]);
    let index: BTreeSet<String> = f.list(&["ls-files", "-z"])?.into_iter().collect();
    let staged = names_of(f, &["--cached", "HEAD"])?;
    let is_new = |path: &&String| {
        let is_there = f.top.join(path).symlink_metadata().is_ok();
        is_there && !index.contains(*path) && !staged.contains(*path)
    };
    let new: Vec<String> = files.iter().filter(is_new).cloned().collect();
    let staged = commit_files(f, &mut steps, &new, files)?;
    let head = f.must(&["rev-parse", "--short", "HEAD"])?;
    steps.add("leave.command.back", &[("commit", &head)]);
    let mut left = vec![steps.says("leave.files_aside", &[("name", &name)])];
    left.extend(staged);
    Ok(steps.way(left))
}

/// The files that a `git diff` with these words names.
fn names_of(f: &Factory, more: &[&str]) -> R<BTreeSet<String>> {
    let args = [&["diff", "--name-only", "-z", "--no-renames"], more].concat();
    Ok(f.list(&args)?.into_iter().collect())
}

/// Those of the paths that are submodules. No commit and no switch here brings the folder of one back.
pub(super) fn submodules(f: &Factory, paths: &[String]) -> R<Vec<String>> {
    let pointers: BTreeSet<String> = [
        f.list(&["ls-files", "-s", "-z"])?,
        f.list(&["ls-tree", "-r", "-z", "HEAD"])?,
    ]
    .concat()
    .iter()
    .filter(|entry| entry.starts_with("160000 "))
    .filter_map(|entry| Some(entry.split_once('\t')?.1.to_string()))
    .collect();
    let is_one = |path: &&String| pointers.contains(*path);
    Ok(paths.iter().filter(is_one).cloned().collect())
}

/// The "no" for submodules that are changed and in the way. It prints no command, because none ends it.
pub(super) fn for_submodules(f: &Factory, paths: &[String]) -> R<Option<Fail>> {
    let all = submodules(f, paths)?;
    let of = [("paths", &*all.join(", "))];
    Ok((!all.is_empty()).then(|| from_key("sync.refuse.submodule", &of)))
}

/// Whether a switch to `target` would write over a file here.
pub(super) fn is_blocked(f: &Factory, target: &str) -> R<bool> {
    Ok(!in_the_way(f, target)?.is_empty() || !written_over(f, target)?.is_empty())
}

/// The commits of the head that no branch and no tag holds, in words.
fn on_nothing(f: &Factory) -> R<Option<String>> {
    let all = [
        "log",
        "--format=%h %s",
        "HEAD",
        "--not",
        "--branches",
        "--tags",
        "--remotes",
        "--",
    ];
    let all = f.must(&all)?;
    match all.is_empty() {
        true => Ok(None),
        false => in_short(&all).map(Some),
    }
}

/// A name for a branch that keeps this commit, which no branch here has yet and which is not `taken` by a step before.
pub(super) fn free_name(f: &Factory, commit: &str, taken: Option<&str>) -> R<String> {
    let short = f.must(&["rev-parse", "--short", commit])?;
    let first = t("leave.kept_name", &[("commit", &short)]);
    let mut name = first.clone();
    let mut n = 1;
    while taken == Some(&name) || f.commit_of(&format!("refs/heads/{name}"))?.is_some() {
        n += 1;
        name = format!("{first}-{n}");
    }
    Ok(name)
}

/// The files that a switch would write over: changed here, and another text on the other branch.
fn in_the_way(f: &Factory, target: &str) -> R<Vec<String>> {
    let names = |args: &[&str]| -> R<BTreeSet<String>> { Ok(f.list(args)?.into_iter().collect()) };
    let mut here = names(&["diff", "--name-only", "-z", "--no-renames", "HEAD"])?;
    // A switch refuses over a change that is only staged too.
    here.extend(names(&[
        "diff",
        "--cached",
        "--name-only",
        "-z",
        "--no-renames",
        "HEAD",
    ])?);
    let there = names(&["diff", "--name-only", "-z", "--no-renames", "HEAD", target])?;
    Ok(here.intersection(&there).cloned().collect())
}

/// The files here that git does not hold and that `target` brings with another text. A switch writes over one that git
/// ignores, and refuses over any other.
pub(super) fn written_over(f: &Factory, target: &str) -> R<Vec<String>> {
    let new = [
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=A",
        "HEAD",
        target,
    ];
    let index: BTreeSet<String> = f.list(&["ls-files", "-z"])?.into_iter().collect();
    let mut out = Vec::new();
    for path in f.list(&new)? {
        let file = f.top.join(&path);
        if index.contains(&path) || !file.is_file() {
            continue;
        }
        let there = f.must(&["rev-parse", &format!("{target}:{path}")])?;
        if f.must(&["hash-object", "--", &path])? != there {
            out.push(path);
        }
    }
    Ok(out)
}

/// No branch is checked out and none is named as the one of the state: the lines of the logs here that no branch holds. No
/// command is printed for them, because the next sync would take the branch it leads to for the state branch.
pub fn on_no_branch(p: &Project) -> R<Way> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Way::default());
    };
    let refs = f.must(&[
        "for-each-ref",
        "--format=%(refname)",
        "refs/heads/",
        "refs/remotes/",
    ])?;
    let refs: Vec<String> = refs.lines().map(str::to_string).collect();
    let lines = witness::not_on(&f, &refs)?;
    if lines.is_empty() {
        return Ok(Way::default());
    }
    Ok(Way {
        command: String::new(),
        left: t("leave.nowhere", &[("lines", &in_words(lines))]),
    })
}
