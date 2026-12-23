//! The guard of the one flow: what it closes, and how a command can reach it. It closes the engine's own
//! logs, receipts and evidence, its private folder, the state folder with the keys, and the harness's
//! session and transcript folders to a write. It refuses what poses as the human. It has no other rule:
//! where it cannot tell what a command touches, the command runs.

use super::*;
use crate::shellparse::Parsed;
use crate::store::layout;
use std::path::Path;

/// The folders of a run that only the engine writes.
const ENGINE_FOLDERS: [&str; 3] = ["log", "receipts", "evidence"];

/// Does a path below the project root lie in a place only the engine writes and trusts? Its private folder
/// is closed but for the working copies an old run left and the folders of drafts and pages. Under
/// `factory/` the three folders of the flat run, the workspace's log, and the three folders of each run are
/// closed, and nothing else that happens to bear such a name.
pub(super) fn closed_rel(rel: &str) -> bool {
    let low = rel.to_lowercase();
    let parts: Vec<&str> = low.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [".bf", "work" | "drafts" | "pages" | "briefs", ..] => false,
        [".bf", "intents", _, _, "drafts" | "pages" | "briefs", ..] => false,
        [".bf", ..] => true,
        ["factory", f, ..] if ENGINE_FOLDERS.contains(f) => true,
        ["factory", "spaces", "log", ..] => true,
        ["factory", "spaces", _, "intents", _, f, ..] => ENGINE_FOLDERS.contains(f),
        _ => false,
    }
}

/// The table as the rules of the one flow read it: what it closes is the fixed list above for the runs
/// that lie on the disk now, whichever engine wrote the table, and it knows no working copy and no
/// repository of its own to fence.
pub(super) fn table_of(table: &Value) -> Value {
    let mut t = table.clone();
    let root = table["root"].as_str().unwrap_or("");
    let closed = if root.is_empty() {
        Vec::new()
    } else {
        layout::engine_places(Path::new(root))
    };
    t["protected"] = json!(closed);
    for k in [
        "protected_write",
        "worktrees",
        "work_prefixes",
        "repos",
        "bindings",
    ] {
        t[k] = json!([]);
    }
    t["work_prefix"] = json!("");
    // Not fenced, and still a place where the engine runs a command it is given.
    t["runs_in"] = table["repos"].clone();
    t
}

/// The table for a call that touches no project of this machine: the state folder holds the keys of every
/// project, and nobody but the human speaks as the human, wherever the call runs. A machine with no state
/// folder holds no key, and nothing is refused there.
pub(super) fn bare_table() -> Option<Value> {
    let (base, _) = layout::state_base()?;
    if !base.is_dir() {
        return None;
    }
    let base = base.to_string_lossy();
    let base = base.trim_end_matches('/');
    (!base.is_empty()).then(|| json!({"root": "", "state_dir": format!("{base}/none")}))
}

/// The table that holds back what poses as the human, and the state folders where a project waits for its own.
pub(super) fn poses_table(awaited: bool) -> Value {
    let base = layout::state_base().filter(|_| awaited);
    let state = base.map_or_else(String::new, |(base, _)| {
        base.join("none").to_string_lossy().into_owned()
    });
    json!({"root": "", "state_dir": state})
}

/// The table with the state folder by its real path, when a link lies on the way to it.
pub(super) fn table_by_real_state(table: &Value) -> Option<Value> {
    let (base, id) = super::state_dir(table).rsplit_once('/')?;
    let real = fs::canonicalize(base).ok()?;
    if real == Path::new(base) {
        return None;
    }
    let mut out = table.clone();
    out["state_dir"] = json!(real.join(id).to_string_lossy());
    Some(out)
}

/// The table for a project that has none on the disk: git ignores its folder, so a clean or a copy of the
/// project takes it away. What the one flow closes is a fixed list, so the guard needs no file for it, and
/// the next command that writes to the log writes the signed one again.
fn table_without_a_file(root: &Path) -> Option<Value> {
    // A folder with a log and no settings names no state folder of its own: the base of them all is closed.
    let state = crate::store::Project::state_dir_of_root(root)
        .or_else(|| Some(layout::state_base()?.0.join("none")))?;
    Some(json!({
        "root": root.to_string_lossy(),
        "state_dir": state.to_string_lossy(),
        "harness": crate::guardtable::harness_folders(),
    }))
}

