//! `bf repo sync`: the engine brings a code repository's main branch in from its remote, by
//! fast-forward only, so the human is never asked to run `git fetch` and `git merge --ff-only` by hand.
//!
//! It is the one place where the engine reaches a repository's own remote (a `git fetch`, nothing is
//! pushed). The step cannot lose work: a branch that is not a straight line from the local tip to the
//! remote tip is left alone, named, and the command stops there. It runs when a session calls it, and
//! nothing else asks for it. The space's policy says whether the engine does it by itself
//! (`[repo] sync = "auto"`) or takes the human's word once (`"ask"`).

use crate::events::{self, Event, Scope};
use crate::lock::guards;
use crate::project::worktrees;
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::remote::{shown_dir, shown_name};
use crate::state::workspace::{self};
use crate::statecache::Cx;
use crate::store::Repo;
use crate::strings::t;
use crate::{gitx, intents};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The point of a command that names none with `--for`.
pub const POINT_MANUAL: &str = "manual";

/// How a sync ended.
enum Ended {
    /// The main branch moved: the commit before and after, and how many commits came in.
    Moved(String, String, u64),
    /// Nothing to bring in: the local branch is at the remote's commit, or ahead of it by this many.
    Current(String, u64),
}

/// Why a sync stopped before it moved anything.
struct Stop {
    /// The word the log keeps (`no_remote`, `dirty`, `fetch`, `diverged`, `fast_forward`).
    why: &'static str,
    /// The refusal, with its four parts.
    fail: crate::refusal::Fail,
}

/// `bf repo sync [<repo>] [--for <point>] [--quote <words>]`: bring each named repository's main
/// branch in from its remote, or each repository of the workspace. Every repository that is brought in
/// or found current is recorded in the workspace log; one that cannot be is refused, and recorded as
/// stopped when the call named a point.
pub fn sync_command(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    name: Option<&str>,
    point: &str,
    quote: &str,
) -> R<Value> {
    let p = &cx.project().clone();
    let repos: Vec<Repo> = match name {
        Some(n) => vec![p.repo(n)?.clone()],
        None => p.repos.clone(),
    };
    if repos.is_empty() {
        return Err(from_key("repo_sync.none", &[]));
    }
    // What a sync did is written to the workspace log, so no branch moves while that log takes no line.
    events::require_writable(p, events::Place::Workspace)?;
    // Every repository is tried: one that cannot be brought in does not keep back the ones after it. The
    // refusals are given at the end in one, and the repositories that moved are in the log.
    let mut results = Vec::new();
    let mut stops: Vec<(String, Fail)> = Vec::new();
    let mut took_word = false;
    for r in &repos {
        match sync_one(cx, ctx, r, point, (quote, &mut took_word)) {
            Ok(v) => results.push(v),
            Err(e) => stops.push((r.name.clone(), e)),
        }
    }
    let stop = match stops.len() {
        0 => return Ok(json!({"repos": results})),
        1 => stops.remove(0).1,
        _ => all_stops(stops),
    };
    // What the call did all the same: nobody has to run it again to learn that, or to ask the human again.
    let mut done: Vec<String> = Vec::new();
    if took_word {
        done.push(t("repo_sync.did.word", &[("space", p.space())]));
    }
    if !results.is_empty() {
        let texts = results.iter().filter_map(|v| v["text"].as_str());
        let texts: Vec<&str> = texts.map(|text| text.trim_end_matches('.')).collect();
        done.push(t("repo_sync.did.others", &[("texts", &texts.join(". "))]));
    }
    Err(with_done(stop, &done))
}

/// The refusal with what the call did before it, behind its reason.
fn with_done(stop: Fail, done: &[String]) -> Fail {
    let with = |why: &str| {
        let all = std::iter::once(why).chain(done.iter().map(String::as_str));
        all.collect::<Vec<_>>().join("; ")
    };
    match stop {
        Fail::Refused(mut r) => {
            r.because = with(&r.because);
            Fail::Refused(r)
        }
        Fail::Error(why) => Fail::Error(with(&why)),
    }
}

