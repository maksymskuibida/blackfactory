//! The git worktrees of a repository as `git worktree list --porcelain` prints them, and which of them no
//! cleanup entry names (spec 3.6: "nobody's"). The text is parsed here; running git is the caller's.

use std::path::{Path, PathBuf};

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

fn norm(p: &Path) -> String {
    let s = p.to_string_lossy();
    let t = s.trim_end_matches('/');
    if t.is_empty() {
        "/".into()
    } else {
        t.to_string()
    }
}

/// The worktrees that no entry names. The main worktree (the first) is never nobody's. A path is named
/// when an entry's path is it or is inside it. Paths are compared as written, so the caller passes
/// resolved paths on both sides.
pub fn nobodys<'a>(all: &'a [Worktree], named: &[PathBuf]) -> Vec<&'a Worktree> {
    let named: Vec<String> = named.iter().map(|p| norm(p)).collect();
    all.iter()
        .skip(1)
        .filter(|w| !w.bare)
        .filter(|w| {
            let p = norm(&w.path);
            !named
                .iter()
                .any(|n| *n == p || n.starts_with(&format!("{p}/")))
        })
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
    fn an_entry_below_a_worktree_names_it() {
        let w = parse_porcelain(SAMPLE);
        let named = vec![PathBuf::from("/tmp/two/target"), PathBuf::from("/tmp/gone")];
        let n = nobodys(&w, &named);
        let paths: Vec<_> = n
            .iter()
            .map(|x| x.path.to_string_lossy().to_string())
            .collect();
        assert_eq!(paths, vec!["/work/app/.claude/worktrees/one"]);
    }
}
