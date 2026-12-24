//! The witness of a log: the history of the remote's state branch as this clone holds it. A log only grows, so every
//! version of it there is the beginning of the log here. A state folder that is made again from the logs has nothing
//! else that could tell a log that was cut. Nothing here reaches the remote.
//!
//! Anybody who may push can write a line into a version of a log, and the history keeps it for good. So a version speaks
//! against the log here only with a line that this key sealed for it. What a line is known by is its first seal: the one
//! it had before any join moved it. Each good line of an older version is one of the good lines here, in the same order,
//! and other lines may stand between them.

use crate::events::{self, Place};
use crate::log::{lines::lines, place::log_at};
use crate::project::factory::{self, any_remote, shown_dir, shown_name, Factory};
use crate::refusal::{from_key, R};
use crate::store::shape::Shape;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, Read};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Why a log is not what the remote's history says it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The commit holds every line of this log and more.
    Cut,
    /// The commit holds every line of this log and more, but after a join, so under other numbers. A sync carries no log
    /// that does not begin as before, so git brings it back at the remote too.
    Moved,
    /// Both sides have lines of their own after the same beginning.
    Apart,
    /// The log begins in another way.
    Other,
    /// The commit lacks lines of this log too, and no sync brings anything of it: this clone stands on it already, or it
    /// lies on another branch than the state's. So neither a sync nor a restore gives a log with the lines of both.
    Beside,
}

/// A commit of the remote's state branch that holds lines the log here lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    pub how: How,
    pub commit: String,
    /// How many of its lines are not here.
    pub more: usize,
    /// The git command that brings that version back.
    pub command: String,
    /// Where no version brings them back: every good line that is not here, each once, by the version that holds it.
    pub given_up: Vec<LeftOut>,
}

/// What the witness found out about one log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub cut: Option<Cut>,
    /// The commit of the oldest version that was compared, when the clone lacks some.
    pub from: Option<String>,
    /// How many versions the history names, and how many of them were compared.
    pub versions: usize,
    pub compared: usize,
    /// The lines of older versions that this key did not seal, so that they say nothing. Each is named once.
    pub left_out: Vec<LeftOut>,
    /// Whether a version that is no beginning of the log holds a line that this key sealed.
    pub any_good: bool,
    /// The good lines that are not here, as far as was looked.
    pub lost: Vec<LeftOut>,
}

/// Lines of one version of a log that were left out, by their numbers in that version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub commit: String,
    pub lines: Vec<usize>,
}

/// How far back the witness reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// To the first commit.
    Whole,
    /// The clone is shallow: to this commit, short.
    From(String),
    /// The clone holds no copy of the remote's state branch.
    Nothing,
}

/// Where the witness is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// This ref holds the remote's state branch.
    Here(String),
    /// A remote and a state branch are named, and the clone does not hold it: the command that fetches it, and the one
    /// that brings its name back when the remote has no such branch any more.
    NotFetched(String, String),
    /// Nothing names one.
    None,
}

/// The remote's state branch as this clone holds it. Before a state branch is named it is the branch checked out.
fn standing_of(f: &Factory) -> R<Standing> {
    let named = f.state_branch();
    let Some(branch) = named
        .clone()
        .map_or_else(|| f.current_branch(), |b| Ok(Some(b)))?
    else {
        return Ok(Standing::None);
    };
    let (remote, there, tracking) = match f.upstream(&branch)? {
        Some(up) => (up.remote, up.merge, up.tracking),
        // A clone made for one branch may have no local branch of that name.
        None => match any_remote(f)? {
            Some(r) => {
                let tracking = format!("refs/remotes/{r}/{branch}");
                (r, format!("refs/heads/{branch}"), tracking)
            }
            None => return Ok(Standing::None),
        },
    };
    if f.commit_of(&tracking)?.is_some() {
        return Ok(Standing::Here(tracking));
    }
    if named.is_none() {
        return Ok(Standing::None);
    }
    let top = shown_dir(&f.top);
    let (to, from) = (shown_name(&remote), shown_name(&there));
    let fetch = [
        ("top", top.as_str()),
        ("remote", &to),
        ("from", &from),
        ("to", &shown_name(&tracking)),
    ];
    // What the remote names as its first branch, and not what this session has on a branch of its own.
    let head = format!("refs/remotes/{remote}/HEAD");
    // Nothing else tells which branch it is now, so the command leaves the name open.
    let open = [
        shown_name(&format!("refs/remotes/{remote}/")),
        t("rebuild.command.open_name", &[]),
    ];
    let source = match f.commit_of(&head)? {
        Some(_) => shown_name(&head),
        None => open.concat(),
    };
    let push = [
        ("top", top.as_str()),
        ("remote", &to),
        ("from", &source),
        ("to", &from),
    ];
    Ok(Standing::NotFetched(
        t("rebuild.command.fetch", &fetch),
        t("rebuild.command.push", &push),
    ))
}

pub fn standing(p: &Project) -> R<Standing> {
    Factory::open(p)?.map_or(Ok(Standing::None), |f| standing_of(&f))
}

fn state_ref(f: &Factory) -> R<Option<String>> {
    Ok(match standing_of(f)? {
        Standing::Here(of) => Some(of),
        _ => None,
    })
}

/// The state branch that the newest line about it with a good seal names. A line with a bad one names none.
pub fn recorded_branch(p: &Project) -> R<Option<String>> {
    let (text, _) = events::whole_text(p, Place::Workspace)?;
    let text = String::from_utf8_lossy(&text);
    let lines = text.lines().filter(|l| l.contains(events::STATE_BRANCH));
    let lines = lines.collect::<Vec<_>>().join("\n");
    let sealed = events::seals_of(p, Place::Workspace, &lines).unwrap_or_default();
    let mut good = sealed.iter().rev().filter(|(_, good)| *good);
    let newest = good.find(|(e, _)| e["kind"] == events::STATE_BRANCH);
    Ok(newest.and_then(|(e, _)| Some(e["branch"].as_str()?.to_string())))
}

/// The branches of the remote whose history is asked about a log.
struct Asked {
    /// The state branch, when the clone holds it.
    state: Option<String>,
    /// The branches where commits wait for a sync of this state branch, and all others. Both are empty once a sealed
    /// line names the state branch, and on a machine that has its state.
    waiting: Vec<String>,
    others: Vec<String>,
}

impl Asked {
    fn of(f: &Factory) -> R<Asked> {
        // A machine that has its state took its state branch from its own work, not from what was pushed.
        let works = !crate::store::machine::is_due(f.p);
        Asked::by(f, works && state_ref(f)?.is_some())
    }

