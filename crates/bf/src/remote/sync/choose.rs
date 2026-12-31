//! Which branch carries the factory's state when the configuration does not say it: the newest sealed line that names one,
//! then the branch of the remote that holds this factory's own log, then the first branch of the remote. The remote is asked,
//! because a clone may hold one branch alone. Where that leaves a choice, it is a "no" that offers each way with its command,
//! and nobody has to know a name.

use super::report::Ask;
use crate::events::{self, Place};
use crate::log::lines::{lines, seals};
use crate::log::place::log_at;
use crate::refusal::{from_key, refuse_owned, Fail, R};
pub(super) use crate::remote::apart::OWN_BRANCH;
use crate::remote::own::Own;
use crate::remote::{
    apart, is_branch_name, leave, notice, remotes, shown_dir, shown_name, waiting, Factory,
    Upstream,
};
use crate::store::{layout, Project};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// The branch that a sync takes, and why.
#[derive(Clone, Debug, Default)]
pub struct Choice {
    /// Its name in this clone, and the one on the remote.
    pub branch: String,
    pub there: String,
    pub remote: String,
    /// Why, in words. Empty when the configuration names it and only the remote was open.
    pub why: String,
    /// The configuration does not name it yet.
    pub naming: bool,
    /// No branch of the remote holds this factory's state: the branches that it may begin on, in their order.
    pub begins: Vec<String>,
    /// The remote has no branch at all.
    pub is_empty: bool,
    /// It is the remote of a workspace, and its first branch holds code: others read it, and only the records go there.
    pub is_shared: bool,
    /// This branch of the remote holds state of this factory, and whether any branch does.
    pub is_there: bool,
    pub is_held: bool,
    /// The branches that held the state before and have no line that would be missing. They are told where it went.
    pub olds: Vec<String>,
    /// The branch before when it lies on another remote, and that remote.
    pub left_on: Option<(String, String)>,
    /// Somebody asked for this one, so a sealed line about another one does not speak against it.
    pub is_asked_for: bool,
    /// The branches of the remote that hold another factory in this folder.
    pub others: Vec<String>,
    /// The branches of the remote that the commit which is checked out stands on, the nearest first, but its first one.
    pub under_head: Vec<String>,
}

/// What was found out about the branch.
pub enum Found {
    /// The configuration names it, and nothing else is open.
    Named,
    Picked(Box<Choice>),
    /// There is no remote, so there is nothing to look for.
    NoRemote,
    /// The clone knows no branch of this remote. Only a look says this: a sync asks.
    Unasked(String),
}

/// The project as it is once the configuration names this branch.
pub fn named(p: &Project, branch: &str) -> Project {
    let mut p = p.clone();
    p.config.state_branch = branch.to_string();
    p
}

/// A branch of a remote that holds logs of this factory.
struct Holder {
    name: String,
    commit: String,
    /// The branch itself is not there: only commits wait for it.
    is_absent: bool,
    /// The first seals of the lines of each log, by its path. The lines that wait for the branch count as its own.
    logs: BTreeMap<String, BTreeSet<String>>,
}

impl Look {
    /// Whether the remote has no branch but those that wait for one.
    fn is_empty(&self) -> bool {
        self.heads.keys().all(|name| waits_for(name).is_some())
    }

    fn holder(&self, name: &str) -> Option<&Holder> {
        self.holders.iter().find(|h| h.name == name)
    }
}

impl Holder {
    fn contains(&self, other: &Holder) -> bool {
        let has = |(path, lines): (&String, &BTreeSet<String>)| {
            lines.is_empty() || self.logs.get(path).is_some_and(|all| lines.is_subset(all))
        };
        other.logs.iter().all(has)
    }

    fn count(&self) -> usize {
        self.logs.values().map(BTreeSet::len).sum()
    }
}

/// What a remote has, asked now or as of the last fetch.
struct Look {
    remote: String,
    first: Option<String>,
    /// Every branch with its commit.
    heads: BTreeMap<String, String>,
    holders: Vec<Holder>,
    /// Why git could not reach it.
    away: Option<String>,
}

/// The commits of the branches as `ls-remote --symref` prints them, and the first branch.
fn listed(said: &str) -> (Option<String>, BTreeMap<String, String>) {
    let mut first = None;
    let mut heads = BTreeMap::new();
    for (left, name) in said.lines().filter_map(|l| l.split_once('\t')) {
        if let Some(to) = left.strip_prefix("ref: refs/heads/") {
            if name == "HEAD" {
                first = Some(to.to_string());
            }
        } else if let Some(name) = name.strip_prefix("refs/heads/") {
            heads.insert(name.to_string(), left.to_string());
        }
    }
    (first, heads)
}

/// The same as this clone knows it.
fn known(f: &Factory, remote: &str) -> R<(Option<String>, BTreeMap<String, String>)> {
    let below = format!("refs/remotes/{remote}/");
    let rows = f.must(&["for-each-ref", "--format=%(objectname) %(refname)", &below])?;
    let one = |row: &str| {
        let (commit, name) = row.split_once(' ')?;
        let name = name.strip_prefix(&below).filter(|name| *name != "HEAD")?;
        Some((name.to_string(), commit.to_string()))
    };
    let first = f.git(&["symbolic-ref", "--quiet", &format!("{below}HEAD")])?;
    let first = first.stdout.strip_prefix(&below).map(str::to_string);
    Ok((first, rows.lines().filter_map(one).collect()))
}

/// The state branch that a waiting branch waits for.
fn waits_for(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(waiting::FOLDER)?.strip_prefix('/')?;
    rest.rsplit_once('/').map(|(branch, _)| branch)
}

