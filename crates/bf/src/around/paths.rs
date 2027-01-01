//! The file a tool call writes. What a shell command writes is not seen here.

use crate::base::paths;
pub use crate::shell::path_patterns::{fits, pattern_ok};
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

/// Whether the tool is one that writes one file.
pub fn names_a_file(tool: &str) -> bool {
    WRITERS.iter().any(|(t, _)| *t == tool)
}

/// Where a file of a linked worktree would lie in the main checkout, or none for any other file.
fn in_main_checkout(file: &Path) -> Option<PathBuf> {
    let top = file.ancestors().skip(1).find(|d| d.join(".git").exists())?;
    if !top.join(".git").is_file() {
        return None;
    }
    let git = store::git_dir_of(top)?;
    let main = store::git_folder::main_of_gitdir(&git);
    let main = main.or_else(|| store::main_root_from_gitdir(&git))?;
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