    /// `state_alone` leaves out all but the state branch.
    fn by(f: &Factory, state_alone: bool) -> R<Asked> {
        let state = state_ref(f)?;
        let mut asked = Asked {
            state,
            waiting: Vec::new(),
            others: Vec::new(),
        };
        if state_alone || recorded_branch(f.p)?.is_some() {
            return Ok(asked);
        }
        // Nothing says which branch is the right one, so each that the clone holds is asked.
        let branch = match f.state_branch() {
            Some(b) => Some(b),
            None => f.current_branch()?,
        };
        let waiting = branch.map(|b| format!("/{}/{b}/", factory::WAITING_FOLDER));
        let format = "--format=%(refname) %(symref)";
        for line in f.must(&["for-each-ref", format, "refs/remotes/"])?.lines() {
            let (name, other) = line.split_once(' ').unwrap_or((line, ""));
            if !other.is_empty() || asked.state.as_deref() == Some(name) {
                continue;
            }
            match waiting.as_ref().is_some_and(|w| name.contains(w.as_str())) {
                true => asked.waiting.push(name.to_string()),
                false => asked.others.push(name.to_string()),
            }
        }
        Ok(asked)
    }

    /// Those that hold what is there to stay.
    fn settled(&self) -> Vec<String> {
        self.state.iter().chain(&self.others).cloned().collect()
    }

    fn all(&self) -> Vec<String> {
        let mut all = self.settled();
        all.extend(self.waiting.iter().cloned());
        all
    }

    /// How a version of this commit is not the log here, once it is known where the commit lies.
    fn how(&self, f: &Factory, commit: &str, how: How) -> R<How> {
        let lies_in = |of: &String| -> R<bool> {
            Ok(f.git(&["merge-base", "--is-ancestor", commit, of])?.ok)
        };
        if how != How::Cut && lies_in(&"HEAD".to_string())? {
            return Ok(How::Beside);
        }
        if let Some(true) = self.state.as_ref().map(lies_in).transpose()? {
            return Ok(how);
        }
        for of in &self.waiting {
            // The sync takes those in.
            if lies_in(of)? {
                return Ok(How::Apart);
            }
        }
        // No sync brings anything from another branch.
        Ok(match how {
            How::Cut => How::Cut,
            _ => How::Beside,
        })
    }
}

/// Whether git takes this as the name of a branch. Outside a repository nothing can tell, and nothing uses it.
pub fn is_branch_name(p: &Project, name: &str) -> bool {
    let f = Factory::open(p).ok().flatten();
    f.is_none_or(|f| factory::is_branch_name(&f, name))
}

/// The name of the remote, for a command that is printed.
pub fn remote_name(p: &Project) -> String {
    let find = || {
        Factory::open(p)
            .ok()
            .flatten()
            .and_then(|f| any_remote(&f).ok()?)
    };
    find().unwrap_or_else(|| "origin".to_string())
}

/// Whether the clone holds a branch of the remote that can be asked about the logs.
pub fn any_to_ask(p: &Project) -> R<bool> {
    let Some(f) = Factory::open(p)? else {
        return Ok(false);
    };
    Ok(!Asked::of(&f)?.all().is_empty())
}

/// The commits of the branches that are asked, as far as their lines of the log of `place` were here. A fetch may have
/// brought commits that nobody took in: for such a branch it is the newest commit that the last commit here holds too.
/// When the log begins with all that the branch holds of it, its lines are here all the same.
///
/// A branch that no sync brings in is named as it stands when `was_told`: the "no" to this log named the lines that such
/// branches hold and that the human gives up. Not while the state branch has lines that were not here, because the other one may hold those too.
pub fn commits_known(p: &Project, place: Place, was_told: bool) -> Vec<String> {
    let find = || -> R<Vec<String>> {
        let Some(f) = Factory::open(p)? else {
            return Ok(Vec::new());
        };
        let name = from_top(&f, &place.log_path(p));
        let text = fs::read(place.log_path(p)).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let here = lines(Some(&text));
        let mut out: Vec<String> = Vec::new();
        // A new machine may ask all of them later, so each is looked at.
        let asked = Asked::by(&f, false)?;
        let mut all_is_known = true;
        for of in asked.all() {
            let Some(there) = f.commit_of(&of)? else {
                continue;
            };
            let held = match &name {
                Some(name) => f.blob(&there, name)?,
                None => None,
            };
            let held = lines(held.as_deref());
            let known = match !held.is_empty() && here.starts_with(&held) {
                true => Some(there.clone()),
                false => {
                    let both = f.git(&["merge-base", "HEAD", &there])?;
                    both.ok.then_some(both.stdout)
                }
            };
            let is_whole = known.as_ref() == Some(&there);
            if asked.state.as_ref() == Some(&of) {
                all_is_known = is_whole;
            }
            let known = match was_told && all_is_known && asked.others.contains(&of) {
                true => Some(there),
                false => known,
            };
            out.extend(known.filter(|c| !c.is_empty() && !out.contains(c)));
        }
        Ok(out)
    };
    find().unwrap_or_default()
}

/// The path of a file from the top of the factory's repository.
fn from_top(f: &Factory, path: &Path) -> Option<String> {
    let below = path.strip_prefix(&f.p.root).ok()?;
    Some(format!("{}{}", f.prefix, below.to_string_lossy()))
}

/// The id of the content that a line of `git log --raw` gives a path, `<mode> <mode> <old id> <new id> <what>`. None when
/// the path was deleted, and when what stands there is no file: a submodule or a link is no version of a log.
fn file_in(raw: &str) -> Option<&str> {
    let mut parts = raw.split_whitespace().skip(1);
    let (mode, id) = (parts.next()?, parts.nth(1)?);
    mode.starts_with("100").then_some(id)
}

/// Every version of a file in the history, newest first and each once, as (commit, the id of its content). What is
/// reachable from the commits `but` is left out.
fn versions(f: &Factory, of: &[String], path: &str, but: &[String]) -> R<Vec<(String, String)>> {
    let but: Vec<String> = but.iter().map(|c| format!("^{c}")).collect();
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        "--format=commit %H",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--full-history",
        "-m",
    ];
    if of.is_empty() {
        return Ok(Vec::new());
    }
    args.extend(of.iter().map(String::as_str));
    args.extend(but.iter().map(String::as_str));
    args.extend(["--", path]);
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut commit = "";
    let text = f.must(&args)?;
    for line in text.lines() {
        if let Some(c) = line.strip_prefix("commit ") {
            commit = c;
        } else if let Some(raw) = line.strip_prefix(':') {
            if let Some(id) = file_in(raw).filter(|id| seen.insert(*id)) {
                out.push((commit.to_string(), id.to_string()));
            }
        }
    }
    Ok(out)
}

/// A log as the disk holds it: the closed parts and the open one put together, and where each of them begins.
struct Here {
    text: Vec<u8>,
    starts: Vec<usize>,
}

impl Here {
    fn read(p: &Project, place: Place) -> R<Here> {
        let (text, starts) = events::whole_text(p, place)?;
        Ok(Here::of(&text, &starts))
    }

    /// What stands after the last line break is no line yet: the engine reads up to there, and the next append takes
    /// the rest away. So a log that lost only its last byte lacks its last line.
    fn of(text: &[u8], starts: &[usize]) -> Here {
        let whole = text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let text = &text[..whole];
        let mut here = Here {
            text: Vec::new(),
            starts: Vec::new(),
        };
        let ends = starts.iter().skip(1).copied().chain([text.len()]);
        for (from, to) in starts.iter().zip(ends) {
            here.starts.push(here.text.len());
            here.text.extend(plain(&text[(*from).min(whole)..to]));
        }
        here
    }