/// The table that judges a call in a project: the signed one, or the fixed list where there is no file. A
/// file that is there and does not verify is an error, because somebody changed it.
pub(super) fn table_for(loc: &Loc) -> Result<Value, String> {
    if loc.table_text.is_none() {
        if let Some(t) = table_without_a_file(&loc.dir) {
            return Ok(t);
        }
    }
    load_table(loc)
}

/// Whether this machine holds the key of any project: where it holds none there is nothing of the engine to
/// close, and no call is denied.
pub(super) fn holds_any_key() -> bool {
    layout::state_base()
        .and_then(|(base, _)| fs::read_dir(base).ok())
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| crate::key::file_holds_a_key(&e.path()))
}

/// Every project a call in the folder `start` may touch: the one the engine works on first, then each folder
/// above that holds a project's settings or log. For a folder in a linked checkout that is the project of the
/// main checkout, whatever the checkout itself holds, unless the checkout is a workspace of its own
/// (`layout::checkout_of`): then its own comes first and the main checkout's second. Every one of them judges
/// the call, so a folder planted above or below a project takes nothing from it. A table with no settings and
/// no log beside it counts only when the engine signed it.
///
/// With `named`, the harness said which folder the project is: a folder further up is not looked at then, as
/// the engine does not look at it either.
pub(super) fn projects(start: &Path, named: bool) -> Vec<Loc> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut main: Option<PathBuf> = None;
    if let Some(linked) = layout::linked_worktree(start) {
        match layout::project_root(start) {
            Some(own) if own.starts_with(&linked.top) => {
                // The same place in the main checkout. A join with nothing would add a separator.
                main = own.strip_prefix(&linked.top).ok().map(|rel| {
                    if rel.as_os_str().is_empty() {
                        linked.main.clone()
                    } else {
                        linked.main.join(rel)
                    }
                });
                dirs.push(own);
            }
            root => dirs.push(root.unwrap_or(linked.main)),
        }
        dirs.extend(main.clone());
        // Any other copy of a project in the checkout is not read by the engine.
        dirs.extend(linked.top.ancestors().skip(1).map(Path::to_path_buf));
    } else {
        dirs.extend(start.ancestors().map(Path::to_path_buf));
    }
    let mut out: Vec<Loc> = Vec::new();
    for d in dirs {
        let of_main = main.as_ref() == Some(&d);
        if named && !out.is_empty() && !of_main {
            continue;
        }
        let d = crate::missing::canonicalize(&d).unwrap_or(d);
        let is_project = crate::missing::is_file(layout::config_file(&d))
            || crate::missing::is_file(layout::flat_log_file(&d));
        let loc = Loc {
            table_text: read_counted(&layout::guard_file(&d)).ok(),
            dir: d,
            has_factory: true,
        };
        // The main checkout may stand on a branch that holds no settings, or they may be gone.
        let counts = is_project || (loc.table_text.is_some() && load_table(&loc).is_ok());
        if counts && out.iter().all(|l| l.dir != loc.dir) {
            out.push(loc);
        }
    }
    out
}

// ---------------------------------------------------------------- the state folder, reached from above

/// Whether a path is a folder above the state folder of the engine, or that folder.
fn above_state(table: &Value, abs: &str) -> bool {
    state_base(table).is_some_and(|b| !b.is_empty() && under(b, abs).is_some())
}

