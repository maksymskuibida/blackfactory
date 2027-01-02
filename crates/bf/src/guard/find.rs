//! `find` and `fd`: where they start, what they let through and what they write.

use super::archives::tar_parse;
use super::code_text::shell_text_writes;
use super::places::{closed_rel, is_intent_folder_rel, under};
use super::programs::{attached, basename, ends_with_a_pattern, is_flag, SHELLS};
use super::refusals::{No, Reach};
use super::targets::target_abs;
use super::writers::{deletes_or_edits, writer_args};
use crate::shell::patterns::glob_match;
use crate::strings;
use serde_json::Value;
use std::fs;
use std::path::Path;

fn filter_holds(f: &crate::shell::FindFilter, text: &str) -> bool {
    let (p, s) = if f.fold {
        (f.pattern.to_lowercase(), text.to_lowercase())
    } else {
        (f.pattern.clone(), text.to_string())
    };
    glob_match(
        &p.chars().collect::<Vec<_>>(),
        &s.chars().collect::<Vec<_>>(),
    )
}

/// The first entry at or below `path` that every filter lets through. `shown` is how `find` would print
/// it. Open folders and the working copies are not walked. A walk that grows too large counts as a hit.
pub(super) fn walk_for_match(
    table: &Value,
    path: &Path,
    shown: &str,
    filters: &[crate::shell::FindFilter],
    budget: &mut usize,
) -> Option<String> {
    let text = path.to_string_lossy().to_string();
    let root = table["root"].as_str().unwrap_or("");
    if let Some(rel) = under(&text, root) {
        if rel == ".bf/work"
            || rel.starts_with(".bf/work/")
            || (is_intent_folder_rel(table, rel) && !closed_rel(rel))
        {
            return None;
        }
    }
    if *budget == 0 {
        return Some(text);
    }
    *budget -= 1;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if filters
        .iter()
        .all(|f| filter_holds(f, if f.path { shown } else { &name }))
    {
        return Some(text);
    }
    let md = fs::symlink_metadata(path).ok()?;
    if md.is_dir() {
        for e in fs::read_dir(path).ok()?.flatten() {
            let child = format!(
                "{}/{}",
                shown.trim_end_matches('/'),
                e.file_name().to_string_lossy()
            );
            if let Some(h) = walk_for_match(table, &e.path(), &child, filters, budget) {
                return Some(h);
            }
        }
    }
    None
}

/// A `find` whose name filter lets a protected file through, and that deletes it or hands it to a
/// program that writes. A starting point that is only a folder above the protected places is not a
/// target: what the filters can match is.
pub(super) fn find_filter_denial(
    table: &Value,
    args: &[String],
    dir: &Option<String>,
) -> Option<No> {
    let (filters, unread) = readable_filters(args);
    if filters.is_empty() {
        return None;
    }
    // Matches handed to code that only reads them are not a write, at the folder or below it.
    if !find_writes(args, dir) {
        return None;
    }
    let mut starts = crate::shell::find_starts(args);
    if starts.is_empty() {
        starts.push(".".to_string());
    }
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let places: Vec<String> = table["protected"]
        .as_array()?
        .iter()
        .filter_map(|x| x.as_str())
        .map(|e| format!("{root}/{}", e.trim_end_matches('/')))
        .collect();
    for s in &starts {
        let Some(abs) = target_abs(s, dir) else {
            continue;
        };
        for place in &places {
            let (walk, shown) = if let Some(rel) = under(place, &abs) {
                let shown = if rel.is_empty() {
                    s.clone()
                } else {
                    format!("{}/{rel}", s.trim_end_matches('/'))
                };
                (place.clone(), shown)
            } else if under(&abs, place).is_some() {
                (abs.clone(), s.clone())
            } else {
                continue;
            };
            let mut budget = 50_000usize;
            if let Some(hit) =
                walk_for_match(table, Path::new(&walk), &shown, &filters, &mut budget)
            {
                if let Some(filter) = unread {
                    return Some(No::UnreadFilter { filter });
                }
                let f = &filters[0];
                return Some(No::ClosedPath {
                    abs: hit,
                    part: strings::t(
                        "sweep_core.guard.find_filter_denial.1",
                        &[("pattern", &f.pattern)],
                    ),
                    reach: Reach::Delete,
                });
            }
        }
    }
    None
}

