//! The file a tool call writes, and whether a pattern names it. A module is named by its folder. What a shell
//! command writes is not seen here.

use crate::base::paths;
use crate::store::{self, Project};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The tools that write one file, each with the field that names it.
const WRITERS: &[(&str, &str)] = &[
    ("Write", "file_path"),
    ("Edit", "file_path"),
    ("MultiEdit", "file_path"),
    ("NotebookEdit", "notebook_path"),
];

fn segments(text: &str) -> impl Iterator<Item = &str> {
    text.split('/').filter(|s| !s.is_empty() && *s != ".")
}

/// The longest pattern, in characters.
const MAX_PATTERN: usize = 500;

/// Whether a pattern can name a file below a folder: relative, not empty, not too long, with no step up.
pub fn pattern_ok(pattern: &str) -> bool {
    !pattern.starts_with('/')
        && pattern.chars().count() <= MAX_PATTERN
        && segments(pattern).next().is_some()
        && segments(pattern).all(|s| s != "..")
}

/// Whether a pattern names the file, or a folder the file is in. `*` stands for any run of characters in one
/// name, and `**` for any number of folders. Every other character is itself.
pub fn fits(pattern: &str, file: &str) -> bool {
    if !pattern_ok(pattern) {
        return false;
    }
    let mut pattern: Vec<&str> = segments(pattern).collect();
    let file: Vec<&str> = segments(file).collect();
    // `**` at the end stands for what is below, so something has to be.
    let mut below = false;
    while pattern.last() == Some(&"**") {
        pattern.pop();
        below = true;
    }
    // Going back to the last `**` is enough: the end is open, so the first place that fits is the best one.
    let (mut p, mut f) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while p < pattern.len() {
        if pattern[p] == "**" {
            p += 1;
            back = Some((p, f));
        } else if f < file.len() && crate::shellparse::words::word_fits(pattern[p], file[f]) {
            p += 1;
            f += 1;
        } else {
            match back.as_mut() {
                Some((after, from)) if *from + 1 < file.len() => {
                    *from += 1;
                    (p, f) = (*after, *from);
                }
                _ => return false,
            }
        }
    }
    !below || f < file.len()
}

/// Where a file of a linked worktree would lie in the main checkout, or none for any other file.
fn in_main_checkout(file: &Path) -> Option<PathBuf> {
    let top = file.ancestors().skip(1).find(|d| d.join(".git").exists())?;
    if !top.join(".git").is_file() {
        return None;
    }
    let main = store::main_root_from_gitdir(&store::git_dir_of(top)?)?;
    Some(main.join(file.strip_prefix(top).ok()?))
}

/// The file a tool call writes, relative to the project's folder and to each of its repositories. A file of a
/// linked worktree is named as in the main checkout too, and one behind a link both as written and at its
/// target. Empty for a call that writes no file and for a file outside the project.
pub fn written(tool: &str, input: &Value, cwd: &Path, p: &Project) -> Vec<String> {
    let field = WRITERS.iter().find(|(t, _)| *t == tool).map(|(_, f)| *f);
    let Some(file) = field
        .and_then(|f| input.get(f))
        .and_then(Value::as_str)
        .filter(|f| !f.is_empty())
    else {
        return Vec::new();
    };
    let cwd = cwd.to_string_lossy();
    let whole = paths::absolutize(file, &cwd);
    let real = PathBuf::from(paths::resolve(file, &cwd));
    let mut files = vec![PathBuf::from(paths::normalize(&whole)), real.clone()];
    files.extend(in_main_checkout(&real));
    let mut bases: Vec<PathBuf> = Vec::new();
    for base in std::iter::once(&p.root).chain(p.repos.iter().map(|r| &r.path)) {
        bases.push(base.clone());
        bases.extend(std::fs::canonicalize(base));
    }
    let mut out: Vec<String> = Vec::new();
    for (file, base) in files.iter().flat_map(|f| bases.iter().map(move |b| (f, b))) {
        if let Ok(rel) = file.strip_prefix(base) {
            let rel = rel.to_string_lossy().into_owned();
            if !rel.is_empty() && !out.contains(&rel) {
                out.push(rel);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_names_everything_below_it_and_nothing_beside_it() {
        assert!(fits("crates/bf", "crates/bf/src/a.rs"));
        assert!(fits("crates/bf/", "crates/bf/src/a.rs"));
        assert!(fits("./crates/bf/src/a.rs", "crates/bf/src/a.rs"));
        assert!(!fits("crates/bf", "crates/bf2/src/a.rs"));
        assert!(!fits("crates/bf/src", "crates/bf"));
    }

    #[test]
    fn a_star_stays_in_one_name_and_two_stars_cross_folders() {
        assert!(fits("*.md", "README.md"));
        assert!(!fits("*.md", "docs/engine.md"));
        assert!(fits("docs/*.md", "docs/engine.md"));
        assert!(fits("**/*.md", "docs/deep/engine.md"));
        assert!(fits("**/*.md", "README.md"));
        assert!(fits("src/**/gen", "src/a/b/gen/x.rs"));
        assert!(!fits("src/**/gen", "src/a/b/x.rs"));
    }

    #[test]
    fn a_pattern_from_the_top_of_the_disk_or_with_a_step_up_is_none() {
        for bad in ["", "/", "/etc", "../x", "a/../b", "."] {
            assert!(!pattern_ok(bad), "{bad}");
        }
        assert!(pattern_ok("a"));
    }

    #[test]
    fn two_stars_at_the_end_stand_for_what_is_below() {
        assert!(fits("src/**", "src/a.rs"));
        assert!(fits("**", "a"));
        assert!(!fits("a.rs/**", "a.rs"));
        assert!(fits("**/a/**/b", "x/a/a/c/b/d"));
        assert!(!fits("**/a/**/b", "x/b/a/c"));
    }

    #[test]
    fn a_pattern_with_many_stars_stays_cheap() {
        let deep = "a/".repeat(400) + "z";
        let many = "**/a/".repeat(90) + "b";
        assert!(!fits(&many, &deep));
        assert!(!pattern_ok(&"a/".repeat(MAX_PATTERN)));
    }
}
