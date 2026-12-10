//! `bf repo sync`: the engine brings a code repository's main branch in from its remote, by
//! fast-forward only, so the human is never asked to run `git fetch` and `git merge --ff-only` by hand.
//!
//! It is the one place where the engine reaches a repository's own remote (a `git fetch`, nothing is
//! pushed). The step cannot lose work: a branch that is not a straight line from the local tip to the
//! remote tip is left alone, named, and the command stops there. `bf next` gives the step to the
//! conductor as a directive at the points where a stage needs the newer commit: the start of a design
//! (which is when the code knowledge note reads the main commit), a rewrite of that note, and the
//! merge of a checkpoint onto the main branch. The space's policy says whether the engine does it by
//! itself (`[repo] sync = "auto"`) or takes the human's word once (`"ask"`).

use crate::events::workspace::{self, WorkspaceState};
use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::store::{Project, Repo};
use crate::strings::t;
use crate::{gitx, intents};
use serde_json::{json, Value};

/// The point of a run the sync of a design start is made for.
pub const POINT_DESIGN: &str = "design";
/// The point a command that names none is made for: it satisfies no point `bf next` owes.
pub const POINT_MANUAL: &str = "manual";
/// The action of the directive `bf next` gives.
pub const ACTION: &str = "sync-main";

/// The point of a rewrite of the code knowledge note, counted by the human's requests for one.
fn point_refresh(n: u32) -> String {
    format!("refresh-{n}")
}

/// The point of the merge of a checkpoint onto the main branch.
fn point_land(k: &str) -> String {
    format!("land-{k}")
}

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
/// stopped when the sync was made for a point `bf next` owes.
pub fn sync_command(
    p: &Project,
    ctx: &crate::session::Ctx,
    name: Option<&str>,
    point: &str,
    quote: &str,
) -> R<Value> {
    let repos: Vec<Repo> = match name {
        Some(n) => vec![p.repo(n)?.clone()],
        None => p.repos.clone(),
    };
    if repos.is_empty() {
        return Err(from_key("repo_sync.none", &[]));
    }
    // Every repository is tried: one that cannot be brought in does not keep back the ones after it. The
    // first refusal is given at the end, and the repositories that moved are in the log.
    let mut results = Vec::new();
    let mut first_refusal = None;
    for r in &repos {
        match sync_one(p, ctx, r, point, quote) {
            Ok(v) => results.push(v),
            Err(e) => {
                if first_refusal.is_none() {
                    first_refusal = Some(e);
                }
            }
        }
    }
    match first_refusal {
        Some(e) => Err(e),
        None => Ok(json!({"repos": results})),
    }
}

fn sync_one(
    p: &Project,
    ctx: &crate::session::Ctx,
    r: &Repo,
    point: &str,
    quote: &str,
) -> R<Value> {
    // Nothing is judged or moved while a landing is under way: it merges into branches of this
    // repository and reads its main branch.
    if let Some(k) = landing_under_way(p) {
        return Err(from_key(
            "repo_sync.landing",
            &[("repo", &r.name), ("checkpoint", &k)],
        ));
    }
    let _repo_lock = crate::lock::repo(p, &r.name, &t("git.lock.step.sync", &[]))?;
    // What can be told without the network is judged first, and a stop for it costs no word of the human.
    let local = gitx::must(&r.path, &["rev-parse", &format!("refs/heads/{}", r.branch)]).ok();
    let Some(local) = local else {
        return Err(from_key(
            "repo_sync.no_branch",
            &[
                ("repo", &r.name),
                ("branch", &r.branch),
                ("path", &r.path.display().to_string()),
            ],
        ));
    };
    let Some(remote) = gitx::remote_of(&r.path) else {
        return stopped(p, r, point, "", &local, fail_no_remote(r));
    };
    if let Some(stop) = dirty_stop(r) {
        return stopped(p, r, point, &remote, &local, stop);
    }
    // The human's word, once, when the policy asks for it: taken under the repository's lock, before
    // the remote is reached.
    take_word(p, ctx, r, quote)?;
    match bring_in(r, &remote, &local) {
        Ok(ended) => recorded(p, r, point, &remote, ended),
        Err(stop) => stopped(p, r, point, &remote, &local, stop),
    }
}

