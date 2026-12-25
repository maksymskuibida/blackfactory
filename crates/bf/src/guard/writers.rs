//! What a program writes or deletes, by its arguments.

use super::archives::{tar_targets, unzip_targets};
use super::code_text::shell_text_writes;
use super::programs::{
    attached_or_last, basename, is_flag, long_option, COMPRESSORS, COPIERS, EDITORS, SHELLS,
    WRITERS,
};
use super::temp_names::mktemp_targets;
use super::transfers::transfer_targets;
use crate::shell::words::git_sub;

/// The folders a command is told to work in by the standard options of the programs a build uses:
/// `make -C`, `make -sC`, `make --directory=`/`--dir=`, `tar -C`/`--directory`, `git -C` (before the
/// subcommand), `cargo --target-dir`/`--manifest-path`, `npm --prefix`, `env -C`/`--chdir`, and a
/// `CARGO_TARGET_DIR=` assignment. Other programs' options (`grep -C 3`, `git log -C`) are not folders.
pub(super) fn folder_operands(prog: &str, words: &[String], i: usize) -> Vec<String> {
    let args = &words[i + 1..];
    let mut out: Vec<String> = Vec::new();
    for w in &words[..=i] {
        if let Some(v) = w.strip_prefix("CARGO_TARGET_DIR=") {
            out.push(v.to_string());
        }
    }
    // `env -C X prog ...`: the program the line runs comes after the wrapper.
    for (k, a) in words[..i].iter().enumerate() {
        if a == "-C" || a == "--chdir" {
            if let Some(n) = words.get(k + 1) {
                out.push(n.clone());
            }
        } else if let Some(v) = a.strip_prefix("--chdir=") {
            out.push(v.to_string());
        }
    }
    let attached = |a: &str, long: &str| -> Option<String> {
        // `--directory=X`, or an abbreviation of at least three letters (`--dir=X`).
        let (name, v) = a.strip_prefix("--")?.split_once('=')?;
        (name.len() >= 3 && long.starts_with(name)).then(|| v.to_string())
    };
    let separate = |a: &str, long: &str, next: Option<&String>| -> Option<String> {
        let name = a.strip_prefix("--")?;
        (name.len() >= 3 && long.starts_with(name)).then(|| next.cloned())?
    };
    match prog {
        "make" | "gmake" | "tar" => {
            for (k, a) in args.iter().enumerate() {
                if let Some(v) = attached(a, "directory") {
                    out.push(v);
                } else if let Some(v) = separate(a, "directory", args.get(k + 1)) {
                    out.push(v);
                } else if a.starts_with('-') && !a.starts_with("--") && a.len() >= 2 {
                    // `-C X`, `-sC X`, `-kC X`, and `-CX`.
                    if a.ends_with('C') {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                    } else if let Some(at) = a.find('C') {
                        if prog != "tar" || at == 1 {
                            let v = &a[at + 1..];
                            if !v.is_empty() {
                                out.push(v.to_string());
                            }
                        }
                    }
                }
            }
        }
        "git" => {
            let mut k = 0;
            while k < args.len() && args[k].starts_with('-') {
                match args[k].as_str() {
                    "-C" | "--work-tree" => {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                        k += 1;
                    }
                    "-c" | "--git-dir" | "--namespace" | "--exec-path" => k += 1,
                    a => {
                        if let Some(v) = a.strip_prefix("--work-tree=") {
                            out.push(v.to_string());
                        } else if let Some(v) = a.strip_prefix("-C").filter(|v| !v.is_empty()) {
                            out.push(v.to_string());
                        }
                    }
                }
                k += 1;
            }
        }
        "cargo" => {
            for (k, a) in args.iter().enumerate() {
                for flag in ["--target-dir", "--manifest-path"] {
                    if a == flag {
                        if let Some(n) = args.get(k + 1) {
                            out.push(n.clone());
                        }
                    } else if let Some(v) = a.strip_prefix(&format!("{flag}=")) {
                        out.push(v.to_string());
                    }
                }
            }
        }
        "npm" => {
            for (k, a) in args.iter().enumerate() {
                if a == "--prefix" {
                    if let Some(n) = args.get(k + 1) {
                        out.push(n.clone());
                    }
                } else if let Some(v) = a.strip_prefix("--prefix=") {
                    out.push(v.to_string());
                }
            }
        }
        "env" => {
            for (k, a) in args.iter().enumerate() {
                if a == "-C" || a == "--chdir" {
                    if let Some(n) = args.get(k + 1) {
                        out.push(n.clone());
                    }
                } else if let Some(v) = a.strip_prefix("--chdir=") {
                    out.push(v.to_string());
                }
            }
        }
        _ => {}
    }
    out
}

