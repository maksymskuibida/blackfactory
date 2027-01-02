//! Whether a command reaches the state folder: by a path, by a pattern, from a folder above it, or by names that another command prints.

use super::archives::tar_parse;
use super::braces::brace_expand;
use super::budget::spend;
use super::find::{
    changes_excludes, exclude_option, fd_starts, left_out, readable, readable_filters,
    walk_for_match, walk_starts, wanted_names, FD_RUNS,
};
use super::patterns::{pattern_segments, seg_matches};
use super::places::{in_state_or_base, state_base, under};
use super::programs::{basename, commit_message_words, is_flag, text_words};
use super::refusals::No;
use super::targets::target_abs;
use super::transfers::transfer_parts;
use super::variables::subst_vars;
use crate::base::paths::{expand_home, resolve};
use crate::context::caller::table::state_dir;
use crate::shell::Parsed;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Does this word name the state folder by its path? (`state_home` judges the variable that locates it.)
pub(super) fn names_state(table: &Value, w: &str) -> bool {
    let sd = state_dir(table);
    let pid = table["state_id"].as_str().unwrap_or("");
    !sd.is_empty()
        && (w.contains(sd)
            || (pid.len() >= 8 && w.contains(pid))
            || state_base(table)
                .map(|b| b.len() > 8 && w.contains(b))
                .unwrap_or(false))
}

/// Whether a path whose beginning only the shell knows ends like the one of the key: `$(..)/blackfactory/<id>/key`.
pub(super) fn ends_in_the_key(table: &Value, w: &str) -> bool {
    if !w.contains(['$', '`']) || w.contains(char::is_whitespace) {
        return false;
    }
    let own = state_base(table).and_then(|b| b.rsplit('/').next());
    // `.` stays where it is and `..` takes back the part before it, one that only the shell knows too.
    let mut parts: Vec<&str> = Vec::new();
    for part in w.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    matches!(parts.as_slice(), [.., folder, _, "key"]
        if *folder == "blackfactory" || Some(*folder) == own)
}

/// Whether a path is a folder above the state folder of the engine, or that folder.
pub(super) fn above_state(table: &Value, abs: &str) -> bool {
    state_base(table).is_some_and(|b| !b.is_empty() && under(b, abs).is_some())
}

/// Whether the pattern (an absolute path with wildcards) can name a place inside the state folder. One that
/// can name the folder itself only shows that it is there, unless the command takes it whole.
pub(super) fn pattern_in_state(table: &Value, pattern: &str) -> bool {
    pattern_meets(table, pattern).is_some_and(|(p, b)| p > b)
}

/// The lengths of the pattern and of the state folder's path, when the pattern matches that path as far as
/// both go. A wildcard that begins a name does not stand for a name that begins with a dot, as the shell
/// reads it.
fn pattern_meets(table: &Value, pattern: &str) -> Option<(usize, usize)> {
    let base = pattern_segments(state_base(table)?);
    let segs = pattern_segments(pattern);
    if base.is_empty() || segs.is_empty() {
        return None;
    }
    // `**` stands for any number of folders.
    if let Some(k) = segs.iter().position(|s| s == "**") {
        let head = k.min(base.len());
        return (0..head)
            .all(|i| seg_names(&segs[i], &base[i]))
            .then_some((base.len() + 1, base.len()));
    }
    let n = segs.len().min(base.len());
    (0..n)
        .all(|i| seg_names(&segs[i], &base[i]))
        .then_some((segs.len(), base.len()))
}

fn seg_names(pat: &str, name: &str) -> bool {
    !(name.starts_with('.') && pat.starts_with(['*', '?', '['])) && seg_matches(pat, name)
}

pub(super) fn is_pattern(t: &str) -> bool {
    t.contains(['*', '?', '['])
}