/// The id of the project that the configuration of a commit names. None when it holds no factory.
pub(super) fn project_in(f: &Factory, commit: &str) -> R<Option<String>> {
    let Some(text) = f.blob(commit, &f.config_path())? else {
        return Ok(None);
    };
    let config: Option<toml::Value> = toml::from_str(&text).ok();
    let id = config.and_then(|c| Some(c.get("project_id")?.as_str()?.to_string()));
    Ok(Some(id.unwrap_or_default()))
}

/// Add the logs of a commit when they are this factory's own.
fn add_logs(f: &Factory, commit: &str, logs: &mut BTreeMap<String, BTreeSet<String>>) -> R<()> {
    if project_in(f, commit)?.as_ref() != Some(&f.p.config.project_id) {
        return Ok(());
    }
    let below = format!("{}factory", f.prefix);
    let words = [
        "ls-tree",
        "-r",
        "-z",
        "--name-only",
        "--full-tree",
        commit,
        &below,
    ];
    for path in f.list(&words)? {
        let Some((p, place)) = log_at(f, &path) else {
            continue;
        };
        let text = f
            .blob_whole(&format!("{commit}:{path}"))?
            .unwrap_or_default();
        logs.entry(path)
            .or_default()
            .extend(own_lines(&p, place, &text));
    }
    Ok(())
}

/// The lines of a log by their first seal. On a machine with the key only the lines that it sealed count, when there are any:
/// whoever may push can write another one.
fn own_lines(p: &Project, place: Place, text: &str) -> BTreeSet<String> {
    let sealed = events::seals_of(p, place, text).unwrap_or_default();
    let good: Vec<String> = sealed
        .iter()
        .filter(|(_, good)| *good)
        .map(|(line, _)| line.to_string())
        .collect();
    match good.is_empty() {
        true => seals(Some(text)),
        false => seals(Some(&good.join("\n"))),
    }
}

/// Look at a remote. A sync asks it and fetches the branches that count; a look goes by the last fetch. `also` is a branch
/// that counts beside them.
fn look_at(f: &Factory, remote: &str, may_ask: bool, also: &[String]) -> R<Look> {
    let mut look = Look {
        remote: remote.to_string(),
        first: None,
        heads: BTreeMap::new(),
        holders: Vec::new(),
        away: None,
    };
    let _may = may_ask.then(crate::gitx::may_fetch);
    (look.first, look.heads) = match may_ask {
        true => {
            let words = ["ls-remote", "--symref", remote, "HEAD", "refs/heads/*"];
            let seen = f.git_remote(&words)?;
            if !seen.ok {
                look.away = Some(seen.stderr);
                return Ok(look);
            }
            listed(&seen.stdout)
        }
        false => known(f, remote)?,
    };
    // A remote can name a branch as its first that is not there.
    let usual = Some(f.p.config.main_branch.clone());
    look.first = [look.first.take(), usual]
        .into_iter()
        .flatten()
        .find(|name| look.heads.contains_key(name));
    let waits: Vec<String> = look
        .heads
        .keys()
        .filter(|n| waits_for(n).is_some())
        .cloned()
        .collect();
    let mut names: Vec<String> = look.first.iter().cloned().collect();
    names.push(OWN_BRANCH.to_string());
    names.extend(also.iter().cloned());
    names.extend(
        waits
            .iter()
            .filter_map(|n| waits_for(n))
            .map(str::to_string),
    );
    let mut seen = BTreeSet::new();
    let is_waited_for = |name: &String| waits.iter().any(|w| waits_for(w) == Some(name));
    names.retain(|name| {
        (look.heads.contains_key(name) || is_waited_for(name)) && seen.insert(name.clone())
    });
    let there: Vec<&String> = names
        .iter()
        .filter(|n| look.heads.contains_key(*n))
        .collect();
    if may_ask && !names.is_empty() {
        let spec = |name: &String| format!("+refs/heads/{name}:refs/remotes/{remote}/{name}");
        let specs: Vec<String> = there.into_iter().chain(&waits).map(spec).collect();
        let mut words = vec!["fetch", "--quiet", remote];
        words.extend(specs.iter().map(String::as_str));
        let got = f.git_remote(&words)?;
        if !got.ok {
            look.away = Some(got.stderr);
            return Ok(look);
        }
    }
    for name in names {
        let at = |name: &str| f.commit_of(&format!("refs/remotes/{remote}/{name}"));
        let is_absent = !look.heads.contains_key(&name);
        let mut commits: Vec<String> = match is_absent {
            true => Vec::new(),
            false => at(&name)?.into_iter().collect(),
        };
        for wait in waits.iter().filter(|w| waits_for(w) == Some(&name)) {
            commits.extend(at(wait)?);
        }
        let mut logs = BTreeMap::new();
        for commit in &commits {
            add_logs(f, commit, &mut logs)?;
        }
        let Some(commit) = commits.into_iter().next() else {
            continue;
        };
        if logs.values().any(|lines| !lines.is_empty()) {
            look.holders.push(Holder {
                name,
                commit,
                is_absent,
                logs,
            });
        }
    }
    Ok(look)
}

/// Whether this branch of the remote holds state of this factory, asked now or as of the last fetch, and whether any does. A remote that cannot be
/// reached counts as one that does: the sync then says that by itself.
pub(super) fn holds_state(
    f: &Factory,
    remote: &str,
    branch: &str,
    may_ask: bool,
) -> R<(bool, bool)> {
    let look = look_at(f, remote, may_ask, &[branch.to_string()])?;
    let is_away = look.away.is_some();
    Ok((
        is_away || look.holder(branch).is_some(),
        is_away || !look.holders.is_empty(),
    ))
}

