//! The guard's rule of the design roles (U-97, D-111, D-113): a designer, a design reviewer and a UI/UX
//! designer design and judge only, so a shell command of theirs is refused when it builds or runs cargo,
//! runs a check with `bf evidence run`, or copies a repository of the workspace or a folder of
//! `.bf/work`. Reading stays free.
//!
//! The line is read once. Each simple command comes with the program a shell would run (after
//! assignments and wrappers such as `env`, `sudo`, `xargs` and `rustup run`), the folder it runs in (the
//! session's folder, followed across `cd`, `pushd` and `popd` and moved by `env -C`), and its options
//! read by the program's own table, so a long option, a shortened long option and `--name=value` mean
//! what the short letter means. Every rule below judges that one reading.
//!
//! Stated limit, as for the repair judge: the agent type is the one the harness puts in the hook
//! payload, and a designer started under another type is not caught.

use super::{
    assigned_vars, basename, bf_rest, deny, mktemp_names, subst_vars, target_abs, under,
    var_readings, Decision,
};
use crate::shellparse::Parsed;
use crate::strings::t;
use serde_json::Value;
use std::collections::HashMap;

/// The agent types the rule binds.
const ROLES: &[&str] = &["designer", "design-reviewer", "uiux-designer"];

/// The only cargo subcommands a design role may run: short and read-only. Any other (`install`, `miri`,
/// `llvm-cov`, a subcommand read from stdin by `xargs`) is refused, and so is the program form
/// `cargo-<sub>` of any subcommand not on this list.
const CARGO_ALLOWED: &[&str] = &[
    "version",
    "--version",
    "-V",
    "--list",
    "--explain",
    "metadata",
    "tree",
    "search",
    "help",
    "--help",
    "-h",
];

/// Does the rule bind this agent type?
pub fn binds(agent: &str) -> bool {
    ROLES.contains(&agent)
}

fn refuse(key: &str, values: &[(&str, &str)]) -> Decision {
    deny(
        &t(&format!("guard_design.{key}.refused"), values),
        &t(&format!("guard_design.{key}.because"), &[]),
        &[&t(&format!("guard_design.{key}.step"), &[])],
        &t(&format!("guard_design.{key}.worked"), &[]),
    )
}

// ---------------------------------------------------------------- options, by each program's table

/// How a program reads its options, as far as this rule needs: the short letters that take a value,
/// and each long name with the letter it stands for and whether it takes a value. Where the program
/// accepts a shortened long name (GNU tools, git), `abbrev` reads one that stays unambiguous in the table;
/// a program that takes only whole names (`rsync`, `ditto`) has it off, so a whole option of its own
/// (`--partial`) is never taken for a longer one of the table (`--partial-dir`).
struct Opts {
    short_value: &'static str,
    long: &'static [(&'static str, char, bool)],
    abbrev: bool,
}

/// One item of a command's arguments, in order.
enum Item {
    /// An option, by its letter, with its value when it takes one.
    Opt(char, Option<String>),
    /// A word that is not an option.
    Word(String),
}

/// The letter a long option name that is not in the table stands for: none.
const UNKNOWN: char = '\0';

fn read_opts(args: &[String], o: &Opts) -> Vec<Item> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < args.len() {
        let a = args[k].as_str();
        k += 1;
        if a == "--" {
            out.extend(args[k..].iter().map(|w| Item::Word(w.clone())));
            break;
        }
        if let Some(long) = a.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let exact = o.long.iter().find(|(n, ..)| *n == name);
            let found = exact.or_else(|| {
                let mut hits = o
                    .long
                    .iter()
                    .filter(|(n, ..)| o.abbrev && name.len() >= 3 && n.starts_with(name));
                match (hits.next(), hits.next()) {
                    (Some(h), None) => Some(h),
                    _ => None,
                }
            });
            match found {
                Some((_, c, true)) => {
                    let v = inline.or_else(|| {
                        k += 1;
                        args.get(k - 1).cloned()
                    });
                    out.push(Item::Opt(*c, v));
                }
                Some((_, c, false)) => out.push(Item::Opt(*c, None)),
                None => out.push(Item::Opt(UNKNOWN, inline)),
            }
            continue;
        }
        if a.len() > 1 && a.starts_with('-') {
            let cs: Vec<char> = a[1..].chars().collect();
            for (n, c) in cs.iter().enumerate() {
                if o.short_value.contains(*c) {
                    let rest: String = cs[n + 1..].iter().collect();
                    let v = if rest.is_empty() {
                        k += 1;
                        args.get(k - 1).cloned()
                    } else {
                        Some(rest)
                    };
                    out.push(Item::Opt(*c, v));
                    break;
                }
                out.push(Item::Opt(*c, None));
            }
            continue;
        }
        out.push(Item::Word(a.to_string()));
    }
    out
}