/// The paths of the arguments of `chmod`, `chown` and the like, without the words that are not paths: the
/// mode or owner, and the values of options.
fn writer_paths(prog: &str, args: &[String]) -> Vec<String> {
    if prog == "mktemp" {
        return mktemp_targets(args);
    }
    let by_reference = args
        .iter()
        .any(|a| a == "--reference" || a.starts_with("--reference="));
    let valued: &[&str] = match prog {
        "truncate" => &["-s", "--size", "-r", "--reference"],
        "mkdir" => &["-m", "--mode"],
        "touch" => &["-t", "-d", "--date", "-r", "--reference"],
        // The patch file is read. The folder is one that `patch` changes files in, and the patch names them.
        "patch" => &["-i", "--input", "-p", "--strip", "-F", "--fuzz"],
        _ => &[],
    };
    let mut out = Vec::new();
    // The first word of `chmod` and `chown` is the mode or the owner, not a path.
    let mut mode_given = !matches!(prog, "chmod" | "chown") || by_reference;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if valued.contains(&a.as_str()) {
            it.next();
        } else if is_flag(a) {
            // A mode that removes permission (`-w`, `-x`) looks like an option; no option of `chmod`
            // is spelled with only these letters.
            if prog == "chmod" && !mode_given && a[1..].chars().all(|c| "rwxXstugoa".contains(c)) {
                mode_given = true;
            }
        } else if !mode_given {
            mode_given = true;
        } else {
            out.push(a.clone());
        }
    }
    out
}

/// Is the mode word of `chmod` one that only takes permissions away (`go-w`, `a-x,o-r`)?
pub(super) fn chmod_only_removes(args: &[String]) -> bool {
    let Some(mode) = args.iter().find(|a| !is_flag(a)) else {
        return false;
    };
    !mode.is_empty()
        && mode.split(',').all(|clause| {
            clause.split_once('-').is_some_and(|(who, what)| {
                who.chars().all(|c| "ugoa".contains(c))
                    && !what.is_empty()
                    && what.chars().all(|c| "rwxXst".contains(c))
            })
        })
}