/// Whether the pattern (an absolute path with wildcards) can name a place inside the state folder. One that
/// can name the folder itself only shows that it is there, unless the command takes it whole.
fn pattern_in_state(table: &Value, pattern: &str) -> bool {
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

fn is_pattern(t: &str) -> bool {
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
fn absolute_pattern(t: &str, dir: &Option<String>) -> Option<String> {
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

/// The folders `fd` walks, without the words of the command it runs: the pattern comes first, then the folders.
fn fd_starts(args: &[String]) -> Vec<String> {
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
const FD_RUNS: [&str; 4] = ["-x", "--exec", "-X", "--exec-batch"];

/// Values of the options that leave something out (`--exclude=.local`, `--exclude-dir .local`).
fn left_out(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if a.starts_with("--exclude") {
            match a.split_once('=') {
                Some((_, v)) => out.push(v.to_string()),
                None => out.extend(it.peek().map(|v| v.to_string())),
            }
        }
    }
    out
}

/// Whether a walk down from `abs` is told to leave out a folder on the way to the state folder.
fn leaves_state_out(table: &Value, abs: &str, args: &[String]) -> bool {
    let Some(way) = state_base(table).and_then(|b| under(b, abs)) else {
        return false;
    };
    left_out(args).iter().any(|v| {
        let last = v.trim_end_matches(['/', '*']).rsplit('/').next();
        last.is_some_and(|l| !l.is_empty() && way.split('/').any(|s| seg_matches(l, s)))
    })
}

/// Whether the names a file filter lets through (`--include=*.rs`, `-g '*.rs'`) can be those of a file the
/// state folder holds. No filter lets every name through.
fn filter_lets_state_through(table: &Value, wanted: &[String]) -> bool {
    let wanted: Vec<&String> = wanted.iter().filter(|w| !w.starts_with('!')).collect();
    if wanted.is_empty() {
        return true;
    }
    let Some(base) = state_base(table) else {
        return false;
    };
    wanted.iter().any(|w| {
        let filter = crate::shellparse::FindFilter {
            path: false,
            pattern: w.rsplit('/').next().unwrap_or(w).to_string(),
            fold: true,
        };
        brace_expand(&filter.pattern).iter().any(|p| {
            let f = crate::shellparse::FindFilter {
                path: false,
                pattern: p.clone(),
                fold: true,
            };
            let mut budget = 5_000usize;
            walk_for_match(table, Path::new(base), base, &[f], &mut budget).is_some()
        })
    })
}

/// The values of the options that name the files a search reads.
fn wanted_names(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if let Some(v) = a
            .strip_prefix("--include=")
            .or_else(|| a.strip_prefix("--glob="))
        {
            out.push(v.to_string());
        } else if matches!(a.as_str(), "--include" | "-g" | "--glob") {
            out.extend(it.peek().map(|v| v.to_string()));
        }
    }
    out
}

/// Programs a `find` hands its matches to that print names and open nothing.
const NAMES_ONLY: &[&str] = &[
    "echo", "printf", "ls", "stat", "basename", "dirname", "realpath", "readlink", "test", "[",
    "true", "du",
];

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
            let hidden = long(&["--hidden", "-.", "-uu", "-uuu", "-u"]);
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
                || crate::shellparse::exec_commands(args).iter().any(|w| {
                    crate::shellparse::program_index(w)
                        .is_none_or(|i| !NAMES_ONLY.contains(&basename(&w[i])))
                });
            if !opens {
                return Vec::new();
            }
            let filters = crate::shellparse::find_filters(args);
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

/// The first letter of a bundle of short options that takes a value, with the letters before it and the value when it
/// stands in the same word: `-czf/tmp/a.tgz` gives `cz`, `f` and `/tmp/a.tgz`. `None` for a bundle with no such value.
pub(super) fn attached<'a>(a: &'a str, takes: &[char]) -> Option<(&'a str, char, &'a str)> {
    let letters = a.strip_prefix('-').filter(|l| !l.starts_with('-'))?;
    let (at, letter) = letters.char_indices().find(|(_, c)| takes.contains(c))?;
    let value = &letters[at + letter.len_utf8()..];
    (!value.is_empty()).then_some((&letters[..at], letter, value))
}

/// Whether a bundle of a search's short options ends with one whose value, the pattern, is the next word (`-rne`).
pub(super) fn ends_with_a_pattern(a: &str) -> bool {
    a.len() > 2 && !a.starts_with("--") && a.starts_with('-') && a.ends_with(['e', 'f'])
}

/// The place of the word that a search looks for: it is text, whatever it names. Only in the plain form, with options
/// that take no value: elsewhere every word may be a file.
pub(super) fn sought_word(words: &[String]) -> Option<usize> {
    const LONG: [&str; 9] = [
        "--include=",
        "--exclude=",
        "--exclude-dir=",
        "--color=",
        "--recursive",
        "--line-number",
        "--ignore-case",
        "--fixed-strings",
        "--files-with-matches",
    ];
    let i = crate::shellparse::program_index(words)?;
    let from = match basename(&words[i]) {
        "grep" | "egrep" | "fgrep" | "rg" => i + 1,
        "git" if words.get(i + 1).is_some_and(|w| w == "grep") => i + 2,
        _ => return None,
    };
    let at = (from..words.len()).find(|k| !is_flag(&words[*k]))?;
    let plain = |a: &String| match a.starts_with("--") {
        true => LONG.iter().any(|l| a.starts_with(l)),
        false => a[1..].chars().all(|c| "rRnilFEHhowsqc".contains(c)),
    };
    // A file has to follow, else the word may be one that a pipe of names was meant for.
    let text = words[from..at].iter().all(plain) && !words[at].contains(['$', '`']);
    text.then_some(at)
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
    let program = crate::shellparse::program_index(&p.words);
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

/// The files that `curl` and `wget` write: the one that is named, else one for each address, under its last part.
pub(super) fn download_targets(prog: &str, args: &[String]) -> Vec<String> {
    let wget = prog == "wget";
    let (file_letter, folder_long) = match wget {
        true => ('O', "--directory-prefix"),
        false => ('o', "--output-dir"),
    };
    let long_file = if wget {
        "--output-document"
    } else {
        "--output"
    };
    // The letters that take a value, so that a value in the same word is not read as letters.
    let takes: &[char] = match wget {
        true => &[
            'O', 'P', 'o', 'a', 'e', 'i', 'B', 't', 'T', 'w', 'Q', 'U', 'l', 'A', 'R', 'D', 'I',
            'X',
        ],
        false => &[
            'o', 'A', 'b', 'c', 'C', 'd', 'D', 'e', 'E', 'F', 'h', 'H', 'K', 'm', 'P', 'Q', 'r',
            't', 'T', 'u', 'U', 'w', 'x', 'X', 'y', 'Y', 'z',
        ],
    };
    let (mut named, mut folder, mut addresses) = (Vec::new(), None, Vec::new());
    let mut by_address = wget;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let long = a.split_once('=').filter(|_| a.starts_with("--"));
        if let Some((name, value)) = long {
            match name {
                n if n == long_file => named.push(value.to_string()),
                n if n == folder_long => folder = Some(value.to_string()),
                "--output-file" | "--append-output" | "--dump-header" | "--cookie-jar" => {
                    named.push(value.to_string())
                }
                _ => {}
            }
        } else if a == long_file {
            named.extend(it.next().cloned());
        } else if a == folder_long {
            folder = it.next().cloned();
        } else if matches!(
            a.as_str(),
            "--output-file" | "--append-output" | "--dump-header" | "--cookie-jar"
        ) {
            named.extend(it.next().cloned());
        } else if a.starts_with("--") {
            by_address |= a.starts_with("--remote-name");
        } else if let Some(letters) = a.strip_prefix('-').filter(|l| !l.is_empty()) {
            let at = letters.char_indices().find(|(_, c)| takes.contains(c));
            let flags = at.map_or(letters, |(k, _)| &letters[..k]);
            by_address |= !wget && flags.contains('O');
            let Some((k, letter)) = at else {
                continue;
            };
            let value = match &letters[k + 1..] {
                "" => it.next().cloned(),
                rest => Some(rest.to_string()),
            };
            match letter {
                l if l == file_letter => named.extend(value),
                'P' if wget => folder = value,
                'o' | 'a' if wget => named.extend(value),
                'D' | 'c' if !wget => named.extend(value),
                _ => {}
            }
        } else {
            addresses.push(a);
        }
    }
    let into = |name: &str| match &folder {
        Some(f) => [f.trim_end_matches('/'), name].join("/"),
        None => name.to_string(),
    };
    let documents = args
        .iter()
        .any(|a| a.starts_with("--output-document") || (wget && attached_or_last(a, 'O', takes)));
    // `wget -O FILE` writes the one file, whatever the addresses.
    if by_address && !(wget && documents) {
        for a in addresses {
            let path = a.split(['?', '#']).next().unwrap_or(a);
            let path = path.split_once("://").map_or(path, |(_, p)| p);
            let last = path
                .split_once('/')
                .map_or("", |(_, p)| p)
                .rsplit('/')
                .next()
                .unwrap_or("");
            named.push(into(if last.is_empty() { "index.html" } else { last }));
        }
        // The names of a list or of a whole site are not on the line.
        named.push(into("."));
    }
    named.retain(|n| n != "-");
    named
}

/// Whether a bundle of short options holds `letter`, before any other that takes a value.
fn attached_or_last(a: &str, letter: char, takes: &[char]) -> bool {
    a.strip_prefix('-')
        .filter(|l| !l.starts_with('-'))
        .and_then(|l| l.chars().find(|c| takes.contains(c)))
        == Some(letter)
}

/// Whether the command takes the names of files from its standard input. `xargs` stands before the program it runs.
fn takes_names(p: &Parsed) -> bool {
    let program = crate::shellparse::program_index(&p.words);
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
        let program = crate::shellparse::program_index(&p.words);
        let name = program.map_or("", |i| basename(&p.words[i]));
        // What these get after an option is the text of a comment, a reason or a pull request.
        let writes_texts =
            matches!(name, "gh" | "glab" | "git") || crate::shellparse::is_engine(name);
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
                    && crate::shellparse::program_index(&p.words).is_some_and(|i| {
                        matches!(basename(&p.words[i]), "parallel" | "cpio" | "read")
                    }))
        })
}