    fn first_line(&self, at: usize) -> &[u8] {
        let rest = &self.text[at..];
        rest.split(|b| *b == b'\n').next().unwrap_or(rest)
    }

    /// How many lines of this version are not in the log.
    fn lacks(&self, version: &str) -> usize {
        let ours: BTreeSet<&[u8]> = self.text.split(|b| *b == b'\n').collect();
        let theirs = version.split('\n').filter_map(|l| line_of(l.as_bytes()));
        theirs.filter(|l| !ours.contains(l)).count()
    }

    /// The part of the log that a version with this beginning is held to. An older version begins where the log
    /// began then, and that is where a closed part or the open one begins now.
    fn beginning_at(&self, first: &[u8]) -> Option<&[u8]> {
        let at = self.starts.iter().find(|at| self.first_line(**at) == first);
        at.map(|at| &self.text[*at..])
    }
}

/// A line as it counts: without its end, which git may write in another way in each clone. A blank line is none.
fn line_of(line: &[u8]) -> Option<&[u8]> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    (!line.trim_ascii().is_empty()).then_some(line)
}

/// Whether this is a last line that a killed process left half written. It is no line yet, as for the sync: the next
/// append takes it away.
fn is_torn(line: &[u8]) -> bool {
    !line.ends_with(b"\n")
        && line.starts_with(b"{")
        && serde_json::from_slice::<Value>(line.trim_ascii_end()).is_err()
}

/// A text with its lines as they count, each with one plain end.
fn plain(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    for line in text.split(|b| *b == b'\n').filter_map(line_of) {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// Whether `version` is the beginning of `log`, line by line. The lines of both count as `line_of` says.
fn begins(log: &[u8], version: &[u8]) -> bool {
    let whole = version
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    let version = match is_torn(&version[whole..]) {
        true => &version[..whole],
        false => version,
    };
    plain(log).starts_with(&plain(version))
}

/// The same for a version that is read line by line, so that a long history costs no memory.
fn begins_read(here: &Here, version: &mut dyn BufRead) -> std::io::Result<bool> {
    let mut rest: Option<&[u8]> = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if version.read_until(b'\n', &mut line)? == 0 || is_torn(&line) {
            return Ok(true);
        }
        let Some(line) = line_of(&line) else {
            continue;
        };
        let log = match rest {
            Some(rest) => rest,
            None => match here.beginning_at(line) {
                Some(log) => log,
                None => return Ok(false),
            },
        };
        let after = log.strip_prefix(line).and_then(|r| r.strip_prefix(b"\n"));
        let Some(after) = after else {
            return Ok(false);
        };
        rest = Some(after);
    }
}

/// What the human replaced when they took the log as it stood (`bf head accept`), as the sealed lines say: the last
/// seal of the log before, and the commits of the remote's state branch of then.
fn replaced(lines: &[Value]) -> (Vec<String>, Vec<String>) {
    let lines = lines.iter().filter(|e| e["kind"] == "head.accept");
    let seals = lines.clone().filter_map(|e| e[events::REPLACED].as_str());
    let seals = seals.filter(|s| !s.is_empty()).map(str::to_string);
    (
        seals.collect(),
        lines.flat_map(events::commits_named).collect(),
    )
}

/// Whether `version` is a log that the human replaced: one of its own lines carries a replaced seal, and none says that
/// this seal was replaced. Each version from after that word names the seal too. `reads` gives the lines of a text, each
/// with whether its seal is good: a word that nobody sealed says nothing.
fn was_replaced(
    version: &str,
    seals: &[String],
    reads: impl Fn(&str) -> Vec<(Value, bool)>,
) -> bool {
    // Most lines hold none of the seals, so few are read.
    let holds = |l: &&str| seals.iter().any(|s| l.contains(s.as_str()));
    let lines: Vec<&str> = version.lines().filter(holds).collect();
    let lines = reads(&lines.join("\n"));
    seals.iter().any(|s| {
        let is = |e: &Value, k: &str| e[k].as_str() == Some(s.as_str());
        let named = |e: &Value| e["kind"] == "head.accept" && is(e, events::REPLACED);
        lines.iter().any(|(e, _)| is(e, "h")) && !lines.iter().any(|(e, good)| *good && named(e))
    })
}

/// What a version that is no beginning of the log says of it.
struct Against {
    /// How many of its lines are good and not in the log.
    lacks: usize,
    /// Whether those that are in the log stand there in the same order, each once.
    in_order: bool,
    /// Whether every line of it is good and stands on the one before, from the beginning of a log on.
    whole: bool,
    /// Whether it names every line of the log.
    holds_all: bool,
}

/// The seal that a line had before any join moved it. The caller knows that the line's own seal is good: that seal covers
/// what the line says here.
fn first_seal(e: &Value) -> &str {
    e[events::FIRST_SEAL]
        .as_str()
        .or(e["h"].as_str())
        .unwrap_or("")
}

/// Both sides are lines with whether their seal is good. A bad line says nothing on either side.
fn against(ours: &[(Value, bool)], version: &[(Value, bool)]) -> Against {
    let seal = |e: &Value| e["h"].as_str().unwrap_or("").to_string();
    let here: BTreeMap<&str, usize> = ours
        .iter()
        .enumerate()
        .filter(|(_, (_, good))| *good)
        .map(|(at, (e, _))| (first_seal(e), at))
        .collect();
    let (mut lacks, mut in_order, mut last) = (0, true, None);
    for (e, _) in version.iter().filter(|(_, good)| *good) {
        match here.get(first_seal(e)) {
            Some(at) => {
                in_order &= last.is_none_or(|last| at > last);
                last = Some(at);
            }
            None => lacks += 1,
        }
    }
    let theirs: BTreeSet<String> = version.iter().map(|(e, _)| seal(e)).collect();
    let follows = |two: &[(Value, bool)]| two[1].0["prev"] == two[0].0["h"];
    Against {
        lacks,
        in_order,
        whole: version.iter().all(|(_, good)| *good) && version.windows(2).all(follows),
        holds_all: ours.iter().all(|(e, _)| theirs.contains(&seal(e))),
    }
}

/// The good lines of the logs here that none of these refs holds, each log by its name with their numbers. A line is held
/// by its first seal, and by what it says: a taking gives the lines of a log other seals. Without the key each line counts.
pub fn not_on(f: &Factory, refs: &[String]) -> R<Vec<(String, Vec<usize>)>> {
    let says = |e: &Value| {
        let mut e = e.clone();
        for key in ["h", "prev", "seq", events::FIRST_SEAL, events::PUT_BEFORE] {
            e.as_object_mut().map(|e| e.remove(key));
        }
        e.to_string()
    };
    let mut out = Vec::new();
    let all = crate::store::layout::intents_of(&f.p.root).into_iter();
    let all = all.filter_map(|(s, i)| Some((f.p.clone().with_intent(&s, &i).ok()?, Place::Intent)));
    for (q, place) in std::iter::once((f.p.clone(), Place::Workspace)).chain(all) {
        let Some(name) = from_top(f, &place.log_path(&q)) else {
            continue;
        };
        let read = |text: &str| {
            let plain = |l: &str| (serde_json::from_str(l).unwrap_or_default(), true);
            let lines = text.lines().filter(|l| !l.trim().is_empty());
            events::seals_of(&q, place, text).unwrap_or_else(|| lines.map(plain).collect())
        };
        let (mut held, mut said) = (BTreeSet::new(), BTreeSet::new());
        let mut texts = BTreeSet::new();
        for of in refs {
            let there = f.blob(of, &name)?.unwrap_or_default();
            if texts.insert(there.clone()) {
                for (e, _) in read(&there).iter().filter(|(_, good)| *good) {
                    held.insert(first_seal(e).to_string());
                    said.insert(says(e));
                }
            }
        }
        let here = fs::read(place.log_path(&q)).unwrap_or_default();
        let here = String::from_utf8_lossy(&here).into_owned();
        let lines = here.lines().zip(1..);
        let lines = lines.filter(|(line, _)| !line.trim().is_empty());
        let numbers: Vec<usize> = lines
            .zip(read(&here))
            .filter(|(_, (e, good))| {
                *good && !held.contains(first_seal(e)) && !said.contains(&says(e))
            })
            .map(|((_, number), _)| number)
            .collect();
        if !numbers.is_empty() {
            out.push((name, numbers));
        }
    }
    Ok(out)
}

/// The numbers of the good lines of a version that the log here lacks, as far as `is_new` takes them.
fn lacking_lines(
    version: &str,
    sealed: &[(Value, bool)],
    ours: &[(Value, bool)],
    mut is_new: impl FnMut(&Value) -> bool,
) -> Vec<usize> {
    let good = ours.iter().filter(|(_, good)| *good);
    let here: BTreeSet<&str> = good.map(|(e, _)| first_seal(e)).collect();
    let lines = version.lines().zip(1..);
    let lines = lines.filter(|(line, _)| !line.trim().is_empty());
    let lacking = lines.zip(sealed);
    let lacking = lacking.filter(|(_, (e, good))| *good && !here.contains(first_seal(e)));
    lacking
        .filter(|(_, (e, _))| is_new(e))
        .map(|((_, number), _)| number)
        .collect()
}

fn cut_of(f: &Factory, how: How, more: usize, commit: &str, name: &str) -> Cut {
    let commit = short(f, commit);
    let command = match how {
        How::Beside => show(f, &commit, name),
        _ => restore(f, &commit, name),
    };
    Cut {
        how,
        more,
        command,
        commit,
        given_up: Vec::new(),
    }
}

/// The numbers of the lines of a version that have no good seal, without those that `named` holds already.
fn bad_lines(version: &str, sealed: &[(Value, bool)], named: &mut BTreeSet<String>) -> Vec<usize> {
    let lines = version.lines().zip(1..);
    let lines = lines.filter(|(line, _)| !line.trim().is_empty());
    let bad = lines.zip(sealed).filter(|(_, (_, good))| !good);
    bad.filter(|((line, _), _)| named.insert(line.to_string()))
        .map(|((_, number), _)| number)
        .collect()
}

/// How `version`, which is no beginning of the log here, is not one.
fn how(here: &Here, version: &[u8]) -> How {
    let version = &plain(version);
    let first = version.split(|b| *b == b'\n').next().unwrap_or(version);
    match here.beginning_at(first) {
        Some(log) if begins(version, log) => How::Cut,
        Some(_) => How::Apart,
        // An empty log, or one without its beginning, holds nothing that is lost with it.
        None if here.text.trim_ascii().is_empty() => How::Cut,
        None => How::Other,
    }
}

/// When the look at the history has to be over, for a hook with a limit of its own.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// While it lives, the look at the history ends after this time with a "no".
pub struct Limit;

pub fn limit(time: Duration) -> Limit {
    *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + time);
    Limit
}

