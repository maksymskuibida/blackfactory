//! Where `cp`, `mv`, `ln`, `install` and `rsync` put what they take.

use super::budget::spend;
use super::places::{is_protected_abs, under};
use super::programs::{attached, is_flag};
use super::state_reach::spellings;
use super::targets::{is_home_form, target_abs};
use crate::shell::patterns::pattern_matches;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Options of the copiers and movers that take the next word as their value.
fn takes_value(prog: &str, a: &str) -> bool {
    match prog {
        "cp" | "mv" | "ln" => matches!(a, "-S" | "--suffix"),
        "install" => matches!(
            a,
            "-m" | "-o" | "-g" | "-S" | "--mode" | "--owner" | "--group" | "--suffix"
        ),
        "rsync" => matches!(
            a,
            "-e" | "--rsh"
                | "--exclude"
                | "--include"
                | "--filter"
                | "-f"
                | "--exclude-from"
                | "--include-from"
                | "--files-from"
                | "--rsync-path"
                | "--chmod"
                | "--log-file"
                | "--partial-dir"
                | "--backup-dir"
                | "--suffix"
                | "--compare-dest"
                | "--copy-dest"
                | "--link-dest"
                | "-T"
                | "--temp-dir"
                | "--port"
                | "--bwlimit"
                | "--timeout"
                | "--max-size"
                | "--min-size"
                | "--password-file"
                | "--usermap"
                | "--groupmap"
                | "--chown"
        ),
        _ => false,
    }
}

/// The parts of a copy, move, link, install or sync: what it reads, and where it puts it.
pub(super) struct Transfer {
    pub(super) sources: Vec<String>,
    /// The last word, or the folder given with `-t` / `--target-directory`.
    pub(super) dest: Option<String>,
    /// The destination is a folder because `-t` said so.
    pub(super) by_option: bool,
    /// `-T` / `--no-target-directory`: the destination is the thing itself, never a folder to go into.
    pub(super) plain: bool,
}

pub(super) fn transfer_parts(prog: &str, args: &[String]) -> Transfer {
    let mut pos: Vec<String> = Vec::new();
    let mut tdir: Option<String> = None;
    let mut plain = false;
    let mut rest_are_words = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if rest_are_words {
            pos.push(a.clone());
        } else if a == "--" {
            rest_are_words = true;
        } else if a == "-t" || a == "--target-directory" {
            tdir = it.next().cloned();
        } else if let Some(d) = a.strip_prefix("--target-directory=") {
            tdir = Some(d.to_string());
        } else if a == "--no-target-directory" || (prog != "rsync" && a == "-T") {
            plain = true;
        } else if takes_value(prog, a) {
            it.next();
        } else if is_flag(a) {
            // A bundle of short options ends with `t` when the folder follows (`cp -at dir file`), and
            // holds `T` for the no-target-folder form (`cp -rT a b`). Not for rsync, where `-t` keeps times.
            let short = a.starts_with('-') && !a.starts_with("--");
            if prog != "rsync" && short && a.len() > 2 {
                if let Some((_, 't', folder)) = attached(a, &['t', 'S', 'm', 'o', 'g']) {
                    // `cp -rt/tmp/x dir`.
                    tdir = Some(folder.to_string());
                } else if a.ends_with('t') {
                    tdir = it.next().cloned();
                } else if a[1..].contains('T') {
                    plain = true;
                }
            }
            // `ln -n` treats a link to a folder as a file: the link itself is replaced.
            if prog == "ln" && (a == "--no-dereference" || (short && a[1..].contains('n'))) {
                plain = true;
            }
        } else {
            pos.push(a.clone());
        }
    }
    match tdir {
        Some(d) => Transfer {
            sources: pos,
            dest: Some(d),
            by_option: true,
            plain,
        },
        None => {
            // `ln` with one word makes the link `./<name>` in the working directory.
            let dest = if pos.len() > 1 || prog != "ln" {
                pos.pop()
            } else if pos.len() == 1 {
                Some(".".to_string())
            } else {
                None
            };
            Transfer {
                sources: pos,
                dest,
                by_option: false,
                plain,
            }
        }
    }
}

/// Is the destination of a transfer a folder the sources go into? By option, by a trailing slash or a
/// dot, because several sources need one, or because it is one on disk.
pub(super) fn goes_into_folder(tp: &Transfer, dest: &str, dir: &Option<String>) -> bool {
    if tp.by_option {
        return true;
    }
    if tp.plain {
        return false;
    }
    let dot = dest == "." || dest == ".." || dest.ends_with("/.") || dest.ends_with("/..");
    dest.ends_with('/')
        || dot
        || tp.sources.len() > 1
        || target_abs(dest, dir).is_some_and(|a| Path::new(&a).is_dir())
}

/// Where a source ends up when it goes into a folder: the folder with the source's own name. A source
/// that stands for its contents (a trailing slash, `.`, a variable) or for several names lands as a
/// wildcard.
fn landing(dest: &str, src: &str) -> String {
    let trimmed = src.trim_end_matches('/');
    let base = trimmed.rsplit('/').next().unwrap_or("");
    let contents = src.ends_with('/')
        || base.is_empty()
        || base == "."
        || base == ".."
        || base.contains('$')
        || base.contains('`')
        // Input that `xargs` hands over and the guard cannot read.
        || base.contains('\u{1}');
    format!(
        "{}/{}",
        dest.trim_end_matches('/'),
        if contents { "*" } else { base }
    )
}

