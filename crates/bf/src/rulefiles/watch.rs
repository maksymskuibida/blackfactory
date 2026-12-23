//! Which rule files are watched, and what they hold.

use crate::around::way;
use crate::remote::own;
use crate::store::{layout, Project};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// A file larger than this is not read as a text.
pub const LIMIT: u64 = 256 * 1024;

/// What stands for the text of a file that is none, or is too large: this, and the hash of its bytes. No text holds a
/// NUL byte, so nothing else reads like it.
const RAW: &str = "\0raw:";
/// What stands for the text of a link that leads to no file: this, and where the link leads.
const LINK: &str = "\0link:";

/// Where the bytes of a file that is no text are kept, and the name of the state branch as it was last known.
const KEPT: &str = "rulefiles-kept";
const BRANCH: &str = "rulefiles.branch";

pub fn is_raw(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.starts_with(RAW))
}

/// Whether the text only stands for something that is no text.
pub fn stands_for_other(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.starts_with('\0'))
}

/// A text for the eyes of a reader.
pub fn shown(text: Option<&str>) -> String {
    use crate::strings::t;
    let Some(text) = text else {
        return t("rulefiles.no_file", &[]);
    };
    if let Some(hash) = text.strip_prefix(RAW) {
        return t("rulefiles.raw", &[("file", &format!("{KEPT}/{hash}"))]);
    }
    match text.strip_prefix(LINK) {
        Some(to) => t("rulefiles.link", &[("to", to)]),
        None => text.to_string(),
    }
}

/// The text that stands for a link to `to`.
pub fn link_text(to: &str) -> String {
    format!("{LINK}{to}")
}

/// The factory's repository as the watch sees it. It is read with no git process, so that a hook stays fast.
#[derive(Clone, Debug)]
pub struct Watch {
    pub top: PathBuf,
    /// The factory's folder below the top, with a closing `/`, or empty when they are the same.
    pub prefix: String,
    /// The rule files and rule folders outside `factory/`.
    pub roots: Vec<String>,
    /// Where bytes that are no text are kept.
    kept: PathBuf,
}

/// The top of the repository that holds the project, git's folder of it, and the project's folder below it.
fn repository(root: &Path) -> Option<(PathBuf, PathBuf, String)> {
    let root = fs::canonicalize(root).ok()?;
    let top = root.ancestors().find(|d| d.join(".git").exists())?;
    let dot = top.join(".git");
    let git = match dot.is_dir() {
        true => dot,
        false => {
            let text = fs::read_to_string(&dot).ok()?;
            top.join(text.trim().strip_prefix("gitdir:")?.trim())
        }
    };
    let below = root.strip_prefix(top).ok()?.to_string_lossy().to_string();
    let prefix = match below.is_empty() {
        true => below,
        false => format!("{below}/"),
    };
    Some((top.to_path_buf(), git, prefix))
}

/// The project's folder below the top of its repository, with a closing `/`, or empty.
pub fn prefix_of(p: &Project) -> String {
    repository(&p.root).map(|r| r.2).unwrap_or_default()
}

pub fn advice_path(prefix: &str) -> String {
    format!("{prefix}factory/policy.md")
}