/// The `(mode, path)` entries `git update-index --cacheinfo` is given: `mode,object,path` or three words.
fn cacheinfo_entries(rest: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if long_option(&rest[i], "--cacheinfo", 4) {
            if let Some(v) = rest.get(i + 1) {
                if v.contains(',') {
                    let mut it = v.splitn(3, ',');
                    let mode = it.next().unwrap_or("").to_string();
                    let _object = it.next();
                    out.push((mode, it.next().unwrap_or("").to_string()));
                    i += 2;
                    continue;
                }
                if let (Some(_), Some(p)) = (rest.get(i + 2), rest.get(i + 3)) {
                    out.push((v.clone(), p.clone()));
                    i += 4;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Does `git` with these arguments only change the index? `restore --staged` without `--worktree`, and
/// `rm --cached`, leave the files in the working tree alone.
pub(super) fn git_index_only(sub: &str, rest: &[String]) -> bool {
    let has = |long: &str, short: &str| {
        rest.iter().any(|a| {
            a == long
                || (!short.is_empty()
                    && a.starts_with('-')
                    && !a.starts_with("--")
                    && a[1..].contains(short))
        })
    };
    match sub {
        "restore" => has("--staged", "S") && !has("--worktree", "W"),
        "rm" => has("--cached", ""),
        _ => false,
    }
}

/// The paths a program writes or deletes, from its arguments. Programs that only read give none. `dir` is
/// the folder the command runs in: a copy into a folder lands on the file inside it, so whether the
/// destination is a folder is read from disk.
pub(super) fn writer_args(prog: &str, args: &[String], dir: &Option<String>) -> Vec<String> {
    let words = |keep: &dyn Fn(&String) -> bool| args.iter().filter(|a| keep(a)).cloned().collect();
    match prog {
        "install" if args.iter().any(|a| a == "-d" || a == "--directory") => {
            words(&|a| !is_flag(a))
        }
        _ if prog == "mv" || COPIERS.contains(&prog) => transfer_targets(prog, args, dir),
        _ if WRITERS.contains(&prog) => writer_paths(prog, args),
        "dd" => args
            .iter()
            .filter_map(|a| a.strip_prefix("of=").map(|s| s.to_string()))
            .collect(),
        "sed" | "perl" | "ruby" => edited_in_place(prog, args),
        "find" => found_and_written(args),
        "git" => git_paths(args),
        "curl" | "wget" => download_targets(prog, args),
        "tar" => tar_targets(args),
        "unzip" | "7z" | "7za" => unzip_targets(prog, args),
        _ if COMPRESSORS.contains(&prog) => packed(args),
        _ if EDITORS.contains(&prog) => words(&|a| !is_flag(a) && !a.starts_with('+')),
        // It writes `xx` followed by a number.
        "csplit" => vec!["xx".to_string()],
        "split" => vec![split_prefix(args)],
        "sort" => sort_output(args),
        "uniq" | "xxd" | "zip" | "ditto" | "iconv" | "base64" | "openssl" | "gpg" => {
            filter_output(prog, args)
        }
        _ => Vec::new(),
    }
}

/// The files that `sed`, `perl` or `ruby` edits in place.
fn edited_in_place(prog: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let in_place = args.iter().any(|a| {
        a == "--in-place"
            || a.starts_with("--in-place=")
            || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('i'))
    });
    if in_place {
        let mut script_given = false;
        let mut skip = false;
        let mut it = args.iter().peekable();
        while let Some(a) = it.next() {
            if skip {
                skip = false;
                script_given = true;
                continue;
            }
            if a.starts_with("--") {
                if a == "--expression" || a == "--file" {
                    skip = true;
                }
                continue;
            }
            if is_flag(a) {
                // This machine's sed takes the backup suffix as the next word, and an empty one
                // (`-i ''`) is not the script.
                if prog == "sed"
                    && a.ends_with('i')
                    && it.peek().map(|n| n.is_empty()) == Some(true)
                {
                    it.next();
                    continue;
                }
                if a.ends_with('e')
                    || (prog == "sed" && a.ends_with('f'))
                    || (prog == "perl" && a.ends_with('E'))
                {
                    skip = true;
                }
                continue;
            }
            if !script_given {
                // The first word that is not an option is the script.
                script_given = true;
                continue;
            }
            out.push(a.clone());
        }
    }
    out
}

/// Whether `find` hands its starting points to code, and whether that code can write what it is given (a redirect, an
/// `rm`).
fn hands_to_code(args: &[String]) -> (bool, bool) {
    // Only `-delete` removes what the starting point holds; the command after `-exec` is judged
    // by itself, with `{}` read as each starting point.
    // A shell given `{}` as an argument (`-exec sh -c 'rm -f $1' _ {} \;`) reaches it only as `$1` or
    // `$@`, which the inner code is not read for, so the starting points stay write targets there.
    let mut hands_start_to_code = false;
    // The handed code can write what it is given (a redirect, an `rm`).
    let mut code_writes = false;
    let mut k = 0;
    while k < args.len() {
        if matches!(args[k].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
            let mut j = k + 1;
            let mut words: Vec<&String> = Vec::new();
            while j < args.len() && args[j] != ";" && args[j] != "+" {
                words.push(&args[j]);
                j += 1;
            }
            // A wrapper (`env`, `nice`, `timeout`, ...) before the program is read through.
            let owned: Vec<String> = words.iter().map(|w| (*w).clone()).collect();
            if let Some(pi) = crate::shell::program_index(&owned) {
                let b = basename(&owned[pi]);
                if (SHELLS.contains(&b) || b == "eval")
                    && owned.iter().skip(pi + 1).any(|w| w.contains("{}"))
                {
                    hands_start_to_code = true;
                    if shell_text_writes(&owned[pi + 1..]) {
                        code_writes = true;
                    }
                }
            }
            k = j;
        }
        k += 1;
    }
    (hands_start_to_code, code_writes)
}

/// What `find` deletes, hands to code that writes, or prints into.
fn found_and_written(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let (hands_start_to_code, code_writes) = hands_to_code(args);
    // A name filter binds what is deleted or handed to the code: the matches are named files below the
    // starting point, not the starting point. The code of the command is judged with `{}` read as those
    // matches (see `shell`), and a delete against the protected places by `find_filter_hit`.
    let filters = crate::shell::find_filters(args);
    let names: Vec<&String> = filters
        .iter()
        .filter(|f| !f.path)
        .map(|f| &f.pattern)
        .collect();
    let delete = args.iter().any(|x| x == "-delete");
    let mut starts = crate::shell::find_starts(args);
    if starts.is_empty() {
        starts.push(".".to_string());
    }
    if (delete || code_writes) && !names.is_empty() {
        // Known gap (named in docs/engine.md): a match deeper than the starting point's own folder
        // is judged as if it were in it; the landing step holds the whole branch to the unit's list.
        for s in &starts {
            for n in &names {
                out.push(format!("{}/{}", s.trim_end_matches('/'), n));
            }
        }
    } else if (hands_start_to_code && (filters.is_empty() || code_writes)) || delete {
        out.extend(starts);
    }
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "-fprint" | "-fprintf" | "-fprint0" | "-fls") {
            out.extend(it.next().cloned());
        }
    }
    out
}

/// The paths that a command of git writes, deletes or puts into the index.
fn git_paths(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut full = vec!["git".to_string()];
    full.extend(args.iter().cloned());
    if let Some((i, sub)) = git_sub(&full) {
        if matches!(sub, "checkout" | "restore" | "rm" | "mv" | "clean")
            && !git_index_only(sub, &full[i + 1..])
        {
            out.extend(full[i + 1..].iter().filter(|a| !is_flag(a)).cloned());
        }
        if sub == "checkout-index" {
            out.extend(full[i + 1..].iter().filter(|a| !is_flag(a)).cloned());
        }
        if sub == "update-index" {
            out.extend(
                cacheinfo_entries(&full[i + 1..])
                    .into_iter()
                    .map(|(_, p)| p),
            );
        }
    }
    out
}

/// What a program that packs or unpacks single files writes.
fn packed(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    // `-c`, `--stdout`, `-t`, `-l`: nothing is written.
    let quiet = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--stdout" | "--to-stdout" | "--test" | "--list" | "--help" | "--version"
        ) || (a.starts_with('-')
            && !a.starts_with("--")
            && a[1..]
                .chars()
                .any(|c| matches!(c, 'c' | 't' | 'l' | 'h' | 'V')))
    });
    if !quiet {
        // The value of an option that takes one (`-T 4`, `-b 9`) is not a file; `-o out` names one.
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if matches!(
                a.as_str(),
                "-T" | "--threads"
                    | "-b"
                    | "-B"
                    | "-M"
                    | "--memory"
                    | "-S"
                    | "--suffix"
                    | "-j"
                    | "-p"
                    | "--block-size"
                    | "-w"
                    | "--window"
            ) {
                it.next();
            } else if matches!(a.as_str(), "-o" | "--output") {
                out.extend(it.next().cloned());
            } else if !is_flag(a) {
                out.push(a.clone());
            }
        }
    }
    out
}