impl Drop for Limit {
    fn drop(&mut self) {
        *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn in_time() -> std::io::Result<()> {
    let until = *UNTIL.lock().unwrap_or_else(|e| e.into_inner());
    match until {
        Some(until) if Instant::now() >= until => Err(std::io::ErrorKind::TimedOut.into()),
        _ => Ok(()),
    }
}

/// The first version that is no beginning, by its place in the list, and how many the clone could give up to there.
fn first_that_does_not(
    f: &Factory,
    here: &Here,
    all: &[(String, String)],
) -> R<(Option<usize>, usize)> {
    let ids: String = all.iter().map(|(_, id)| format!("{id}\n")).collect();
    let (mut bad, mut given, mut late) = (None, 0, false);
    // The command ends in an error where the clone lacks a version, and nothing is fetched for it.
    let done = crate::gitx::stream(&f.top, &["cat-file", "--batch"], ids, |out| {
        for i in 0..all.len() {
            late = in_time().is_err();
            let mut head = String::new();
            if late || out.read_line(&mut head)? == 0 || head.trim_end().ends_with(" missing") {
                break;
            }
            let mut parts = head.split_whitespace().skip(1);
            let kind = parts.next().unwrap_or("");
            let size = parts.next().and_then(|n| n.parse().ok());
            let Some(size) = size else { break };
            let mut one = out.take(size);
            // Anybody can give a path the id of something that is no content. It says nothing.
            let good = match kind {
                "blob" => begins_read(here, &mut one)?,
                _ => std::io::copy(&mut one, &mut std::io::sink()).is_ok(),
            };
            given += 1;
            if !good {
                bad = Some(i);
                break;
            }
            // The line that ends the content.
            out.read_line(&mut head)?;
        }
        Ok(())
    });
    if late {
        return Err(from_key("rebuild.refuse.late", &[]));
    }
    done.map(|()| (bad, given))
}

/// How many versions are looked at for one that verifies.
pub const LOOKED_AT: usize = 50;

/// The newest version of a log in the remote's history that `is_good` takes, as its commit and the command that brings
/// it back and its text.
pub fn good_version(
    p: &Project,
    place: Place,
    is_good: impl Fn(&str) -> bool,
) -> R<Option<(String, String, String)>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let (of, Some(name)) = (Asked::of(&f)?.all(), from_top(&f, &place.log_path(p))) else {
        return Ok(None);
    };
    for (commit, id) in versions(&f, &of, &name, &[])?.iter().take(LOOKED_AT) {
        let o = f.git(&["cat-file", "blob", id])?;
        // The output comes without the end of its last line.
        if o.ok && is_good(&format!("{}\n", o.stdout)) {
            let commit = short(&f, commit);
            let command = restore(&f, &commit, &name);
            return Ok(Some((commit, command, o.stdout)));
        }
    }
    Ok(None)
}

/// The versions of a file that a clone without old contents lacks, by the id of their content.
fn lacking(f: &Factory, of: &[String], path: &str) -> R<BTreeSet<String>> {
    let mut args = vec!["rev-list", "--objects", "--missing=print"];
    args.extend(of.iter().map(String::as_str));
    args.extend(["--", path]);
    let text = f.must(&args)?;
    let ids = text.lines().filter_map(|l| l.strip_prefix('?'));
    Ok(ids.map(str::to_string).collect())
}

/// The command that brings the clone to the remote's state branch, when it is only behind it and nothing of the
/// factory was changed here.
pub fn behind(p: &Project) -> R<Option<String>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let Some(of) = state_ref(&f)? else {
        return Ok(None);
    };
    let (Some(here), Some(there)) = (f.commit_of("HEAD")?, f.commit_of(&of)?) else {
        return Ok(None);
    };
    let below = format!("{}factory", f.prefix);
    let clean = f.must(&["status", "--porcelain", "--", &below])?.is_empty();
    if here == there || !clean || !f.git(&["merge-base", "--is-ancestor", &here, &there])?.ok {
        return Ok(None);
    }
    let of = shown_name(of.trim_start_matches("refs/remotes/"));
    let top = shown_dir(&f.top);
    Ok(Some(t(
        "rebuild.command.forward",
        &[("top", &top), ("of", &of)],
    )))
}