/// The command of one choice of a pick: what was asked for, with this branch or remote in it.
fn command(ask: &Ask, branch: Option<&str>, remote: Option<&str>) -> String {
    let own = |now: Option<&str>, was: &Option<String>| now.map(str::to_string).or(was.clone());
    let ask = Ask {
        waiting: ask.waiting,
        solved: None,
        state_branch: own(branch, &ask.state_branch),
        on_remote: own(remote, &ask.on_remote),
    };
    t("sync.pick.command", &[("more", &ask.more())])
}

/// The "no" while it is open which remote holds the state: one may be a fork, and a sync guesses none.
fn which_remote(looks: &[Look], ask: &Ask) -> Fail {
    let mut steps = vec![t("sync.pick.ask", &[])];
    for look in looks {
        let what = match &look.away {
            Some(why) => t(
                "sync.pick.remote.away",
                &[("remote", &look.remote), ("why", why)],
            ),
            None if look.holders.is_empty() => t("sync.pick.remote.none", &[]),
            None => {
                let n: usize = look.holders.iter().map(Holder::count).max().unwrap_or(0);
                t("sync.pick.remote.holds", &[("n", &n.to_string())])
            }
        };
        let of = [
            ("name", look.remote.as_str()),
            ("what", &what),
            ("command", &command(ask, None, Some(&look.remote))),
        ];
        steps.push(t("sync.pick.one", &of));
    }
    let names: Vec<&str> = looks.iter().map(|l| l.remote.as_str()).collect();
    refuse_owned(
        t("sync.pick.refused", &[]),
        t(
            "sync.pick.remote.because",
            &[("remotes", &names.join(", "))],
        ),
        steps,
        t("sync.pick.worked_when", &[]),
    )
}

/// A branch as one choice of a pick: what it holds, and the command that takes it.
fn one_branch(f: &Factory, holder: &Holder, ask: &Ask) -> R<String> {
    let last = f.must(&["log", "-1", "--format=%cs, %s", &holder.commit])?;
    let mut intents = Vec::new();
    for (path, lines) in &holder.logs {
        match log_at(f, path) {
            Some((p, Place::Intent)) if !lines.is_empty() => intents.push(Place::Intent.show(&p)),
            _ => {}
        }
    }
    let intents = match intents.is_empty() {
        true => t("sync.commits.none", &[]),
        false => intents.join(", "),
    };
    let what = [
        ("last", last.as_str()),
        ("n", &holder.count().to_string()),
        ("intents", &intents),
    ];
    let of = [
        ("name", holder.name.as_str()),
        ("what", &t("sync.pick.branch.what", &what)),
        ("command", &command(ask, Some(&holder.name), None)),
    ];
    Ok(t("sync.pick.one", &of))
}

/// The "no" while two branches each hold lines that the other lacks.
fn which_branch(f: &Factory, look: &Look, ask: &Ask) -> R<Fail> {
    let mut steps = vec![t("sync.pick.ask", &[])];
    for holder in &look.holders {
        steps.push(one_branch(f, holder, ask)?);
    }
    steps.push(t("sync.pick.branch.rest", &[]));
    let names: Vec<&str> = look.holders.iter().map(|h| h.name.as_str()).collect();
    let of = [
        ("remote", look.remote.as_str()),
        ("branches", &names.join(", ")),
    ];
    Ok(refuse_owned(
        t("sync.pick.refused", &[]),
        t("sync.pick.branch.because", &of),
        steps,
        t("sync.pick.worked_when", &[]),
    ))
}

/// The one remote that counts: the only one there is, or the only one that holds this factory's log.
fn one_remote(mut looks: Vec<Look>, ask: &Ask) -> R<Look> {
    if looks.len() == 1 {
        let look = looks.remove(0);
        if let Some(why) = &look.away {
            let of = [("remote", look.remote.as_str()), ("why", why)];
            return Err(from_key("sync.refuse.fetch", &of));
        }
        return Ok(look);
    }
    let holding = looks.iter().filter(|l| !l.holders.is_empty()).count();
    if holding != 1 || looks.iter().any(|l| l.away.is_some()) {
        return Err(which_remote(&looks, ask));
    }
    let at = looks.iter().position(|l| !l.holders.is_empty());
    Ok(looks.remove(at.unwrap_or(0)))
}

/// The lines of a branch, by its log, that are neither here nor on the branch `to`.
fn missing<'a>(f: &Factory, look: &Look, from: &'a Holder, to: &str) -> Option<(&'a str, usize)> {
    let new = look.holder(to);
    from.logs.iter().find_map(|(path, there)| {
        let here = std::fs::read(f.top.join(path)).unwrap_or_default();
        let here = seals(Some(&String::from_utf8_lossy(&here)));
        let there = there.difference(&here);
        let new = new.and_then(|h| h.logs.get(path));
        let n = there
            .filter(|line| !new.is_some_and(|new| new.contains(*line)))
            .count();
        (n > 0).then_some((path.as_str(), n))
    })
}

/// The state moves to another branch only from a machine that has every line of the branch before.
fn guard_move(f: &Factory, look: &Look, from: &str, to: &str) -> R<()> {
    let Some(holder) = look.holder(from) else {
        return Ok(());
    };
    let Some((path, n)) = missing(f, look, holder, to) else {
        return Ok(());
    };
    let n = n.to_string();
    let of = [("from", from), ("to", to), ("path", path), ("n", &n)];
    Err(from_key("sync.refuse.move_behind", &of))
}

/// The branch that the newest line about it names on a machine without the key, which cannot check its seal.
fn unchecked_branch(p: &Project) -> Option<String> {
    let text = std::fs::read_to_string(layout::workspace_log(&p.root)).unwrap_or_default();
    let mut lines = text
        .lines()
        .rev()
        .filter(|l| l.contains(events::STATE_BRANCH));
    lines.find_map(|l| {
        let line: serde_json::Value = serde_json::from_str(l).ok()?;
        let is_it = line["kind"] == events::STATE_BRANCH;
        is_it.then(|| line["branch"].as_str().map(str::to_string))?
    })
}

