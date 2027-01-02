//! What a command writes or deletes: by a redirect, by its arguments, or by the code it is fed; and whether a target is a closed
//! place, lies in one or takes one along.

use super::super::archives::{unpack_dir, unpacks_unnamed};
use super::super::find::find_filter_denial;
use super::super::programs::basename;
use super::super::refusals::{No, Reach};
use super::super::state_reach::spellings;
use super::super::targets::{covers_protected, judge_target, leaves_closed_out, target_abs};
use super::super::transfers::{
    brings_closed, goes_into_folder, landing_entries, transfer_parts, Transfer,
};
use super::super::variables::{bind_positional, neutral_positional, subst_vars};
use super::super::writers::{
    changes_rights_below, chmod_only_removes, git_index_only, writer_args,
};
use super::folder::Here;
use super::{input, no, spent, Command, Line, Write};
use crate::base::paths::normalize;
use crate::shell::words::git_sub;
use crate::shell::Parsed;
use crate::strings;
use std::path::Path;

pub(super) fn of_redirects(p: &Parsed) -> Vec<Write> {
    // A `..` leads out of the devices: `/dev/fd/../cwd` is the folder of the command.
    let is_device = |t: &str| {
        t.starts_with("/dev/")
            && !t.split('/').any(|part| part == "..")
            && below_a_number(t).is_none()
    };
    let targets = p.redirects.iter().filter(|t| !is_device(t));
    let one = |t: &String| {
        let part = strings::t("sweep_core.guard.check_bash.11", &[("t", t)]);
        let path = below_a_number(t).unwrap_or(t);
        (path.to_string(), part, Reach::Write)
    };
    targets.map(one).collect()
}

/// The path below an open folder, `/dev/fd/3/src/a`, which is read from the folder of the command.
fn below_a_number(t: &str) -> Option<&str> {
    let (number, path) = t.strip_prefix("/dev/fd/")?.split_once('/')?;
    (number.chars().all(|c| c.is_ascii_digit()) && !path.is_empty()).then_some(path)
}

/// What the arguments name, once nothing closed goes along as a whole.
pub(super) fn of_arguments(line: &Line, c: &Command) -> Result<Vec<Write>, No> {
    let args = without_what_git_leaves_out(line, c, input::arguments(c));
    let tp = transfer_parts(&c.prog, &args);
    takes_a_folder(line, c, &args, &tp)?;
    copies_into_a_folder(line, c, &tp)?;
    unpacks_into_a_folder(line, c, &args)?;
    // A `find` with a name filter that deletes, or hands its matches to a program that
    // writes: what counts is whether a protected file can be one of the matches.
    if c.prog == "find" {
        for r in &line.readings {
            spent(1 + c.args.len())?;
            let args: Vec<String> = c.args.iter().map(|w| subst_vars(w, r)).collect();
            no(find_filter_denial(line.table, &args, &c.here.start))?;
        }
    }
    Ok(targets(line, c, &args))
}

/// The arguments of `git checkout` and `git restore` without the folders whose closed places the call leaves out by name:
/// `git checkout -- . ':!factory'`. Only an exclusion written in plain words counts, by the letters it is written in: git
/// compares those and asks no disk, so `:!Factory`, or a link to the folder, leaves nothing out on any system.
fn without_what_git_leaves_out(line: &Line, c: &Command, args: Vec<String>) -> Vec<String> {
    let plain = |p: &str| {
        let first = p.chars().next();
        first.is_some_and(|f| f.is_alphanumeric() || matches!(f, '.' | '_'))
            && !p.contains(['*', '?', '[', '\\', '$', '`', '{'])
    };
    let is_checkout = c.prog == "git"
        && !input::via_xargs(c)
        && matches!(
            args.first().map(String::as_str),
            Some("checkout" | "restore")
        );
    if !is_checkout {
        return args;
    }
    let left_out: Vec<String> = args
        .iter()
        .filter_map(|a| {
            a.strip_prefix(":!")
                .or_else(|| a.strip_prefix(":^"))
                .or_else(|| a.strip_prefix(":(exclude)"))
        })
        .filter(|p| plain(p))
        .filter_map(|p| Some(normalize(&format!("{}/{p}", c.here.start.as_ref()?))))
        .collect();
    if left_out.is_empty() {
        return args;
    }
    let is_left = |a: &String| {
        target_abs(a, &c.here.start).is_some_and(|abs| {
            covers_protected(line.table, &abs).is_some()
                && leaves_closed_out(line.table, &abs, &left_out)
        })
    };
    args.into_iter().filter(|a| !is_left(a)).collect()
}