/// What the remote's history holds against the log of `place`, or none. A version that has every good line of the log
/// and more, and no bad one, goes first, wherever it lies: bringing it back loses nothing. When a sync would not help
/// either, every good line that is not here is named.
/// `lines` are the lines of that log. Without a copy of the remote's state branch there is no witness (`standing`).
pub fn check(p: &Project, place: Place, lines: &[Value]) -> R<Found> {
    let mut found = look(p, place, lines, None, (false, true))?;
    if let Some(cut) = found.cut.as_mut().filter(|c| c.how == How::Moved) {
        if let Some(of_the_state) = in_the_state_branch(p, place)? {
            *cut = of_the_state;
        }
    }
    Ok(found)
}

/// The version of the state branch, when it is not the older log that somebody put back there: this clone stands on an older
/// one. It comes back here alone. Nothing goes to the remote then, where it may be one that the human took.
fn in_the_state_branch(p: &Project, place: Place) -> R<Option<Cut>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let (Some(of), Some(name)) = (state_ref(&f)?, from_top(&f, &place.log_path(p))) else {
        return Ok(None);
    };
    let Some(text) = f.blob_whole(&format!("{of}:{name}"))? else {
        return Ok(None);
    };
    let there = events::log_from_bytes_with(p, place, text.as_bytes(), None);
    let there = look(p, place, &there.events, Some(&text), (false, true))?;
    if there.cut.is_some_and(|c| c.how == How::Moved) {
        return Ok(None);
    }
    let here = Here::read(p, place)?;
    let more = here.lacks(&text);
    let commit = f.commit_of(&of)?.unwrap_or(of);
    Ok(Some(cut_of(&f, How::Cut, more, &commit, &name)))
}

/// Every good line of the history that the log here lacks, each once, by the version that holds it. Behind a new key no
/// line of the log or of the history has a good seal, so each line counts.
pub fn lost(p: &Project, place: Place, lines: &[Value]) -> R<Vec<LeftOut>> {
    let found = look(p, place, lines, None, (true, true))?;
    let is_ours = |e: &Value| events::good_lines(p, std::slice::from_ref(e)) == 1;
    if found.any_good || lines.first().is_some_and(is_ours) {
        return Ok(found.lost);
    }
    Ok(look(p, place, lines, None, (true, false))?.lost)
}

/// The versions of the log of `place` in the branches that are asked about it, newest first, each by the id of its content.
pub fn versions_of(p: &Project, place: Place) -> R<Vec<String>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Vec::new());
    };
    let Some(name) = from_top(&f, &place.log_path(p)) else {
        return Ok(Vec::new());
    };
    let all = versions(&f, &Asked::of(&f)?.all(), &name, &[])?;
    Ok(all.into_iter().map(|(_, id)| id).collect())
}

/// The command that fetches the older versions of the log of `place` that this clone lacks: it is shallow, or it was made
/// without old contents. None when nothing is lacking, and when the clone has no branch to ask.
pub fn to_fetch(p: &Project, place: Place) -> R<Option<String>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let of = Asked::of(&f)?.all();
    let (Some(name), false) = (from_top(&f, &place.log_path(p)), of.is_empty()) else {
        return Ok(None);
    };
    let key = if f.must(&["rev-parse", "--is-shallow-repository"])? == "true" {
        "rebuild.command.unshallow"
    } else if !lacking(&f, &of, &name)?.is_empty() {
        "rebuild.command.refetch"
    } else {
        return Ok(None);
    };
    let (top, remote) = (shown_dir(&f.top), shown_name(&remote_name(p)));
    Ok(Some(t(key, &[("top", &top), ("remote", &remote)])))
}