/// The branches that the lines of the workspace log in a commit named for the state, the oldest first. With the key only the
/// lines that it sealed count.
pub(super) fn said_in(f: &Factory, commit: &str) -> R<Vec<String>> {
    let spec = format!("{commit}:{}", waiting::workspace_path(f));
    let text = f.blob_whole(&spec)?.unwrap_or_default();
    let own: Vec<&str> = text
        .lines()
        .filter(|l| l.contains(events::STATE_BRANCH))
        .collect();
    let own = own.join("\n");
    let plain = |l: &str| (serde_json::from_str(l).unwrap_or_default(), true);
    let all: Vec<(serde_json::Value, bool)> = events::seals_of(f.p, Place::Workspace, &own)
        .unwrap_or_else(|| own.lines().map(plain).collect());
    let good = all
        .iter()
        .filter(|(line, good)| *good && line["kind"] == events::STATE_BRANCH);
    Ok(good
        .filter_map(|(line, _)| line["branch"].as_str().map(str::to_string))
        .collect())
}

/// Every branch of the remote with this factory in this folder, but `new` and the first one. The state can lie on any of
/// them, and a second one beside it would part the log. Gives the branches that hold another factory: nothing here can go on
/// one, so they are no choice. `is_named` when something here names `new`.
fn guard_elsewhere(
    f: &Factory,
    look: &Look,
    (new, is_named): (&str, bool),
    may_ask: bool,
    ask: &Ask,
) -> R<Vec<String>> {
    let remote = look.remote.as_str();
    let mut names: Vec<&String> = look
        .heads
        .keys()
        .filter(|n| waits_for(n).is_none())
        .collect();
    names.retain(|name| *name != new && look.first.as_ref() != Some(name));
    if names.is_empty() {
        return Ok(Vec::new());
    }
    if may_ask {
        let specs = names.iter();
        let specs = specs.map(|n| format!("+refs/heads/{n}:refs/remotes/{remote}/{n}"));
        let specs: Vec<String> = specs.collect();
        let mut words = vec!["fetch", "--quiet", "--no-tags", remote];
        words.extend(specs.iter().map(String::as_str));
        let got = f.git_remote(&words)?;
        if !got.ok {
            let of = [("remote", remote), ("why", &got.stderr)];
            return Err(from_key("sync.refuse.fetch", &of));
        }
    }
    let mut steps = vec![t("sync.pick.ask", &[])];
    let mut others = Vec::new();
    for name in names {
        let Some(commit) = f.commit_of(&format!("refs/remotes/{remote}/{name}"))? else {
            continue;
        };
        let Some(id) = project_in(f, &commit)? else {
            continue;
        };
        if id != f.p.config.project_id {
            others.push(name.clone());
            continue;
        }
        let mut logs = BTreeMap::new();
        add_logs(f, &commit, &mut logs)?;
        let holder = Holder {
            name: name.clone(),
            commit,
            is_absent: false,
            logs,
        };
        steps.push(one_branch(f, &holder, ask)?);
    }
    if steps.len() == 1 {
        return Ok(others);
    }
    let of = [("name", new), ("command", &*command(ask, Some(new), None))];
    steps.push(t("sync.pick.elsewhere.new", &of));
    let why = match is_named {
        true => "sync.pick.elsewhere.named",
        false => "sync.pick.elsewhere.because",
    };
    let of = [("remote", remote), ("branch", new)];
    let why = [t(why, &of), said_of_others(remote, &others)].concat();
    Err(refuse_owned(
        t("sync.pick.refused", &[]),
        why,
        steps,
        t("sync.pick.worked_when", &[]),
    ))
}

/// One sentence about the branches with another factory, or nothing.
pub(super) fn said_of_others(remote: &str, others: &[String]) -> String {
    let n = others.len().to_string();
    match others {
        [] => String::new(),
        [name] => t("sync.others.one", &[("remote", remote), ("name", name)]),
        _ => t("sync.others", &[("remote", remote), ("n", &n)]),
    }
}

/// The same for a sync that finds its branch gone from the remote while it is under way.
pub(super) fn guard_gone(f: &Factory, remote: &str, new: &str, ask: &Ask) -> R<()> {
    if !notice::is_seen_again(f, remote)? {
        return Ok(());
    }
    let look = look_at(f, remote, true, &[new.to_string()])?;
    if look.away.is_some() || look.heads.contains_key(new) || ask.state_branch.is_some() {
        return Ok(());
    }
    guard_elsewhere(
        f,
        &Look {
            first: None,
            ..look
        },
        (new, true),
        true,
        ask,
    )
    .map(|_| ())
}

/// What nobody named may begin only where no factory of this folder lies.
fn may_begin(
    f: &Factory,
    look: &Look,
    new: (&str, bool),
    may_ask: bool,
    ask: &Ask,
) -> R<Vec<String>> {
    guard_begin(f, look)?;
    guard_elsewhere(f, look, new, may_ask, ask)
}

/// Whether `--state-branch` with this branch can go through here: what is made on the remote has to be seen again by a fetch,
/// and a machine without the key takes no other branch than the one that a line names.
pub(super) fn may_take(f: &Factory, remote: &str, name: &str) -> R<bool> {
    let is_there = f
        .commit_of(&format!("refs/remotes/{remote}/{name}"))?
        .is_some();
    let is_free = || super::holds_key(f.p) || unchecked_branch(f.p).is_none_or(|b| b == name);
    Ok((is_there || notice::is_seen_again(f, remote)?) && is_free())
}

