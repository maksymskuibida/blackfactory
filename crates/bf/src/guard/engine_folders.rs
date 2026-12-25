//! The folders in which a line runs the engine.

use super::budget::spend;
use super::engine_calls::{engine_args, shell_word};
use super::programs::{basename, is_flag};
use super::variables::subst_vars;
use crate::base::paths::{expand_home, resolve};
use crate::store::layout;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The line with `${HOME}` written as `$HOME`, which every rule reads as the home.
fn with_one_name_for_the_home(cmd: &str) -> String {
    const BRACED: &str = "${HOME}";
    const PLAIN: &str = "$HOME";
    let mut parts = cmd.split(BRACED);
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        // Without the braces the next letters would join the name.
        let joins = part.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        out.push_str(if joins { BRACED } else { PLAIN });
        out.push_str(part);
    }
    out
}

/// The line with `$(pwd)` and `$PWD` read as the folder the command stands in. Where the line stays in one folder that
/// is `cwd`. Where it moves, `$PWD/` is read as `./`, which the guard follows through every `cd`; a variable that is
/// set from it keeps its text then, because it may be used from another folder. The home has one spelling after it.
pub(super) fn with_the_folder_named(cmd: &str, cwd: &str) -> String {
    const WAYS: [&str; 6] = [
        "$(pwd)",
        "$(pwd -P)",
        "$(pwd -L)",
        "`pwd`",
        "${PWD}",
        "$PWD",
    ];
    let cmd = &with_one_name_for_the_home(cmd);
    if !WAYS.iter().any(|w| cmd.contains(w)) {
        return cmd.to_string();
    }
    let moves = cmd
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| matches!(w, "cd" | "pushd" | "popd" | "chdir"));
    let plain = |c: char| c.is_alphanumeric() || "/._-+@,".contains(c);
    let stays = !moves && cwd.starts_with('/') && cwd.chars().all(plain);
    let mut out = cmd.to_string();
    for way in WAYS {
        let mut read = String::new();
        let mut rest = out.as_str();
        while let Some(at) = rest.find(way) {
            let (before, after) = (&rest[..at], &rest[at + way.len()..]);
            read.push_str(before);
            let named =
                !after.starts_with(|c: char| c.is_alphanumeric() || c == '_') || way != "$PWD";
            let set = before.trim_end_matches('"').ends_with('=');
            read.push_str(match (stays && named, after.starts_with('/') && !set) {
                (true, _) => cwd,
                (false, true) => ".",
                _ => way,
            });
            rest = after;
        }
        read.push_str(rest);
        out = read;
    }
    out
}

/// The folders that a line sends the engine to: the value of `-C` of its calls and, where it calls the engine, the
/// targets of `cd`. The project there is the one the call works on, whichever the harness names.
pub(super) fn folders_of_the_engine(cmd: &str, cwd: &str) -> Vec<PathBuf> {
    let calls = crate::shell::engine_calls(cmd);
    if calls.is_empty() {
        return Vec::new();
    }
    let known = |d: &String| !d.contains(['$', '`', '*']);
    let mut stands = vec![cwd.to_string()];
    for p in crate::shell::commands(cmd) {
        let Some(i) = crate::shell::program_index(&p.words) else {
            continue;
        };
        if !matches!(p.words[i].as_str(), "cd" | "pushd") {
            continue;
        }
        let to = p.words[i + 1..].iter().find(|w| !is_flag(w));
        if let Some(to) = to.filter(|d| known(d)) {
            let from = stands.last().map_or(cwd, String::as_str);
            stands.push(resolve(&expand_home(to), from));
        }
    }
    let given = calls
        .iter()
        .filter_map(|c| engine_args(&c.words).flags.get("C").cloned())
        .filter(known);
    let sent: Vec<String> = given
        .flat_map(|d| {
            let d = expand_home(&d);
            stands.iter().map(|s| resolve(&d, s)).collect::<Vec<_>>()
        })
        .collect();
    stands.into_iter().chain(sent).map(PathBuf::from).collect()
}