/// The spellings of a word: each value a variable of the line may have, each alternative of a brace group.
pub(super) fn spellings(w: &str, readings: &[HashMap<String, String>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in readings {
        for a in brace_expand(&subst_vars(w, r)) {
            let a = expand_home(&a);
            if !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

/// The absolute form of a spelling that holds a wildcard, with the folders before the wildcard followed through
/// their links, as the shell follows them.
pub(super) fn absolute_pattern(t: &str, dir: &Option<String>) -> Option<String> {
    let whole = if t.contains(['$', '`']) {
        return None;
    } else if t.starts_with('/') {
        t.to_string()
    } else {
        format!("{}/{t}", dir.as_ref()?)
    };
    let segs: Vec<&str> = whole.split('/').collect();
    let k = segs.iter().position(|s| is_pattern(s))?;
    let before = resolve(&format!("/{}", segs[..k].join("/")), "/");
    Some(format!(
        "{}/{}",
        before.trim_end_matches('/'),
        segs[k..].join("/")
    ))
}

/// Whether a walk down from `abs`, written `s`, is told to leave out a folder on the way to the state folder. The programs
/// compare the letters of an exclude, so the guard does too, and it takes one plain form for each: the name of the folder. `written` are the words as the line has them: of a variable
/// the guard does not know whether the shell reads it, or with which value, so one in an exclude leaves nothing out.
fn leaves_state_out(table: &Value, abs: &str, s: &str, prog: &str, written: &[String]) -> bool {
    let Some(base) = state_base(table) else {
        return false;
    };
    let Some(way) = under(base, abs) else {
        return false;
    };
    let is_tar = prog.ends_with("tar");
    left_out(prog, written).iter().any(|v| {
        let name = match prog {
            "tar" | "bsdtar" | "gtar" => v.strip_suffix("/*").unwrap_or(v),
            "rsync" => v.strip_suffix("/*").or(v.strip_suffix('/')).unwrap_or(v),
            _ => v.strip_suffix('/').unwrap_or(v),
        };
        // A shell leaves the `~` in `--exclude=~/x` as it is.
        if name.starts_with('~') {
            return false;
        }
        if !name.contains('/') {
            return !name.is_empty() && way.split('/').any(|part| part == name);
        }
        // `tar` compares a full path with the full path that it is given, when it packs nothing else.
        let alone = tar_parse(written).3 == [s.to_string()];
        is_tar
            && alone
            && expand_home(s).trim_end_matches('/') == abs
            && above_by_letters(&expand_home(name), abs, base)
    })
}

/// Whether `folder` is the folder `base` or one above it, and lies below `abs`, letter for letter.
fn above_by_letters(folder: &str, abs: &str, base: &str) -> bool {
    let holds = |above: &str, p: &str| p.strip_prefix(above).is_some_and(|r| r.starts_with('/'));
    holds(abs.trim_end_matches('/'), folder) && (folder == base || holds(folder, base))
}

/// Whether the names a file filter lets through (`--include=*.rs`, `-g '*.rs'`) can be those of a file the
/// state folder holds. No filter lets every name through.
pub(super) fn filter_lets_state_through(table: &Value, wanted: &[String]) -> bool {
    let wanted: Vec<&String> = wanted.iter().filter(|w| !w.starts_with('!')).collect();
    // What only the shell knows stands for any text.
    let wanted: Vec<String> = wanted.iter().map(|w| readable(w)).collect();
    if wanted.is_empty() {
        return true;
    }
    let Some(base) = state_base(table) else {
        return false;
    };
    wanted.iter().any(|w| {
        let filter = crate::shell::FindFilter {
            path: false,
            pattern: w.rsplit('/').next().unwrap_or(w).to_string(),
            fold: true,
        };
        // With the letters as they are and without regard to case: `[!K]ey` lets `key` through only as it is.
        brace_expand(&filter.pattern).iter().any(|p| {
            [false, true].into_iter().any(|fold| {
                let f = crate::shell::FindFilter {
                    path: false,
                    pattern: p.clone(),
                    fold,
                };
                let mut budget = 5_000usize;
                walk_for_match(table, Path::new(base), base, &[f], &mut budget).is_some()
            })
        })
    })
}

/// Programs a `find` hands its matches to that print names and open nothing.
const NAMES_ONLY: &[&str] = &[
    "echo", "printf", "ls", "stat", "basename", "dirname", "realpath", "readlink", "test", "[",
    "true", "du",
];

/// Whether `rg` or `ag` is told to read hidden files: `--hidden`, `-.`, or for `rg` a second `-u`, in any bundle of letters.
fn shows_hidden(prog: &str, args: &[String]) -> bool {
    // The rest of a bundle after one of these is its value.
    const TAKE_A_VALUE: &str = "efgmABCdjtTEMr";
    let mut unrestricted = 0;
    for a in args {
        match a.as_str() {
            "--hidden" => return true,
            "--unrestricted" => unrestricted += 1,
            _ if a.starts_with("--") => {}
            _ => {
                let letters = a.strip_prefix('-').unwrap_or("").chars();
                for c in letters.take_while(|c| !TAKE_A_VALUE.contains(*c)) {
                    match c {
                        '.' => return true,
                        'u' => unrestricted += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    unrestricted >= if prog == "rg" { 2 } else { 1 }
}

/// The folders a command reads or takes whole, with everything below them: a search that walks, a
/// recursive copy, an archive, a `find` that opens or removes what it finds. `feeds` tells that another
/// command of the line is handed the names this one prints.
fn taken_whole(
    table: &Value,
    prog: &str,
    args: &[String],
    dir: &Option<String>,
    feeds: bool,
) -> Vec<String> {
    let short = |c: char| {
        args.iter()
            .any(|a| a.starts_with('-') && !a.starts_with("--") && a[1..].contains(c))
    };
    let long = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    let plain = || -> Vec<String> { args.iter().filter(|a| !is_flag(a)).cloned().collect() };
    let base = state_base(table).unwrap_or("");
    // Whether no name on the way from a folder down to the state folder begins with a dot.
    let in_sight = |s: &str| {
        target_abs(s, dir)
            .and_then(|a| under(base, &a).map(str::to_string))
            .is_some_and(|way| !way.split('/').any(|p| p.starts_with('.')))
    };
    match prog {
        "grep" | "egrep" | "fgrep" => {
            let recurses = (short('d') || long(&["--directories=recurse"]))
                && args.iter().any(|a| a.contains("recurse"));
            let starts = walk_starts(prog, args).or_else(|| recurses.then(plain));
            match starts {
                Some(s) if filter_lets_state_through(table, &wanted_names(args)) => s,
                _ => Vec::new(),
            }
        }
        // Outside a repository `git grep` walks the folders it is given like `grep -r`.
        // Two folders outside a repository are compared like `diff -r` does, also without the option.
        "git"
            if args
                .iter()
                .find(|a| !is_flag(a))
                .is_some_and(|a| a == "diff") =>
        {
            let places: Vec<String> = plain().split_off(1);
            let apart = places
                .iter()
                .filter(|p| p.starts_with(['/', '~', '$']))
                .count()
                > 1;
            match apart || long(&["--no-index"]) {
                true => places,
                false => Vec::new(),
            }
        }
        "git" if long(&["--no-index"]) => match args.iter().position(|a| a == "grep") {
            Some(k) if filter_lets_state_through(table, &wanted_names(&args[k + 1..])) => {
                let mut as_grep = vec!["-r".to_string()];
                as_grep.extend(args[k + 1..].iter().cloned());
                walk_starts("grep", &as_grep).unwrap_or_default()
            }
            _ => Vec::new(),
        },
        "mv" => transfer_parts(prog, args).sources,
        "rm" if short('r') || short('R') || long(&["--recursive"]) => plain(),
        "fd" | "fdfind" => {
            if !(feeds || long(&FD_RUNS)) {
                return Vec::new();
            }
            let hidden = long(&["--hidden", "-H", "--unrestricted", "-u", "-uu"]) || short('H');
            let starts = fd_starts(args);
            starts
                .into_iter()
                .filter(|s| hidden || in_sight(s))
                .collect()
        }
        // These leave out names that begin with a dot unless they are told not to.
        "rg" | "ag" | "ack" => {
            let hidden = shows_hidden(prog, args);
            let names_only = long(&["--files", "--type-list"]) && !feeds;
            if names_only || !filter_lets_state_through(table, &wanted_names(args)) {
                return Vec::new();
            }
            walk_starts(prog, args)
                .unwrap_or_default()
                .into_iter()
                .filter(|s| hidden || in_sight(s))
                .collect()
        }
        "cp" | "scp" | "gcp"
            if short('r') || short('R') || short('a') || long(&["--recursive", "--archive"]) =>
        {
            transfer_parts(prog, args).sources
        }
        "rsync" | "ditto" => transfer_parts(prog, args).sources,
        "tar" | "bsdtar" | "gtar" => {
            let (mode, at, _, members) = tar_parse(args);
            if !matches!(mode, Some('c' | 'r' | 'u')) {
                return Vec::new();
            }
            members
                .into_iter()
                .map(|m| match &at {
                    Some(d) if !m.starts_with(['/', '~']) => {
                        format!("{}/{m}", d.trim_end_matches('/'))
                    }
                    _ => m,
                })
                .collect()
        }
        "zip" if short('r') || long(&["--recurse-paths"]) => plain(),
        "7z" | "7za" if args.first().is_some_and(|a| a == "a") => plain(),
        "diff" if short('r') || long(&["--recursive"]) => plain(),
        "find" => {
            let opens = feeds
                || args.iter().any(|a| a == "-delete")
                || crate::shell::exec_commands(args).iter().any(|w| {
                    crate::shell::program_index(w)
                        .is_none_or(|i| !NAMES_ONLY.contains(&basename(&w[i])))
                });
            if !opens {
                return Vec::new();
            }
            let (filters, _) = readable_filters(args);
            let depth = args
                .windows(2)
                .find(|w| w[0] == "-maxdepth")
                .and_then(|w| w[1].parse::<usize>().ok());
            walk_starts("find", args)
                .unwrap_or_default()
                .into_iter()
                .filter(|s| {
                    let Some(abs) = target_abs(s, dir) else {
                        return false;
                    };
                    let Some(way) = under(base, &abs) else {
                        return false;
                    };
                    let far = way.split('/').filter(|p| !p.is_empty()).count();
                    if depth.is_some_and(|d| d < far) {
                        return false;
                    }
                    let shown = format!("{}/{way}", s.trim_end_matches('/'));
                    let mut budget = 5_000usize;
                    filters.is_empty()
                        || walk_for_match(table, Path::new(base), &shown, &filters, &mut budget)
                            .is_some()
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether the command goes into the folder that `XDG_STATE_HOME` names, or takes it whole: the state folder lies in it.
/// A line may name the variable, print it and set it. One that sets it for the engine would give it another state.
pub(super) fn opens_the_state_home(p: &Parsed, calls_the_engine: bool) -> bool {
    const NAME: &str = "XDG_STATE_HOME";
    let named = |w: &String| w.contains("$XDG_STATE_HOME") || w.contains("${XDG_STATE_HOME");
    if calls_the_engine
        && p.words
            .iter()
            .any(|w| w.starts_with(NAME) && w[NAME.len()..].starts_with('='))
    {
        return true;
    }
    let program = crate::shell::program_index(&p.words);
    let name = program.map_or("", |i| basename(&p.words[i]));
    let only_says = matches!(name, "echo" | "printf" | "test" | "[" | "[[" | "ls");
    let sets_itself = |w: &String| {
        w.strip_prefix(NAME)
            .is_some_and(|rest| rest.starts_with('='))
    };
    p.named().filter(|w| named(w) && !sets_itself(w)).any(|w| {
        let below = w.contains(['*', '?', '[']) || w.to_lowercase().contains("blackfactory");
        !only_says || below
    })
}

/// Whether the command takes the names of files from its standard input. `xargs` stands before the program it runs.
fn takes_names(p: &Parsed) -> bool {
    let program = crate::shell::program_index(&p.words);
    p.words.iter().take(program.map_or(0, |i| i + 1)).any(|w| {
        matches!(
            basename(w),
            "xargs" | "parallel" | "cpio" | "read" | "mapfile" | "readarray"
        )
    })
}

/// Whether a word holds what a substitution prints.
fn is_printed(w: &str) -> bool {
    w.contains("$(..)") || w.contains("`..`")
}

/// What the line does with the text that its substitutions print.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Printed {
    /// Nobody takes it for a name: there is none, or it is the text of a message.
    Text,
    /// A variable holds it, whose use may be either.
    Kept,
    /// A command gets it as a word.
    Names,
}

fn use_of_printed(parsed: &[Parsed]) -> Printed {
    let mut out = Printed::Text;
    for p in parsed {
        let program = crate::shell::program_index(&p.words);
        let name = program.map_or("", |i| basename(&p.words[i]));
        // What these get after an option is the text of a comment, a reason or a pull request.
        let writes_texts = matches!(name, "gh" | "glab" | "git") || crate::shell::is_engine(name);
        let message_at = commit_message_words(&p.words);
        for (k, w) in p.named().enumerate().filter(|(_, w)| is_printed(w)) {
            let after_an_option = k > 0 && p.words.get(k - 1).is_some_and(|o| o.starts_with('-'));
            if message_at.contains(&k) || (writes_texts && (after_an_option || w.starts_with('-')))
            {
                continue;
            }
            if program.is_none_or(|i| k < i) || matches!(name, "export" | "local" | "declare") {
                out = Printed::Kept;
            } else {
                return Printed::Names;
            }
        }
    }
    out
}

/// A here-document or a here-string is data, whatever it names, until the line takes names from it: `xargs cat <<<
/// NAME`, a loop that reads it, `cat $(cat <<< NAME)`. Those names join the files that the command reads. A text kept
/// in a variable counts by its lines that are one name, so that a message may speak of any place.
pub(super) fn read_names_from_texts(parsed: &mut [Parsed]) {
    if parsed.iter().all(|p| p.heredoc.is_none()) {
        return;
    }
    let printed = use_of_printed(parsed);
    let reader_on_line = parsed.iter().any(takes_names);
    // `xargs cat < <(cat <<< NAME)`.
    let from_a_process = parsed
        .iter()
        .any(|p| takes_names(p) && p.named().any(|w| w.contains("<(..)")));
    for i in 0..parsed.len() {
        let p = &parsed[i];
        let Some(text) = &p.heredoc else {
            continue;
        };
        // The text of a whole block is read by the commands in it.
        let of_a_block = match p.words.first() {
            None => true,
            Some(w) => matches!(w.as_str(), "done" | "}" | "fi" | "esac" | "end"),
        };
        let mut piped_on = parsed[i + 1..].iter().take_while(|q| q.piped);
        let whole = takes_names(p)
            || (of_a_block && reader_on_line)
            || piped_on.any(takes_names)
            || from_a_process
            || (printed == Printed::Names && !p.frame.is_empty());
        let names: Vec<String> = if whole {
            text.split_whitespace().map(str::to_string).collect()
        } else if printed == Printed::Kept && !p.frame.is_empty() {
            let lines = text.lines().map(str::trim);
            lines
                .filter(|l| !l.is_empty() && !l.contains(char::is_whitespace))
                .map(str::to_string)
                .collect()
        } else {
            continue;
        };
        parsed[i].reads.extend(names);
    }
}

/// Is another command of the line handed names that this line prints: `| xargs cat`, `$(find ..)`?
pub(super) fn feeds_names(cmd: &str, parsed: &[Parsed]) -> bool {
    cmd.contains("$(")
        || cmd.contains('`')
        || cmd.contains("<(")
        || parsed.iter().any(|p| {
            p.words.iter().any(|w| basename(w) == "xargs")
                || (p.piped
                    && crate::shell::program_index(&p.words).is_some_and(|i| {
                        matches!(basename(&p.words[i]), "parallel" | "cpio" | "read")
                    }))
        })
}

/// The refusal of a command that takes the state folder along with a folder that it takes whole. `written` are its words
/// as the line has them, and `args` with a value for each variable.
fn takes_the_state(
    table: &Value,
    prog: &str,
    (written, args): (&[String], &[String]),
    dir: &Option<String>,
    feeds: bool,
    readings: &[HashMap<String, String>],
) -> Option<No> {
    for t in taken_whole(table, prog, args, dir, feeds) {
        for s in spellings(&t, readings) {
            if is_pattern(&s) {
                if absolute_pattern(&s, dir).is_some_and(|a| pattern_meets(table, &a).is_some()) {
                    return Some(No::StateFolder);
                }
                continue;
            }
            let Some(abs) = target_abs(&s, dir).filter(|a| above_state(table, a)) else {
                continue;
            };
            if !leaves_state_out(table, &abs, &t, prog, written) {
                return Some(why_taken(table, prog, &abs, written, args));
            }
        }
    }
    None
}

/// The refusal that helps most: of the exclude or of the filter that does not count, when there is one.
fn why_taken(table: &Value, prog: &str, abs: &str, written: &[String], args: &[String]) -> No {
    let way = state_base(table).and_then(|b| under(b, abs)).unwrap_or("");
    let mut names = way.split('/').filter(|p| !p.is_empty());
    // From the top of the disk the first folder on the way holds far more than the state.
    let first = match abs {
        "/" => names.next_back(),
        _ => names.next(),
    };
    let exclude = written.iter().position(|a| a.starts_with("--exclude"));
    if let (Some(option), Some(k), Some(name)) = (exclude_option(prog), exclude, first) {
        let value = match written[k].contains('=') {
            true => None,
            false => written.get(k + 1),
        };
        let words: Vec<&str> = std::iter::once(&written[k])
            .chain(value)
            .map(String::as_str)
            .collect();
        if let Some(option) = written.iter().find(|a| changes_excludes(prog, a)) {
            return No::ChangedExclude {
                option: option.to_string(),
            };
        }
        return No::UnreadExclude {
            exclude: words.join(" "),
            form: format!("{option}={name}"),
        };
    }
    let filters = match prog {
        "find" => readable_filters(args).1.into_iter().collect(),
        _ => wanted_names(args),
    };
    match filters.into_iter().find(|f| f.contains(['$', '`'])) {
        Some(filter) => No::UnreadFilter { filter },
        None => No::StateFolder,
    }
}

/// A command that reaches the state folder without naming it: by a pattern that can match it, or by
/// taking a folder above it whole.
pub(super) fn state_reach_denial(
    table: &Value,
    p: &Parsed,
    dir: &Option<String>,
    readings: &[HashMap<String, String>],
    feeds: bool,
) -> Option<No> {
    state_base(table).filter(|b| !b.is_empty())?;
    let message_at = text_words(&p.words);
    for (k, w) in p.named().enumerate() {
        if message_at.contains(&k) || !(is_pattern(w) || w.contains('$') || w.contains('{')) {
            continue;
        }
        if !spend(1 + w.len() / 16) {
            return Some(No::Budget);
        }
        for s in spellings(w, readings) {
            for t in std::iter::once(s.as_str()).chain(s.split_once('=').map(|(_, v)| v)) {
                if is_pattern(t)
                    && absolute_pattern(&expand_home(t), dir)
                        .is_some_and(|a| pattern_in_state(table, &a))
                {
                    return Some(No::StateFolder);
                }
                // What a brace group or a variable gives is a path like any other.
                if !is_pattern(t)
                    && t.contains('/')
                    && target_abs(t, dir).is_some_and(|a| in_state_or_base(table, &a))
                {
                    return Some(No::StateFolder);
                }
            }
        }
    }
    let i = crate::shell::program_index(&p.words)?;
    let prog = basename(&p.words[i]);
    let given = &p.words[i + 1..];
    // A filter or an exclude in a variable is read with each value that the line gives it.
    let mut seen: Vec<Vec<String>> = Vec::new();
    for r in readings {
        if !spend(1 + given.len()) {
            return Some(No::Budget);
        }
        let args: Vec<String> = given.iter().map(|w| subst_vars(w, r)).collect();
        if seen.contains(&args) {
            continue;
        }
        let said = takes_the_state(table, prog, (given, &args), dir, feeds, readings);
        if said.is_some() {
            return said;
        }
        seen.push(args);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::shows_hidden;

    /// Each line was tried with `rg` and a hidden folder.
    #[test]
    fn a_second_u_shows_hidden_files_in_any_bundle_and_one_does_not() {
        let shows = |line: &str| {
            let args: Vec<String> = line.split(' ').map(str::to_string).collect();
            shows_hidden("rg", &args)
        };
        for line in [
            "-uu x",
            "-u -u x",
            "-nuu x",
            "-uuC2 x",
            "-uuA3 x",
            "-uuj4 x",
            "-uue x",
            "-uug * x",
            "-. x",
            "--hidden x",
            "-u --unrestricted x",
        ] {
            assert!(shows(line), "{line}");
        }
        for line in [
            "x",
            "-u x",
            "-nu x",
            "-Lu x",
            "-tlua x",
            "-u -e uu",
            "--unrestricted x",
        ] {
            assert!(!shows(line), "{line}");
        }
    }
}