/// The "no" for a branch that would be made at another address than a fetch asks.
fn guard_unseen(f: &Factory, look: &Look, name: &str) -> R<()> {
    let remote = look.remote.as_str();
    if look.heads.contains_key(name) || notice::is_seen_again(f, remote)? {
        return Ok(());
    }
    let shown = |urls: Vec<String>| {
        let all: Vec<String> = urls.iter().map(|url| notice::shown_address(url)).collect();
        all.join(", ")
    };
    let of = [
        ("name", name),
        ("remote", remote),
        ("fetched", &shown(notice::fetch_urls(f, remote)?)),
        ("pushed", &shown(notice::push_urls(f, remote)?)),
    ];
    Err(from_key("sync.refuse.unseen", &of))
}

/// The branch that somebody asked for with `--state-branch`.
fn asked_for(f: &Factory, look: &Look, name: &str, key: bool) -> R<Choice> {
    let sealed = match key {
        true => crate::remote::witness::recorded_branch(f.p)?,
        false => unchecked_branch(f.p),
    };
    if let Some(sealed) = sealed.as_deref().filter(|sealed| !key && *sealed != name) {
        // A machine with the key may have moved it, and then the branch before says so.
        let there = format!("refs/remotes/{}/{sealed}", look.remote);
        let told = match f.commit_of(&there)? {
            Some(commit) => f.state_branch_in(&commit)?,
            None => None,
        };
        if told.as_deref() != Some(name) {
            let of = [("name", name), ("sealed", sealed)];
            return Err(from_key("sync.refuse.move_keyless", &of));
        }
    }
    if let Some(there) = f.commit_of(&format!("refs/remotes/{}/{name}", look.remote))? {
        let id = project_in(f, &there)?.unwrap_or_default();
        if !id.is_empty() && id != f.p.config.project_id && look.heads.contains_key(name) {
            let of = [("name", name), ("remote", &look.remote)];
            return Err(from_key("sync.refuse.other_factory", &of));
        }
    }
    let holds = look.holder(name).is_some_and(|h| !h.is_absent);
    if !holds {
        guard_begin(f, look)?;
    }
    if let Some(from) = f.state_branch().or(sealed).filter(|from| from != name) {
        guard_move(f, look, &from, name)?;
    }
    Ok(Choice {
        there: name.to_string(),
        why: t("sync.why.asked_for", &[]),
        begins: match holds {
            true => Vec::new(),
            false => vec![name.to_string()],
        },
        olds: look
            .holders
            .iter()
            .filter(|h| h.name != name && !h.is_absent && missing(f, look, h, name).is_none())
            .map(|h| h.name.clone())
            .collect(),
        is_asked_for: true,
        ..Choice::default()
    })
}

/// The state begins on no remote whose first branch holds another factory: somebody else set one up, and the two would lie in
/// one folder.
fn guard_begin(f: &Factory, look: &Look) -> R<()> {
    let Some(first) = &look.first else {
        return Ok(());
    };
    let there = format!("refs/remotes/{}/{first}", look.remote);
    let id = match f.commit_of(&there)? {
        Some(there) => project_in(f, &there)?.unwrap_or_default(),
        None => String::new(),
    };
    if id.is_empty() || id == f.p.config.project_id {
        return Ok(());
    }
    // A workspace never goes to the first branch of the code, so what lies there is no matter to it.
    if first_of_the_code(f, look, &Own::read(f)?)?.is_some() {
        return Ok(());
    }
    let of = [("branch", first.as_str()), ("remote", &look.remote)];
    Err(from_key("sync.refuse.factory_there", &of))
}

/// The branch that a name stands for, where the remote lacks it: it is made there when nothing holds the state, or when
/// commits wait for it. Where another branch holds the state, the sync says so by itself. The branches with another factory
/// come second.
fn begins_anew(
    f: &Factory,
    look: &Look,
    name: &str,
    may_ask: bool,
    ask: &Ask,
) -> R<(Vec<String>, Vec<String>)> {
    if look.heads.contains_key(name) {
        return Ok(Default::default());
    }
    let mut others = Vec::new();
    if look.holder(name).is_none() {
        if !look.holders.is_empty() {
            return Ok(Default::default());
        }
        others = may_begin(f, look, (name, true), may_ask, ask)?;
    }
    Ok((vec![name.to_string()], others))
}

/// The first branch of the remote where that is no place for the records: a workspace keeps the code in repositories of its
/// own, and this branch holds code.
fn first_of_the_code(f: &Factory, look: &Look, own: &Own) -> R<Option<String>> {
    let Some(first) = look.first.as_ref().filter(|_| apart::is_workspace(f)) else {
        return Ok(None);
    };
    let there = format!("refs/remotes/{}/{first}", look.remote);
    let is_code = match f.commit_of(&there)? {
        Some(there) => apart::has_code(f, own, &there)?,
        None => false,
    };
    Ok(is_code.then(|| first.clone()))
}

/// The branch of the remote that the one checked out stands for.
pub(super) fn stands_for(f: &Factory, remote: &str) -> R<Option<String>> {
    let Some(now) = f.current_branch()? else {
        return Ok(None);
    };
    let up = f.upstream(&now)?.filter(|up| up.remote == remote);
    let there = up.map(|up| up.merge.trim_start_matches("refs/heads/").to_string());
    Ok(Some(there.unwrap_or(now)))
}

/// The same when it can carry the records: it holds this factory and no code, and so does what the remote has of it, if
/// anything. The first branch of the remote is none.
fn checked_out(f: &Factory, look: &Look, own: &Own) -> R<Option<String>> {
    let there = stands_for(f, &look.remote)?;
    let there = there.filter(|there| look.first.as_ref() != Some(there));
    let (Some(there), Some(head)) = (there, f.commit_of("HEAD")?) else {
        return Ok(None);
    };
    if project_in(f, &head)?.as_ref() != Some(&f.p.config.project_id)
        || apart::has_code(f, own, &head)?
    {
        return Ok(None);
    }
    let is_free = match look.heads.contains_key(&there) {
        true => is_free(f, own, &look.remote, &there)?,
        false => may_take(f, &look.remote, &there)?,
    };
    Ok(is_free.then_some(there))
}

