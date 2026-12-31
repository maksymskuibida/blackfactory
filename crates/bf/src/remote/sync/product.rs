//! What a sync does not send: commits with a product file to the main branch of a repository that holds the code. Nobody
//! looks at a diff before a sync, so whoever wants to publish the product there says so with a push of their own. Every other
//! branch goes as it is, and its commits are listed. This is asked last, when the commits stand on top of the remote's and
//! every other check has passed: the printed push then sends just what was checked.

use super::state_branch::is_picked_in;
use super::{Report, Run};
use crate::refusal::{from_key, Fail, Refusal, R};
use crate::remote::leave::{self, on_it, on_it::Main};
use crate::remote::own::Own;
use crate::remote::told::{news_of, rules_of};
use crate::remote::{apart, notice, shown_dir, shown_name, Factory, Upstream};
use crate::store::{layout, Project};
use crate::strings::t;
use std::collections::BTreeSet;

/// How many files a "no" names before it counts the rest.
const NAMED_FILES: usize = 20;

fn in_short(files: &BTreeSet<String>) -> String {
    let named: Vec<&str> = files.iter().take(NAMED_FILES).map(String::as_str).collect();
    let named = named.join(", ");
    match files.len().saturating_sub(NAMED_FILES) {
        0 => named,
        n => t(
            "sync.files.more",
            &[("files", &named), ("n", &n.to_string())],
        ),
    }
}