/// A command that reaches the state folder without naming it: by a pattern that can match it, or by
/// taking a folder above it whole.
pub(super) fn state_reach_denial(
    table: &Value,
    p: &Parsed,
    dir: &Option<String>,
    readings: &[HashMap<String, String>],
    feeds: bool,
) -> Option<Decision> {
    state_base(table).filter(|b| !b.is_empty())?;
    let message_at = text_words(&p.words);
    for (k, w) in p.named().enumerate() {
        if message_at.contains(&k) || !(is_pattern(w) || w.contains('$') || w.contains('{')) {
            continue;
        }
        if !spend(1 + w.len() / 16) {
            return Some(budget_denial());
        }
        for s in spellings(w, readings) {
            for t in std::iter::once(s.as_str()).chain(s.split_once('=').map(|(_, v)| v)) {
                if is_pattern(t)
                    && absolute_pattern(&expand_home(t), dir)
                        .is_some_and(|a| pattern_in_state(table, &a))
                {
                    return Some(state_denial());
                }
                // What a brace group or a variable gives is a path like any other.
                if !is_pattern(t)
                    && t.contains('/')
                    && target_abs(t, dir).is_some_and(|a| in_state_or_base(table, &a))
                {
                    return Some(state_denial());
                }
            }
        }
    }
    let i = crate::shellparse::program_index(&p.words)?;
    let prog = basename(&p.words[i]);
    let args = &p.words[i + 1..];
    for t in taken_whole(table, prog, args, dir, feeds) {
        for s in spellings(&t, readings) {
            let reaches = if is_pattern(&s) {
                absolute_pattern(&s, dir).is_some_and(|a| pattern_meets(table, &a).is_some())
            } else {
                target_abs(&s, dir)
                    .is_some_and(|a| above_state(table, &a) && !leaves_state_out(table, &a, args))
            };
            if reaches {
                return Some(state_denial());
            }
        }
    }
    None
}