/// A target that is a folder holding a protected place (the project's root, `.claude`,
/// `.git`) is deleted, moved, re-permissioned, linked or checked out as a whole: refused
/// like a target inside the place.
fn takes_a_folder(line: &Line, c: &Command, args: &[String], tp: &Transfer) -> Result<(), No> {
    let start = &c.here.start;
    let all = writer_args(&c.prog, args, start);
    let covering: Vec<&String> = match c.prog.as_str() {
        // Taking permissions away (`chmod -R go-w .`) gives no access to anything.
        "chmod" if chmod_only_removes(args) => Vec::new(),
        "chmod" | "chown" if !changes_rights_below(args) => Vec::new(),
        "rm" | "rmdir" | "unlink" | "shred" | "chmod" | "chown" | "git" => all.iter().collect(),
        // Only `-delete` removes what the starting point holds; `-exec` runs a
        // command that is judged by itself.
        "find" if deletes_matches(c) => all.iter().collect(),
        // Every source of a move goes, with or without `-t`.
        "mv" => tp
            .sources
            .iter()
            .chain(tp.dest.iter().filter(|d| !goes_into_folder(tp, d, start)))
            .collect(),
        // A copy onto a name that is no folder yet makes that name: `cp -r evil .claude` makes the
        // protected folder out of `evil`.
        "cp" | "rsync" | "install" => tp
            .dest
            .iter()
            .filter(|d| target_abs(d, start).is_none_or(|a| !Path::new(&a).is_dir()))
            .collect(),
        // A link that replaces a folder (`ln -sfn x .claude`) takes it with it; a link
        // made inside a folder does not.
        "ln" => tp
            .dest
            .iter()
            .filter(|d| !goes_into_folder(tp, d, start))
            .collect(),
        _ => Vec::new(),
    };
    for t in covering {
        if let Some((abs, hit)) = covered(line, t, start) {
            return Err(No::TakesFolder {
                abs,
                hit,
                part: c.prog.clone(),
                target: t.clone(),
            });
        }
    }
    Ok(())
}

/// The path of a target and the closed place that it is or holds.
fn covered(line: &Line, target: &str, start: &Option<String>) -> Option<(String, String)> {
    let abs = target_abs(target, start)?;
    let hit = covers_protected(line.table, &abs)?;
    Some((abs, hit))
}

fn deletes_matches(c: &Command) -> bool {
    c.args.iter().any(|a| a == "-delete")
}

/// Whether one of the short options in a word such as `-xR` is among these letters.
fn has_letter(a: &str, letters: &[char]) -> bool {
    a.starts_with('-') && !a.starts_with("--") && a[1..].contains(letters)
}

/// A folder copied or synchronised into a folder that holds a protected place, from a
/// source that is, or holds, a protected folder's name or its whole contents. (Unpacking
/// an archive there is not judged: see docs/engine.md.)
fn copies_into_a_folder(line: &Line, c: &Command, tp: &Transfer) -> Result<(), No> {
    if !matches!(c.prog.as_str(), "cp" | "rsync") {
        return Ok(());
    }
    let is_recursive =
        |a: &String| a == "--recursive" || a == "--archive" || has_letter(a, &['r', 'R', 'a']);
    let recursive = c.prog == "rsync" || c.args.iter().any(is_recursive);
    // `cp -rT a b` puts what `a` holds into `b`, whatever `a` is called.
    if !recursive && !tp.plain {
        return Ok(());
    }
    let start = &c.here.start;
    let lands = tp.dest.as_ref().and_then(|dest| covered(line, dest, start));
    let Some((abs, hit)) = lands else {
        return Ok(());
    };
    for s in tp.sources.iter().flat_map(|s| spellings(s, &line.readings)) {
        let last = s.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        let whole = tp.plain || s.ends_with('/') || matches!(last, "." | "..");
        // What the source holds now tells whether it can land there.
        let brings =
            target_abs(&s, start).is_some_and(|src| brings_closed(line.table, &src, &abs, whole));
        if brings {
            return Err(No::TakesFolder {
                abs,
                hit,
                part: c.prog.clone(),
                target: s,
            });
        }
    }
    Ok(())
}

/// Unpacking, with no member named, into a folder that holds a protected place
/// (`tar xf a.tar -C .claude`): whatever the archive holds lands there.
fn unpacks_into_a_folder(line: &Line, c: &Command, args: &[String]) -> Result<(), No> {
    let prog = c.prog.as_str();
    let is_archiver = matches!(prog, "tar" | "bsdtar" | "gtar" | "unzip" | "7z" | "7za");
    if !is_archiver || !unpacks_unnamed(prog, args) {
        return Ok(());
    }
    let root = line.table["root"].as_str().unwrap_or("");
    let is_root = |abs: &str| abs.trim_end_matches('/') == root.trim_end_matches('/');
    let into = unpack_dir(prog, args)
        .and_then(|d| target_abs(&d, &c.here.start).map(|abs| (d, abs)))
        .filter(|(_, abs)| !is_root(abs));
    if let Some((d, abs)) = into {
        if let Some(hit) = covers_protected(line.table, &abs) {
            return Err(No::TakesFolder {
                abs,
                hit,
                part: c.prog.clone(),
                target: d,
            });
        }
    }
    Ok(())
}