/// Several refusals as one: each reason and each step behind the repositories it is about, and one that is the same for
/// several stands there once.
fn all_stops(stops: Vec<(String, Fail)>) -> Fail {
    let quoted = |names: &[String]| {
        let all: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
        all.join(", ")
    };
    let mut because: Vec<(String, Vec<String>)> = Vec::new();
    let mut steps: Vec<(String, Vec<String>)> = Vec::new();
    let add = |to: &mut Vec<(String, Vec<String>)>, text: String, repo: &str| match to
        .iter_mut()
        .find(|(known, _)| *known == text)
    {
        Some((_, repos)) => repos.push(repo.to_string()),
        None => to.push((text, vec![repo.to_string()])),
    };
    for (repo, stop) in &stops {
        match stop {
            Fail::Refused(r) => {
                add(&mut because, r.because.clone(), repo);
                for step in &r.do_this {
                    add(&mut steps, step.clone(), repo);
                }
            }
            Fail::Error(why) => add(&mut because, why.clone(), repo),
        }
    }
    let lines = |all: &[(String, Vec<String>)]| -> Vec<String> {
        let line = |(text, repos): &(String, Vec<String>)| {
            t(
                "repo_sync.many.line",
                &[("repos", &quoted(repos)), ("text", text)],
            )
        };
        all.iter().map(line).collect()
    };
    // What broke has no way on that the engine could print.
    if steps.is_empty() {
        return crate::refusal::err(lines(&because).join("; "));
    }
    let names: Vec<String> = stops.iter().map(|(repo, _)| repo.clone()).collect();
    refuse_owned(
        t("repo_sync.many.refused", &[("repos", &quoted(&names))]),
        lines(&because).join("; "),
        lines(&steps),
        t("repo_sync.many.worked_when", &[]),
    )
}

/// One line on a repository whose folder is not here, with the command that brings it back. None when it is here.
pub fn is_gone(r: &Repo) -> Option<String> {
    let path = r.path.display().to_string();
    let of = [
        ("name", r.name.as_str()),
        ("path", &path),
        ("shown", &shown_dir(&r.path)),
        ("branch", &shown_name(&r.branch)),
    ];
    (!r.path.is_dir()).then(|| t("repo_sync.gone", &of))
}

fn sync_one(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    r: &Repo,
    point: &str,
    (quote, took_word): (&str, &mut bool),
) -> R<Value> {
    let _repo_lock = guards::repo(cx, &r.name, &t("git.lock.step.sync", &[]))?;
    if let Some(gone) = is_gone(r) {
        let shown = shown_name(&r.name);
        let of = [
            ("repo", r.name.as_str()),
            ("shown", &shown),
            ("gone", &gone),
        ];
        return Err(from_key("repo_sync.no_folder", &of));
    }
    // What can be told without the network is judged first, and a stop for it costs no word of the human.
    let local = gitx::must(&r.path, &["rev-parse", &format!("refs/heads/{}", r.branch)]).ok();
    let Some(local) = local else {
        return Err(from_key(
            "repo_sync.no_branch",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("branch", &r.branch),
                ("path", &r.path.display().to_string()),
            ],
        ));
    };
    let Some(remote) = gitx::remote_of(&r.path) else {
        return stopped(cx, r, point, "", &local, fail_no_remote(r));
    };
    let folders = Folders::of(r);
    if let Err(stop) = main_checkout(r, &folders) {
        return stopped(cx, r, point, &remote, &local, stop);
    }
    // The human's word, once, when the policy asks for it: taken under the repository's lock, before
    // the remote is reached.
    *took_word |= take_word(cx, ctx, r, quote)?;
    match bring_in(r, &folders, &remote, &local) {
        Ok(ended) => recorded(cx, r, point, &remote, ended),
        Err(stop) => stopped(cx, r, point, &remote, &local, stop),
    }
}

