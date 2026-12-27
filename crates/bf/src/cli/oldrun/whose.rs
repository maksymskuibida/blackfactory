//! Whose a working copy, a clone or a folder is: of another intent or old run, or of the move in hand. The engine goes by
//! the cleanup lists of the intents, and by what the old runs wrote down of their worktrees. Where these do not say, or
//! where the move in hand has a claim too, nobody else owns the place, and the human is asked about it as before.

use super::super::cleanup_cmd;
use super::reading_cmd::target;
use crate::oldrun::facts::Facts;
use crate::oldrun::outside_git::{folders_of, OutsideGit};
use crate::oldrun::state::{self, Entry};
use crate::project::worktrees::{parse_porcelain, resolved, Worktree};
use crate::refusal::R;
use crate::standing::cleanup_kept::kept_targets;
use crate::standing::{old_places, old_runs};
use crate::statecache::Cx;
use crate::store::{layout, Project};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The folders that somebody has a claim to, by their resolved paths.
#[derive(Default)]
struct Claims {
    mine: BTreeSet<String>,
    others: BTreeMap<String, BTreeSet<String>>,
}

/// How long the longest of these folders is that is this place or lies around it. Nothing for none.
fn nearest<'a>(at: &str, all: impl Iterator<Item = &'a String>) -> Option<&'a String> {
    let around = all.filter(|x| Path::new(at).starts_with(x.as_str()));
    around.max_by_key(|x| x.len())
}

impl Claims {
    /// The intents whose claim to this place is nearer than any of the move in hand.
    fn of(&self, at: &str) -> Option<&BTreeSet<String>> {
        let theirs = nearest(at, self.others.keys())?;
        let mine = nearest(at, self.mine.iter());
        let is_nearer = mine.is_none_or(|x| x.len() < theirs.len());
        self.others.get(theirs).filter(|_| is_nearer)
    }
}

/// The claims of the intents, by their cleanup lists. While no intent has the move in hand, one of them may be the one
/// that takes it, so none counts.
fn claims(cx: &mut Cx, run: &str, f: &Facts) -> R<Claims> {
    let p = &cx.project().clone();
    let at = |x: &Path| resolved(&p.root.join(x));
    let mut all = Claims::default();
    all.mine.insert(at(&p.root));
    all.mine.extend(p.repos.iter().map(|r| at(&r.path)));
    all.mine.extend(folders_of(f).iter().map(|x| at(&x.path)));
    let Some(q) = target(cx, run)? else {
        return Ok(all);
    };
    let own = cleanup_cmd::own_folders(&mut cx.at(&q));
    all.mine.extend(own.iter().map(|x| at(&x.path)));
    let mover = [q.space(), q.intent()].join("/");
    let there = layout::intents_of(&p.root);
    let archived: BTreeSet<(String, String)> = {
        let intents = cx.registry()?.intents.iter();
        let away = intents.filter(|(_, x)| x.archived);
        away.map(|(name, _)| name.clone()).collect()
    };
    for (name, paths) in kept_targets(p) {
        let paths = paths.iter().map(|x| at(x.as_ref()));
        if name == mover {
            all.mine.extend(paths);
            continue;
        }
        let of = name.split_once('/');
        let of = of.map(|(space, intent)| (space.to_string(), intent.to_string()));
        if !of.is_some_and(|x| there.contains(&x) && !archived.contains(&x)) {
            continue;
        }
        for path in paths {
            all.others.entry(path).or_default().insert(name.clone());
        }
    }
    Ok(all)
}

/// The worktrees of the project's repositories, by their resolved paths.
fn worktrees(p: &Project) -> BTreeMap<String, Worktree> {
    let repos = p.repos.iter().map(|r| &r.path).chain([&p.root]);
    let listing = |repo: &PathBuf| {
        let args = ["worktree", "list", "--porcelain"];
        let out = crate::gitx::run(repo, &args, &[]).ok()?;
        out.ok.then(|| parse_porcelain(&out.stdout))
    };
    let all = repos.filter_map(listing).flatten();
    all.map(|w| (resolved(&w.path), w)).collect()
}