/// Whether a branch of the remote, as of the last fetch, holds neither code nor another factory.
pub(super) fn is_free(f: &Factory, own: &Own, remote: &str, name: &str) -> R<bool> {
    let Some(there) = f.commit_of(&format!("refs/remotes/{remote}/{name}"))? else {
        return Ok(true);
    };
    let id = project_in(f, &there)?.unwrap_or_default();
    let is_other = !id.is_empty() && id != f.p.config.project_id;
    Ok(!is_other && !apart::has_code(f, own, &there)?)
}

/// The same of the branch that a sync makes by itself.
pub(super) fn is_own_free(f: &Factory, own: &Own, remote: &str) -> R<bool> {
    is_free(f, own, remote, OWN_BRANCH)
}

/// Whether the state begins on the branch that the configuration of a workspace names and that the remote has: it holds no
/// factory yet, and what is checked out does not stand on it or has files of a person that no shared remote gets, so the
/// records have to begin there first.
fn begins_on_the_named(f: &Factory, look: &Look, there: &str) -> R<bool> {
    if !apart::is_workspace(f) || !look.holders.is_empty() {
        return Ok(false);
    }
    let tip = f.commit_of(&format!("refs/remotes/{}/{there}", look.remote))?;
    let (Some(tip), Some(head)) = (tip, f.commit_of("HEAD")?) else {
        return Ok(false);
    };
    if !look.heads.contains_key(there) || project_in(f, &tip)?.is_some() {
        return Ok(false);
    }
    let own = Own::read(f)?;
    let is_shared = first_of_the_code(f, look, &own)?.is_some();
    Ok(apart::are(f, &head, &tip)? || (is_shared && !apart::is_clean(f, &own, &head, Some(&tip))?))
}

/// The branch that the look at the remote gives.
fn from_the_remote(f: &Factory, look: &Look, ask: &Ask, may_ask: bool) -> R<Choice> {
    let remote = look.remote.as_str();
    let one = |there: &str, why: &str, begins: Vec<String>| Choice {
        there: there.to_string(),
        why: t(why, &[("remote", remote), ("branch", there)]),
        begins,
        ..Choice::default()
    };
    let at = |holder: &Holder| match holder.is_absent {
        true => vec![holder.name.clone()],
        false => Vec::new(),
    };
    if let Some(sealed) = crate::remote::witness::recorded_branch(f.p)? {
        let (begins, others) = begins_anew(f, look, &sealed, may_ask, ask)?;
        return Ok(Choice {
            others,
            ..one(&sealed, "sync.why.sealed", begins)
        });
    }
    // One whose log ends with the name of another branch of the remote was left for that one.
    let is_left = |h: &Holder| -> R<bool> {
        let to = said_in(f, &h.commit)?.pop();
        Ok(to.is_some_and(|to| to != h.name && look.heads.contains_key(&to)))
    };
    let mut holders: Vec<&Holder> = Vec::new();
    for holder in &look.holders {
        if !is_left(holder)? {
            holders.push(holder);
        }
    }
    if holders.is_empty() {
        holders = look.holders.iter().collect();
    }
    match holders.as_slice() {
        [] => {
            let own = Own::read(f)?;
            // The first branch of the code is no place for the records of a workspace.
            let shut = first_of_the_code(f, look, &own)?;
            let (new, why) = match (&shut, &look.first) {
                (Some(_), _) => (checked_out(f, look, &own)?, "sync.why.checked_out"),
                (None, Some(first)) => (Some(first.clone()), "sync.why.first"),
                (None, None) => (None, "sync.why.new"),
            };
            let is_named = new.is_some();
            let others = new.as_deref().unwrap_or(OWN_BRANCH);
            let others = may_begin(f, look, (others, false), may_ask, ask)?;
            let mut begins: Vec<String> = new.into_iter().collect();
            // One of that name with files of somebody is their own.
            let is_free = !look.heads.contains_key(OWN_BRANCH) || is_own_free(f, &own, remote)?;
            let is_new = !begins.iter().any(|name| name == OWN_BRANCH);
            if is_new && is_free && (begins.is_empty() || may_take(f, remote, OWN_BRANCH)?) {
                begins.push(OWN_BRANCH.to_string());
            }
            let Some(first) = begins.first().cloned() else {
                return Err(from_key("sync.refuse.no_first", &[("remote", remote)]));
            };
            let mut choice = Choice {
                others,
                ..one(&first, why, begins)
            };
            if let Some(code) = &shut {
                let key = match is_named {
                    true => why,
                    false => "sync.why.apart",
                };
                choice.why = t(key, &[("remote", remote), ("code", code)]);
            }
            Ok(choice)
        }
        [holder] => Ok(one(&holder.name, "sync.why.log", at(holder))),
        all => match all
            .iter()
            .find(|h| all.iter().all(|other| h.contains(other)))
        {
            Some(whole) => Ok(one(&whole.name, "sync.why.contains", at(whole))),
            None => Err(which_branch(f, look, ask)?),
        },
    }
}

/// The name for a remote that holds nothing yet: the main branch when it is here, else what is checked out.
fn for_an_empty_one(f: &Factory) -> R<String> {
    let main = f.p.config.main_branch.clone();
    let is_here = f.commit_of(&format!("refs/heads/{main}"))?.is_some();
    Ok(match f.current_branch()? {
        Some(now) if !is_here => now,
        _ => main,
    })
}