fn fail_no_remote(r: &Repo) -> Stop {
    Stop {
        why: "no_remote",
        fail: from_key(
            "repo_sync.no_remote",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("path", &r.path.display().to_string()),
            ],
        ),
    }
}

/// What git says of the folders of a repository. No fetch and no commit changes it, so one sync asks once.
struct Folders {
    git: Option<String>,
    common: Option<String>,
    top: Option<String>,
}

impl Folders {
    fn of(r: &Repo) -> Folders {
        let say = |what: &str| gitx::must(&r.path, &["rev-parse", what]).ok();
        Folders {
            git: say("--git-dir"),
            common: say("--git-common-dir"),
            top: say("--show-toplevel"),
        }
    }
}

/// The folders that have the main branch checked out: the repository's own, or a linked worktree of it. The files
/// there have to move with the branch. A worktree whose folder is gone for good has no files.
fn main_checkouts(r: &Repo, folders: &Folders) -> R<Vec<PathBuf>> {
    let folder = |said: &Option<String>| std::fs::canonicalize(r.path.join(said.as_ref()?)).ok();
    // git names the main worktree first, and not always by the folder it is in. The repository's own folder is asked
    // for its branch itself, so its entry is left out here.
    let is_main = folder(&folders.git) == folder(&folders.common);
    let top = folder(&folders.top);
    let list = gitx::must(&r.path, &["worktree", "list", "--porcelain"])?;
    let others = worktrees::parse_porcelain(&list)
        .into_iter()
        .skip(usize::from(is_main))
        .filter(|w| w.branch == r.branch && !w.bare && !w.prunable)
        .map(|w| w.path)
        .filter(|w| top.is_none() || std::fs::canonicalize(w).ok() != top);
    let own = gitx::current_branch(&r.path).as_deref() == Some(r.branch.as_str());
    Ok(own
        .then(|| r.path.clone())
        .into_iter()
        .chain(others)
        .collect())
}

/// Where the main branch is checked out, when one place at most has it and nothing stands in the way there. Changes
/// that are not committed do: a fast-forward would have to write into the files those changes sit in. Where the main
/// branch is checked out nowhere, its name is moved without touching a tree.
fn main_checkout(r: &Repo, folders: &Folders) -> Result<Option<PathBuf>, Stop> {
    let mut all = main_checkouts(r, folders).map_err(|fail| Stop {
        why: "fast_forward",
        fail,
    })?;
    let stop = |why: &'static str, key: &str, path: &str| Stop {
        why,
        fail: from_key(
            key,
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("branch", &r.branch),
                ("path", path),
            ],
        ),
    };
    if all.len() > 1 {
        let paths: Vec<String> = all.iter().map(|p| p.display().to_string()).collect();
        return Err(stop("fast_forward", "repo_sync.several", &paths.join(", ")));
    }
    let Some(at) = all.pop() else {
        return Ok(None);
    };
    let shown = at.display().to_string();
    if !at.is_dir() {
        let quoted = crate::remote::shown_dir(&at);
        return Err(stop("fast_forward", "repo_sync.away", &quoted));
    }
    if gitx::has_uncommitted(&at) {
        return Err(stop("dirty", "repo_sync.dirty", &shown));
    }
    Ok(Some(at))
}