/// The paths a transfer writes: where each source lands, or the destination itself when it is a file.
/// A mover also deletes its sources, and a linker names the path it points at, so those count too.
pub(super) fn transfer_targets(prog: &str, args: &[String], dir: &Option<String>) -> Vec<String> {
    let tp = transfer_parts(prog, args);
    let mut out = Vec::new();
    if prog == "mv" {
        out.extend(tp.sources.iter().cloned());
    } else if prog == "ln" {
        // The target of a symbolic link, when it is relative, is read from the folder the link is made
        // in, not from the working directory.
        let symbolic = args.iter().any(|a| {
            a == "--symbolic"
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('s'))
        });
        // With `-r` GNU ln reads the target from the working directory and writes the relative link
        // itself, so the target is judged from there.
        let from_cwd = args.iter().any(|a| {
            a == "--relative"
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('r'))
        });
        let link_dir = tp.dest.as_ref().map(|d| {
            if goes_into_folder(&tp, d, dir) {
                d.trim_end_matches('/').to_string()
            } else {
                match d.trim_end_matches('/').rsplit_once('/') {
                    Some(("", _)) => "/".to_string(),
                    Some((parent, _)) => parent.to_string(),
                    None => ".".to_string(),
                }
            }
        });
        for s in &tp.sources {
            let relative =
                !(s.starts_with('/') || is_home_form(s) || s.contains('$') || s.contains('`'));
            match (&link_dir, symbolic && relative && !from_cwd) {
                (Some(l), true) if !l.is_empty() => out.push(format!("{l}/{s}")),
                _ => out.push(s.clone()),
            }
        }
    }
    if let Some(d) = &tp.dest {
        if goes_into_folder(&tp, d, dir) {
            out.extend(tp.sources.iter().map(|s| landing(d, s)));
        } else {
            out.push(d.clone());
        }
    }
    out
}

/// Whether a copy of `source` into the folder `into` puts something over a closed place below that folder.
/// `whole`: what the source holds lands there, and not the source under its own name. A source that is not on
/// the disk now is not known, and the guard does not refuse what it cannot tell.
pub(super) fn brings_closed(table: &Value, source: &str, into: &str, whole: bool) -> bool {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let (folder, last) = match source.trim_end_matches('/').rsplit_once('/') {
        Some((f, l)) => (Path::new(if f.is_empty() { "/" } else { f }), l),
        None => return false,
    };
    let pattern = last.contains(['*', '?', '[']);
    table["protected"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str())
        .map(|e| format!("{root}/{}", e.trim_end_matches('/')))
        .filter_map(|place| under(&place, into).map(str::to_string))
        .filter(|rel| !rel.is_empty())
        .any(|rel| {
            // A disk that folds case puts `Factory` over `factory`, so the name is compared without regard to it.
            let (first, below) = rel.split_once('/').unwrap_or((&rel, ""));
            let lands = |name: &str| {
                name.eq_ignore_ascii_case(first) && folder.join(name).join(below).exists()
            };
            if pattern {
                let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
                entries
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .any(|e| pattern_matches(last, &e) && lands(&e))
            } else if whole {
                Path::new(source).join(&rel).exists()
            } else {
                lands(last)
            }
        })
}

/// The places a copy or a move writes when `target` stands for the entries of a source given by a pattern
/// (`cp -r dist/* .` writes `./*`): one for each entry that the source folder holds now, and none where it holds
/// none. `None` for every other target, and for a folder too big to read.
pub(super) fn landing_entries(
    table: &Value,
    prog: &str,
    target: &str,
    args: &[String],
    dir: &Option<String>,
    readings: &[HashMap<String, String>],
) -> Option<Vec<String>> {
    let last = |s: &str| {
        s.trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string()
    };
    let name = last(target);
    if !matches!(prog, "cp" | "mv" | "rsync" | "install" | "ln")
        || !name.contains(['*', '?', '['])
        || args.iter().any(|a| a == target)
    {
        return None;
    }
    let into = &target[..target.trim_end_matches('/').len() - name.len()];
    // Into a closed folder nothing goes, whatever the source holds.
    if target_abs(if into.is_empty() { "." } else { into }, dir)
        .is_some_and(|d| is_protected_abs(table, &d))
    {
        return None;
    }
    let mut out = Vec::new();
    let sources = args.iter().filter(|a| !is_flag(a) && last(a) == name);
    for source in sources.flat_map(|s| spellings(s, readings)) {
        let folder = source.trim_end_matches('/');
        let folder = folder.strip_suffix(name.as_str()).unwrap_or(folder);
        // What a folder with an unknown name holds cannot be told, so nothing is refused for it.
        let Some(folder) = target_abs(if folder.is_empty() { "." } else { folder }, dir) else {
            continue;
        };
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let entry = e.file_name().to_string_lossy().into_owned();
            if out.len() > 2_000 || !spend(1) {
                return None;
            }
            if pattern_matches(&name, &entry) {
                out.push(format!("{into}{entry}"));
            }
        }
    }
    Some(out)
}