fn has(items: &[Item], letters: &str) -> bool {
    items
        .iter()
        .any(|i| matches!(i, Item::Opt(c, _) if letters.contains(*c)))
}

fn value_of(items: &[Item], letter: char) -> Option<&str> {
    items.iter().rev().find_map(|i| match i {
        Item::Opt(c, v) if *c == letter => v.as_deref(),
        _ => None,
    })
}

fn words(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Word(w) => Some(w.as_str()),
            _ => None,
        })
        .collect()
}

const CP: Opts = Opts {
    short_value: "tS",
    long: &[
        ("recursive", 'r', false),
        ("archive", 'a', false),
        ("target-directory", 't', true),
        ("suffix", 'S', true),
    ],
    abbrev: true,
};

const ZIP: Opts = Opts {
    short_value: "bntPZsO",
    long: &[
        ("recurse-paths", 'r', false),
        ("recurse-patterns", 'R', false),
        ("temp-path", 'b', true),
        ("suffixes", 'n', true),
        ("output-file", 'O', true),
        ("password", 'P', true),
        ("compression-method", 'Z', true),
        ("split-size", 's', true),
    ],
    abbrev: true,
};

const RSYNC: Opts = Opts {
    short_value: "efBTM",
    long: &[
        ("rsh", 'e', true),
        ("filter", 'f', true),
        ("exclude", UNKNOWN, true),
        ("include", UNKNOWN, true),
        ("exclude-from", UNKNOWN, true),
        ("include-from", UNKNOWN, true),
        ("files-from", UNKNOWN, true),
        ("temp-dir", 'T', true),
        ("link-dest", UNKNOWN, true),
        ("compare-dest", UNKNOWN, true),
        ("copy-dest", UNKNOWN, true),
        ("partial-dir", UNKNOWN, true),
        ("backup-dir", UNKNOWN, true),
        ("suffix", UNKNOWN, true),
        ("chmod", UNKNOWN, true),
        ("chown", UNKNOWN, true),
        ("log-file", UNKNOWN, true),
        ("password-file", UNKNOWN, true),
        ("rsync-path", UNKNOWN, true),
    ],
    abbrev: false,
};

const DITTO: Opts = Opts {
    short_value: "",
    long: &[("arch", UNKNOWN, true), ("bom", UNKNOWN, true)],
    abbrev: false,
};

const TAR: Opts = Opts {
    // `-L` and `-H` take no value in the bsdtar of macOS, so they are read as plain letters.
    short_value: "fCbTXKNgVIs",
    long: &[
        ("create", 'c', false),
        ("append", 'r', false),
        ("update", 'u', false),
        ("catenate", 'A', false),
        ("concatenate", 'A', false),
        ("extract", 'x', false),
        ("get", 'x', false),
        ("list", 't', false),
        ("diff", 'd', false),
        ("compare", 'd', false),
        ("delete", 'D', false),
        ("file", 'f', true),
        ("directory", 'C', true),
        ("files-from", 'T', true),
        ("exclude-from", 'X', true),
        ("exclude", UNKNOWN, true),
        ("format", 'H', true),
        ("blocking-factor", 'b', true),
        ("use-compress-program", 'I', true),
        ("transform", UNKNOWN, true),
        ("newer", 'N', true),
        ("listed-incremental", 'g', true),
        ("label", 'V', true),
    ],
    abbrev: true,
};

const GIT_CLONE: Opts = Opts {
    short_value: "bojuc",
    long: &[
        ("branch", 'b', true),
        ("origin", 'o', true),
        ("jobs", 'j', true),
        ("upload-pack", 'u', true),
        ("config", 'c', true),
        ("depth", UNKNOWN, true),
        ("reference", UNKNOWN, true),
        ("reference-if-able", UNKNOWN, true),
        ("separate-git-dir", UNKNOWN, true),
        ("filter", UNKNOWN, true),
        ("template", UNKNOWN, true),
        ("shallow-since", UNKNOWN, true),
        ("shallow-exclude", UNKNOWN, true),
        ("server-option", UNKNOWN, true),
        ("bundle-uri", UNKNOWN, true),
        ("ref-format", UNKNOWN, true),
        ("revision", UNKNOWN, true),
    ],
    abbrev: true,
};