/// The rule files and folders outside `factory/`: the repository's own ones, and what the head line `rules:`
/// of the policy's accepted text adds to them.
pub fn roots_of(policy: Option<&str>) -> Vec<String> {
    let mut out = own::RULE_ROOTS.map(str::to_string).to_vec();
    for r in own::rules_line(policy.unwrap_or("")).unwrap_or_default() {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// The same in the repository at `top`, where the paths that the policy adds are spelled as the disk spells them.
pub fn roots_in(top: &Path, policy: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for root in roots_of(policy) {
        let root = match own::RULE_ROOTS.contains(&&*root) {
            true => root,
            false => own::spelled(top, &root),
        };
        if !out.contains(&root) {
            out.push(root);
        }
    }
    out
}

/// The state branch as the engine last knew it. The configuration is no rule file, so an edit of the name there
/// switches no watch off. Before the engine kept a name, the configuration's counts.
fn state_branch(p: &Project, dir: &Path) -> String {
    let kept = fs::read_to_string(dir.join(BRANCH)).unwrap_or_default();
    match kept.trim() {
        "" => p.config.state_branch.trim().to_string(),
        name => name.to_string(),
    }
}

/// Keep the name of the state branch: `Some` for the branch of a sync, `None` for the first one that is known, which is
/// the one the configuration names, or else the one checked out.
pub fn keep_branch(p: &Project, synced: Option<&str>) {
    let dir = super::quick::dir(p);
    let file = dir.join(BRANCH);
    let known = state_branch(p, &dir);
    let name = match synced {
        Some(name) => Some(name.to_string()),
        None if file.exists() => None,
        None if known.is_empty() => checked_out(p),
        None => Some(known.clone()),
    };
    if let Some(name) = name.filter(|n| *n != known || !file.exists()) {
        let _ = crate::util::atomic_write(&file, name.as_bytes());
    }
}

fn checked_out(p: &Project) -> Option<String> {
    let (_, git, _) = repository(&p.root)?;
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")?;
    Some(branch.to_string())
}

/// The state branch, for the line that says that nothing is watched.
pub fn branch_shown(p: &Project) -> String {
    state_branch(p, &super::quick::dir(p))
}

impl Watch {
    /// The watch of the project, or `None` where nothing is watched: outside a repository, and while another branch
    /// than the state branch is checked out. Before a state branch is named, the branch checked out is taken.
    pub fn open(p: &Project, policy: Option<&str>) -> Option<Watch> {
        let (top, _, prefix) = repository(&p.root)?;
        let branch = checked_out(p)?;
        let dir = super::quick::dir(p);
        let state = state_branch(p, &dir);
        if !state.is_empty() && state != branch {
            return None;
        }
        Some(Watch {
            roots: roots_in(&top, policy),
            top,
            prefix,
            kept: dir.join(KEPT),
        })
    }

    pub fn is_rule(&self, path: &str) -> bool {
        own::is_rule(&format!("{}factory", self.prefix), &self.roots, path)
    }

    /// Whether the path is one that the watch looks for by its name, and not only as a file of a rules folder.
    fn is_named(&self, path: &str) -> bool {
        path.starts_with(&format!("{}factory/", self.prefix))
            || self.roots.iter().any(|r| r == path)
    }

    /// Where the first link above `path` leads, below the top of the repository.
    pub fn linked_above(&self, path: &str) -> Option<String> {
        let mut at = self.top.clone();
        let mut parts: Vec<&str> = path.split('/').collect();
        parts.pop();
        parts.into_iter().find_map(|part| {
            at.push(part);
            let to = fs::read_link(&at).ok()?;
            Some(to.to_string_lossy().to_string())
        })
    }

    /// What the file at `path` holds now, as it is compared ([`canon`]), or `None` when there is no file. A link to a
    /// file is read through. A link that leads to a folder or nowhere is what it is: a change of its own, because
    /// nobody sees what comes and goes behind it.
    pub fn now(&self, path: &str) -> Option<String> {
        if let Some(to) = self.linked_above(path) {
            return self.is_named(path).then(|| link_text(&to));
        }
        let file = self.top.join(path);
        let meta = fs::metadata(&file).ok();
        if !meta.as_ref().is_some_and(fs::Metadata::is_file) {
            let link = fs::read_link(&file).ok();
            return link.map(|to| link_text(&to.to_string_lossy()));
        }
        if meta.is_some_and(|m| m.len() <= LIMIT) {
            if let Ok(Ok(text)) = fs::read(&file).map(String::from_utf8) {
                if !text.contains('\0') {
                    return canon(&self.prefix, path, Some(text));
                }
            }
        }
        let hash = crate::util::sha256_file(&file).unwrap_or_default();
        Some(format!("{RAW}{hash}"))
    }

    /// What the file at `path` holds against its accepted state. `link` is where it led when it was accepted as a link.
    /// Any other link reads as a link, also when it leads to the same text, and so does an accepted one whose own target
    /// became a link: nothing is written through either.
    pub fn seen(&self, path: &str, link: Option<&str>) -> Option<String> {
        match self.link(path) {
            Some(to) if link != Some(&*to) || !self.leads_to_a_file(path, &to) => {
                Some(link_text(&to))
            }
            _ => self.now(path),
        }
    }

    /// Whether the target of the link at `path` is a file with no further link on the way to it. The way outside the
    /// repository is not looked at, but only a link that says so may lead back in.
    pub fn leads_to_a_file(&self, path: &str, to: &str) -> bool {
        let file = self.top.join(path);
        let top = fs::canonicalize(&self.top).unwrap_or_else(|_| self.top.clone());
        let Some(real) = fs::canonicalize(&file).ok().filter(|real| real.is_file()) else {
            return false;
        };
        let to = Path::new(to);
        let inside = to.strip_prefix(&self.top).or(to.strip_prefix(&top)).ok();
        let at = match inside {
            Some(rest) => below_top("", &rest.to_string_lossy()),
            None => below_top(path, &to.to_string_lossy()),
        };
        match (at, real.strip_prefix(&top)) {
            (Some(at), Ok(real)) => real == Path::new(&at),
            (None, Err(_)) => file.parent().is_some_and(|dir| !dir.join(to).is_symlink()),
            _ => false,
        }
    }

    /// Whether [`Watch::write`] would bring a text into the file at `path` as it stands now: not below a linked folder, not
    /// in the place of a link that nobody accepted, and not through an accepted one that leads out of the repository.
    pub fn can_be_written(&self, path: &str, link: Option<&str>) -> bool {
        if self.linked_above(path).is_some() || stands_for_other(self.seen(path, link).as_deref()) {
            return false;
        }
        if self.link(path).is_none() {
            return true;
        }
        let top = fs::canonicalize(&self.top).unwrap_or_else(|_| self.top.clone());
        fs::canonicalize(self.top.join(path)).is_ok_and(|to| to.starts_with(top))
    }

    /// Where the link at `path` leads, when it is a link to a file.
    pub fn link(&self, path: &str) -> Option<String> {
        let file = self.top.join(path);
        let to = fs::read_link(&file).ok().filter(|_| file.is_file())?;
        Some(to.to_string_lossy().to_string())
    }

    /// Keep the bytes of the file at `path` when `text` stands for them, so that they are never lost.
    pub fn keep_bytes(&self, path: &str, text: Option<&str>) -> std::io::Result<()> {
        let Some(hash) = text.and_then(|t| t.strip_prefix(RAW)) else {
            return Ok(());
        };
        let to = self.kept.join(hash);
        if to.exists() {
            return Ok(());
        }
        fs::create_dir_all(&self.kept)?;
        let part = to.with_extension("part");
        fs::copy(self.top.join(path), &part)?;
        fs::rename(part, to)
    }

    /// The paths of the rule files that are on the disk.
    pub fn on_disk(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let factory = format!("{}factory", self.prefix);
        for name in ["policy.md", "policy.toml"] {
            self.take(&format!("{factory}/{name}"), &mut out);
        }
        let spaces = format!("{factory}/spaces");
        for space in names(&self.top.join(&spaces)) {
            for name in ["policy.toml", own::SPACE_RULES] {
                let path = format!("{spaces}/{space}/{name}");
                // Below a folder that is a link, only what is there counts.
                if self.top.join(&path).symlink_metadata().is_ok() {
                    self.take(&path, &mut out);
                }
            }
        }
        for root in &self.roots {
            self.take(root, &mut out);
        }
        out
    }

    fn take(&self, path: &str, out: &mut BTreeSet<String>) {
        let at = self.top.join(path);
        // A link to a folder may lead anywhere, itself included.
        let one = at.is_file() || at.is_symlink() || self.linked_above(path).is_some();
        if one {
            if self.is_rule(path) {
                out.insert(path.to_string());
            }
            return;
        }
        for name in names(&at) {
            self.take(&format!("{path}/{name}"), out);
        }
    }

    /// Every rule file on the disk and every path of `known`, with what it holds.
    pub fn all<'a>(
        &self,
        known: impl Iterator<Item = &'a String>,
    ) -> BTreeMap<String, Option<String>> {
        let mut paths = self.on_disk();
        paths.extend(known.filter(|p| self.is_rule(p)).cloned());
        paths
            .into_iter()
            .map(|p| {
                let now = self.now(&p);
                (p, now)
            })
            .collect()
    }

    /// Write `text` as the text of `path`, or take the file away for `None`. A link is written through only when it is
    /// the one that was accepted, `link`, and stays inside the repository. Any other link gives way to a file. The
    /// section on the way of building stays as it is, or as `section` has it when the file is gone.
    pub fn write(
        &self,
        path: &str,
        text: Option<&str>,
        section: Option<&str>,
        link: Option<&str>,
    ) -> std::io::Result<()> {
        let refused = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let gone = |file: &Path| match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        if self.linked_above(path).is_some() {
            return Err(refused());
        }
        let mut file = self.top.join(path);
        let raw = fs::read_to_string(&file).ok();
        if let Some(to) = text.and_then(|t| t.strip_prefix(LINK)) {
            gone(&file)?;
            return std::os::unix::fs::symlink(to, &file);
        }
        let bytes = match text.and_then(|t| t.strip_prefix(RAW)) {
            Some(hash) => Some(fs::read(self.kept.join(hash))?),
            None => {
                render(&self.prefix, path, text, raw.as_deref().or(section)).map(String::into_bytes)
            }
        };
        let Some(bytes) = bytes else {
            return gone(&file);
        };
        if let Ok(to) = fs::read_link(&file) {
            let to = to.to_string_lossy();
            if link == Some(&*to) {
                if !self.leads_to_a_file(path, &to) {
                    return Err(refused());
                }
                file = fs::canonicalize(&file)?;
                if !file.starts_with(&self.top) {
                    return Err(refused());
                }
            } else {
                gone(&file)?;
            }
        }
        let mode = fs::metadata(&file).map(|m| m.permissions()).ok();
        crate::util::atomic_write(&file, &bytes)?;
        match mode {
            Some(mode) => fs::set_permissions(&file, mode),
            None => Ok(()),
        }
    }
}

/// Where a link at `path` leads, from the top of the repository. `None` when it leads out of it.
pub fn below_top(path: &str, to: &str) -> Option<String> {
    if to.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    for part in to.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    out.sort();
    out
}

/// The text of a rule file as it is compared and accepted. For the advisor's text the section on the way of building
/// is left out, and blank lines are made even, because the section brings its own. What is then empty is no file.
/// Any other file is taken as it is.
pub fn canon(prefix: &str, path: &str, text: Option<String>) -> Option<String> {
    let text = text?;
    if path != advice_path(prefix) {
        return Some(text);
    }
    let rest = way::split(&text).0;
    let mut out: Vec<&str> = Vec::new();
    for line in rest.lines() {
        let blank = line.trim().is_empty();
        let after_blank = out.last().is_none_or(|l| l.is_empty());
        if blank && after_blank {
            continue;
        }
        if line.starts_with("## ") && !after_blank {
            out.push("");
        }
        out.push(if blank { "" } else { line });
    }
    let whole = out.join("\n");
    let whole = whole.trim_end();
    (!whole.is_empty()).then(|| format!("{whole}\n"))
}

/// The accepted `text` as the file is to hold it: with the section on the way of building that `raw`, the file as
/// it is now, holds. It goes before the heading it stood before, or to the end.
pub fn render(prefix: &str, path: &str, text: Option<&str>, raw: Option<&str>) -> Option<String> {
    if path != advice_path(prefix) {
        return text.map(str::to_string);
    }
    let Some(section) = raw.and_then(|r| way::split(r).1) else {
        return text.map(str::to_string);
    };
    let text = text.unwrap_or("");
    let raw = raw.unwrap_or("");
    let next = raw
        .lines()
        .skip_while(|l| Some(l.trim_end()) != section.lines().next().map(str::trim_end))
        .skip(1)
        .find(|l| l.starts_with("## "));
    let at = next.and_then(|n| {
        let mut from = 0;
        text.split_inclusive('\n').find_map(|l| {
            let here = from;
            from += l.len();
            (l.trim_end() == n.trim_end()).then_some(here)
        })
    });
    let (before, after) = text.split_at(at.unwrap_or(text.len()));
    let parts = [before.trim_end(), &section, after.trim_end()];
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    Some(format!("{}\n", parts.join("\n\n")))
}

/// The files the doctor names: rule files that are not watched because they are no text, too large or a link that
/// leads on to another one. One that had an accepted text before stays watched, and is a change.
pub fn unwatched(p: &Project) -> Vec<String> {
    let q = super::quick::fresh(p).unwrap_or_default();
    let Some(w) = super::turn::watch_of(p, &q) else {
        return Vec::new();
    };
    super::propose::states(&w, &q)
        .into_iter()
        .filter(|(path, now)| match q.files.get(path) {
            Some(held) => stands_for_other(now.as_deref()) && held.text == *now,
            None => is_raw(now.as_deref()),
        })
        .map(|(path, _)| path)
        .collect()
}

/// The advisor's text as the file holds it.
pub fn advice_now(p: &Project) -> Option<String> {
    fs::read_to_string(layout::advice_file(&p.root)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "factory/policy.md";
    const WAY: &str = "## The way of building\n\nIn small steps.\n";

    fn canon_of(text: &str) -> Option<String> {
        canon("", P, Some(text.to_string()))
    }

    #[test]
    fn the_way_of_building_makes_no_difference_wherever_it_stands() {
        let plain = "# Policy\n\nBe kind.\n\n## Next\nb\n";
        let base = canon_of(plain);
        assert_eq!(base.as_deref(), Some(plain));
        for with in [
            format!("{plain}\n{WAY}"),
            format!("# Policy\n\nBe kind.\n\n{WAY}\n## Next\nb\n"),
            format!("{WAY}\n{plain}"),
        ] {
            let got = canon_of(&with);
            if with.starts_with("## The way") {
                // Text without a heading of its own before it belongs to the section.
                assert_eq!(got.as_deref(), Some("## Next\nb\n"));
                continue;
            }
            assert_eq!(got, base, "{with}");
            assert_eq!(
                canon("", P, render("", P, base.as_deref(), Some(&with))),
                base
            );
            assert!(render("", P, base.as_deref(), Some(&with))
                .unwrap()
                .contains("In small steps."));
        }
        assert_ne!(canon_of("# Policy\n\nBe cruel.\n\n## Next\nb\n"), base);
    }

    #[test]
    fn a_policy_that_holds_the_section_alone_is_no_text() {
        assert_eq!(canon_of(WAY), None);
        assert_eq!(render("", P, None, Some(WAY)).as_deref(), Some(WAY));
        assert_eq!(render("", P, None, Some("x\n")), None);
        // Another file is taken as it is.
        assert_eq!(
            canon("", "CLAUDE.md", Some(WAY.into())).as_deref(),
            Some(WAY)
        );
    }

    #[test]
    fn the_head_line_adds_paths_and_takes_none_away() {
        let own = ["CLAUDE.md", ".claude/CLAUDE.md", ".claude/rules"];
        assert_eq!(roots_of(None), own);
        assert_eq!(
            roots_of(Some("rules: docs/rules, CLAUDE.md\n")),
            [&own[..], &["docs/rules"]].concat()
        );
    }
}