/// `split [options] [input [prefix]]` writes `prefix` followed by a suffix, `x` by default, in the
/// working directory.
fn split_prefix(args: &[String]) -> String {
    let mut positional: Vec<&String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if matches!(
            a.as_str(),
            "-l" | "-b"
                | "-n"
                | "-a"
                | "-C"
                | "--lines"
                | "--bytes"
                | "--number"
                | "--suffix-length"
                | "--line-bytes"
                | "--additional-suffix"
                | "-f"
                | "--filter"
                | "-t"
                | "--separator"
        ) {
            it.next();
        } else if !is_flag(a) {
            positional.push(a);
        }
    }
    positional
        .get(1)
        .map(|s| s.to_string())
        .unwrap_or_else(|| "x".to_string())
}

/// The file that `sort` writes.
fn sort_output(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-o" || a == "--output" {
            out.extend(it.next().cloned());
        } else if let Some(f) = a.strip_prefix("--output=") {
            out.push(f.to_string());
        } else if a.starts_with("-o") && !a.starts_with("--") && a.len() > 2 {
            out.push(a[2..].to_string());
        }
    }
    out
}

/// Does this program, with these arguments, delete files or edit them in place?
pub(super) fn deletes_or_edits(prog: &str, args: &[String]) -> bool {
    if matches!(
        prog,
        "rm" | "rmdir" | "unlink" | "shred" | "truncate" | "mv" | "chmod" | "chown" | "tee"
    ) {
        return true;
    }
    if prog == "find" {
        return args.iter().any(|a| a == "-delete");
    }
    if prog == "sed" || prog == "perl" || prog == "ruby" {
        return args.iter().any(|a| {
            a == "--in-place"
                || a.starts_with("--in-place=")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('i'))
        });
    }
    if prog == "git" {
        let mut full = vec!["git".to_string()];
        full.extend(args.iter().cloned());
        return matches!(
            git_sub(&full),
            Some((_, "rm" | "clean" | "checkout" | "restore"))
        );
    }
    false
}