/// The folders a command that lists files by walking folders starts from: `find`, `grep -r`, `rg`,
/// `fd`, `ag`, `ack`. `None` for any other command.
pub(super) fn walk_starts(prog: &str, args: &[String]) -> Option<Vec<String>> {
    let positional = |value_flags: &[&str], pattern_flags: &[&str]| -> Vec<String> {
        let mut out = Vec::new();
        let mut has_pattern_flag = false;
        let mut k = 0;
        while k < args.len() {
            let a = args[k].as_str();
            if a == "--" {
                out.extend(args[k + 1..].iter().cloned());
                break;
            }
            let bundle = !pattern_flags.is_empty()
                && attached(a, &['e', 'f', 'm', 'A', 'B', 'C', 'd', 'D', 'g', 't', 'T'])
                    .is_some_and(|(_, letter, _)| matches!(letter, 'e' | 'f'));
            if bundle
                || pattern_flags.iter().any(|p| {
                    p.starts_with("--") && a.strip_prefix(p).is_some_and(|r| r.starts_with('='))
                })
            {
                // `-e.`, `-rne x` and `--regexp=x` hold the pattern, or it follows.
                has_pattern_flag = true;
                k += 1;
            } else if pattern_flags.contains(&a)
                || (!pattern_flags.is_empty() && ends_with_a_pattern(a))
            {
                has_pattern_flag = true;
                k += 2;
            } else if value_flags.contains(&a) {
                k += 2;
            } else if a.starts_with('-') && a.len() > 1 {
                k += 1;
            } else {
                out.push(a.to_string());
                k += 1;
            }
        }
        if !has_pattern_flag && !out.is_empty() {
            out.remove(0);
        }
        if out.is_empty() {
            out.push(".".to_string());
        }
        out
    };
    match prog {
        "find" => {
            let mut s = crate::shell::find_starts(args);
            if s.is_empty() {
                s.push(".".to_string());
            }
            Some(s)
        }
        "grep" | "egrep" | "fgrep" => {
            let recursive = args.iter().any(|a| {
                a == "--recursive"
                    || a == "--dereference-recursive"
                    || (a.starts_with('-')
                        && !a.starts_with("--")
                        && a[1..].chars().any(|c| c == 'r' || c == 'R'))
            });
            recursive.then(|| {
                positional(
                    &[
                        "-m",
                        "-A",
                        "-B",
                        "-C",
                        "--include",
                        "--exclude",
                        "--exclude-dir",
                    ],
                    &["-e", "-f", "--regexp", "--file"],
                )
            })
        }
        "rg" | "ag" | "ack" => Some(positional(
            &[
                "-g", "--glob", "-t", "-T", "--type", "-m", "-A", "-B", "-C", "-j",
            ],
            &["-e", "-f", "--regexp", "--file"],
        )),
        "fd" | "fdfind" => Some(positional(
            &[
                "-e",
                "--extension",
                "-E",
                "--exclude",
                "-t",
                "--type",
                "-d",
                "--max-depth",
                "-j",
            ],
            &[],
        )),
        _ => None,
    }
}

/// Does a `find` delete what it finds, or hand it to a program that writes?
fn find_writes(args: &[String], dir: &Option<String>) -> bool {
    const MATCH: &str = "\u{1}match";
    let deletes = args.iter().any(|a| a == "-delete");
    let exec_writes = crate::shell::exec_commands(args).iter().any(|words| {
        let owned: Vec<String> = words.iter().map(|w| w.replace("{}", MATCH)).collect();
        let Some(pi) = crate::shell::program_index(&owned) else {
            return false;
        };
        let prog = basename(&owned[pi]);
        let rest = &owned[pi + 1..];
        // A shell whose text can write what it is handed deletes the matches.
        let handed_writes = (SHELLS.contains(&prog) || prog == "eval")
            && rest.iter().any(|w| w.contains(MATCH))
            && shell_text_writes(rest);
        handed_writes
            || writer_args(prog, rest, dir)
                .iter()
                .any(|t| t.contains(MATCH))
            || (deletes_or_edits(prog, rest) && rest.iter().any(|w| w.contains(MATCH)))
    });
    deletes || exec_writes
}