/// The human's word, once: when the policy asks and the workspace log holds none for the space, the
/// words are judged like any decision about a space and recorded; after that the space goes on as
/// `auto`. A space that does not ask needs no words, and is never refused for lacking them.
/// Gives whether the words were taken now.
fn take_word(cx: &mut Cx, ctx: &crate::session::Ctx, r: &Repo, quote: &str) -> R<bool> {
    let p = &cx.project().clone();
    if !p.policy.repo.asks() {
        return Ok(false);
    }
    let space = p.space().to_string();
    if workspace::replay_workspace(p)?
        .sync_allowed
        .contains(&space)
    {
        return Ok(false);
    }
    if quote.trim().is_empty() {
        return Err(from_key(
            "repo_sync.need_word",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("space", &space),
            ],
        ));
    }
    let said = intents::decide(
        cx,
        ctx,
        crate::decisions::Kind::Policy,
        quote,
        &space,
        None,
        true,
        false,
    )?;
    let _held = guards::workspace(cx, &t("lock.step.write_workspace_log", &[]))?;
    let mut fields = intents::said_fields(&said);
    fields["space"] = json!(space);
    crate::context::record::append_to(
        p,
        &Scope::Workspace,
        Event::new("repo.sync.allowed", fields),
    )?;
    said.release();
    Ok(true)
}

/// Fetch the remote's main branch and move the local one to it when that is a straight line forward.
fn bring_in(r: &Repo, folders: &Folders, remote: &str, local: &str) -> Result<Ended, Stop> {
    let b = &r.branch;
    let spec = format!("+refs/heads/{b}:refs/remotes/{remote}/{b}");
    let fetched = gitx::run_net(&r.path, &["fetch", "--quiet", remote, &spec], &[]);
    let fetched = match fetched {
        Ok(o) if o.ok => o,
        Ok(o) => return Err(fetch_stop(r, remote, &o.stderr)),
        Err(e) => return Err(fetch_stop(r, remote, &e.to_string())),
    };
    let _ = fetched;
    let remote_tip = gitx::must(
        &r.path,
        &["rev-parse", &format!("refs/remotes/{remote}/{b}")],
    )
    .map_err(|e| fetch_stop(r, remote, &e.to_string()))?;
    if remote_tip == local {
        return Ok(Ended::Current(local.to_string(), 0));
    }
    if gitx::is_ancestor(&r.path, &remote_tip, local) {
        let ahead = count(r, &format!("{remote_tip}..{local}"));
        return Ok(Ended::Current(local.to_string(), ahead));
    }
    if !gitx::is_ancestor(&r.path, local, &remote_tip) {
        return Err(diverged_stop(r, remote, local, &remote_tip));
    }
    let came = count(r, &format!("{local}..{remote_tip}"));
    // Asked again: the fetch took its time.
    let moved = match main_checkout(r, folders)? {
        // A file that git ignores there and that the remote brings is not written over either.
        Some(at) => gitx::run(
            &at,
            &[
                "merge",
                "--ff-only",
                "--no-overwrite-ignore",
                "--quiet",
                &remote_tip,
            ],
            &[],
        ),
        None => gitx::run(
            &r.path,
            &["update-ref", &format!("refs/heads/{b}"), &remote_tip, local],
            &[],
        ),
    };
    match moved {
        Ok(o) if o.ok => Ok(Ended::Moved(local.to_string(), remote_tip, came)),
        Ok(o) => Err(ff_stop(r, remote, &o.stderr)),
        Err(e) => Err(ff_stop(r, remote, &e.to_string())),
    }
}

fn count(r: &Repo, range: &str) -> u64 {
    gitx::must(&r.path, &["rev-list", "--count", range])
        .ok()
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

fn short(c: &str) -> &str {
    &c[..c.len().min(10)]
}

fn fetch_stop(r: &Repo, remote: &str, stderr: &str) -> Stop {
    Stop {
        why: "fetch",
        fail: from_key(
            "repo_sync.fetch",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("remote", remote),
                ("branch", &r.branch),
                ("stderr", stderr),
            ],
        ),
    }
}

fn ff_stop(r: &Repo, remote: &str, stderr: &str) -> Stop {
    Stop {
        why: "fast_forward",
        fail: from_key(
            "repo_sync.fast_forward",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("remote", remote),
                ("branch", &r.branch),
                ("stderr", stderr),
            ],
        ),
    }
}