const GIT_ARCHIVE: Opts = Opts {
    short_value: "o",
    long: &[
        ("remote", 'R', true),
        ("output", 'o', true),
        ("prefix", UNKNOWN, true),
        ("format", UNKNOWN, true),
        ("exec", UNKNOWN, true),
        ("add-file", UNKNOWN, true),
    ],
    abbrev: true,
};

// ---------------------------------------------------------------- the reading of the line

/// One simple command as the rule reads it.
struct Step {
    /// The program's name, without its folder.
    prog: String,
    /// The words after the program.
    args: Vec<String>,
    /// The assignments and wrapper words before the program.
    lead: Vec<String>,
    /// The folder the command runs in, `None` when the line does not show it.
    dir: Option<String>,
}

/// The folders a line moves through: per shell and subshell, the last folder for `cd -`, and the stack
/// of `pushd`. A `cd` inside `( )` or `$( )` holds only there.
struct Folders {
    cwd: String,
    dirs: HashMap<(usize, Vec<usize>), Option<String>>,
    prev: Option<String>,
    stack: Vec<Option<String>>,
}

impl Folders {
    fn start(&self, p: &Parsed) -> Option<String> {
        for k in (0..=p.frame.len()).rev() {
            if let Some(d) = self.dirs.get(&(p.scope, p.frame[..k].to_vec())) {
                return d.clone();
            }
        }
        self.dirs
            .get(&(p.parent, Vec::new()))
            .cloned()
            .unwrap_or_else(|| Some(self.cwd.clone()))
    }

    /// Follow `cd`, `pushd` or `popd` with its words after the program.
    fn moves(&mut self, p: &Parsed, prog: &str, args: &[String], vars: &HashMap<String, String>) {
        let here = self.start(p);
        let given = args
            .iter()
            .find(|a| !(a.starts_with('-') && a.len() > 1))
            .map(|s| subst_vars(s, vars));
        let target = given.unwrap_or_else(|| {
            if prog == "cd" {
                "~".into()
            } else {
                String::new()
            }
        });
        let stack_move = prog == "popd"
            || (prog == "cd" && target == "-")
            || (prog == "pushd" && (target.is_empty() || target.starts_with(['+', '-'])));
        // A relative folder that `CDPATH` may send elsewhere, `~-`, `~+` and `~user`, and a pattern:
        // the line does not show where they lead.
        let plain = target.starts_with('/')
            || target == "~"
            || target.starts_with("~/")
            || target.starts_with("$HOME")
            || target == "."
            || target == ".."
            || target.starts_with("./")
            || target.starts_with("../");
        let after = if stack_move {
            match prog {
                "popd" if target.is_empty() => self.stack.pop().flatten(),
                "cd" => self.prev.clone(),
                _ => None,
            }
        } else if target.contains(['*', '?', '[', '{'])
            || (target.starts_with('~') && !plain)
            || (vars.contains_key("CDPATH") && !plain)
        {
            None
        } else {
            target_abs(&target, &here)
        };
        if prog == "pushd" && !stack_move {
            self.stack.push(here.clone());
        }
        self.prev = here;
        self.dirs.insert((p.scope, p.frame.clone()), after);
    }
}

/// A word with `$PWD` read as the folder the command runs in (a relative `.` when the line does not
/// show it), and `${HOME}` as `$HOME`.
fn with_pwd(w: &str, dir: &Option<String>) -> String {
    if !w.contains('$') {
        return w.to_string();
    }
    let here = dir.as_deref().unwrap_or(".");
    w.replace("${PWD}", here)
        .replace("$PWD", here)
        .replace("${HOME}", "$HOME")
}

/// The folder `env -C <dir>` (`--chdir`) runs its program in, from the words before the program.
fn env_chdir(lead: &[String], here: &Option<String>) -> Option<Option<String>> {
    let mut in_env = false;
    let mut out = None;
    let mut k = 0;
    while k < lead.len() {
        let w = lead[k].as_str();
        if basename(w) == "env" {
            in_env = true;
        } else if in_env && (w == "-C" || w == "--chdir") {
            out = lead.get(k + 1).map(|d| target_abs(d, here));
            k += 1;
        } else if let Some(d) = w.strip_prefix("--chdir=").filter(|_| in_env) {
            out = Some(target_abs(d, here));
        } else if in_env && !w.starts_with('-') && !w.contains('=') {
            in_env = false;
        }
        k += 1;
    }
    out
}