/// The branch here that stands for `there` of a remote: the one checked out when it tracks that, else one of the same name.
fn here_for(f: &Factory, remote: &str, there: &str) -> R<String> {
    if let Some(now) = f.current_branch()? {
        let up = f.upstream(&now)?;
        let merge = format!("refs/heads/{there}");
        if up.is_some_and(|up| up.remote == remote && up.merge == merge) {
            return Ok(now);
        }
    }
    Ok(there.to_string())
}

/// The "no" for a remote that was asked for while the branch here tracks another one: git would push there.
fn guard_tracked(f: &Factory, name: &str, remote: &str) -> R<()> {
    let Some(up) = f.upstream(name)?.filter(|up| up.remote != remote) else {
        return Ok(());
    };
    let of = [
        ("branch", name),
        ("there", up.short()),
        ("remote", remote),
        ("shown", &shown_name(remote)),
        ("key", &shown_name(&format!("branch.{name}.remote"))),
        ("top", &shown_dir(&f.top)),
    ];
    Err(from_key("sync.refuse.tracks_other", &of))
}

/// The configuration names the branch. The remote can still be open, and it can lack the branch: then the state begins there,
/// where it holds nothing of it. The remote is asked that only while this machine sent nothing there or knows no such branch.
fn for_the_named(
    f: &Factory,
    name: &str,
    (up, all): (Option<Upstream>, &[String]),
    ask: &Ask,
    may_ask: bool,
) -> R<Found> {
    let there = match &up {
        Some(up) => up.merge.strip_prefix("refs/heads/").unwrap_or(&up.merge),
        None => name,
    };
    let there = there.to_string();
    let picked = |remote: &str, begins: Vec<String>| {
        Found::Picked(Box::new(Choice {
            branch: name.to_string(),
            there: there.clone(),
            remote: remote.to_string(),
            why: t("sync.why.named", &[]),
            begins,
            ..Choice::default()
        }))
    };
    let also = std::slice::from_ref(&there);
    let remote = match (&up, all) {
        (Some(up), _) => up.remote.clone(),
        (None, []) => return Ok(Found::Named),
        (None, [one]) => one.clone(),
        (None, all) => {
            let mut holding = Vec::new();
            for remote in all {
                let look = look_at(f, remote, may_ask, also)?;
                // One that is out of reach, or that this clone knows nothing of, can hold the state too.
                if look.away.is_some() || (look.heads.is_empty() && !may_ask) {
                    return Ok(Found::Named);
                }
                holding.extend(look.holder(&there).map(|_| remote));
            }
            match holding.as_slice() {
                [one] => return Ok(picked(one, Vec::new())),
                _ => return Ok(Found::Named),
            }
        }
    };
    let is_open = up.is_none() && ask.on_remote.is_some();
    let tracking = format!("refs/remotes/{remote}/{there}");
    let urls = notice::push_urls(f, &remote)?;
    let is_settled =
        f.commit_of(&tracking)?.is_some() && urls.iter().all(|url| notice::pushed_before(f.p, url));
    if may_ask && !is_settled {
        let look = look_at(f, &remote, true, also)?;
        if look.away.is_none() {
            let (mut begins, mut others) = begins_anew(f, &look, &there, true, ask)?;
            if begins.is_empty() && begins_on_the_named(f, &look, &there)? {
                others = may_begin(f, &look, (&there, true), true, ask)?;
                begins.push(there.clone());
            }
            // A push that goes elsewhere than a fetch keeps its branch there, and the ordinary sync goes on with it.
            if !notice::is_seen_again(f, &remote)? {
                begins.clear();
            }
            if look.is_empty() && look.holders.is_empty() && is_ordinary(f, name)? {
                begins.clear();
            }
            if !begins.is_empty() {
                let mut found = picked(&remote, begins);
                if let Found::Picked(choice) = &mut found {
                    choice.others = others;
                    choice.is_empty = look.is_empty();
                    choice.is_shared = first_of_the_code(f, &look, &Own::read(f)?)?.is_some();
                    choice.under_head = under_head(f, &look)?;
                }
                return Ok(found);
            }
        }
    }
    Ok(match is_open {
        true => picked(&remote, Vec::new()),
        false => Found::Named,
    })
}

/// Whether the ordinary sync makes the branch on an empty remote: it is checked out here, or there is no commit yet. Its
/// history goes with it, and a product file in that stops the sync.
fn is_ordinary(f: &Factory, name: &str) -> R<bool> {
    Ok(f.current_branch()?.as_deref() == Some(name) || f.commit_of("HEAD")?.is_none())
}

/// The branches of the remote that the head stands on, the nearest first, but the first one of the remote.
fn under_head(f: &Factory, look: &Look) -> R<Vec<String>> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (name, commit) in &look.heads {
        let is_other = waits_for(name).is_some() || look.first.as_ref() == Some(name);
        if is_other || f.commit_of(commit)?.is_none() || !f.holds("HEAD", commit)? {
            continue;
        }
        let far = f.must(&["rev-list", "--count", &format!("{commit}..HEAD")])?;
        out.push((far.parse().unwrap_or(usize::MAX), name.clone()));
    }
    out.sort();
    Ok(out.into_iter().map(|(_, name)| name).collect())
}