/// `whole` looks at every version, also after one that brings the log back. Without `by_seal` each line that can be read
/// counts as a good one. `text` is the log to look at when it is not the one that lies here.
fn look(
    p: &Project,
    place: Place,
    lines: &[Value],
    text: Option<&str>,
    (whole, by_seal): (bool, bool),
) -> R<Found> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Found::default());
    };
    let path = place.log_path(p);
    let (asked, Some(name)) = (Asked::of(&f)?, from_top(&f, &path)) else {
        return Ok(Found::default());
    };
    let of = asked.all();
    let (seals, commits) = replaced(lines);
    let mut but = Vec::new();
    for c in commits {
        if f.commit_of(&c)?.is_some() {
            but.push(c);
        }
    }
    let here = match text {
        Some(text) => Here::of(text.as_bytes(), &[0]),
        None => Here::read(p, place)?,
    };
    let mut all = versions(&f, &of, &name, &but)?;
    let mut found = Found {
        versions: all.len(),
        ..Found::default()
    };
    // Versions that say nothing against the log, as far as the history holds them. Older ones are the beginning of one.
    let mut old: Vec<String> = Vec::new();
    let mut at = 0;
    let mut cut: Option<Cut> = None;
    let mut named: BTreeSet<String> = BTreeSet::new();
    // The good lines that are not here, and what they are known by.
    let mut given_up: Vec<LeftOut> = Vec::new();
    let mut lost: BTreeSet<String> = BTreeSet::new();
    // The seals of the log here, read once and only when a version asks for them.
    let mut ours: Option<Vec<(Value, bool)>> = None;
    let seals_in = |text: &str| {
        let sealed = events::seals_of(p, place, text)?.into_iter();
        let each = sealed.map(|(e, good)| {
            let counts = good || (!by_seal && !e.is_null());
            (e, counts)
        });
        Some(each.collect::<Vec<_>>())
    };
    loop {
        let rest = &all[at..];
        let (bad, given) = first_that_does_not(&f, &here, rest)?;
        found.compared += given;
        let Some(i) = bad else {
            if given < rest.len() {
                // The clone lacks one. The others are looked at all the same.
                let lacks = lacking(&f, &of, &name)?;
                let next = at + given;
                let mut i = 0;
                // The one that git could not give goes in any case, whatever else git says of it.
                all.retain(|(_, id)| {
                    i += 1;
                    i <= next || (i > next + 1 && !lacks.contains(id))
                });
                if next < all.len() {
                    at = next;
                    continue;
                }
            }
            let last = all.last().filter(|_| found.versions > all.len());
            found.from = last.map(|(commit, _)| short(&f, commit));
            break;
        };
        let (commit, id) = &rest[i];
        // With its blank lines, so that the numbers of its lines are the ones a reader sees.
        let version = f.blob_whole(id)?.unwrap_or_default();
        at += i + 1;
        if old.iter().any(|o| begins(o.as_bytes(), version.as_bytes())) {
            continue;
        }
        // Without the key nothing tells a good line from a bad one, so each counts.
        let reads = |text: &str| {
            let plain = |l| (serde_json::from_str(l).unwrap_or_default(), true);
            seals_in(text).unwrap_or_else(|| text.lines().map(plain).collect())
        };
        if was_replaced(&version, &seals, reads) {
            old.push(version);
            continue;
        }
        let sealed = seals_in(&version);
        found.any_good |= sealed.iter().flatten().any(|(_, good)| *good);
        let begins_here = |v: &[(Value, bool)]| {
            let first = version.lines().find_map(|l| line_of(l.as_bytes()));
            v.first().is_some_and(|(e, _)| e["prev"] == "")
                || first.is_some_and(|l| here.beginning_at(l).is_some())
        };
        let says = sealed.as_ref().map(|v| {
            let ours = ours.get_or_insert_with(|| {
                let text = String::from_utf8_lossy(&here.text);
                seals_in(&text).unwrap_or_default()
            });
            let mut says = against(ours, v);
            says.whole &= begins_here(v);
            says
        });
        let bad = bad_lines(&version, sealed.as_deref().unwrap_or_default(), &mut named);
        if !bad.is_empty() {
            found.left_out.push(LeftOut {
                commit: short(&f, commit),
                lines: bad,
            });
        }
        if says.as_ref().is_some_and(|s| s.lacks == 0 && s.in_order) {
            old.push(version);
            continue;
        }
        // Without the key the first one that differs says it.
        let Some((says, sealed)) = says.zip(sealed) else {
            let how = asked.how(&f, commit, how(&here, version.as_bytes()))?;
            let more = here.lacks(&version);
            cut = Some(cut_of(&f, how, more, commit, &name));
            break;
        };
        let is_new = |e: &Value| lost.insert(first_seal(e).to_string());
        let numbers = lacking_lines(
            &version,
            &sealed,
            ours.as_deref().unwrap_or_default(),
            is_new,
        );
        if !numbers.is_empty() {
            given_up.push(LeftOut {
                commit: short(&f, commit),
                lines: numbers,
            });
        }
        let holds_ours = against(&sealed, ours.as_deref().unwrap_or_default());
        let holds_ours = holds_ours.lacks == 0 && holds_ours.in_order;
        let longer = how(&here, version.as_bytes()) == How::Cut;
        if says.whole && holds_ours && says.lacks > 0 {
            // It has every line that is here, and more: bringing it back loses nothing.
            let how = match (asked.how(&f, commit, How::Cut)?, longer) {
                (How::Cut, false) => How::Moved,
                (how, _) => how,
            };
            let mut one = cut_of(&f, how, says.lacks, commit, &name);
            if one.how == How::Moved {
                one.command = back_at_the_remote(&f, &asked, &one.commit, &name)?;
            }
            cut = Some(one);
            if !whole {
                break;
            }
            old.push(version);
            continue;
        }
        let how = match how(&here, version.as_bytes()) {
            _ if says.lacks == 0 => How::Apart,
            _ if !says.whole && says.holds_all => How::Cut,
            // It is no longer version, because the good lines here are not all in it.
            How::Cut => How::Apart,
            other => other,
        };
        let how = asked.how(&f, commit, how)?;
        // A sync comes first, then a version that has to be brought back with its bad lines.
        let rank = |how: &How| match how {
            How::Apart | How::Other => 0,
            How::Cut | How::Moved => 1,
            How::Beside => 2,
        };
        if cut.as_ref().is_none_or(|c| rank(&how) < rank(&c.how)) {
            cut = Some(cut_of(&f, how, says.lacks, commit, &name));
        }
        // What an older one holds that is its beginning is in it too.
        if says.whole {
            old.push(version);
        }
    }
    if let Some(cut) = cut.as_mut().filter(|c| c.how == How::Beside) {
        cut.more = given_up.iter().map(|g| g.lines.len()).sum();
        cut.given_up = given_up.clone();
    }
    found.lost = given_up;
    found.cut = cut;
    Ok(found)
}

/// The logs of the one flow in the remote's state branch that are not here as such: each with the commit and the
/// command that bring it back. `here` are the intents whose logs were read.
pub fn missing(p: &Project, here: &[(String, String)]) -> R<Option<(String, Cut)>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let asked = Asked::of(&f)?;
    let below = format!("{}factory", f.prefix);
    let Some(of) = asked.state.clone() else {
        return missing_in_history(&f, &asked.settled(), &below, here);
    };
    let list = [
        "ls-tree",
        "-r",
        "-z",
        "--name-only",
        "--full-tree",
        &of,
        "--",
        &below,
    ];
    for path in f.list(&list)? {
        let Some((q, place)) = log_at(&f, &path) else {
            continue;
        };
        let known = match place {
            Place::Workspace => fs::metadata(q.workspace_log_path()).is_ok_and(|m| m.len() > 0),
            Place::Intent => here.iter().any(|(s, i)| s == q.space() && i == q.intent()),
        };
        if known {
            continue;
        }
        // A clone without old contents may lack it. A log that is not here counts as missing then too.
        let there = f.blob(&of, &path)?;
        let is_known = there.is_some();
        let there = there.unwrap_or_default();
        let first: Value =
            serde_json::from_str(there.lines().find(|l| !l.trim().is_empty()).unwrap_or(""))
                .unwrap_or_default();
        if !is_known && place.log_path(&q).exists() {
            continue;
        }
        // The log of a run of the old flow is not rebuilt.
        if is_known && place == Place::Intent && first["kind"] != events::INTENT_BEGUN {
            continue;
        }
        // One that begins the same belongs to an intent whose folders are not in the clone.
        let local = fs::read(place.log_path(&q)).unwrap_or_default();
        let begin = |b: &[u8]| {
            b.split(|b| *b == b'\n')
                .find_map(line_of)
                .map(<[u8]>::to_vec)
        };
        if !local.is_empty() && begin(&local) == begin(there.as_bytes()) {
            continue;
        }
        let commit = short(&f, &of);
        let is_empty = local.trim_ascii().is_empty();
        let cut = Cut {
            how: if is_empty { How::Cut } else { How::Other },
            more: there.lines().count(),
            command: restore(&f, &commit, &path),
            commit,
            given_up: Vec::new(),
        };
        return Ok(Some((path, cut)));
    }
    // What only waits for a sync is not missing.
    missing_in_history(&f, &asked.settled(), &below, here)
}

