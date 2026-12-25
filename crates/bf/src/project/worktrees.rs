//! The git worktrees of a repository as `git worktree list --porcelain` prints them, and which of them no
//! cleanup entry names ("nobody's"). The text is parsed here; running git is the caller's.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: String,
    /// The branch, without `refs/heads/`; empty for a detached head.
    pub branch: String,
    pub bare: bool,
    pub locked: bool,
    pub prunable: bool,
}

/// Parses the porcelain list. Blocks are apart by an empty line; the first block is the main worktree.
pub fn parse_porcelain(text: &str) -> Vec<Worktree> {
    let mut out = Vec::new();
    let mut cur: Option<Worktree> = None;
    for line in text.lines().chain(std::iter::once("")) {
        if line.is_empty() {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            continue;
        }
        let (key, val) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            cur = Some(Worktree {
                path: PathBuf::from(val),
                head: String::new(),
                branch: String::new(),
                bare: false,
                locked: false,
                prunable: false,
            });
            continue;
        }
        let Some(w) = cur.as_mut() else { continue };
        match key {
            "HEAD" => w.head = val.to_string(),
            "branch" => w.branch = val.strip_prefix("refs/heads/").unwrap_or(val).to_string(),
            "bare" => w.bare = true,
            "locked" => w.locked = true,
            "prunable" => w.prunable = true,
            _ => {}
        }
    }
    out
}

/// A path with `.`, `..` and a closing slash taken out, by its words alone.
pub(crate) fn norm(p: &Path) -> String {
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

/// The path with its links resolved, as far as it is on the disk; the rest as written.
pub(crate) fn resolved(p: &Path) -> String {
    let p = PathBuf::from(norm(p));
    let there = p
        .ancestors()
        .find_map(|a| Some((a.canonicalize().ok()?, a)));
    match there.and_then(|(real, a)| Some(real.join(p.strip_prefix(a).ok()?))) {
        Some(x) => norm(&x),
        None => norm(&p),
    }
}

/// The worktrees that no entry names. The main worktree (the first) is never nobody's. A worktree is named
/// only by an entry for the worktree itself: an entry for a folder inside it names that folder alone. Links
/// are resolved on both sides, since git lists a worktree by its real path.
pub fn nobodys<'a>(all: &'a [Worktree], named: &[PathBuf]) -> Vec<&'a Worktree> {
    let named: Vec<String> = named.iter().map(|p| resolved(p)).collect();
    all.iter()
        .skip(1)
        .filter(|w| !w.bare)
        .filter(|w| !named.contains(&resolved(&w.path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "worktree /work/app\nHEAD aaaa\nbranch refs/heads/main\n\n\
worktree /work/app/.claude/worktrees/one\nHEAD bbbb\nbranch refs/heads/feature/one\n\n\
worktree /tmp/two\nHEAD cccc\ndetached\nlocked reason\n\n\
worktree /tmp/gone\nHEAD dddd\nbranch refs/heads/x\nprunable gitdir file points to non-existent location\n";

    #[test]
    fn the_list_is_parsed_with_its_branches_and_marks() {
        let w = parse_porcelain(SAMPLE);
        assert_eq!(w.len(), 4);
        assert_eq!(w[0].branch, "main");
        assert_eq!(w[1].branch, "feature/one");
        assert_eq!(w[2].branch, "");
        assert!(w[2].locked);
        assert!(w[3].prunable);
        assert_eq!(w[1].path, PathBuf::from("/work/app/.claude/worktrees/one"));
    }

    #[test]
    fn an_empty_or_odd_list_parses_to_nothing_without_a_panic() {
        assert!(parse_porcelain("").is_empty());
        assert!(parse_porcelain("HEAD abc\n\n\n").is_empty());
    }

    #[test]
    fn a_worktree_no_entry_names_is_nobodys_and_the_main_one_never_is() {
        let w = parse_porcelain(SAMPLE);
        let named = vec![PathBuf::from("/work/app/.claude/worktrees/one/")];
        let n = nobodys(&w, &named);
        let paths: Vec<_> = n
            .iter()
            .map(|x| x.path.to_string_lossy().to_string())
            .collect();
        assert_eq!(paths, vec!["/tmp/two", "/tmp/gone"]);
    }

    #[test]
    fn an_entry_below_a_worktree_does_not_name_it() {
        let w = parse_porcelain(SAMPLE);
        let named = vec![PathBuf::from("/tmp/two/target"), PathBuf::from("/tmp/gone")];
        let n = nobodys(&w, &named);
        let paths: Vec<_> = n
            .iter()
            .map(|x| x.path.to_string_lossy().to_string())
            .collect();
        assert_eq!(paths, vec!["/work/app/.claude/worktrees/one", "/tmp/two"]);
    }

    #[test]
    fn a_path_written_with_steps_back_names_the_same_worktree() {
        let w = parse_porcelain(SAMPLE);
        let left = nobodys(
            &w,
            &[PathBuf::from("/work/app/sub/../.claude/worktrees/one")],
        );
        assert!(!left.iter().any(|w| w.path.ends_with("one")), "{left:?}");
    }
}