/// Find the branch. Nothing is written here but what a fetch writes, and that only by a sync that `may_ask`.
pub(super) fn find(f: &Factory, key: bool, ask: &Ask, may_ask: bool) -> R<Found> {
    let named = f.state_branch();
    if let Some(name) = ask
        .state_branch
        .as_deref()
        .filter(|n| !is_branch_name(f, n))
    {
        return Err(from_key("sync.refuse.no_name", &[("name", name)]));
    }
    let wanted = ask.state_branch.as_ref();
    let mut all = remotes(f)?;
    if let Some(remote) = &ask.on_remote {
        if !all.contains(remote) {
            let of = [("remote", remote.as_str()), ("remotes", &all.join(", "))];
            return Err(from_key("sync.refuse.no_such_remote", &of));
        }
        all = vec![remote.clone()];
    }
    if let (Some(name), None) = (&named, wanted) {
        let up = f.upstream(name)?;
        if let Some(remote) = &ask.on_remote {
            guard_tracked(f, name, remote)?;
        }
        if !is_branch_name(f, name) {
            return Ok(Found::Named);
        }
        return for_the_named(f, name, (up, &all), ask, may_ask);
    }
    if all.is_empty() {
        return Ok(Found::NoRemote);
    }
    let sealed = crate::remote::witness::recorded_branch(f.p)?;
    let also = wanted.into_iter().chain(&named).chain(&sealed);
    let also: Vec<String> = also.cloned().collect();
    let mut looks = Vec::new();
    for remote in &all {
        let mut also = also.clone();
        if apart::is_workspace(f) {
            also.extend(stands_for(f, remote)?);
        }
        looks.push(look_at(f, remote, may_ask, &also)?);
    }
    let blank = looks.iter().filter(|look| look.heads.is_empty());
    let blank: Vec<&str> = blank.map(|look| look.remote.as_str()).collect();
    if !may_ask && !blank.is_empty() {
        return Ok(Found::Unasked(blank.join(", ")));
    }
    let look = one_remote(looks, ask)?;
    let mut out = if look.is_empty() && look.holders.is_empty() {
        let there = match wanted.cloned().or(sealed) {
            Some(name) => name,
            None => for_an_empty_one(f)?,
        };
        Choice {
            why: t("sync.why.empty", &[("remote", &look.remote)]),
            begins: match is_ordinary(f, &there)? {
                true => Vec::new(),
                false => vec![there.clone()],
            },
            there,
            is_empty: true,
            is_asked_for: wanted.is_some(),
            ..Choice::default()
        }
    } else if let Some(name) = wanted {
        asked_for(f, &look, name, key)?
    } else {
        from_the_remote(f, &look, ask, may_ask)?
    };
    if !out.begins.is_empty() || look.is_empty() {
        guard_unseen(f, &look, &out.there)?;
    }
    out.branch = here_for(f, &look.remote, &out.there)?;
    if wanted.is_some() {
        guard_tracked(f, &out.branch, &look.remote)?;
        let was = match &named {
            Some(was) => f.upstream(was)?,
            None => None,
        };
        // The other remote is not changed by this sync, and nobody there is told.
        let was = was.filter(|up| up.remote != look.remote);
        out.left_on = was.map(|up| (up.short().to_string(), up.remote.clone()));
    }
    out.naming = true;
    out.is_there = look.holder(&out.there).is_some();
    out.is_held = !look.holders.is_empty();
    out.is_shared = first_of_the_code(f, &look, &Own::read(f)?)?.is_some();
    // Where the head stands is asked with every branch at hand, and only for a state that begins.
    if may_ask && !out.begins.is_empty() && f.commit_of("HEAD")?.is_some() {
        out.under_head = under_head(f, &look)?;
    }
    out.remote = look.remote;
    Ok(Found::Picked(Box::new(out)))
}

/// The newest commit that the head stands on and that the remote holds, by the branches it has. When the two have nothing in
/// common that this clone can see, it is the first branch of the remote, and the second answer is false.
pub(super) fn newest_held(f: &Factory, remote: &str) -> R<Option<(String, bool)>> {
    let seen = f.git_remote(&["ls-remote", "--symref", remote, "HEAD", "refs/heads/*"])?;
    let (first, heads) = listed(&seen.stdout);
    let mut here = Vec::new();
    for commit in heads.values() {
        if f.git(&["cat-file", "-e", &format!("{commit}^{{commit}}")])?
            .ok
        {
            here.push(commit.clone());
        }
    }
    let head = f.commit_of("HEAD")?;
    if let (Some(head), false) = (&head, here.is_empty()) {
        let mut words = vec!["rev-list", "--first-parent", head, "--not"];
        words.extend(here.iter().map(String::as_str));
        words.push("--");
        let own = f.must(&words)?;
        let base = match lines(Some(&own)).last() {
            None => Some(head.clone()),
            Some(oldest) => f.commit_of(&format!("{oldest}^"))?,
        };
        if let Some(base) = base {
            return Ok(Some((base, true)));
        }
    }
    Ok(first
        .and_then(|first| heads.get(&first).cloned())
        .filter(|c| here.contains(c))
        .map(|c| (c, false)))
}

/// The commands that set what a branch tracks, for a branch that a sync found by itself.
pub(super) fn track(f: &Factory, branch: &str, up: &Upstream) -> R<()> {
    let name = |key: &str| format!("branch.{branch}.{key}");
    for key in ["remote", "merge"] {
        if f.git(&["config", "--get", &name(key)])?.ok {
            return Ok(());
        }
    }
    f.must(&["config", &name("remote"), &up.remote])?;
    f.must(&["config", &name("merge"), &up.merge])?;
    Ok(())
}

/// What the branch tracks: what the clone says, else the remote that was found, else the only one there is. A clone made of
/// one branch may have no branch of that name.
pub(in crate::remote) fn upstream(
    f: &Factory,
    branch: &str,
    remote: Option<&str>,
) -> R<Option<Upstream>> {
    if let Some(up) = f.upstream(branch)? {
        return Ok(Some(up));
    }
    match remote {
        Some(remote) => Ok(Some(leave::on(remote.to_string(), branch))),
        None => leave::upstream_of(f, branch),
    }
}