/// The simple commands of the line, each with its program and its folder, under one reading of the
/// variables the line sets.
fn steps(parsed: &[Parsed], cwd: &str, vars: &HashMap<String, String>) -> Vec<Step> {
    let mut f = Folders {
        cwd: cwd.to_string(),
        dirs: HashMap::from([((0, Vec::new()), Some(cwd.to_string()))]),
        prev: None,
        stack: Vec::new(),
    };
    let mut out = Vec::new();
    for p in parsed {
        let Some(i) = crate::shellparse::program_index(&p.words) else {
            continue;
        };
        let prog = basename(&p.words[i]).to_string();
        let mut lead: Vec<String> = p.words[..i].iter().map(|w| subst_vars(w, vars)).collect();
        let here = f.start(p);
        let dir = env_chdir(&lead, &here).unwrap_or(here);
        let args: Vec<String> = p.words[i + 1..]
            .iter()
            .map(|w| with_pwd(&subst_vars(w, vars), &dir))
            .collect();
        // `export GIT_DIR=...` earlier on the line reaches git as a prefix does.
        if let Some(g) = vars.get("GIT_DIR") {
            if !lead.iter().any(|w| w.starts_with("GIT_DIR=")) {
                lead.push(format!("GIT_DIR={g}"));
            }
        }
        if matches!(prog.as_str(), "cd" | "pushd" | "popd") {
            f.moves(p, &prog, &args, vars);
        }
        out.push(Step {
            prog,
            args,
            lead,
            dir,
        });
    }
    out
}

// ---------------------------------------------------------------- what a command copies

/// Does a command copy a checkout: yes, no, or the guard cannot tell (a relative path in a folder the
/// line does not show)?
#[derive(PartialEq, Clone, Copy)]
enum Hit {
    No,
    Yes,
    Unknown,
}

fn any(hits: impl IntoIterator<Item = Hit>) -> Hit {
    let mut out = Hit::No;
    for h in hits {
        match h {
            Hit::Yes => return Hit::Yes,
            Hit::Unknown => out = Hit::Unknown,
            Hit::No => {}
        }
    }
    out
}

/// Is a path, as a command gives it, a checkout? A remote place (`host:path`, `https://...`) is not, a
/// word built at run time is not judged, and a relative path in an unknown folder is unknown.
fn place(table: &Value, p: &str, dir: &Option<String>) -> Hit {
    let p = p.strip_prefix("file://").unwrap_or(p);
    let remote = p.contains("://")
        || p.split_once(':')
            .is_some_and(|(host, _)| !host.is_empty() && !host.contains('/'));
    if remote || p.is_empty() || p.contains('`') || (p.contains('$') && !p.starts_with("$HOME")) {
        return Hit::No;
    }
    match target_abs(p, dir) {
        Some(abs) if is_checkout(table, &abs) => Hit::Yes,
        Some(_) => Hit::No,
        None => Hit::Unknown,
    }
}

/// Is the folder a command runs in a checkout?
fn folder(table: &Value, dir: &Option<String>) -> Hit {
    match dir {
        Some(d) if is_checkout(table, d) => Hit::Yes,
        Some(_) => Hit::No,
        None => Hit::Unknown,
    }
}

/// Is the path a repository of the workspace (or one that holds it), or a folder of `.bf/work`?
fn is_checkout(table: &Value, abs: &str) -> bool {
    let wp = table["work_prefix"].as_str().unwrap_or("");
    if !wp.is_empty() && under(abs, wp).is_some() {
        return true;
    }
    let root = table["root"].as_str().unwrap_or("");
    let repos = table["repos"].as_array().into_iter().flatten();
    std::iter::once(root)
        .chain(repos.filter_map(|r| r["path"].as_str()))
        .filter(|p| !p.is_empty())
        .any(|p| {
            let p = p.trim_end_matches('/');
            // The repository itself, or a folder that holds it.
            let a = abs.trim_end_matches('/');
            // A path inside a repository's `.git` folder holds its whole history.
            a == p
                || abs == "/"
                || under(p, abs).is_some()
                || under(a, &format!("{p}/.git")).is_some()
        })
}