fn fail_no_remote(r: &Repo) -> Stop {
    Stop {
        why: "no_remote",
        fail: from_key(
            "repo_sync.no_remote",
            &[("repo", &r.name), ("path", &r.path.display().to_string())],
        ),
    }
}

/// A tree with changes that are not committed, with the main branch checked out in it: a fast-forward
/// would have to write into the files those changes sit in. Where another branch is checked out the
/// main branch's name is moved without touching the tree, so the changes are not in the way.
fn dirty_stop(r: &Repo) -> Option<Stop> {
    let on_main = gitx::current_branch(&r.path).as_deref() == Some(r.branch.as_str());
    if on_main && gitx::has_uncommitted(&r.path) {
        return Some(Stop {
            why: "dirty",
            fail: from_key(
                "repo_sync.dirty",
                &[
                    ("repo", &r.name),
                    ("branch", &r.branch),
                    ("path", &r.path.display().to_string()),
                ],
            ),
        });
    }
    None
}

/// The first checkpoint of the plan whose landing turn is running now, if any.
fn landing_under_way(p: &Project) -> Option<String> {
    let pl = crate::plan::load(p).ok()?;
    pl.checkpoints
        .iter()
        .filter_map(|k| k["id"].as_str())
        .find(|k| crate::lock::turn_open(p, k))
        .map(str::to_string)
}

/// The human's word, once: when the policy asks and the workspace log holds none for the space, the
/// words are judged like any decision about a space and recorded; after that the space goes on as
/// `auto`. A space that does not ask needs no words, and is never refused for lacking them.
fn take_word(p: &Project, ctx: &crate::session::Ctx, r: &Repo, quote: &str) -> R<()> {
    if !p.policy.repo.asks() {
        return Ok(());
    }
    let space = p.space().to_string();
    if workspace::replay_workspace(p)?
        .sync_allowed
        .contains(&space)
    {
        return Ok(());
    }
    if quote.trim().is_empty() {
        return Err(from_key(
            "repo_sync.need_word",
            &[("repo", &r.name), ("space", &space)],
        ));
    }
    let said = intents::decide(
        p,
        ctx,
        crate::decisions::Kind::Policy,
        quote,
        &space,
        None,
        true,
        false,
    )?;
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    let mut fields = intents::said_fields(&said);
    fields["space"] = json!(space);
    events::append_to(
        p,
        &Scope::Workspace,
        Event::new("repo.sync.allowed", fields),
    )?;
    said.release();
    Ok(())
}