/// The same for a log that the tip of the state branch lacks too, because somebody deleted it, emptied it or put
/// something else in its place. A version counts only with a good beginning, so nobody without the key can make a log missing.
fn missing_in_history(
    f: &Factory,
    of: &[String],
    below: &str,
    here: &[(String, String)],
) -> R<Option<(String, Cut)>> {
    for (path, versions) in logs_in_history(f, of, below)? {
        let Some((q, place)) = log_at(f, &path) else {
            continue;
        };
        let is_here = here.iter().any(|(s, i)| s == q.space() && i == q.intent());
        if place != Place::Intent || is_here {
            continue;
        }
        let path_here = place.log_path(&q);
        let is_light = crate::hook::shape::of_log(&path_here) == Shape::Light;
        let local = fs::read(&path_here).unwrap_or_default();
        let first_here = local.split(|b| *b == b'\n').find_map(line_of);
        // The newest version that verifies as a whole, or else the newest one that begins well.
        let mut found: Option<(String, usize)> = None;
        for (commit, id) in versions {
            in_time().map_err(|_| from_key("rebuild.refuse.late", &[]))?;
            let Some(text) = f.blob_whole(&id)? else {
                continue;
            };
            // One that would not be read as the log of an intent brings nothing back.
            let is_blank_first = text.starts_with(char::is_whitespace);
            if is_blank_first && crate::hook::shape::of_text(text.as_bytes()) == Shape::Old {
                continue;
            }
            let sealed = events::seals_of(&q, place, &text).unwrap_or_default();
            let Some((first, true)) = sealed.first() else {
                continue;
            };
            // The log of a run of the old flow is not rebuilt. One that begins the same here belongs to an intent whose
            // folders are not in the clone.
            let begins = text.split('\n').find_map(|l| line_of(l.as_bytes()));
            if first["kind"] != events::INTENT_BEGUN || (is_light && begins == first_here) {
                found = None;
                break;
            }
            let log = events::log_from_bytes_with(&q, place, text.as_bytes(), None);
            if log.chain_ok {
                found = Some((commit, sealed.len()));
                break;
            }
            found.get_or_insert((commit, sealed.len()));
        }
        if let Some((commit, more)) = found {
            let commit = short(f, &commit);
            let cut = Cut {
                how: How::Cut,
                more,
                command: restore(f, &commit, &path),
                commit,
                given_up: Vec::new(),
            };
            return Ok(Some((path, cut)));
        }
    }
    Ok(None)
}

/// The versions of a file, newest first and each once, as (commit, the id of its content).
type Versions = Vec<(String, String)>;

/// Every path below a folder that was the log of an intent in some commit, with its versions.
fn logs_in_history(f: &Factory, of: &[String], below: &str) -> R<BTreeMap<String, Versions>> {
    if of.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        "-z",
        "--format=commit %H",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--full-history",
        "-m",
    ];
    args.extend(of.iter().map(String::as_str));
    args.extend(["--", below]);
    let mut out: BTreeMap<String, Versions> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut commit = String::new();
    let parts = f.list(&args)?;
    let mut parts = parts.iter().map(|part| part.trim_start_matches('\n'));
    while let Some(part) = parts.next() {
        if let Some(c) = part.strip_prefix("commit ") {
            commit = c.to_string();
        } else if let Some(raw) = part.strip_prefix(':') {
            let path = parts.next().unwrap_or("");
            let id = file_in(raw).filter(|_| path.ends_with("log/events.jsonl"));
            if let Some(id) = id.filter(|id| seen.insert((path.to_string(), id.to_string()))) {
                let all = out.entry(path.to_string()).or_default();
                all.push((commit.clone(), id.to_string()));
            }
        }
    }
    Ok(out)
}

fn short(f: &Factory, commit: &str) -> String {
    f.must(&["rev-parse", "--short", commit])
        .unwrap_or_else(|_| commit.to_string())
}

fn restore(f: &Factory, commit: &str, name: &str) -> String {
    command_on(f, "rebuild.command.restore", commit, name)
}

/// The commands that bring a version back here and at the remote. The commit for the remote is made on the remote's own
/// branch, in a working copy that goes again, so no commit of this clone goes along and nothing here is switched.
fn back_at_the_remote(f: &Factory, asked: &Asked, commit: &str, name: &str) -> R<String> {
    let state = asked.state.as_deref().unwrap_or("");
    let to = state
        .strip_prefix("refs/remotes/")
        .and_then(|s| s.split_once('/'));
    let Some((remote, branch)) = to else {
        return Ok(restore(f, commit, name));
    };
    let common = f.must(&["rev-parse", "--git-common-dir"])?;
    let copy = f.top.join(common).join(format!("bf-back-{commit}"));
    let there = f.commit_of(state)?.unwrap_or_default();
    let of = [
        ("restore", restore(f, commit, name)),
        ("top", shown_dir(&f.top)),
        ("copy", shown_dir(&copy)),
        ("there", there),
        ("commit", commit.to_string()),
        ("name", shown_dir(name.as_ref())),
        ("remote", shown_name(remote)),
        ("branch", shown_name(branch)),
    ];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    let back = t("rebuild.command.back", &of);
    // One that a stopped try left behind is in the way.
    Ok(match copy.exists() {
        true => [t("rebuild.command.back_again", &of), back].join(" && "),
        false => back,
    })
}

/// The command that prints the file as `commit` holds it.
fn show(f: &Factory, commit: &str, name: &str) -> String {
    command_on(f, "rebuild.command.show", commit, name)
}

fn command_on(f: &Factory, key: &str, commit: &str, name: &str) -> String {
    let (top, name) = (shown_dir(&f.top), shown_dir(name.as_ref()));
    t(key, &[("top", &top), ("commit", commit), ("name", &name)])
}

/// The git command that brings the file back as `commit` holds it.
pub fn restore_command(p: &Project, commit: &str, path: &Path) -> String {
    let f = Factory::open(p).ok().flatten();
    f.and_then(|f| Some(restore(&f, commit, &from_top(&f, path)?)))
        .unwrap_or_default()
}

/// The commit the clone stands on, short.
pub fn commit_here(p: &Project) -> Option<String> {
    let f = Factory::open(p).ok().flatten()?;
    f.commit_of("HEAD").ok().flatten().map(|c| short(&f, &c))
}