/// Every target that the arguments name, with what happens to it.
fn targets(line: &Line, c: &Command, args: &[String]) -> Vec<Write> {
    let (prog, start) = (&c.prog, &c.here.start);
    let key = match input::via_xargs(c) {
        true => "sweep_core.guard.check_bash.35",
        false => "sweep_core.guard.check_bash.36",
    };
    let reach = reach_of(c, args);
    writer_args(prog, args, start)
        .into_iter()
        .flat_map(|t| {
            landing_entries(line.table, prog, &t, args, start, &line.readings).unwrap_or(vec![t])
        })
        .map(|t| {
            let part = strings::t(key, &[("prog", prog), ("t", &t)]);
            (t, part, reach)
        })
        .collect()
}

/// What happens to the targets of a command.
fn reach_of(c: &Command, args: &[String]) -> Reach {
    let prog = c.prog.as_str();
    let git_removes = prog == "git"
        && git_sub(&c.p.words[c.at..])
            .is_some_and(|(k, s)| s == "rm" && !git_index_only("rm", &c.p.words[c.at + k + 1..]));
    let deletes = matches!(prog, "rm" | "rmdir" | "unlink" | "shred")
        || (prog == "find"
            && (deletes_matches(c)
                || !c
                    .args
                    .iter()
                    .any(|a| a.starts_with("-fprint") || a == "-fls")));
    if deletes || git_removes {
        Reach::Delete
    } else if matches!(prog, "chmod" | "chown" | "chgrp")
        && !(prog == "chmod" && chmod_only_removes(args))
        && args
            .iter()
            .any(|a| a == "--recursive" || has_letter(a, &['R']))
    {
        Reach::Perm
    } else if prog == "mkdir"
        || (prog == "install" && c.args.iter().any(|a| a == "-d" || a == "--directory"))
    {
        Reach::Make
    } else {
        Reach::Write
    }
}

/// Whether the command changes or removes files that are there, and makes none: a pattern among its words stands for them.
fn edits_what_is_there(p: &Parsed) -> bool {
    let program = crate::shell::program_index(&p.words);
    program.is_some_and(|i| matches!(basename(&p.words[i]), "sed" | "perl" | "rm"))
}

/// Judge every target of a command.
pub(super) fn judge(line: &Line, p: &Parsed, here: &Here, writes: Vec<Write>) -> Result<(), No> {
    let edits = !line.brings_files && edits_what_is_there(p);
    for (t, part, reach) in with_parameters(line, p, writes) {
        let on_disk = edits && !p.redirects.contains(&t);
        let reached = (reach, on_disk);
        let found = judge_target(line.table, &t, &here.start, &part, reached, &line.readings)?;
        // Whatever the writer, a target that is a folder above a protected place (`.claude`,
        // `.bf`, the root) is made, replaced or filled whole: refused like a write inside it.
        if has_a_rule_of_its_own(&part, reach) {
            continue;
        }
        for (abs, _) in found.iter().filter(|(_, pattern)| pattern.is_none()) {
            if let Some(hit) = covers_protected(line.table, abs) {
                return Err(No::TakesFolder {
                    abs: abs.clone(),
                    hit,
                    part,
                    target: t,
                });
            }
        }
    }
    Ok(())
}

/// In a `sh -c` string, `$0`, `$1` and `$@` are the words given after the string: they
/// are judged as the paths they stand for. A string that sets its own parameters with
/// `set --` keeps them as variables the line does not assign. In a script fed to a
/// shell the parameters are unknown and stand for a path the caller named.
fn with_parameters(line: &Line, p: &Parsed, writes: Vec<Write>) -> Vec<Write> {
    if p.scope == 0 || line.sets_positional.contains(&p.scope) {
        return writes;
    }
    let mut out = Vec::new();
    for (t, part, reach) in writes {
        match &p.bound {
            Some(args) => {
                let all = bind_positional(&t, args).into_iter();
                out.extend(all.map(|v| (v, part.clone(), reach)));
            }
            None => out.push((neutral_positional(&t), part, reach)),
        }
    }
    out
}

/// Archives have their own rule, and taking permissions away gives no access.
fn has_a_rule_of_its_own(part: &str, reach: Reach) -> bool {
    // The copies are judged by what they bring, and making a folder that
    // is there changes nothing.
    const OWN: [&str; 16] = [
        "`tar`",
        "`bsdtar`",
        "`gtar`",
        "`unzip`",
        "`chmod`",
        "`chown`",
        // These fill a folder with files that they name, and each name they give is
        // judged by itself.
        "`chgrp`",
        "`7z`",
        "`7za`",
        "`curl`",
        "`wget`",
        "`patch`",
        "`cp`",
        "`rsync`",
        "`install`",
        "`ln`",
    ];
    matches!(reach, Reach::Make) || OWN.iter().any(|n| part.starts_with(n))
}