/// The two lines have each moved since they met: what each holds the other lacks.
fn diverged_stop(r: &Repo, remote: &str, local: &str, remote_tip: &str) -> Stop {
    let base = gitx::must(&r.path, &["merge-base", local, remote_tip]).unwrap_or_default();
    let ahead = count(r, &format!("{remote_tip}..{local}"));
    let behind = count(r, &format!("{local}..{remote_tip}"));
    Stop {
        why: "diverged",
        fail: from_key(
            "repo_sync.diverged",
            &[
                ("repo", &r.name),
                ("shown", &shown_name(&r.name)),
                ("remote", remote),
                ("branch", &r.branch),
                ("path", &r.path.display().to_string()),
                ("base", if base.is_empty() { "-" } else { short(&base) }),
                ("local", short(local)),
                ("remote_tip", short(remote_tip)),
                ("ahead", &ahead.to_string()),
                ("behind", &behind.to_string()),
            ],
        ),
    }
}

/// Write the event of a sync that ended, and the answer.
fn recorded(cx: &mut Cx, r: &Repo, point: &str, remote: &str, ended: Ended) -> R<Value> {
    let (from, to, moved, came, ahead) = match &ended {
        Ended::Moved(a, b, n) => (a.clone(), b.clone(), true, *n, 0),
        Ended::Current(c, ahead) => (c.clone(), c.clone(), false, 0, *ahead),
    };
    append(
        cx,
        "repo.synced",
        json!({"repo": r.name, "branch": r.branch, "remote": remote, "point": point,
            "from": from, "to": to, "moved": moved, "commits": came}),
    )?;
    Ok(
        json!({"repo": r.name, "branch": r.branch, "remote": remote, "point": point,
        "updated": moved, "from": from, "to": to, "commits": came, "ahead_of_remote": ahead,
        "text": text_of(r, remote, &ended)}),
    )
}

fn text_of(r: &Repo, remote: &str, ended: &Ended) -> String {
    let base = [
        ("repo", r.name.as_str()),
        ("branch", r.branch.as_str()),
        ("remote", remote),
    ];
    let with = |extra: &[(&str, &str)]| -> Vec<(String, String)> {
        base.iter()
            .chain(extra.iter())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let call = |key: &str, v: Vec<(String, String)>| {
        let refs: Vec<(&str, &str)> = v.iter().map(|(k, x)| (k.as_str(), x.as_str())).collect();
        t(key, &refs)
    };
    match ended {
        Ended::Moved(a, b, n) => call(
            "repo_sync.done",
            with(&[
                ("from", short(a)),
                ("to", short(b)),
                ("count", &n.to_string()),
            ]),
        ),
        Ended::Current(c, 0) => call("repo_sync.current", with(&[("tip", short(c))])),
        Ended::Current(c, n) => call(
            "repo_sync.ahead",
            with(&[("tip", short(c)), ("count", &n.to_string())]),
        ),
    }
}

/// A sync that stopped: recorded when the call named a point, then refused with its four parts. One that named none
/// leaves no trace.
fn stopped(cx: &mut Cx, r: &Repo, point: &str, remote: &str, local: &str, stop: Stop) -> R<Value> {
    if point != POINT_MANUAL {
        append(
            cx,
            "repo.sync.stopped",
            json!({"repo": r.name, "branch": r.branch, "remote": remote, "point": point,
                "from": local, "to": local, "why": stop.why}),
        )?;
    }
    Err(stop.fail)
}

/// Append an event of a sync to the workspace log, with the space and the intent it was made in.
fn append(cx: &mut Cx, kind: &str, mut data: Value) -> R<()> {
    let p = &cx.project().clone();
    data["space"] = json!(p.space());
    data["intent"] = json!(p.intent());
    let _held = guards::workspace(cx, &t("lock.step.write_workspace_log", &[]))?;
    crate::context::record::append_to(p, &Scope::Workspace, Event::new(kind, data))?;
    Ok(())
}