/// Fetch the remote's main branch and move the local one to it when that is a straight line forward.
fn bring_in(r: &Repo, remote: &str, local: &str) -> Result<Ended, Stop> {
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
    let moved = if gitx::current_branch(&r.path).as_deref() == Some(b.as_str()) {
        gitx::run(
            &r.path,
            &["merge", "--ff-only", "--quiet", &remote_tip],
            &[],
        )
    } else {
        gitx::run(
            &r.path,
            &["update-ref", &format!("refs/heads/{b}"), &remote_tip, local],
            &[],
        )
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
fn recorded(p: &Project, r: &Repo, point: &str, remote: &str, ended: Ended) -> R<Value> {
    let (from, to, moved, came, ahead) = match &ended {
        Ended::Moved(a, b, n) => (a.clone(), b.clone(), true, *n, 0),
        Ended::Current(c, ahead) => (c.clone(), c.clone(), false, 0, *ahead),
    };
    append(
        p,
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

/// A sync that stopped: recorded for a point `bf next` owes (so it does not give the step again and
/// again), then refused with its four parts. A sync no point asked for leaves no trace.
fn stopped(p: &Project, r: &Repo, point: &str, remote: &str, local: &str, stop: Stop) -> R<Value> {
    if point != POINT_MANUAL {
        append(
            p,
            "repo.sync.stopped",
            json!({"repo": r.name, "branch": r.branch, "remote": remote, "point": point,
                "from": local, "to": local, "why": stop.why}),
        )?;
    }
    Err(stop.fail)
}

/// Append an event of a sync to the workspace log, with the space and the intent it was made in.
fn append(p: &Project, kind: &str, mut data: Value) -> R<()> {
    data["space"] = json!(p.space());
    data["intent"] = json!(p.intent());
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    events::append_to(p, &Scope::Workspace, Event::new(kind, data))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// What `bf next` gives.

/// One step `bf next` owes: a repository and the point of the run the sync is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Owed {
    pub repo: String,
    pub point: String,
    /// What the coming stage is, for the note.
    pub stage: &'static str,
}

/// The repositories that have a remote and a main branch: only they can be brought in.
fn syncable(p: &Project) -> Vec<&Repo> {
    p.repos
        .iter()
        .filter(|r| gitx::branch_exists(&r.path, &r.branch) && gitx::remote_of(&r.path).is_some())
        .collect()
}

/// Whether the log holds no sync, and no stop, of this repository for the point of this intent.
fn unmade(ws: &WorkspaceState, p: &Project, repo: &str, point: &str) -> bool {
    !ws.synced.contains_key(&(
        p.space().to_string(),
        p.intent().to_string(),
        repo.to_string(),
        point.to_string(),
    ))
}

/// The syncs owed before the design of the intent starts (and before its code knowledge note is
/// written, which reads the main commit), and before a rewrite of the note the human asked for. Only
/// while the plan gate is not passed: that is when the design and the note happen. An old project with
/// one flat intent has no note and is not given the step.
fn owed_in_design(p: &Project, ws: &WorkspaceState) -> Vec<Owed> {
    if p.layout.is_flat() || !p.layout.has_intent() {
        return Vec::new();
    }
    let space = p.space().to_string();
    if !ws
        .intents
        .contains_key(&(space.clone(), p.intent().to_string()))
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for r in syncable(p) {
        if unmade(ws, p, &r.name, POINT_DESIGN) {
            out.push(Owed {
                repo: r.name.clone(),
                point: POINT_DESIGN.to_string(),
                stage: "design",
            });
            continue;
        }
        let n = ws
            .notes
            .get(&(space.clone(), r.name.clone()))
            .cloned()
            .unwrap_or_default();
        if n.marked && n.refreshes > 0 && unmade(ws, p, &r.name, &point_refresh(n.refreshes)) {
            out.push(Owed {
                repo: r.name.clone(),
                point: point_refresh(n.refreshes),
                stage: "refresh",
            });
        }
    }
    out
}

/// Whether a directive is the step that merges a checkpoint onto the main branch: the engine's close of the
/// last checkpoint, or the human's step that decides the merge. Earlier checkpoints do not touch main.
fn lands(d: &Value, last: &str) -> bool {
    let k = d["checkpoint"].as_str().unwrap_or("");
    !k.is_empty()
        && k == last
        && (d["action"] == "close-checkpoint"
            || (d["role"] == "human" && d["decides_merge"] == true && d["info"] != true))
}

/// The id of the last checkpoint of the plan, the one whose close merges onto the main branch.
fn last_checkpoint_id(p: &Project) -> String {
    crate::plan::load(p)
        .ok()
        .and_then(|pl| {
            crate::enforce::last_checkpoint(&pl).and_then(|k| k["id"].as_str().map(str::to_string))
        })
        .unwrap_or_default()
}

/// The syncs owed before the last checkpoint is merged onto the main branch.
fn owed_before_land(p: &Project, ws: &WorkspaceState, directives: &[Value]) -> Vec<Owed> {
    let last = last_checkpoint_id(p);
    if last.is_empty() || !directives.iter().any(|d| lands(d, &last)) {
        return Vec::new();
    }
    syncable(p)
        .into_iter()
        .filter(|r| unmade(ws, p, &r.name, &point_land(&last)))
        .map(|r| Owed {
            repo: r.name.clone(),
            point: point_land(&last),
            stage: "land",
        })
        .collect()
}

/// The directive for one owed sync. Where the space asks for the human's word and has none yet, it is
/// information (`info`, `needs_word`): the stage goes on, and the conductor asks the human once.
fn directive(p: &Project, ws: &WorkspaceState, o: &Owed) -> Value {
    let waits_for_word = p.policy.repo.asks() && !ws.sync_allowed.contains(p.space());
    let branch = p
        .repos
        .iter()
        .find(|r| r.name == o.repo)
        .map(|r| r.branch.clone())
        .unwrap_or_default();
    let checkpoint = o.point.strip_prefix("land-").unwrap_or("");
    let stage = t(
        &format!("repo_sync.stage.{}", o.stage),
        &[("checkpoint", checkpoint)],
    );
    let plain = format!("bf repo sync {} --for {}", o.repo, o.point);
    let mut d = json!({
        "role": "conductor", "action": "sync-main", "repo": o.repo, "branch": branch, "point": o.point,
        "stage": o.stage,
    });
    if waits_for_word {
        d["info"] = json!(true);
        d["needs_word"] = json!(true);
        d["command"] = json!(format!("{plain} --quote \"<the human's words>\""));
        d["note"] = json!(t(
            "repo_sync.next.note_ask",
            &[("repo", &o.repo), ("space", p.space()), ("stage", &stage)]
        ));
    } else {
        d["command"] = json!(plain);
        d["note"] = json!(t(
            "repo_sync.next.note",
            &[("repo", &o.repo), ("branch", &branch), ("stage", &stage)]
        ));
    }
    d
}

/// Put the syncs a coming stage is owed into the answer of `bf next`. Returns whether the stage is held
/// for them: while a design start or a merge waits for a sync, the answer carries the step and not the
/// stage's own directives (a designer, a code knowledge writer, the closing of the checkpoint), because
/// they would read the main commit as it is now. A step that waits for the human's word holds nothing.
pub fn before_stage(p: &Project, run_active: bool, design_only: bool, v: &mut Value) -> R<bool> {
    if p.repos.is_empty() || !p.layout.has_intent() {
        return Ok(false);
    }
    let ws = workspace::replay_workspace(p)?;
    let dirs: Vec<Value> = v["directives"].as_array().cloned().unwrap_or_default();
    let owed = if design_only {
        owed_in_design(p, &ws)
    } else if run_active {
        owed_before_land(p, &ws, &dirs)
    } else {
        Vec::new()
    };
    if owed.is_empty() {
        return Ok(false);
    }
    let steps: Vec<Value> = owed.iter().map(|o| directive(p, &ws, o)).collect();
    let holds = steps.iter().any(|d| d["info"] != true);
    let Some(list) = v["directives"].as_array_mut() else {
        return Ok(false);
    };
    if design_only && holds {
        // The stage has not started: nothing of it is given until the main branch is in.
        list.clear();
    } else if holds {
        // Only what merges is held back; the work of other checkpoints goes on.
        let waiting: Vec<String> = owed.iter().map(|o| o.point.clone()).collect();
        let last = last_checkpoint_id(p);
        let held = waiting.contains(&point_land(&last));
        list.retain(|d| !(held && lands(d, &last)));
    }
    let at = if holds { 0 } else { list.len() };
    for (i, d) in steps.into_iter().enumerate() {
        list.insert(at + i, d);
    }
    Ok(holds && design_only)
}