/// The main branch that the project's configuration names. The default of a missing line is no name.
fn named_main(f: &Factory) -> Option<String> {
    let text = std::fs::read_to_string(layout::config_file(&f.p.root)).ok()?;
    let config: toml::Value = toml::from_str(&text).ok()?;
    let name = config.get("main_branch")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The branch that the remote names as its first, asked of it now. None when it names none or does not answer.
fn first_of(f: &Factory, remote: &str) -> R<Option<String>> {
    let said = f.git_remote(&["ls-remote", "--symref", remote, "HEAD"])?;
    let first = said.stdout.lines().next().unwrap_or_default();
    let name = first.strip_prefix("ref: refs/heads/");
    Ok(name.and_then(|rest| Some(rest.split_once('\t')?.0.to_string())))
}

/// Whether the branch holds nothing but files of the factory on the remote, as of the last fetch.
fn is_state_alone(f: &Factory, own: &Own, up: &Upstream) -> R<bool> {
    let Some(there) = f.commit_of(&up.tracking)? else {
        return Ok(false);
    };
    let files = f.list(&["ls-tree", "-r", "-z", "--name-only", &there])?;
    Ok(!files.iter().any(|path| own.is_product(path)))
}

/// Whether somebody picked this branch for the state: on this machine, or as the configuration here or the one on the branch
/// says, which every clone brings along.
pub(super) fn is_picked(f: &Factory, up: &Upstream) -> R<bool> {
    let there = up.merge.strip_prefix("refs/heads/").unwrap_or(&up.merge);
    if notice::is_picked(f.p, there) {
        return Ok(true);
    }
    let here = std::fs::read_to_string(layout::config_file(&f.p.root)).unwrap_or_default();
    let spec = format!("{}:{}", up.tracking, f.config_path());
    let texts = [Some(here), f.blob_whole(&spec)?];
    let names = [there, &f.state_branch().unwrap_or_default()];
    let is_it = |text: &String| names.iter().any(|name| is_picked_in(text, name));
    Ok(texts.iter().flatten().any(is_it))
}

/// Where a sync pushes. A workspace holds no code, unless it lists its own folder. The main branch of the code is the one of the
/// remote with the name in the configuration, and the first one of the remote unless that carries the factory's state alone.
/// Only a sync that `may_ask` reaches the remote for its first branch.
pub(super) fn is_main(f: &Factory, own: &Own, up: &Upstream, may_ask: bool) -> R<Main> {
    let there = up.merge.strip_prefix("refs/heads/").unwrap_or(&up.merge);
    if is_picked(f, up)? {
        return Ok(Main::Picked);
    }
    let named = match f.p.workspace {
        true => match f.p.repos.iter().find(|r| r.path == f.top) {
            Some(code) => Some(code.branch.clone()),
            None => return Ok(Main::No),
        },
        false => named_main(f),
    };
    if named.as_deref() == Some(there) {
        return Ok(Main::Named);
    }
    if is_state_alone(f, own, up)? {
        return Ok(Main::No);
    }
    if !may_ask {
        return Ok(Main::Unasked);
    }
    let usual = &f.p.config.main_branch;
    Ok(match first_of(f, &up.remote)? {
        Some(first) if first == there => Main::First,
        // Nothing says which branch it is, so the usual name counts.
        None if named.is_none() && usual == there => Main::Named,
        _ => Main::No,
    })
}

/// The commits here over which a sync would stop, as of the last fetch.
pub(super) fn known(f: &Factory, own: &Own, up: &Upstream) -> R<Vec<String>> {
    let (Some(there), Some(here)) = (f.commit_of(&up.tracking)?, f.commit_of("HEAD")?) else {
        return Ok(Vec::new());
    };
    let base = f.git(&["merge-base", &here, &there])?;
    if !base.ok {
        return Ok(Vec::new());
    }
    let since = (Some(there.as_str()), base.stdout.as_str());
    let is_product = |path: &str| own.is_product(path);
    Ok(on_it::with_a_product_file(f, since, &here, &is_product)?.commits)
}

/// What stays the same of each commit here with a product file that the remote lacks when a sync puts it on others: when it
/// was written, its subject and its files.
pub(crate) fn told_apart(p: &Project) -> R<BTreeSet<String>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(BTreeSet::new());
    };
    let Some(up) = f
        .state_branch()
        .map(|b| f.upstream(&b))
        .transpose()?
        .flatten()
    else {
        return Ok(BTreeSet::new());
    };
    let own = Own::read(&f)?;
    let is_product = |path: &str| own.is_product(path);
    let there = f.commit_of(&up.tracking)?;
    let base = match &there {
        // Nothing of the head goes to a branch that shares no commit with it.
        Some(there) => match apart::meet(&f, "HEAD", there)? {
            Some(base) => base,
            None => return Ok(BTreeSet::new()),
        },
        None => f.must(&["hash-object", "-t", "tree", "/dev/null"])?,
    };
    let since = (there.as_deref(), base.as_str());
    let found = on_it::with_a_product_file(&f, since, "HEAD", &is_product)?;
    let commits = found.commits.iter().filter_map(|c| c.split(' ').next());
    let words = [
        "log",
        "--no-walk",
        "--name-only",
        "--no-renames",
        "--format=%x01%at %s",
    ];
    let args: Vec<&str> = words.into_iter().chain(commits).collect();
    if found.is_empty() {
        return Ok(BTreeSet::new());
    }
    let all = f.must(&args)?;
    let all = all.split('\u{1}').map(str::trim).filter(|c| !c.is_empty());
    Ok(all.map(str::to_string).collect())
}

/// Whether this is the "no" over product files, and the step that says what the sync did here, when it has one.
pub(crate) fn of_product(no: &Refusal) -> Option<Option<String>> {
    if no.refused != t("sync.refuse.product.refused", &[]) {
        return None;
    }
    let came = t("sync.product.came", &[("news", "")]);
    let first = no.do_this.first().filter(|step| step.starts_with(&came));
    Some(first.cloned())
}

/// The "no" with what the sync brought here before it, as the first step: no later sync says that again.
pub(super) fn with_what_came(e: Fail, report: &Report) -> Fail {
    // These are said with every "no".
    let said = Report {
        unfinished: Vec::new(),
        kept: Vec::new(),
        short: Vec::new(),
        ..report.clone()
    };
    let news = [news_of(&said), rules_of(&said)].concat().join(" ");
    match e {
        Fail::Refused(mut no) if !news.is_empty() => {
            no.do_this
                .insert(0, t("sync.product.came", &[("news", &news)]));
            Fail::Refused(no)
        }
        e => e,
    }
}