fn copies(table: &Value, s: &Step) -> Hit {
    let dir = &s.dir;
    let at = |p: &str| place(table, p, dir);
    match s.prog.as_str() {
        "cp" => {
            let items = read_opts(&s.args, &CP);
            if !has(&items, "rRa") {
                return Hit::No;
            }
            let pos = words(&items);
            let sources: &[&str] = if value_of(&items, 't').is_some() {
                &pos
            } else if pos.len() >= 2 {
                &pos[..pos.len() - 1]
            } else {
                &[]
            };
            any(sources.iter().map(|p| at(p)))
        }
        // `zip -r <archive> <source>...` copies a checkout whole; `zip -R` recurses by pattern from the
        // folder it runs in.
        "zip" => {
            let items = read_opts(&s.args, &ZIP);
            let pos = words(&items);
            let by_path = if has(&items, "r") && pos.len() >= 2 {
                any(pos[1..].iter().map(|p| at(p)))
            } else {
                Hit::No
            };
            let by_pattern = if has(&items, "R") {
                folder(table, dir)
            } else {
                Hit::No
            };
            any([by_path, by_pattern])
        }
        "rsync" | "ditto" => {
            let items = read_opts(&s.args, if s.prog == "rsync" { &RSYNC } else { &DITTO });
            let pos = words(&items);
            if pos.len() < 2 {
                return Hit::No;
            }
            any(pos[..pos.len() - 1].iter().map(|p| at(p)))
        }
        "tar" => {
            // The old form gives the letters as the first word without a dash (`tar cf a.tar src`).
            let mut args = s.args.clone();
            if let Some(first) = args.first_mut().filter(|a| !a.starts_with('-')) {
                *first = format!("-{first}");
            }
            let items = read_opts(&args, &TAR);
            // Only a mode that writes an archive from files copies them; reading one (`t`, `x`, `d`)
            // does not. A line with no mode the table knows is read as one that writes.
            let reads = has(&items, "txdD") && !has(&items, "cruA");
            if reads {
                return Hit::No;
            }
            // `-C` moves the folder for the words after it.
            let mut base = dir.clone();
            let mut based = false;
            let mut hits = Vec::new();
            for i in &items {
                match i {
                    Item::Opt('C', Some(d)) => {
                        base = target_abs(d, &base);
                        based = true;
                    }
                    Item::Word(w) => hits.push(place(table, w, &base)),
                    _ => {}
                }
            }
            if based {
                hits.push(folder(table, &base));
            }
            any(hits)
        }
        "git" => git_copies(table, s),
        _ => Hit::No,
    }
}