/// The file a filter writes besides standard output: the second file of `uniq` and `xxd`, the output
/// option of `base64`, `openssl`, `gpg` and `iconv`, the archive of `zip`, the destination of `ditto`.
fn filter_output(prog: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let valued: &[&str] = match prog {
        "uniq" => &[
            "-f",
            "-s",
            "-w",
            "--skip-fields",
            "--skip-chars",
            "--check-chars",
        ],
        "xxd" => &["-c", "-g", "-l", "-s", "-o", "-n", "-i"],
        _ => &[],
    };
    let mut positional: Vec<&String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if valued.contains(&a.as_str()) {
            it.next();
            continue;
        }
        match prog {
            "base64" | "gpg" | "iconv" | "openssl" => {
                if matches!(a.as_str(), "-o" | "--output" | "-out" | "--out") {
                    out.extend(it.next().cloned());
                    continue;
                }
                if let Some(f) = a.strip_prefix("--output=") {
                    out.push(f.to_string());
                    continue;
                }
            }
            _ => {}
        }
        if !is_flag(a) {
            positional.push(a);
        }
    }
    match prog {
        "uniq" | "xxd" => out.extend(positional.get(1).map(|s| s.to_string())),
        "zip" => out.extend(positional.first().map(|s| s.to_string())),
        "ditto" => out.extend(
            positional
                .last()
                .filter(|_| positional.len() > 1)
                .map(|s| s.to_string()),
        ),
        _ => {}
    }
    out
}

/// The files that `curl` and `wget` write: the one that is named, else one for each address, under its last part.
fn download_targets(prog: &str, args: &[String]) -> Vec<String> {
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

/// Whether a command changes the rights of a folder with all it holds.
pub(super) fn changes_rights_below(args: &[String]) -> bool {
    args.iter().any(|a| {
        a == "--recursive" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('R'))
    })
}