impl Run<'_, '_> {
    /// Why this sync goes to the main branch of the code, in words. None when it does not.
    fn is_to_main(&self) -> R<Option<String>> {
        let there = self.up.merge.trim_start_matches("refs/heads/");
        let of = [("there", there), ("remote", &self.up.remote)];
        Ok(match is_main(&self.f, &self.own, &self.up, true)? {
            Main::Named => Some(t("sync.product.main.named", &of)),
            Main::First => Some(t("sync.product.main.first", &of)),
            Main::Picked => Some(t("sync.product.main.picked", &of)),
            Main::No | Main::Unasked => None,
        })
    }

    /// The "no" on the way to the main branch of the code when a commit up to `head` that the remote, at `tip`, lacks holds a
    /// product file. The commits stand on `tip`.
    pub(super) fn guard_product(&mut self, tip: Option<&str>, head: &str) -> R<()> {
        // The waiting branch is no main branch. What it holds is asked about when it is taken in. For a branch that somebody
        // picked nobody agreed to publish the code there either.
        if self.ask.waiting && !is_picked(&self.f, &self.up)? {
            return Ok(());
        }
        let empty = self.empty()?;
        let is_product = |path: &str| self.own.is_product(path);
        let since = (tip, tip.unwrap_or(&empty));
        let found = on_it::with_a_product_file(&self.f, since, head, &is_product)?;
        if found.is_empty() {
            return Ok(());
        }
        let main = self.is_to_main()?;
        // The first push of a branch sends the whole history, whatever the branch is for.
        if main.is_none() && tip.is_some() {
            return Ok(());
        }
        self.is_held_back = true;
        let key = match (tip, &main) {
            (Some(_), _) if is_picked(&self.f, &self.up)? => "sync.refuse.product_picked",
            (Some(_), _) => "sync.refuse.product",
            (None, Some(_)) => "sync.refuse.product_first",
            (None, None) => "sync.refuse.product_fresh",
        };
        Err(self.product_no(key, &found, head, main.zip(tip))?)
    }

    /// The "no" over these product files, with the push that sends everything up to `head` on purpose. `to_main` is why the
    /// branch is no place for them, and the commit that the remote has.
    pub(super) fn product_no(
        &self,
        key: &str,
        found: &on_it::Product,
        head: &str,
        to_main: Option<(String, &str)>,
    ) -> R<Fail> {
        let branch = self.report.branch.clone();
        let commits = leave::in_short(&found.commits.join("\n"))?;
        let files = in_short(&found.files);
        let (remote, to) = (shown_name(&self.up.remote), shown_name(&self.up.merge));
        let top = shown_dir(&self.f.top);
        let to_push = [
            ("top", &*top),
            ("remote", &remote),
            ("commit", head),
            ("to", &to),
        ];
        let push = t("sync.product.command.push", &to_push);
        let main = match &to_main {
            Some((main, _)) => main.clone(),
            None => self.is_to_main()?.unwrap_or_default(),
        };
        let mut of = vec![
            ("branch", branch.as_str()),
            ("main", &main),
            ("remote", &self.up.remote),
            ("commits", &commits),
            ("files", &files),
            ("push", &push),
        ];
        // Where the remote has nothing yet there is no commit to go back to.
        let Some((_, tip)) = to_main else {
            return Ok(from_key(key, &of));
        };
        let (name, keep) = on_it::keep_back(&self.f, &branch, head, tip)?;
        of.extend([("name", name.as_str()), ("keep", &keep)]);
        Ok(from_key(key, &of))
    }

    /// The "no" for a waiting branch whose commits from `base` to `commit` hold a product file that `tip` lacks.
    pub(super) fn guard_product_waiting(&self, base: &str, commit: &str, tip: &str) -> R<()> {
        let is_product = |path: &str| self.own.is_product(path);
        let since = (Some(tip), base);
        let found = on_it::with_a_product_file(&self.f, since, commit, &is_product)?;
        if found.is_empty() || self.is_to_main()?.is_none() {
            return Ok(());
        }
        let commits = leave::in_short(&found.commits.join("\n"))?;
        let top = shown_dir(&self.f.top);
        let to_look = [("top", &*top), ("base", base), ("commit", commit)];
        let look = t("sync.product.command.look", &to_look);
        let of = [("commits", commits.as_str()), ("look", &look)];
        Err(from_key("join.refuse.product_waits", &of))
    }
}