/// The folders `fd` walks, without the words of the command it runs: the pattern comes first, then the folders.
pub(super) fn fd_starts(args: &[String]) -> Vec<String> {
    const TAKE_A_VALUE: [&str; 22] = [
        "-e",
        "--extension",
        "-t",
        "--type",
        "-d",
        "--max-depth",
        "--min-depth",
        "--exact-depth",
        "-E",
        "--exclude",
        "-S",
        "--size",
        "-c",
        "--color",
        "-j",
        "--threads",
        "-o",
        "--owner",
        "--changed-within",
        "--changed-before",
        "--max-results",
        "--ignore-file",
    ];
    let mut words: Vec<String> = Vec::new();
    let mut named: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if FD_RUNS.contains(&a.as_str()) {
            break;
        } else if a == "--base-directory" || a == "--search-path" {
            named.extend(it.next().cloned());
        } else if TAKE_A_VALUE.contains(&a.as_str()) {
            it.next();
        } else if !is_flag(a) {
            words.push(a.clone());
        }
    }
    named.extend(words.into_iter().skip(1));
    if named.is_empty() {
        named.push(".".to_string());
    }
    named
}

/// The options by which `fd` runs a command on what it finds.
pub(super) const FD_RUNS: [&str; 4] = ["-x", "--exec", "-X", "--exec-batch"];

/// The option by which a program leaves a folder out of a walk.
pub(super) fn exclude_option(prog: &str) -> Option<&'static str> {
    match prog {
        "grep" | "egrep" | "fgrep" => Some("--exclude-dir"),
        "tar" | "bsdtar" | "gtar" | "rsync" | "diff" | "fd" | "fdfind" => Some("--exclude"),
        _ => None,
    }
}

/// The names of folders that a command leaves out, as the line writes them. None where another option can change what an
/// exclude means.
pub(super) fn left_out(prog: &str, args: &[String]) -> Vec<String> {
    let Some(option) = exclude_option(prog) else {
        return Vec::new();
    };
    if args.iter().any(|a| changes_excludes(prog, a)) {
        return Vec::new();
    }
    const TAKE_A_WORD: [&str; 7] = [
        "-e", "-f", "--regexp", "--file", "--label", "-V", "--suffix",
    ];
    // What `fd` runs has options of its own.
    let runs = args.iter().position(|a| FD_RUNS.contains(&a.as_str()));
    let args = match runs {
        Some(k) if prog.starts_with("fd") => &args[..k],
        _ => args,
    };
    // An exclude of `tar` does nothing for a folder that stands before it.
    let packed = match prog.ends_with("tar") {
        true => tar_parse(args).3,
        false => Vec::new(),
    };
    let mut out: Vec<String> = Vec::new();
    let mut k = 0;
    while k < args.len() {
        let a = args[k].as_str();
        if a == "--" || packed.iter().any(|m| m == a) {
            break;
        }
        // The word after these is a pattern or a file, whatever it looks like.
        if TAKE_A_WORD.contains(&a) || ends_with_a_pattern(a) {
            k += 2;
            continue;
        }
        if a == option {
            out.extend(args.get(k + 1).cloned());
            k += 2;
            continue;
        }
        let value = a.strip_prefix(option).and_then(|v| v.strip_prefix('='));
        out.extend(value.map(str::to_string));
        k += 1;
    }
    // A `!` of `rsync` forgets the rules before it.
    if out.iter().any(|v| v.starts_with(['!', '+', '-'])) {
        return Vec::new();
    }
    out
}

