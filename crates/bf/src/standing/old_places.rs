//! To which run of the old flow a worktree belongs, so that a list of worktrees does not hand the ones of one run to
//! whoever cleans up after another. The old engine kept the place of a copy in up to three places: the path itself,
//! a file in the state folder, and the lines of the log. The log is read last, and only when the others do not tell.

use crate::project::worktrees::{resolved, Worktree};
use crate::store::layout::Layout;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Where the copies of one run lie, and the branches they were made on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub run: String,
    /// The folder below `.bf/work` of the main checkout or of a worktree, with a slash at both ends. Empty for the
    /// first run of a project, whose copies lie in `.bf/work` itself.
    pub folder: String,
    pub paths: BTreeSet<String>,
    pub branches: BTreeSet<String>,
}

/// The runs a worktree belongs to: more than one only where they cannot be told apart.
pub fn runs_of(w: &Worktree, all: &[Places]) -> Vec<String> {
    let at = resolved(&w.path);
    let below = |path: &str, folder: &str| {
        let rest = path.strip_prefix(folder);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    let by = |says: &dyn Fn(&Places) -> bool| -> Vec<String> {
        let of = all.iter().filter(|x| says(x));
        of.map(|x| x.run.clone()).collect()
    };
    let steps: [&dyn Fn(&Places) -> bool; 4] = [
        &|x| !x.folder.is_empty() && [&at, "/"].concat().contains(&x.folder),
        &|x| x.paths.iter().any(|p| below(&at, p)),
        // The worktree of a session holds the copies that the session made.
        &|x| x.paths.iter().any(|p| below(p, &at)),
        &|x| !w.branch.is_empty() && x.branches.contains(&w.branch),
    ];
    let found = steps.iter().map(|says| by(says)).find(|x| !x.is_empty());
    found.unwrap_or_default()
}

/// The runs of each of these worktrees, by its path. One that no run names is left out.
pub fn runs(root: &Path, state_dir: &Path, all: &[&Worktree]) -> BTreeMap<PathBuf, Vec<String>> {
    let mut found = BTreeMap::new();
    if all.is_empty() {
        return found;
    }
    let old = super::old_runs::old_runs(root);
    let mut places: Vec<Places> = old
        .iter()
        .filter_map(|(run, _)| near(root, state_dir, run))
        .collect();
    let mut take = |places: &[Places]| {
        let left = all.iter().filter(|w| !found.contains_key(&w.path));
        let new: Vec<_> = left
            .map(|w| (w.path.clone(), runs_of(w, places)))
            .filter(|(_, runs)| !runs.is_empty())
            .collect();
        found.extend(new);
        found.len() == all.len()
    };
    if take(&places) {
        return found;
    }
    for (x, (_, log)) in places.iter_mut().zip(&old) {
        from_log(log, x);
    }
    take(&places);
    found
}

/// Where the copies of this one run lie, by what stands beside its log and by the log itself.
pub(crate) fn of_run(root: &Path, state_dir: &Path, run: &str, log: &Path) -> Places {
    let mut all = near(root, state_dir, run).unwrap_or_default();
    from_log(log, &mut all);
    all
}

/// What stands beside the log: the folder of the run, and the copies that its sessions made in worktrees.
fn near(root: &Path, state_dir: &Path, run: &str) -> Option<Places> {
    let (space, intent) = run.split_once('/')?;
    let layout = Layout::new(root.to_path_buf())
        .with_intent(space, intent)
        .ok()?;
    let folder = match layout.work_dir().strip_prefix(root) {
        Ok(below) if !layout.is_flat() => ["/", &below.to_string_lossy(), "/"].concat(),
        _ => String::new(),
    };
    let copies = std::fs::read_to_string(layout.intent_state(state_dir).join("copies.json"));
    let copies: BTreeMap<String, String> = copies
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    Some(Places {
        run: run.to_string(),
        folder,
        paths: copies.values().map(|x| resolved(x.as_ref())).collect(),
        branches: BTreeSet::new(),
    })
}

/// The events of one kind in an old log. A log can hold tens of megabytes, and `bf next` waits for this, so the kind is
/// searched in the bytes and only the lines that have it are read.
pub(crate) fn events(log: &Path, kind: &str) -> Vec<Value> {
    let bytes = std::fs::read(log).unwrap_or_default();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = memchr::memmem::find(&bytes[from..], kind.as_bytes()) {
        let at = from + at;
        let start = memchr::memrchr(b'\n', &bytes[..at]).map_or(0, |n| n + 1);
        let end = memchr::memchr(b'\n', &bytes[at..]).map_or(bytes.len(), |n| at + n);
        let line = String::from_utf8_lossy(&bytes[start..end]);
        let ev = serde_json::from_str::<Value>(&line).ok();
        out.extend(ev.filter(|e| e["kind"] == kind));
        from = end;
    }
    out
}

fn from_log(log: &Path, x: &mut Places) {
    for ev in events(log, "unit.start") {
        let of = |k: &str| ev[k].as_str().filter(|v| !v.is_empty());
        x.paths.extend(of("path").map(|v| resolved(v.as_ref())));
        // The branch of the unit, and the one of its checkpoint, which has a copy too.
        let branches = [of("branch"), of("base")].into_iter().flatten();
        x.branches.extend(branches.map(str::to_string));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(path: &str, branch: &str) -> Worktree {
        Worktree {
            path: path.into(),
            head: String::new(),
            branch: branch.into(),
            bare: false,
            locked: false,
            prunable: false,
        }
    }

    fn places(run: &str, folder: &str, path: &str, branch: &str) -> Places {
        Places {
            run: run.into(),
            folder: folder.into(),
            paths: [path.to_string()].into(),
            branches: [branch.to_string()].into(),
        }
    }

    #[test]
    fn a_worktree_is_told_by_its_folder_then_by_its_copies_and_last_by_its_branch() {
        let all = [
            places("s/first", "", "/nowhere/p/.bf/work/U-1", "bf/U-1"),
            places(
                "s/b",
                "/.bf/work/s/b/",
                "/nowhere/trees/one/.bf/work/s/b/U-1",
                "bf/s/b/U-1",
            ),
        ];
        let of = |path: &str, branch: &str| runs_of(&tree(path, branch), &all);
        assert_eq!(of("/nowhere/p/.bf/work/U-1", ""), ["s/first"]);
        assert_eq!(of("/nowhere/p/.bf/work/U-1/api", ""), ["s/first"]);
        assert_eq!(of("/nowhere/p/.bf/work/s/b/K-1", "bf/U-1"), ["s/b"]);
        assert_eq!(of("/nowhere/trees/one", "mine"), ["s/b"]);
        assert_eq!(of("/elsewhere", "bf/U-1"), ["s/first"]);
        assert!(of("/nowhere/p/.bf/work/U-10", "").is_empty());
        assert!(of("/elsewhere", "").is_empty());
    }

    #[test]
    fn only_the_events_of_the_kind_are_read_and_each_once() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("events.jsonl");
        let lines = [
            r#"{"kind":"unit.start","unit":"U-1","note":"unit.start again"}"#,
            r#"{"kind":"human.turn","text":"unit.start"}"#,
            r#"broken unit.start"#,
            r#"{"kind":"unit.start","unit":"U-2"}"#,
        ];
        std::fs::write(&log, lines.join("\n")).unwrap();
        let found = events(&log, "unit.start");
        let units: Vec<&str> = found.iter().filter_map(|e| e["unit"].as_str()).collect();
        assert_eq!(units, ["U-1", "U-2"]);
        assert!(events(&dir.path().join("none"), "unit.start").is_empty());
    }

    #[test]
    fn a_worktree_that_two_runs_claim_alike_names_both() {
        let all = [
            places("s/a", "", "/nowhere/a", "bf/U-1"),
            places("s/b", "", "/nowhere/b", "bf/U-1"),
        ];
        assert_eq!(runs_of(&tree("/x", "bf/U-1"), &all), ["s/a", "s/b"]);
    }
}