/// How far back the witness reaches in this clone.
pub fn reach(p: &Project) -> Reach {
    let look = || -> R<Reach> {
        let Some(f) = Factory::open(p)? else {
            return Ok(Reach::Nothing);
        };
        let Some(of) = state_ref(&f)? else {
            return Ok(Reach::Nothing);
        };
        if f.must(&["rev-parse", "--is-shallow-repository"])? != "true" {
            return Ok(Reach::Whole);
        }
        let ends = f.must(&["rev-list", "--max-parents=0", &of])?;
        let end = ends.lines().last().unwrap_or("");
        Ok(Reach::From(short(&f, end)))
    };
    look().unwrap_or(Reach::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_a_beginning_only_at_the_end_of_a_line() {
        let log = "{\"seq\":1}\n{\"seq\":2}\n{\"seq\":21}\n";
        let both = |log: &str, version: &str| {
            let text: Vec<u8> = log.into();
            let here = Here::of(&text, &[0]);
            let read = begins_read(&here, &mut version.as_bytes()).unwrap();
            assert_eq!(
                read,
                begins(log.as_bytes(), version.as_bytes()),
                "{version}"
            );
            read
        };
        assert!(both(log, "{\"seq\":1}"));
        assert!(both(log, "{\"seq\":1}\n{\"seq\":2}\n"));
        assert!(both(log, ""));
        assert!(both(log, log));
        // The end of a line may differ from clone to clone, and a blank line says nothing.
        let other = log.replace('\n', "\r\n");
        assert!(both(&other, log) && both(log, &other));
        assert!(both(log, &log.replacen('\n', "\n\n", 1)));
        assert!(both(&log.replacen('\n', "\r\n\r\n", 1), log));
        // Half a line that a killed process left is none, and any other line has to be the same.
        assert!(both(log, "{\"seq\":1}\n{\"seq\":2"));
        assert!(!both(log, "{\"seq\":1}\n{\"seq\":3}"));
        assert!(!both(log, "{\"seq\":2}"));
        assert!(!both("{\"seq\":1}\n", log));
    }

    #[test]
    fn a_version_from_before_a_log_was_split_is_held_to_the_part_it_became() {
        let text: Vec<u8> = b"a\nb\nc\nd\n".to_vec();
        let here = Here::of(&text, &[0, 4]);
        let is = |v: &str| begins_read(&here, &mut v.as_bytes()).unwrap();
        assert!(is("a\nb\n") && is("a\nb\nc\n") && is("c\nd\n"));
        assert!(!is("b\nc\n") && !is("c\nx\n"));
    }

    #[test]
    fn only_a_log_whose_own_seal_was_replaced_is_from_before() {
        let seals = ["s2".to_string()];
        let reads = |good: bool| {
            move |text: &str| -> Vec<(Value, bool)> {
                let lines = text.lines();
                lines
                    .map(|l| (serde_json::from_str(l).unwrap(), good))
                    .collect()
            }
        };
        let was_replaced = |v: &str, s: &[String]| super::was_replaced(v, s, reads(true));
        let old = "{\"seq\":1,\"h\":\"s1\"}\n{\"seq\":2,\"h\":\"s2\"}\n";
        assert!(was_replaced(old, &seals));
        assert!(!was_replaced("{\"seq\":1,\"h\":\"s1\"}\n", &seals));
        // From after the word: the line of the word names the seal, and other words may too.
        let word = "{\"seq\":3,\"h\":\"n3\",\"kind\":\"head.accept\",\"replaced\":\"s2\"}\n";
        let new = format!(
            "{{\"seq\":1,\"h\":\"n1\"}}\n{word}{{\"seq\":4,\"h\":\"n4\",\"text\":\"s2\"}}\n"
        );
        assert!(!was_replaced(&new, &seals));
        assert!(!was_replaced(&format!("{old}{word}"), &seals));
        assert!(!was_replaced(
            "{\"seq\":1,\"h\":\"n1\",\"text\":\"s2\"}\n",
            &seals
        ));
        assert!(!was_replaced(old, &[]));
        // Such a word that nobody sealed says nothing.
        assert!(super::was_replaced(
            &format!("{old}{word}"),
            &seals,
            reads(false)
        ));
    }

    #[test]
    fn a_version_speaks_only_with_its_good_lines() {
        let line = |h: &str, prev: &str| serde_json::json!({"h": h, "prev": prev});
        let log = [(line("1", ""), true), (line("2", "1"), true)];
        let of = |version: &[(&str, &str, bool)]| {
            let lines = version.iter().map(|(h, prev, good)| (line(h, prev), *good));
            let a = against(&log, &lines.collect::<Vec<_>>());
            (a.lacks, a.whole, a.holds_all)
        };
        let (one, two, three) = (("1", "", true), ("2", "1", true), ("3", "2", true));
        assert_eq!(of(&[one, two]), (0, true, true));
        assert_eq!(of(&[one, two, ("x", "2", false)]), (0, false, true));
        assert_eq!(of(&[one, ("x", "1", false), two, three]), (1, false, true));
        assert_eq!(of(&[one, ("2", "1", false), three]), (1, false, true));
        assert_eq!(of(&[one, two, three]), (1, true, true));
        assert_eq!(of(&[one, three]), (1, false, false));
        assert_eq!(of(&[]), (0, true, false));
    }

    #[test]
    fn a_moved_line_is_held_only_by_the_good_line_it_became() {
        let line = |h: &str, first: Option<&str>| match first {
            Some(first) => serde_json::json!({"h": h, "first_h": first}),
            None => serde_json::json!({"h": h}),
        };
        let lacks = |log: &[(Value, bool)], version: &[(Value, bool)]| against(log, version).lacks;
        let before = [(line("1", None), true), (line("old", None), true)];
        let one = (line("1", None), true);
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), true)], &before),
            0
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), false)], &before),
            1
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("other")), true)], &before),
            1
        );
        assert_eq!(lacks(&[one.clone(), (line("new", None), true)], &before), 1);
        // Joined twice: both name the same first seal. A bad line of the older version says nothing.
        let between = [one.clone(), (line("x", Some("old")), true)];
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), true)], &between),
            0
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("else")), true)], &between),
            1
        );
        assert_eq!(lacks(&[one], &[(line("x", Some("old")), false)]), 0);
    }

    #[test]
    fn the_good_lines_of_a_version_stand_in_the_order_of_the_log() {
        let of = |seals: &[&str]| -> Vec<(Value, bool)> {
            let line = |h: &&str| (serde_json::json!({ "h": h }), true);
            seals.iter().map(line).collect()
        };
        let in_order =
            |version: &[&str]| against(&of(&["1", "2", "3", "4"]), &of(version)).in_order;
        assert!(in_order(&["1", "2"]) && in_order(&["1", "3"]) && in_order(&["2", "4"]));
        assert!(!in_order(&["2", "1"]) && !in_order(&["1", "3", "2", "4"]));
        assert!(!in_order(&["1", "1"]) && !in_order(&["1", "2", "3", "3"]));
    }

    #[test]
    fn a_cut_log_is_told_from_one_with_lines_of_its_own() {
        let of = |text: &str, version: &str| {
            let text: Vec<u8> = text.into();
            let here = Here::of(&text, &[0]);
            how(&here, version.as_bytes())
        };
        assert_eq!(of("a\nb\n", "a\nb\nc\n"), How::Cut);
        assert_eq!(of("a\nx\n", "a\nb\nc\n"), How::Apart);
        assert_eq!(of("", "a\nb\n"), How::Cut);
        assert_eq!(of("x\nb\n", "a\nb\n"), How::Other);
    }
}