/// Whether an option can change what an exclude of the program means, or take a folder in again.
pub(super) fn changes_excludes(prog: &str, a: &str) -> bool {
    const OF_TAR: [&str; 35] = [
        "--one-file-system",
        "--ignore-failed-read",
        "--warning",
        "--numeric-owner",
        "--acls",
        "--xattrs",
        "--preserve-permissions",
        "--sparse",
        "--checkpoint",
        "--checkpoint-action",
        "--listed-incremental",
        "--format",
        "--owner",
        "--group",
        "--mode",
        "--mtime",
        "--sort",
        "--selinux",
        "--exclude",
        "--exclude-vcs",
        "--exclude-caches",
        "--file",
        "--directory",
        "--create",
        "--append",
        "--update",
        "--gzip",
        "--bzip2",
        "--xz",
        "--zstd",
        "--verbose",
        "--auto-compress",
        "--use-compress-program",
        "--totals",
        "--",
    ];
    match prog {
        // `--no-wildcards` and `--anchored` do, also shortened, so only these are known to leave it alone.
        "tar" | "bsdtar" | "gtar" => {
            a.starts_with("--") && !OF_TAR.contains(&a.split('=').next().unwrap_or(a))
        }
        // The first rule that fits a name counts.
        "rsync" => {
            a.starts_with("--inc")
                || a.starts_with("--exclude-from")
                || a.starts_with("--fil")
                || (a.starts_with('-') && !a.starts_with("--") && a.contains(['f', 'F']))
        }
        _ => false,
    }
}

/// A filter as far as the guard can read it: what only the shell knows stands for any text. One with no letter and no
/// digit of its own, as `*.$EXT`, is left as it is: nothing is known of the names it fits, and the command runs.
pub(super) fn readable(pattern: &str) -> String {
    let c: Vec<char> = pattern.chars().collect();
    let (mut out, mut known, mut i) = (String::new(), false, 0);
    while i < c.len() {
        let end = |close: char| {
            c[i..]
                .iter()
                .position(|x| *x == close)
                .map_or(c.len(), |p| i + p + 1)
        };
        i = match (c[i], c.get(i + 1)) {
            ('$', Some('(')) => end(')'),
            ('$', Some('{')) => end('}'),
            ('$', Some(n)) if n.is_ascii_alphanumeric() || *n == '_' => {
                let name = c[i + 1..]
                    .iter()
                    .take_while(|x| x.is_ascii_alphanumeric() || **x == '_');
                i + 1 + name.count()
            }
            ('$', Some('@' | '*' | '?' | '#' | '!')) => i + 2,
            ('`', _) => c[i + 1..]
                .iter()
                .position(|x| *x == '`')
                .map_or(c.len(), |p| i + p + 2),
            (plain, _) => {
                known |= plain.is_alphanumeric();
                out.push(plain);
                i += 1;
                continue;
            }
        };
        out.push('*');
    }
    match known {
        true => out,
        false => pattern.to_string(),
    }
}

/// The filters of a `find` as far as they can be read, and the first that holds a part only the shell knows.
pub(super) fn readable_filters(args: &[String]) -> (Vec<crate::shell::FindFilter>, Option<String>) {
    let mut filters = crate::shell::find_filters(args);
    let mut unread = None;
    for f in &mut filters {
        let read = readable(&f.pattern);
        if read != f.pattern {
            unread.get_or_insert(std::mem::replace(&mut f.pattern, read));
        }
    }
    (filters, unread)
}

/// The values of the options that name the files a search reads.
pub(super) fn wanted_names(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if let Some(v) = a
            .strip_prefix("--include=")
            .or_else(|| a.strip_prefix("--glob="))
            .or_else(|| a.strip_prefix("--iglob="))
        {
            out.push(v.to_string());
        } else if matches!(a.as_str(), "--include" | "-g" | "--glob" | "--iglob") {
            out.extend(it.peek().map(|v| v.to_string()));
        }
    }
    out
}