/// Code for an interpreter that names the state folder by a pattern, or walks a folder above it.
pub(super) fn code_state_denial(
    table: &Value,
    code: &str,
    paths: &[String],
    dir: &Option<String>,
) -> Option<Decision> {
    const WALKS: &[&str] = &[
        "copytree",
        "os.walk",
        "rglob",
        "rmtree",
        "make_archive",
        "cpSync",
        "cp_r",
        "rm_rf",
        "recursive",
    ];
    let walks = WALKS.iter().any(|w| code.contains(w));
    let hit = paths.iter().any(|t| {
        let t = expand_home(t);
        if is_pattern(&t) {
            return absolute_pattern(&t, dir).is_some_and(|a| pattern_in_state(table, &a));
        }
        walks && target_abs(&t, dir).is_some_and(|a| above_state(table, &a))
    });
    hit.then(state_denial)
}

/// The search tool, which reads every file below its folder that its filters let through.
pub(super) fn search_denial(table: &Value, ti: &Value, cwd: &str) -> Option<Decision> {
    let at = ti["path"].as_str().filter(|p| !p.is_empty()).unwrap_or(".");
    if !above_state(table, &resolve(at, cwd)) {
        return None;
    }
    if ti["type"].as_str().is_some_and(|t| !t.starts_with("json")) {
        return None;
    }
    let wanted: Vec<String> = ti["glob"]
        .as_str()
        .into_iter()
        .flat_map(|g| g.split_whitespace())
        .map(str::to_string)
        .collect();
    filter_lets_state_through(table, &wanted).then(state_denial)
}