/// The lines that a call gives the engine to run: the command of `bf hooks add`, which runs at an event with no
/// tool call, and the words after `bf verify run ... --`. Each is judged as a line of its own, by every rule.
pub(super) fn lines_for_the_engine(
    words: &[String],
    readings: &[HashMap<String, String>],
) -> Vec<String> {
    let args = engine_args(words);
    let mut given: Vec<String> = Vec::new();
    if args
        .pos
        .first()
        .is_some_and(|w| w == "hooks" || w == "duty")
    {
        given.extend(args.multi.get("command").into_iter().flatten().cloned());
    }
    if let Some(run) = crate::shell::checked_command(words) {
        given.push(
            run.iter()
                .map(|w| shell_word(w))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let mut out: Vec<String> = given
        .iter()
        .flat_map(|l| readings.iter().map(move |r| subst_vars(l, r)))
        .collect();
    out.dedup();
    out
}

/// Every folder the engine may run such a line in: the one the call stands in, those that `-C` and `--dir` name from
/// there, the top of the checkout around each, the project and its code repositories. The guard does not work out which
/// of them it is: a line that reaches a closed place from any is refused. `None` when the budget is spent.
pub(super) fn folders_of_a_run(table: &Value, call: &[String], start: &str) -> Option<Vec<String>> {
    let args = engine_args(call);
    let mut named: Vec<&str> = args.flag("C").into_iter().collect();
    for dir in args.multi.get("dir").into_iter().flatten() {
        named.push(dir);
        // `NAME=PATH` names the repository too, and a path may hold the sign itself.
        named.extend(dir.split_once('=').map(|(_, path)| path));
    }
    let mut out = vec![start.to_string()];
    for path in named
        .into_iter()
        .filter(|p| !p.is_empty() && !p.contains(['$', '`']))
    {
        if !spend(1 + path.len() / 16) {
            return None;
        }
        out.push(resolve(&expand_home(path), start));
    }
    for k in 0..out.len() {
        let top = Path::new(&out[k])
            .ancestors()
            .find(|d| d.join(".git").exists());
        out.extend(top.map(|d| d.to_string_lossy().into_owned()));
    }
    let root = table["root"].as_str().unwrap_or("");
    if !root.is_empty() {
        out.push(root.to_string());
        let listed = table["runs_in"].as_array().into_iter().flatten();
        let known = out.len();
        out.extend(listed.filter_map(|r| r["path"].as_str().map(str::to_string)));
        if out.len() == known {
            out.extend(listed_repos(Path::new(root)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|d| seen.insert(d.clone()));
    spend(out.len()).then_some(out)
}

/// The folder that `env -C` gives the command behind it, `at` in the words, or `None` without one. The inner `None` is
/// a folder the guard cannot know. The last `-C` of one `env` counts, and each `env` starts from the one before.
pub(super) fn folder_of_env(
    words: &[String],
    at: usize,
    vars: &HashMap<String, String>,
    start: &Option<String>,
) -> Option<Option<String>> {
    let before = &words[..at];
    let mut found: Option<Option<String>> = None;
    for (k, _) in before
        .iter()
        .enumerate()
        .filter(|(_, w)| basename(w) == "env")
    {
        let own = &before[k + 1..];
        let end = own
            .iter()
            .position(|w| basename(w) == "env")
            .unwrap_or(own.len());
        let own = &own[..end];
        let mut given = own.iter().enumerate().filter_map(|(j, w)| {
            let next = || own.get(j + 1).map(String::as_str);
            match w.as_str() {
                "-C" | "--chdir" => next(),
                _ => w.strip_prefix("--chdir=").or(w.strip_prefix("-C")),
            }
        });
        let Some(dir) = given.next_back() else {
            continue;
        };
        let dir = expand_home(&subst_vars(dir, vars));
        let from = found.clone().unwrap_or_else(|| start.clone());
        found = Some(match (dir.contains(['$', '`']), from) {
            (true, _) => None,
            (false, Some(from)) => Some(resolve(&dir, &from)),
            (false, None) if dir.starts_with('/') => Some(dir),
            (false, None) => None,
        });
    }
    found
}

/// The code repositories that a workspace's own file lists, for a project whose table is not there.
fn listed_repos(root: &Path) -> Vec<String> {
    let file = std::fs::read_to_string(layout::workspace_file(root)).unwrap_or_default();
    let table: toml::Table = toml::from_str(&file).unwrap_or_default();
    let repos = table
        .get("repo")
        .and_then(|r| r.as_array())
        .into_iter()
        .flatten();
    repos
        .filter_map(|r| r.get("path")?.as_str())
        .map(|p| resolve(p, &root.to_string_lossy()))
        .collect()
}