/// What the run in hand made itself. This goes before every claim of another: a worktree of a session can hold copies of
/// two runs, and what one of them approved there is a question of that one.
struct Own {
    /// Where its copies lie, by its log and by what stands beside it.
    paths: Vec<PathBuf>,
    /// Its work folder, with a slash at both ends, and the folders in it that belong to other intents and runs. The first
    /// run of a project has the work folder of all of them.
    folder: String,
    not_its: Vec<String>,
}

impl Own {
    fn of(p: &Project, run: &str, log: &Path) -> Own {
        let mains = p.repos.iter().map(|r| resolved(&r.path));
        let mains: BTreeSet<String> = mains.chain([resolved(&p.root)]).collect();
        let paths = old_places::of_run(&p.root, &p.state_dir(), run, log).paths;
        // A run that worked in a main checkout does not own all that lies in there.
        let paths = paths.into_iter().filter(|x| !mains.contains(x));
        let work = |space: &str, intent: &str| {
            let layout = layout::Layout::new(p.root.clone()).with_intent(space, intent);
            let folder = layout.ok()?.work_dir();
            let below = folder
                .strip_prefix(&p.root)
                .ok()?
                .to_string_lossy()
                .into_owned();
            Some(["/", &below, "/"].concat())
        };
        let mine = run.split_once('/').and_then(|(s, i)| work(s, i));
        let folder = mine.unwrap_or_default();
        let others = layout::intents_of(&p.root).into_iter();
        let others = others.filter_map(|(space, intent)| work(&space, &intent));
        Own {
            paths: paths.map(PathBuf::from).collect(),
            not_its: others.filter(|x| *x != folder).collect(),
            folder,
        }
    }

    /// Whether this place is a copy of the run, lies in one, holds one, or lies in the work folder of the run.
    fn has(&self, at: &str) -> bool {
        let place = Path::new(at);
        let by_copy = |x: &PathBuf| place.starts_with(x) || x.starts_with(place);
        let below = [at, "/"].concat();
        let in_folder = !self.folder.is_empty()
            && below.contains(&self.folder)
            && !self.not_its.iter().any(|x| below.contains(x));
        in_folder || self.paths.iter().any(by_copy)
    }
}

/// The places of what a look at the run found that belong to another intent or old run, each with their names.
pub(super) fn owners(
    cx: &mut Cx,
    run: &str,
    log: &Path,
    f: &Facts,
    found: &OutsideGit,
) -> R<BTreeMap<String, Vec<String>>> {
    let places = found.places();
    if places.is_empty() {
        return Ok(BTreeMap::new());
    }
    let p = &cx.project().clone();
    let claims = claims(cx, run, f)?;
    let own = Own::of(p, run, log);
    let known = worktrees(p);
    let one = |place: &String| Worktree {
        path: place.into(),
        branch: known
            .get(&resolved(place.as_ref()))
            .map(|w| w.branch.clone())
            .unwrap_or_default(),
        head: String::new(),
        bare: false,
        locked: false,
        prunable: false,
    };
    let copies: Vec<Worktree> = places.iter().map(one).collect();
    let runs = old_places::runs(&p.root, &p.state_dir(), &copies.iter().collect::<Vec<_>>());
    // A run that waits no more leaves its worktrees to nobody, as the cleanup list says too.
    let mut keeps = old_runs::unhandled(&p.root, &p.state_dir());
    let states = state::read(&p.state_dir()).into_iter();
    let aside = states.filter(|(_, x)| matches!(x, Entry::Aside { .. }));
    keeps.extend(aside.map(|(run, _)| run));
    let mut all = BTreeMap::new();
    for (place, copy) in places.into_iter().zip(&copies) {
        let at = resolved(&copy.path);
        let of_runs = runs.get(&copy.path).map(Vec::as_slice).unwrap_or_default();
        if own.has(&at) || of_runs.iter().any(|x| x == run) {
            continue;
        }
        let is_mine = claims.mine.contains(&at);
        let of: Vec<String> = match claims.of(&at) {
            Some(of) => of.iter().cloned().collect(),
            None if is_mine => continue,
            None => {
                let of = of_runs.iter().filter(|x| keeps.contains(x));
                of.cloned().collect()
            }
        };
        if !of.is_empty() {
            all.insert(place, of);
        }
    }
    Ok(all)
}