fn git_copies(table: &Value, s: &Step) -> Hit {
    // The folder (`-C`, in order) and the repository (`--git-dir`, `GIT_DIR=`) git runs on. Git takes
    // its own options before the subcommand by their full names only.
    let mut base = s.dir.clone();
    let mut git_dir: Option<Option<String>> = s
        .lead
        .iter()
        .find_map(|w| w.strip_prefix("GIT_DIR="))
        .map(|d| target_abs(d, &base));
    let a = &s.args;
    let mut i = 0;
    while i < a.len() {
        let w = a[i].as_str();
        if let Some(d) = w.strip_prefix("--git-dir=") {
            git_dir = Some(target_abs(d, &base));
            i += 1;
        } else if w == "--git-dir" || w == "-C" {
            if let Some(d) = a.get(i + 1) {
                if w == "-C" {
                    base = target_abs(d, &base);
                } else {
                    git_dir = Some(target_abs(d, &base));
                }
            }
            i += 2;
        } else if matches!(
            w,
            "-c" | "--work-tree"
                | "--namespace"
                | "--config-env"
                | "--super-prefix"
                | "--list-cmds"
        ) {
            i += 2;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    let rest = &a[i..];
    let repo = git_dir.unwrap_or_else(|| base.clone());
    let Some(sub) = rest.first().map(|x| x.as_str()) else {
        return Hit::No;
    };
    match sub {
        "clone" => {
            let items = read_opts(&rest[1..], &GIT_CLONE);
            words(&items)
                .first()
                .map_or(Hit::No, |src| place(table, src, &base))
        }
        // `bundle` writes the whole history of the repository it runs on.
        "bundle" => folder(table, &repo),
        // `git archive` writes the tree of its repository, or of the one `--remote` names.
        "archive" => {
            let items = read_opts(&rest[1..], &GIT_ARCHIVE);
            match value_of(&items, 'R') {
                Some(r) => any([place(table, r, &base), folder(table, &repo)]),
                None => folder(table, &repo),
            }
        }
        "worktree" if rest.get(1).map(|x| x.as_str()) == Some("add") => folder(table, &repo),
        _ => Hit::No,
    }
}

// ---------------------------------------------------------------- cargo

/// The cargo subcommand a command runs, from either form: `cargo <sub>` (cargo's own options and a
/// `+toolchain` may come first) or the program `cargo-<sub>`. `Some("")` for `cargo` with no subcommand.
fn cargo_sub(s: &Step) -> Option<String> {
    if let Some(sub) = s.prog.strip_prefix("cargo-") {
        return Some(sub.to_string());
    }
    if s.prog != "cargo" {
        return None;
    }
    let w = &s.args;
    let mut i = 0;
    while i < w.len() {
        let a = w[i].as_str();
        match a {
            "-C" | "--manifest-path" | "--config" | "-Z" | "--color" | "--target-dir"
            | "--explain" => i += 2,
            _ if a.starts_with('-') || a.starts_with('+') => i += 1,
            // Cargo's built-in short forms name the same subcommands.
            "b" => return Some("build".into()),
            "c" => return Some("check".into()),
            "t" => return Some("test".into()),
            "r" => return Some("run".into()),
            _ => return Some(a.to_string()),
        }
    }
    Some(String::new())
}

/// The refusal of a cargo call, or `None` when it may run.
fn cargo_denial(s: &Step) -> Option<Decision> {
    let sub = cargo_sub(s)?;
    if CARGO_ALLOWED.contains(&sub.as_str()) {
        return None;
    }
    // The options of a call with no subcommand (`cargo --version`, `cargo --list`) are read here.
    if sub.is_empty() && s.args.iter().any(|a| CARGO_ALLOWED.contains(&a.as_str())) {
        return None;
    }
    Some(refuse("cargo", &[("sub", &sub)]))
}

/// The refusal for a shell command of a design role, or `None` when it may run.
pub fn shell_denial(cmd: &str, cwd: &str, table: &Value) -> Option<Decision> {
    for c in crate::shellparse::engine_calls(cmd) {
        if c.cargo {
            continue;
        }
        let rest = bf_rest(&c.words);
        if rest.first().map(|x| x.as_str()) == Some("evidence")
            && rest.get(1).map(|x| x.as_str()) == Some("run")
        {
            return Some(refuse("evidence", &[]));
        }
    }
    let parsed = crate::shellparse::commands(cmd);
    // An alias a line sets for cargo (`CARGO_ALIAS_X=test cargo x`, `export CARGO_ALIAS_X=test; cargo x`,
    // `--config 'alias.x="test"'`) may be any barred subcommand: its words cannot be read here.
    let sets_alias = parsed.iter().any(|p| {
        p.words
            .iter()
            .any(|w| w.to_ascii_uppercase().starts_with("CARGO_ALIAS_"))
    });
    for p in &parsed {
        let is_cargo = crate::shellparse::program_index(&p.words)
            .is_some_and(|i| basename(&p.words[i]) == "cargo");
        if is_cargo && (sets_alias || crate::shellparse::cargo_alias_args(&p.words).is_some()) {
            return Some(refuse("cargo", &[("sub", "alias")]));
        }
    }
    // Each reading of the variables the line sets (a loop's variable takes each of its words in turn).
    let mut readings = var_readings(&assigned_vars(&parsed));
    if readings.is_empty() {
        readings.push(HashMap::new());
    }
    // A folder made by `mktemp` is a temporary one, outside every repository.
    let temps = mktemp_names(cmd);
    let all: Vec<Step> = readings
        .iter_mut()
        .flat_map(|vars| {
            for name in &temps {
                vars.insert(name.clone(), "/tmp/bf-mktemp".into());
            }
            steps(&parsed, cwd, vars)
        })
        .collect();
    for s in all {
        if let Some(d) = cargo_denial(&s) {
            return Some(d);
        }
        let shown = || {
            std::iter::once(s.prog.as_str())
                .chain(s.args.iter().map(|a| a.as_str()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        match copies(table, &s) {
            Hit::Yes => return Some(refuse("copy", &[("command", &shown())])),
            Hit::Unknown => return Some(refuse("copy_unknown", &[("command", &shown())])),
            Hit::No => {}
        }
    }
    None
}
