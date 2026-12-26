//! The witness of a log: the history of the remote's state branch as this clone holds it. A log only grows, so every
//! version of it there is the beginning of the log here. A state folder that is made again from the logs has nothing
//! else that could tell a log that was cut. Nothing here reaches the remote.
//!
//! Anybody who may push can write a line into a version of a log, and the history keeps it for good. So a version speaks
//! against the log here only with a line that this key sealed for it. What a line is known by is its first seal: the one
//! it had before any join moved it. Each good line of an older version is one of the good lines here, in the same order,
//! and other lines may stand between them.

mod asked;
mod commands;
mod lines;
mod look;
mod missing;

use crate::events;
use crate::events::Place;
use crate::project::factory::{any_remote, pushed_to, shown_dir, shown_name, Factory};
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
pub use asked::{any_to_ask, commits_known, is_branch_name, remote_name, remote_to_push};
use asked::{from_top, lacking, versions, Asked};
pub use commands::{commit_here, restore_command};
use commands::{cut_of, restore, short};
use lines::{first_seal, Here};
use look::look;
pub use look::{limit, Limit};
pub use missing::missing;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;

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
    let push_to = match pushed_to(f, &branch)? {
        Some(remote) => shown_name(&remote),
        None => shown_name(&t("rebuild.command.open_remote", &[])),
    };
    let push = [
        ("top", top.as_str()),
        ("remote", &push_to),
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