// ---------------------------------------------------------------- what a delete or a copy takes along

/// The closed places that lie outside the project: a folder above one of them is taken with it.
pub(super) fn outside_places(table: &Value) -> Vec<String> {
    let mut out: Vec<String> = state_base(table)
        .filter(|b| !b.is_empty())
        .map(|b| vec![b.to_string()])
        .unwrap_or_default();
    for f in table["harness"]["folders"].as_array().into_iter().flatten() {
        for k in ["abs", "real"] {
            if let Some(a) = f[k].as_str().filter(|a| a.starts_with('/')) {
                out.push(a.trim_end_matches('/').to_string());
            }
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
            let first = rel.split('/').next().unwrap_or("");
            if pattern {
                pattern_matches(last, first) && folder.join(&rel).exists()
            } else if whole {
                Path::new(source).join(&rel).exists()
            } else {
                last == first && folder.join(&rel).exists()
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

/// Whether a command changes the rights of a folder with all it holds.
pub(super) fn changes_rights_below(args: &[String]) -> bool {
    args.iter().any(|a| {
        a == "--recursive" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('R'))
    })
}

// ---------------------------------------------------------------- what poses as the human

/// Does a call of a question box carry an answer or a note of its own? The human gives them in the box.
pub(super) fn answers_itself(tool: &str, ti: &Value) -> bool {
    let given = |k: &str| ti[k].as_object().is_some_and(|m| !m.is_empty());
    crate::adapter::DATA
        .question_tools
        .iter()
        .any(|q| q.tool == tool)
        && (given("answers") || given("annotations"))
}

/// The hook events whose payload is a word of the human.
fn speaks(event: &str) -> bool {
    event.contains(['$', '`'])
        || crate::hooks::knows(event)
        || crate::around::hooktable::EVENTS.contains(&event)
}

/// The words that only the harness says to the engine: the two that record a word of the human, and the one that
/// seals who makes a call.
pub(super) const HARNESS_WORDS: [&str; 3] = ["human-turn", "hook", "guard"];

/// The arguments of a call of the engine, read by its own parser.
pub(super) fn engine_args(w: &[String]) -> crate::cli::Args {
    crate::cli::Args::parse(w.get(1..).unwrap_or(&[]))
}

/// The words of a call with every value that the line gives its variables.
pub(super) fn with_values(w: &[String], readings: &[HashMap<String, String>]) -> Vec<Vec<String>> {
    if !w.iter().any(|x| x.contains('$')) {
        return vec![w.to_vec()];
    }
    let mut out: Vec<Vec<String>> = readings
        .iter()
        .map(|r| w.iter().map(|x| subst_vars(x, r)).collect())
        .collect();
    out.dedup();
    out
}

/// The words of a call as the engine itself reads them, without its program and its options, wherever those
/// stand.
pub(super) fn as_the_engine_reads(w: &[String]) -> Vec<String> {
    engine_args(w).pos
}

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
    let calls = crate::shellparse::engine_calls(cmd);
    if calls.is_empty() {
        return Vec::new();
    }
    let known = |d: &String| !d.contains(['$', '`', '*']);
    let mut stands = vec![cwd.to_string()];
    for p in crate::shellparse::commands(cmd) {
        let Some(i) = crate::shellparse::program_index(&p.words) else {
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
    if let Some(run) = crate::shellparse::checked_command(words) {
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

/// The words of a call that are the call's own: without the command after `--` that the engine is given to run, which
/// is judged as a line of its own.
pub(super) fn own_words(words: &[String]) -> &[String] {
    let engine = crate::shellparse::program_index(words)
        .filter(|i| crate::shellparse::is_engine(&words[*i]))
        .filter(|i| crate::shellparse::checked_command(&words[*i..]).is_some());
    let end = engine.and_then(|i| words[i..].iter().position(|w| w == "--").map(|k| i + k));
    &words[..end.unwrap_or(words.len())]
}

/// A word of a parsed line as it stands in a new line. One with a sign of the shell in it was quoted. A wildcard and
/// a variable stay open: the parse does not say whether they were quoted, and the shell may have read them.
fn shell_word(w: &str) -> String {
    if w.is_empty() || w.contains(|c: char| c.is_whitespace() || ";|&<>()'\"\\#".contains(c)) {
        return format!("'{}'", w.replace('\'', "'\\''"));
    }
    w.to_string()
}

/// Do the words after `hook` name an event? A command of another program that has a word `hook` does not
/// record a turn.
fn hook_words(words: &[String]) -> bool {
    words
        .iter()
        .enumerate()
        .filter(|(_, w)| *w == "hook")
        .any(|(k, _)| words.get(k + 1).is_none_or(|e| speaks(e)))
}

/// A call of the command that records a turn, or of a hook of the engine, behind any program the parse does
/// not know, behind a variable, through cargo, or under another name of the engine's file.
pub(super) fn posing_denial(cmd: &str, parsed: &[Parsed]) -> Option<Decision> {
    use crate::shellparse as sp;
    for p in parsed {
        let Some(i) = sp::program_index(&p.words) else {
            continue;
        };
        let words = own_words(&p.words);
        let w = &words[i..];
        let prog = basename(&w[0]);
        if DATA_PROGRAMS.contains(&prog) {
            continue;
        }
        let cargo = prog == "cargo"
            && (w.get(1).is_some_and(|a| a == "run" || a == "r")
                || sp::cargo_run_args(&p.words).is_some());
        let behind = names_bf_word_call(words, "hook") && hook_words(w);
        // A program with a name of its own has words of its own (`fd --hidden human-turn`); a file named by its path or
        // by a variable may be the engine under another name.
        let said = match w[0].contains(['/', '$', '`']) {
            true => as_the_engine_reads(w),
            false => Vec::new(),
        };
        let renamed = match said.first().map(String::as_str) {
            Some("human-turn") => true,
            Some("hook") => said.get(1).is_some_and(|e| e == "ask-answer"),
            _ => false,
        };
        if behind || renamed || (cargo && hook_words(w)) {
            return Some(human_turn_denial());
        }
    }
    let through_cargo = sp::engine_calls(cmd)
        .iter()
        .any(|c| c.cargo && hook_words(&c.words));
    through_cargo.then(human_turn_denial)
}

/// Does a command run `bf guard`? That command seals the pass that says who makes a call, from the payload it
/// is given, so whoever runs it by hand can be any session and any agent. The word `guard` is an ordinary one,
/// so it counts only as the subcommand of the engine: straight after its name and its flags.
pub(super) fn makes_a_pass(cmd: &str, parsed: &[Parsed]) -> bool {
    use crate::shellparse as sp;
    let is_guard = |w: &[String]| as_the_engine_reads(w).first().is_some_and(|s| s == "guard");
    if sp::engine_calls(cmd).iter().any(|c| is_guard(&c.words)) {
        return true;
    }
    let dynamic = |w: &str| w.contains(['$', '`']);
    // A variable of the line that may hold the engine's name.
    let engine_in_a_variable = parsed.iter().flat_map(|p| &p.words).any(|w| {
        w.split_once('=')
            .is_some_and(|(_, v)| sp::is_engine(v) || dynamic(v))
    });
    // A line that names the engine, or a file the guard cannot tell, may put the engine's file under another name.
    let copies_the_engine = parsed
        .iter()
        .flat_map(|p| &p.words)
        .any(|w| sp::is_engine(w) || dynamic(w));
    parsed.iter().any(|p| {
        let Some(i) = sp::program_index(&p.words) else {
            return false;
        };
        let w = &p.words[i..];
        if takes_words_as_data(&w[0]) {
            return false;
        }
        (0..w.len()).any(|k| {
            let engine =
                sp::is_engine(&w[k]) || (dynamic(&w[k]) && (k == 0 || engine_in_a_variable));
            engine && is_guard(&w[k..])
        }) || (is_guard(w) && may_be_the_engine(&w[0], copies_the_engine))
    })
}

/// May a program named by a path be the engine's own file under another name? One of the engine's length is taken for
/// it, and one that is not there yet when the same line could make it from the engine (`made`).
fn may_be_the_engine(program: &str, made: bool) -> bool {
    if !program.contains('/') {
        return false;
    }
    let Ok(there) = std::fs::metadata(program) else {
        return made;
    };
    std::env::current_exe()
        .and_then(std::fs::metadata)
        .is_ok_and(|own| own.len() == there.len())
}

/// The command lines that a simple command carries in a setting: a git alias, a pager or an editor given
/// by an option or a variable, the line of `git rebase --exec`, `git bisect run` and
/// `git submodule foreach`. Only those that could pose as the human are given.
pub(super) fn carried_lines(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let start = crate::shellparse::program_index(words).unwrap_or(words.len());
    for w in &words[..start.min(words.len())] {
        out.extend(w.split_once('=').map(|(_, v)| v.to_string()));
    }
    if words.get(start).is_some_and(|p| basename(p) == "git") {
        let messages = commit_message_words(words);
        let args = &words[start + 1..];
        let after = |names: &[&str]| args.iter().position(|a| names.contains(&a.as_str()));
        for (k, a) in args.iter().enumerate() {
            if messages.contains(&(start + 1 + k)) {
                continue;
            }
            // The value of these is a text to look for or to print.
            const TEXTS: [&str; 6] = [
                "--grep=",
                "--author=",
                "--committer=",
                "--format=",
                "--pretty=",
                "--trailer=",
            ];
            if !TEXTS.iter().any(|t| a.starts_with(t)) {
                out.extend(a.split_once('=').map(|(_, v)| v.to_string()));
            }
            if matches!(a.as_str(), "--exec" | "-x") {
                out.extend(args.get(k + 1).cloned());
            }
        }
        if let Some(k) = after(&["config"]) {
            out.extend(args[k + 1..].iter().filter(|a| !is_flag(a)).cloned());
        }
        if after(&["bisect", "submodule"]).is_some() {
            if let Some(k) = after(&["run", "foreach"]) {
                out.push(args[k + 1..].join(" "));
            }
        }
    }
    out.into_iter()
        .map(|l| l.trim_start_matches('!').to_string())
        .filter(|l| {
            let low = l.to_lowercase();
            l.contains(char::is_whitespace)
                && (HARNESS_WORDS.iter().any(|w| low.contains(w))
                    || crate::adapter::DATA
                        .programs
                        .iter()
                        .any(|p| low.contains(p)))
        })
        .collect()
}
